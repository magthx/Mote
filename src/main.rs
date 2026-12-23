#![windows_subsystem = "windows"]

mod config;
mod i18n;
mod measure;
mod render;
mod weather;

use config::{Anchor, Config, Layer, WKind, WidgetCfg};
use i18n::{Lang, Strings};
use measure::{now_ms, Engine};
use render::{Gfx, Spec, Surface};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::SystemTime;
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, INFINITE};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const T_TICK: usize = 1;
const T_RELOAD: usize = 2;
const T_ZORDER: usize = 4;
const ZDELAYS: [u32; 4] = [10, 30, 100, 300]; // ms: Progman is raised a moment after the focus event
const ID_RELOAD: usize = 1;
const ID_OPEN: usize = 2;
const ID_QUIT: usize = 3;
const ID_SETTINGS: usize = 4;
const CLASS: PCWSTR = w!("MoteWindow");

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static CONTROL: Cell<isize> = const { Cell::new(0) };
    static ZSTEP: Cell<usize> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// Runs `f` on the app unless it is already borrowed (e.g. a message arriving mid-reload).
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|c| c.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

struct Monitor {
    rect: RECT,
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
            list.push(Monitor { rect: mi.rcWork, dpi: dx, primary: mi.dwFlags & 1 != 0 });
        }
        TRUE
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut list as *mut _ as isize));
    }
    list.sort_by_key(|m| !m.primary);
    if list.is_empty() {
        list.push(Monitor { rect: RECT { left: 0, top: 0, right: 1280, bottom: 720 }, dpi: 96, primary: true });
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
    last: String,
}

impl Drop for Widget {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl Widget {
    fn create(gfx: &Gfx, cfg: &WidgetCfg, layer: Layer, mons: &[Monitor]) -> windows::core::Result<Widget> {
        let mon = mons.get(cfg.monitor).unwrap_or(&mons[0]);
        let scale = mon.dpi as f32 / 96.0;
        let px = |v: f32| (v * scale).round() as i32;
        let (ww, wh) = (px(cfg.width as f32).max(1), px(cfg.height as f32).max(1));
        let r = mon.rect;
        let x = match cfg.anchor {
            Anchor::TopLeft | Anchor::Left | Anchor::BottomLeft => r.left,
            Anchor::Top | Anchor::Center | Anchor::Bottom => r.left + (r.right - r.left - ww) / 2,
            _ => r.right - ww,
        } + px(cfg.x as f32);
        let y = match cfg.anchor {
            Anchor::TopLeft | Anchor::Top | Anchor::TopRight => r.top,
            Anchor::Left | Anchor::Center | Anchor::Right => r.top + (r.bottom - r.top - wh) / 2,
            _ => r.bottom - wh,
        } + px(cfg.y as f32);

        unsafe {
            let mut ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            if layer == Layer::Top {
                ex |= WS_EX_TOPMOST; // set at creation: more reliable than SetWindowPos afterwards
            }
            let hwnd = CreateWindowExW(
                ex, CLASS, w!("Mote"), WS_POPUP, x, y, ww, wh, None, None,
                Some(GetModuleHandleW(None)?.into()), None,
            )?;
            let wd = Widget {
                hwnd,
                surface: Surface::new(gfx, ww, wh)?,
                cfg: cfg.clone(),
                scale,
                dst: POINT { x, y },
                size: SIZE { cx: ww, cy: wh },
                last: String::new(),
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
                self.hwnd, None, Some(&self.dst), Some(&self.size), Some(self.surface.hdc),
                Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA,
            )
        }
    }

    /// Draws and presents if what is shown changed (or `force`).
    fn refresh(&mut self, gfx: &Gfx, engine: &Engine, force: bool) {
        let c = &self.cfg;
        let (text, ratio) = match c.kind {
            WKind::Text => {
                let t = engine.render(&c.text);
                (if c.uppercase { t.to_uppercase() } else { t }, 0.0)
            }
            WKind::Calendar => (String::new(), 0.0),
            WKind::Bar => {
                (String::new(), c.source.as_deref().and_then(|s| engine.get(s)).map_or(0.0, |v| v.ratio))
            }
        };
        let month = (c.kind == WKind::Calendar).then(|| engine.month());
        let day = month.as_ref().map_or(0, |m| m.today);
        let key = format!("{text}\u{1}{ratio:.3}\u{1}{day}{}", month.as_ref().map_or("", |m| &m.title));
        if !force && key == self.last {
            return;
        }
        let s = self.scale;
        let spec = Spec {
            kind: c.kind,
            text: &text,
            ratio,
            font: &c.font,
            size: c.size * s,
            weight: c.weight,
            color: config::color(&c.color),
            align: c.align,
            spacing: c.spacing * s,
            shadow: c.shadow,
            track: config::color(&c.track),
            radius: c.radius * s,
            accent: config::color(&c.accent),
            month: month.as_ref(),
        };
        if self.surface.draw(gfx, &spec).is_ok() && self.present().is_ok() {
            self.last = key;
        }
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
        let parsed = match std::fs::read_to_string(&self.path) {
            Ok(src) => config::parse(&src),
            Err(_) => config::parse(config::DEFAULT_TOML),
        };
        match parsed {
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
        self.widgets.clear();
        let mons = monitors();
        for wc in cfg.widget.values().filter(|w| w.enabled) {
            match Widget::create(&self.gfx, wc, self.layer, &mons) {
                Ok(mut wd) => {
                    wd.refresh(&self.gfx, &self.engine, true);
                    self.widgets.push(wd);
                }
                Err(e) => self.error = Some(e.message()),
            }
        }
        self.schedule();
    }

    fn tick(&mut self) {
        if self.engine.update(now_ms()) {
            for wd in &mut self.widgets {
                wd.refresh(&self.gfx, &self.engine, false);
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

    /// Everything that depends on the machine (resume, clock or display change).
    fn resync(&mut self) {
        self.load();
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

/// Launches mote-settings.exe from next to this exe (a separate process: zero cost while closed).
fn open_settings() {
    let exe = std::env::current_exe().unwrap_or_default().with_file_name("mote-settings.exe");
    unsafe {
        let _ = ShellExecuteW(None, w!("open"), &HSTRING::from(exe.as_os_str()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

fn show_menu(hwnd: HWND) {
    let Some(s) = with_app(|a| a.strings()) else { return };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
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
                if let Some(p) = with_app(|a| a.path.clone()) {
                    let arg = HSTRING::from(format!("\"{}\"", p.display()));
                    let _ = ShellExecuteW(None, w!("open"), w!("notepad.exe"), &arg, PCWSTR::null(), SW_SHOWNORMAL);
                }
            }
            ID_QUIT => {
                let _ = DestroyWindow(hwnd);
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
                    let i = ZSTEP.with(|z| { z.set(z.get() + 1); z.get() });
                    match ZDELAYS.get(i) {
                        Some(&d) => { SetTimer(Some(hwnd), T_ZORDER, d, None); }
                        None => { let _ = KillTimer(Some(hwnd), T_ZORDER); }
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
                _ => {}
            }
            LRESULT(0)
        }
        WM_TRAY if is_control => {
            match lp.0 as u32 & 0xFFFF {
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                WM_LBUTTONDBLCLK => open_settings(),
                _ => {}
            }
            LRESULT(0)
        }
        // Resume from sleep, clock change, monitor change: bring everything back in sync.
        WM_POWERBROADCAST if is_control && matches!(wp.0 as u32, 0x12 | 0x7) => {
            with_app(|a| a.resync());
            LRESULT(1)
        }
        WM_TIMECHANGE | WM_DISPLAYCHANGE if is_control => {
            with_app(|a| a.resync());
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
    unsafe {
        // One instance only.
        let _guard = CreateMutexW(None, true, w!("Local\\Mote.SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }

        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&class);
        TASKBAR_CREATED.with(|c| c.set(RegisterWindowMessageW(w!("TaskbarCreated"))));

        let Ok(control) = CreateWindowExW(
            WINDOW_EX_STYLE(0), CLASS, w!("Mote"), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hinst), None,
        ) else {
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
            icon: make_icon(),
            error: None,
        };
        app.tray(NIM_ADD);
        let _ = SetWinEventHook(0x3, 0x17, None, Some(on_focus), 0, 0, 0); // EVENT_SYSTEM_FOREGROUND, out of context
        APP.with(|c| *c.borrow_mut() = Some(app));
        with_app(|a| a.load());

        // Sleep until a message arrives or the config directory changes. No polling.
        let watch = FindFirstChangeNotificationW(
            &HSTRING::from(dir.as_os_str()), false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME,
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
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
