#![windows_subsystem = "windows"]

mod config;
mod contrast;
mod i18n;
mod measure;
mod media;
mod render;
mod settings;
mod skins;
mod weather;

use config::{Config, Layer, WidgetCfg};
use contrast::Backdrop;
use i18n::{Lang, Strings};
use measure::{now_ms, Engine};
use render::{Content, Gfx, Surface};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, INFINITE};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const T_TICK: usize = 1;
const T_RELOAD: usize = 2;
const T_ZORDER: usize = 4;
const T_RESYNC: usize = 5;
const ZDELAYS: [u32; 4] = [10, 30, 100, 300]; // ms: Progman is raised a moment after the focus event
const ID_RELOAD: usize = 1;
const ID_OPEN: usize = 2;
const ID_QUIT: usize = 3;
const ID_SETTINGS: usize = 4;
const ID_UNLOAD: usize = 5;
const ID_LOCK: usize = 6;
const ID_LAYOUT: usize = 100; // + index in skins::list
const ID_SKIN: usize = 1000; // + index in skins::modules
const CLASS: PCWSTR = w!("MoteWindow");

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static CONTROL: Cell<isize> = const { Cell::new(0) };
    static ZSTEP: Cell<usize> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    /// Skin being dragged and where the cursor was when it started.
    static DRAG: RefCell<Option<(String, POINT)>> = const { RefCell::new(None) };
}

/// Runs `f` on the app unless it is already borrowed (e.g. a message arriving mid-reload).
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|c| c.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

struct Monitor {
    rect: RECT,
    full: RECT,
    dpi: u32,
    primary: bool,
}

fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn cb(hm: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        let list = &mut *(lp.0 as *mut Vec<Monitor>);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(hm, &mut mi).as_bool() {
            let (mut dx, mut dy) = (96, 96);
            let _ = GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            list.push(Monitor { rect: mi.rcWork, full: mi.rcMonitor, dpi: dx, primary: mi.dwFlags & 1 != 0 });
        }
        TRUE
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut list as *mut _ as isize));
    }
    list.sort_by_key(|m| !m.primary);
    if list.is_empty() {
        let r = RECT { left: 0, top: 0, right: 1280, bottom: 720 };
        list.push(Monitor { rect: r, full: r, dpi: 96, primary: true });
    }
    list
}

// ---------------------------------------------------------------- widgets

struct Widget {
    hwnd: HWND,
    surface: Surface,
    cfg: WidgetCfg,
    scale: f32,
    dst: POINT,
    size: SIZE,
    /// Full rectangle of the monitor, to find the wallpaper behind the widget.
    screen: RECT,
    last: String,
    group: String,
    locked: bool,
    name: String,
    ex: WINDOW_EX_STYLE,
}

/// Where a widget's window goes and how: all that cannot change without a new window.
struct Place {
    dst: POINT,
    size: SIZE,
    ex: WINDOW_EX_STYLE,
    scale: f32,
    screen: RECT,
}

fn place(cfg: &WidgetCfg, layer: Layer, locked: bool, mons: &[Monitor]) -> Place {
    let mon = mons.get(cfg.monitor).unwrap_or(&mons[0]);
    let scale = mon.dpi as f32 / 96.0;
    let px = |v: f32| (v * scale).round() as i32;
    let (ww, wh) = (px(cfg.width as f32).max(1), px(cfg.height as f32).max(1));
    let r = mon.rect;
    let (ax, ay) = cfg.anchor.origin((ww, wh), (r.right - r.left, r.bottom - r.top));
    let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    if locked && cfg.action.is_empty() {
        ex |= WS_EX_TRANSPARENT; // click-through
    }
    if layer == Layer::Top {
        ex |= WS_EX_TOPMOST; // set at creation: more reliable than SetWindowPos afterwards
    }
    Place {
        dst: POINT { x: r.left + ax + px(cfg.x as f32), y: r.top + ay + px(cfg.y as f32) },
        size: SIZE { cx: ww.min(render::MAX_SIDE), cy: wh.min(render::MAX_SIDE) },
        ex,
        scale,
        screen: mon.full,
    }
}

impl Drop for Widget {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl Widget {
    fn create(
        gfx: &Gfx,
        name: &str,
        cfg: &WidgetCfg,
        layer: Layer,
        locked: bool,
        mons: &[Monitor],
    ) -> windows::core::Result<Widget> {
        let Place { dst, size, ex, scale, screen } = place(cfg, layer, locked, mons);
        let (x, y, ww, wh) = (dst.x, dst.y, size.cx, size.cy);
        // Before the window: if this fails there is nothing to clean up.
        let surface = Surface::new(gfx, ww, wh)?;
        unsafe {
            let hwnd = CreateWindowExW(
                ex,
                CLASS,
                w!("Mote"),
                WS_POPUP,
                x,
                y,
                ww,
                wh,
                None,
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?;
            let wd = Widget {
                hwnd,
                surface,
                cfg: cfg.clone(),
                scale,
                dst,
                size,
                screen,
                last: String::new(),
                group: Widget::group_of(name, cfg),
                locked,
                name: name.to_string(),
                ex,
            };
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            // After showing: placing a hidden window in the z-order is not reliable.
            place_top_level(hwnd, layer);
            Ok(wd)
        }
    }

    fn present(&self) -> windows::core::Result<()> {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (self.cfg.opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&self.dst),
                Some(&self.size),
                Some(self.surface.hdc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }

    fn group_of(name: &str, cfg: &WidgetCfg) -> String {
        if cfg.group.is_empty() {
            name.to_string()
        } else {
            cfg.group.clone()
        }
    }

    /// Draws and presents if what is shown changed (or `force`). False if that failed.
    fn refresh(&mut self, gfx: &Gfx, engine: &Engine, backdrop: Option<&Backdrop>, force: bool) -> bool {
        let content = Content::new(&self.cfg, engine);
        let key = content.key();
        if !force && key == self.last {
            return true;
        }
        let m = self.screen;
        let (left, top) = (self.dst.x - m.left, self.dst.y - m.top);
        let behind = backdrop.map(|b| move |x, y| b.at(left + x, top + y, m.right - m.left, m.bottom - m.top));
        let behind = behind.as_ref().map(|f| f as &dyn Fn(i32, i32) -> f32);
        let painted = self.surface.paint(gfx, &self.cfg, self.scale, &content, behind).is_ok();
        if !self.locked || !self.cfg.action.is_empty() {
            self.surface.make_grabbable();
        }
        let shown = painted && self.present().is_ok();
        if shown {
            self.last = key;
        }
        shown
    }
}

/// Showing the desktop raises Progman over the widgets: put them back whenever focus moves.
unsafe extern "system" fn on_focus(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    // Progman is raised just after the event, so re-place now and once more shortly after.
    replace_bottom();
    ZSTEP.with(|z| z.set(0));
    with_app(|a| unsafe { SetTimer(Some(a.control), T_ZORDER, ZDELAYS[0], None) });
}

fn replace_bottom() {
    with_app(|a| {
        if a.layer == Layer::Bottom {
            for wd in &a.widgets {
                place_top_level(wd.hwnd, Layer::Bottom);
            }
        }
    });
}

fn place_top_level(hwnd: HWND, layer: Layer) {
    unsafe {
        // HWND_BOTTOM would put the widget under Progman, which paints the wallpaper: invisible.
        // SetWindowPos inserts *behind* its anchor, so anchor on the window above Progman
        // (HWND_TOP if there is none): over wallpaper and icons, under every app window.
        let after = match (layer, FindWindowW(w!("Progman"), PCWSTR::null())) {
            (Layer::Top, _) => HWND_TOPMOST,
            (_, Ok(p)) => match GetWindow(p, GW_HWNDPREV) {
                Ok(above) if above == hwnd => return,
                Ok(above) => above,
                Err(_) => HWND_TOP,
            },
            _ => HWND_BOTTOM,
        };
        let _ = SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

// ---------------------------------------------------------------- application

struct App {
    control: HWND,
    path: PathBuf,
    stamp: Option<SystemTime>,
    lang: Lang,
    layer: Layer,
    engine: Engine,
    gfx: Gfx,
    widgets: Vec<Widget>,
    backdrop: Option<Backdrop>,
    icon: HICON,
    error: Option<String>,
}

impl App {
    fn strings(&self) -> Strings {
        self.lang.strings()
    }

    /// Reads the config file. A broken file keeps the current setup and shows the error in the tray.
    fn load(&mut self) {
        self.stamp = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        match config::read(&self.path).and_then(|src| config::parse(&src)) {
            Ok(cfg) => {
                self.error = None;
                self.apply(cfg);
            }
            Err(e) => {
                self.error = Some(e);
                if self.widgets.is_empty() {
                    if let Ok(cfg) = config::parse(config::DEFAULT_TOML) {
                        self.apply(cfg);
                    }
                }
            }
        }
        self.tray(NIM_MODIFY);
    }

    fn apply(&mut self, cfg: Config) {
        self.lang = Lang::resolve(&cfg.general.language);
        self.layer = cfg.general.layer;
        self.engine = Engine::new(&cfg.measure, Lang::locale_for(&cfg.general.language));
        let mons = monitors();
        self.backdrop = if cfg.general.adaptive { Backdrop::load() } else { None };
        // Unlocking and resuming reload with nothing moved: redraw in the same windows, or they blink.
        if self.redraw(&cfg, &mons) {
            self.schedule();
            return;
        }
        self.widgets.clear();
        for (name, wc) in cfg.widget.iter().filter(|(_, w)| w.enabled) {
            match Widget::create(&self.gfx, name, wc, self.layer, cfg.general.locked, &mons) {
                Ok(mut wd) => {
                    wd.refresh(&self.gfx, &self.engine, self.backdrop.as_ref(), true);
                    self.widgets.push(wd);
                }
                Err(e) => self.error = Some(e.message()),
            }
        }
        self.schedule();
    }

    /// Puts `cfg` into the existing windows. False if any has to be created, moved or resized.
    fn redraw(&mut self, cfg: &Config, mons: &[Monitor]) -> bool {
        let wanted: Vec<_> = cfg.widget.iter().filter(|(_, w)| w.enabled).collect();
        if wanted.len() != self.widgets.len() {
            return false;
        }
        for (wd, (name, wc)) in self.widgets.iter_mut().zip(wanted) {
            let p = place(wc, self.layer, cfg.general.locked, mons);
            if wd.name != *name || wd.dst != p.dst || wd.size != p.size || wd.ex != p.ex || wd.scale != p.scale {
                return false;
            }
            wd.cfg = wc.clone();
            wd.screen = p.screen;
            wd.group = Widget::group_of(name, wc);
            wd.locked = cfg.general.locked;
            if !wd.refresh(&self.gfx, &self.engine, self.backdrop.as_ref(), true) {
                return false;
            }
        }
        true
    }

    fn widget(&self, hwnd: HWND) -> Option<&Widget> {
        self.widgets.iter().find(|w| w.hwnd == hwnd)
    }

    /// Moves every widget of `group` by (dx, dy) screen pixels from its saved position.
    fn drag(&self, group: &str, dx: i32, dy: i32) {
        for wd in self.widgets.iter().filter(|w| w.group == group) {
            unsafe {
                let _ = SetWindowPos(
                    wd.hwnd,
                    None,
                    wd.dst.x + dx,
                    wd.dst.y + dy,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    /// Ends a drag: writes the new position without reloading (the windows are already there).
    fn drop_at(&mut self, group: &str, dx: i32, dy: i32) {
        let Some(scale) = self.widgets.iter().find(|w| w.group == group).map(|w| w.scale) else { return };
        let (lx, ly) = ((dx as f32 / scale).round() as i64, (dy as f32 / scale).round() as i64);
        let saved = config::read(&self.path)
            .and_then(|c| skins::shift(&c, group, lx, ly))
            .and_then(|c| config::write(&self.path, &c).map_err(|e| e.to_string()));
        if let Err(e) = saved {
            self.drag(group, 0, 0);
            self.error = Some(e);
            self.tray(NIM_MODIFY);
            return;
        }
        self.stamp = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        for wd in self.widgets.iter_mut().filter(|w| w.group == group) {
            wd.dst.x += dx;
            wd.dst.y += dy;
            wd.refresh(&self.gfx, &self.engine, self.backdrop.as_ref(), true);
        }
    }

    fn tick(&mut self) {
        if self.engine.update(now_ms()) {
            for wd in &mut self.widgets {
                wd.refresh(&self.gfx, &self.engine, self.backdrop.as_ref(), false);
            }
        }
        self.schedule();
    }

    /// One timer, set for the next measure that is due. Nothing runs in between.
    fn schedule(&self) {
        unsafe {
            match self.engine.next_due() {
                Some(due) => {
                    let ms = due.saturating_sub(now_ms()).clamp(50, 3_600_000) as u32;
                    SetTimer(Some(self.control), T_TICK, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(self.control), T_TICK);
                }
            }
        }
    }

    fn tray(&self, op: NOTIFY_ICON_MESSAGE) {
        let tip = match &self.error {
            Some(e) => format!("Mote - {}: {}", self.strings().config_error, e.lines().next().unwrap_or("")),
            None => "Mote".to_string(),
        };
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.control,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        for (d, s) in nid.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
            *d = s;
        }
        unsafe {
            let _ = Shell_NotifyIconW(op, &nid);
        }
    }
}

fn changed_on_disk(app: &App) -> bool {
    std::fs::metadata(&app.path).and_then(|m| m.modified()).ok() != app.stamp
}

/// Runs this exe again as the settings window (a separate process: zero cost while closed).
fn open_settings() {
    let exe = std::env::current_exe().unwrap_or_default();
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(exe.as_os_str()),
            w!("--settings"),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Rewrites the config with `f` and reloads. Errors end up in the tray tooltip.
fn edit_config(f: impl FnOnce(&Path, String) -> Result<(), String>) {
    with_app(|a| match config::read(&a.path).and_then(|text| f(&a.path, text)) {
        Ok(()) => a.load(),
        Err(e) => {
            a.error = Some(e);
            a.tray(NIM_MODIFY);
        }
    });
}

fn write_config(path: &Path, text: Result<String, String>) -> Result<(), String> {
    config::write(path, &text?).map_err(|e| e.to_string())
}

fn run_action(hwnd: HWND) {
    // Copied out: ShellExecute can pump messages, so the app must not stay borrowed.
    let Some((action, args)) =
        with_app(|a| a.widget(hwnd).map(|w| (w.cfg.action.clone(), w.cfg.args.clone()))).flatten()
    else {
        return;
    };
    if !action.is_empty() {
        unsafe {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(action),
                &HSTRING::from(args),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

/// Tray menu, or the menu of the skin that was right-clicked.
fn show_menu(hwnd: HWND, skin: Option<String>) {
    let Some((s, path)) = with_app(|a| (a.strings(), a.path.clone())) else { return };
    let dir = path.parent().unwrap_or(&path).to_path_buf();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let (modules, layouts, loaded) = (skins::modules(&dir), skins::list(&dir), skins::loaded(&text));
    let locked = config::parse(&text).is_ok_and(|c| c.general.locked);
    let check = |on: bool| if on { MF_STRING | MF_CHECKED } else { MF_STRING };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        if let Some(name) = &skin {
            let _ = AppendMenuW(menu, MF_STRING, ID_UNLOAD, &HSTRING::from(format!("{} {name}", s.unload)));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        // Skins sit at the top level: one click toggles one.
        for (i, (name, _)) in modules.iter().enumerate() {
            let _ = AppendMenuW(menu, check(loaded.contains(name)), ID_SKIN + i, &HSTRING::from(name.as_str()));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        if let Ok(sub) = CreatePopupMenu() {
            for (i, layout) in layouts.iter().enumerate() {
                let _ =
                    AppendMenuW(sub, MF_STRING, ID_LAYOUT + i, &HSTRING::from(layout.file_stem().unwrap_or_default()));
            }
            let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, &HSTRING::from(s.layouts));
            // destroyed with `menu`
        }
        let _ = AppendMenuW(menu, check(locked), ID_LOCK, &HSTRING::from(s.lock));
        let _ = AppendMenuW(menu, MF_STRING, ID_SETTINGS, &HSTRING::from(s.settings));
        let _ = AppendMenuW(menu, MF_STRING, ID_RELOAD, &HSTRING::from(s.reload));
        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN, &HSTRING::from(s.open_config));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, &HSTRING::from(s.quit));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        // The menu runs its own message loop, so no borrow of the app may be held here.
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, Some(0), hwnd, None).0 as usize;
        let _ = DestroyMenu(menu);
        match cmd {
            ID_SETTINGS => open_settings(),
            ID_RELOAD => {
                with_app(|a| a.load());
            }
            ID_OPEN => {
                let arg = HSTRING::from(format!("\"{}\"", path.display()));
                let _ = ShellExecuteW(None, w!("open"), w!("notepad.exe"), &arg, PCWSTR::null(), SW_SHOWNORMAL);
            }
            ID_QUIT => {
                let _ = DestroyWindow(hwnd);
            }
            ID_LOCK => edit_config(|p, c| write_config(p, skins::set_locked(&c, !locked))),
            ID_UNLOAD => {
                if let Some(name) = skin {
                    edit_config(|p, c| write_config(p, skins::toggle(&c, &name, "")));
                }
            }
            n if n >= ID_SKIN => {
                if let Some((name, source)) = modules.get(n - ID_SKIN) {
                    edit_config(|p, c| write_config(p, skins::toggle(&c, name, source)));
                }
            }
            n if n >= ID_LAYOUT => {
                if let Some(layout) = layouts.get(n - ID_LAYOUT) {
                    edit_config(|p, _| skins::apply(p, layout).map_err(|e| e.to_string()));
                }
            }
            _ => {}
        }
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let is_control = hwnd.0 as isize == CONTROL.with(Cell::get);
    match msg {
        WM_TIMER if is_control => {
            match wp.0 {
                T_TICK => {
                    with_app(|a| a.tick());
                }
                T_ZORDER => unsafe {
                    replace_bottom();
                    let i = ZSTEP.with(|z| {
                        z.set(z.get() + 1);
                        z.get()
                    });
                    match ZDELAYS.get(i) {
                        Some(&d) => {
                            SetTimer(Some(hwnd), T_ZORDER, d, None);
                        }
                        None => {
                            let _ = KillTimer(Some(hwnd), T_ZORDER);
                        }
                    }
                },
                T_RELOAD => unsafe {
                    let _ = KillTimer(Some(hwnd), T_RELOAD);
                    with_app(|a| {
                        if changed_on_disk(a) {
                            a.load()
                        }
                    });
                },
                T_RESYNC => unsafe {
                    let _ = KillTimer(Some(hwnd), T_RESYNC);
                    with_app(|a| a.load());
                },
                _ => {}
            }
            LRESULT(0)
        }
        // Wallpaper or taskbar, clock, monitors, resume from sleep: bring everything back in sync.
        // These come in bursts, so they share one delayed reload.
        WM_SETTINGCHANGE
            if is_control && (wp.0 as u32 == SPI_SETDESKWALLPAPER.0 || wp.0 as u32 == SPI_SETWORKAREA.0) =>
        unsafe {
            SetTimer(Some(hwnd), T_RESYNC, 1000, None);
            LRESULT(0)
        },
        WM_TIMECHANGE | WM_DISPLAYCHANGE if is_control => unsafe {
            SetTimer(Some(hwnd), T_RESYNC, 1000, None);
            LRESULT(0)
        },
        WM_POWERBROADCAST if is_control && matches!(wp.0 as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => unsafe {
            SetTimer(Some(hwnd), T_RESYNC, 1000, None);
            LRESULT(1)
        },
        // The capture was taken away mid-drag (Alt+Tab, UAC prompt): put the skin back.
        WM_CAPTURECHANGED if !is_control => {
            if let Some((group, _)) = DRAG.take() {
                with_app(|a| a.drag(&group, 0, 0));
            }
            LRESULT(0)
        }
        WM_TRAY if is_control => {
            match lp.0 as u32 & 0xFFFF {
                WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, None),
                _ => {}
            }
            LRESULT(0)
        }
        // Widgets: drag to move the whole skin (unless locked), click to run the action, right-click for the menu.
        WM_LBUTTONDOWN if !is_control => unsafe {
            let group = with_app(|a| a.widget(hwnd).map(|w| w.group.clone())).flatten();
            let mut at = POINT::default();
            if let (Some(group), Ok(())) = (group, GetCursorPos(&mut at)) {
                DRAG.set(Some((group, at)));
                SetCapture(hwnd);
            }
            LRESULT(0)
        },
        WM_MOUSEMOVE | WM_LBUTTONUP if !is_control => unsafe {
            let mut at = POINT::default();
            if let (Some((group, from)), Ok(())) = (DRAG.with_borrow(Clone::clone), GetCursorPos(&mut at)) {
                let (dx, dy) = (at.x - from.x, at.y - from.y);
                let still = dx.abs() < 4 && dy.abs() < 4; // a click, not a drag
                let locked = with_app(|a| a.widget(hwnd).is_some_and(|w| w.locked)).unwrap_or(true);
                if msg == WM_MOUSEMOVE {
                    if !still && !locked {
                        with_app(|a| a.drag(&group, dx, dy));
                    }
                } else {
                    DRAG.set(None);
                    let _ = ReleaseCapture();
                    if still {
                        with_app(|a| a.drag(&group, 0, 0));
                        run_action(hwnd);
                    } else if !locked {
                        with_app(|a| a.drop_at(&group, dx, dy));
                    }
                }
            }
            LRESULT(0)
        },
        WM_SETCURSOR
            if !is_control && with_app(|a| a.widget(hwnd).is_some_and(|w| !w.cfg.action.is_empty())) == Some(true) =>
        unsafe {
            SetCursor(LoadCursorW(None, IDC_HAND).ok());
            LRESULT(1)
        },
        WM_RBUTTONUP if !is_control => {
            let group = with_app(|a| a.widget(hwnd).map(|w| w.group.clone())).flatten();
            if group.is_some() {
                show_menu(HWND(CONTROL.with(Cell::get) as *mut _), group);
            }
            LRESULT(0)
        }
        m if is_control && m == TASKBAR_CREATED.with(Cell::get) => {
            with_app(|a| a.tray(NIM_ADD));
            LRESULT(0)
        }
        WM_DESTROY if is_control => unsafe {
            with_app(|a| {
                a.widgets.clear();
                a.tray(NIM_DELETE);
            });
            PostQuitMessage(0);
            LRESULT(0)
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// A 32x32 warm dot, drawn at startup so the exe needs no icon file.
unsafe fn make_icon() -> HICON {
    const N: i32 = 32;
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: N,
            biHeight: -N,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let Ok(color) = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        return HICON::default();
    };
    let px = std::slice::from_raw_parts_mut(bits as *mut u32, (N * N) as usize);
    for (i, p) in px.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % N) as f32 - 15.5, (i as i32 / N) as f32 - 15.5);
        let a = (13.5 - (x * x + y * y).sqrt()).clamp(0.0, 1.0);
        let (r, g, b) = (242.0 * a, 163.0 * a, 84.0 * a); // premultiplied
        *p = (((a * 255.0) as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
    }
    let mask = CreateBitmap(N, N, 1, 1, None);
    let ii = ICONINFO { fIcon: TRUE, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let icon = CreateIconIndirect(&ii).unwrap_or_default();
    let _ = DeleteObject(mask.into());
    let _ = DeleteObject(color.into());
    icon
}

fn main() {
    // Before the single-instance check: the settings window runs next to the widgets.
    if std::env::args().any(|a| a == "--settings") {
        let _ = settings::run();
        return;
    }
    unsafe {
        // One instance only.
        let _guard = CreateMutexW(None, true, w!("Local\\Mote.SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }

        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        TASKBAR_CREATED.with(|c| c.set(RegisterWindowMessageW(w!("TaskbarCreated"))));

        // Never shown, but top-level: a message-only window would not receive broadcasts.
        let Ok(control) =
            CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, w!("Mote"), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst), None)
        else {
            return;
        };
        CONTROL.with(|c| c.set(control.0 as isize));

        let exe = std::env::current_exe().unwrap_or_default();
        let dir = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let path = dir.join("mote.toml");
        if !path.exists() {
            let _ = std::fs::write(&path, config::DEFAULT_TOML);
        }
        let gfx = match Gfx::new() {
            Ok(g) => g,
            Err(_) => return,
        };
        let empty = Engine::new(&Default::default(), None);
        let app = App {
            control,
            path,
            stamp: None,
            lang: Lang::En,
            layer: Layer::Bottom,
            engine: empty,
            gfx,
            widgets: Vec::new(),
            backdrop: None,
            icon: make_icon(),
            error: None,
        };
        app.tray(NIM_ADD);
        // Only focus and minimize events: a wider range would also wake Mote on every mouse capture.
        for (first, last) in
            [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND)]
        {
            let _ = SetWinEventHook(first, last, None, Some(on_focus), 0, 0, WINEVENT_OUTOFCONTEXT);
        }
        APP.with(|c| *c.borrow_mut() = Some(app));
        with_app(|a| a.load());

        // Sleep until a message arrives or the config directory changes. No polling.
        let watch = FindFirstChangeNotificationW(
            &HSTRING::from(dir.as_os_str()),
            false,
            FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME,
        )
        .ok();
        let mut msg = MSG::default();
        loop {
            let handles: &[HANDLE] = watch.as_slice();
            let r = MsgWaitForMultipleObjects(Some(handles), false, INFINITE, QS_ALLINPUT);
            if let (Some(h), true) = (watch, r == WAIT_OBJECT_0 && !handles.is_empty()) {
                let _ = FindNextChangeNotification(h);
                SetTimer(Some(control), T_RELOAD, 300, None); // debounce editors that save in several steps
            }
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    // Release the COM objects now: doing it from thread-local destructors during
                    // process shutdown crashed in ntdll and made quitting take seconds.
                    APP.with(|c| c.borrow_mut().take());
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
