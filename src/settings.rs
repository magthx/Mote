//! Mote Settings: a visual editor for mote.toml, drawn on a live preview of the desktop. It only edits the file (keeping comments and
//! layout, via toml_edit); the engine's file watcher applies every change live. Closing this
//! window frees everything, so the engine itself stays tiny.
#![windows_subsystem = "windows"]
#![allow(dead_code)]

#[path = "config.rs"]
mod config;
#[path = "contrast.rs"]
mod contrast;
#[path = "i18n.rs"]
mod i18n;
#[path = "measure.rs"]
mod measure;
#[path = "media.rs"]
mod media;
#[path = "render.rs"]
mod render;
#[path = "weather.rs"]
mod weather;

use config::{Anchor, Config, WidgetCfg};
use contrast::Backdrop;
use eframe::egui::{
    self, pos2, vec2, Color32, DragValue, Key, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, TextureHandle, Ui,
};
use i18n::Lang;
use measure::{now_ms, Engine};
use render::{Content, Gfx, Surface};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use toml_edit::{DocumentMut, Item, Table, Value};

const ANCHORS: [&str; 9] =
    ["top-left", "top", "top-right", "left", "center", "right", "bottom-left", "bottom", "bottom-right"];
const KINDS: [&str; 12] =
    ["time", "countdown", "cpu", "memory", "disk", "network", "battery", "uptime", "file", "calc", "weather", "media"];
const FONTS: [&str; 10] = [
    "Poppins",
    "Segoe UI",
    "Segoe UI Light",
    "Segoe UI Semibold",
    "Bahnschrift",
    "Calibri",
    "Consolas",
    "Cascadia Code",
    "Arial",
    "Georgia",
];
const TEXT_COLORS: [&str; 5] = ["#FFFFFF", "#F4E6D3", "#D7E3F4", "#C9CDD3", "#1B1F24"];
const ACCENTS: [&str; 7] = ["#9FD3AC", "#8EC9F0", "#F2A354", "#F08A8A", "#C3A6F0", "#F0D77A", "#FFFFFF"];
const ORANGE: Color32 = Color32::from_rgb(242, 163, 84);
/// Distance kept from the screen edges when snapping or placing, at 100% scaling.
const MARGIN: f32 = 40.0;

// ---------------------------------------------------------------- toml helpers

fn gi(t: &Table, k: &str, d: i64) -> i64 {
    t.get(k).and_then(Item::as_integer).unwrap_or(d)
}
fn gf(t: &Table, k: &str, d: f64) -> f64 {
    t.get(k).and_then(|i| i.as_float().or_else(|| i.as_integer().map(|v| v as f64))).unwrap_or(d)
}
fn gs<'a>(t: &'a Table, k: &str, d: &'a str) -> &'a str {
    t.get(k).and_then(Item::as_str).unwrap_or(d)
}
fn gb(t: &Table, k: &str, d: bool) -> bool {
    t.get(k).and_then(Item::as_bool).unwrap_or(d)
}

/// Replaces a value in place (keeping the key's comments) or appends it.
fn set(t: &mut Table, k: &str, v: impl Into<Value>) {
    let mut v: Value = v.into();
    match t.get_mut(k) {
        Some(item) => {
            if let Some(old) = item.as_value() {
                *v.decor_mut() = old.decor().clone(); // keeps a trailing `# comment`
            }
            *item = Item::Value(v);
        }
        None => {
            t.insert(k, Item::Value(v));
        }
    }
}

/// `[sect.name]`, created (with an implicit `[sect]`) if missing.
fn section<'a>(doc: &'a mut DocumentMut, sect: &str, name: &str) -> &'a mut Table {
    config::child(config::child(doc.as_table_mut(), sect), name)
}

/// Turns inline widgets and measures into tables, the only form the editor works on.
fn normalize(doc: &mut DocumentMut) {
    for sect in ["widget", "measure"] {
        for name in names_of(config::child(doc.as_table_mut(), sect)) {
            section(doc, sect, &name);
        }
    }
}

fn names_of(t: &Table) -> Vec<String> {
    t.iter().map(|(k, _)| k.to_string()).collect()
}

fn tbl<'a>(doc: &'a DocumentMut, sect: &str, name: &str) -> Option<&'a Table> {
    doc.get(sect)?.get(name)?.as_table()
}

fn names(doc: &DocumentMut, sect: &str) -> Vec<String> {
    doc.get(sect).and_then(Item::as_table).map(names_of).unwrap_or_default()
}

fn unique(doc: &DocumentMut, sect: &str, base: &str) -> String {
    let have = names(doc, sect);
    (1..).map(|n| format!("{base}{n}")).find(|n| !have.contains(n)).unwrap()
}

// ---------------------------------------------------------------- form rows (each returns "changed")

fn row_int(ui: &mut Ui, t: &mut Table, label: &str, k: &str, d: i64, range: std::ops::RangeInclusive<i64>) -> bool {
    ui.label(label);
    let mut v = gi(t, k, d);
    let c = ui.add(DragValue::new(&mut v).range(range)).changed();
    if c {
        set(t, k, v);
    }
    ui.end_row();
    c
}

#[allow(clippy::too_many_arguments)]
fn row_flt(ui: &mut Ui, t: &mut Table, label: &str, k: &str, d: f64, lo: f64, hi: f64, speed: f64) -> bool {
    ui.label(label);
    let mut v = gf(t, k, d);
    let c = ui.add(DragValue::new(&mut v).range(lo..=hi).speed(speed)).changed();
    if c {
        set(t, k, (v * 1000.0).round() / 1000.0);
    }
    ui.end_row();
    c
}

fn row_txt(ui: &mut Ui, t: &mut Table, label: &str, k: &str, d: &str, hint: &str) -> bool {
    ui.label(label);
    let mut v = gs(t, k, d).to_owned();
    let c = ui.add(TextEdit::singleline(&mut v).desired_width(280.0).hint_text(hint)).changed();
    if c {
        if v.is_empty() {
            t.remove(k);
        } else {
            set(t, k, v);
        }
    }
    ui.end_row();
    c
}

fn row_chk(ui: &mut Ui, t: &mut Table, label: &str, k: &str, d: bool) -> bool {
    ui.label(label);
    let mut v = gb(t, k, d);
    let c = ui.checkbox(&mut v, "").changed();
    if c {
        set(t, k, v);
    }
    ui.end_row();
    c
}

fn combo(ui: &mut Ui, id: &str, t: &mut Table, k: &str, d: &str, opts: &[&str]) -> bool {
    let old = gs(t, k, d).to_owned();
    let mut cur = old.clone();
    egui::ComboBox::from_id_salt(id).selected_text(cur.clone()).show_ui(ui, |ui| {
        for o in opts {
            ui.selectable_value(&mut cur, o.to_string(), *o);
        }
    });
    let c = cur != old;
    if c {
        set(t, k, cur);
    }
    c
}

fn row_combo(ui: &mut Ui, t: &mut Table, label: &str, k: &str, d: &str, opts: &[&str]) -> bool {
    ui.label(label);
    let c = combo(ui, k, t, k, d, opts);
    ui.end_row();
    c
}

fn row_color(ui: &mut Ui, t: &mut Table, label: &str, k: &str, d: &str) -> bool {
    ui.label(label);
    let mut c = config::color(gs(t, k, d));
    let ch = ui.color_edit_button_rgba_unmultiplied(&mut c).changed();
    if ch {
        let b = |v: f32| (v * 255.0).round() as u8;
        let hex = if c[3] >= 0.999 {
            format!("#{:02X}{:02X}{:02X}", b(c[0]), b(c[1]), b(c[2]))
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", b(c[0]), b(c[1]), b(c[2]), b(c[3]))
        };
        set(t, k, hex);
    }
    ui.end_row();
    ch
}

fn row_font(ui: &mut Ui, t: &mut Table, label: &str, d: &str) -> bool {
    ui.label(label);
    let mut v = gs(t, "font", d).to_owned();
    let mut c = false;
    ui.horizontal(|ui| {
        c |= ui.add(TextEdit::singleline(&mut v).desired_width(200.0)).changed();
        egui::ComboBox::from_id_salt("fonts").selected_text("").width(10.0).show_ui(ui, |ui| {
            for f in FONTS {
                c |= ui.selectable_value(&mut v, f.to_string(), f).changed();
            }
        });
    });
    if c {
        set(t, "font", v);
    }
    ui.end_row();
    c
}

// ---------------------------------------------------------------- ready-made pieces

struct Preset {
    id: &'static str,
    es: &'static str,
    en: &'static str,
    toml: &'static str,
}

const PRESETS: [Preset; 8] = [
    Preset {
        id: "clock",
        es: "Reloj",
        en: "Clock",
        toml: r##"
[measure.hour]
type = "time"
format = "%H"
[measure.minute]
type = "time"
format = "%M"
[widget.hour]
anchor = "center"
x = -150
width = 300
height = 160
font = "Poppins"
weight = 300
size = 150
align = "right"
text = "{hour}"
[widget.minute]
anchor = "center"
x = 150
width = 300
height = 160
font = "Poppins"
weight = 300
size = 150
color = "#9FD3AC"
text = "{minute}"
"##,
    },
    Preset {
        id: "date",
        es: "Fecha",
        en: "Date",
        toml: r##"
[measure.day]
type = "time"
format = "%A"
[measure.date]
type = "time"
format = "%e %B %Y"
[widget.date]
anchor = "center"
width = 800
height = 48
font = "Poppins"
size = 28
spacing = 4
align = "center"
text = "{day}  |  {date}"
"##,
    },
    Preset {
        id: "weather",
        es: "Clima",
        en: "Weather",
        toml: r##"
[measure.weather]
type = "weather"
city = ""
format = "{icon}  {temp}  {desc}\n{city}  ·  ↑ {high}  ↓ {low}"
[widget.weather]
anchor = "center"
width = 640
height = 72
font = "Poppins"
size = 22
spacing = 3
align = "center"
text = "{weather}"
"##,
    },
    Preset {
        id: "calendar",
        es: "Calendario",
        en: "Calendar",
        toml: r##"
[widget.calendar]
type = "calendar"
anchor = "center"
width = 294
height = 270
font = "Poppins"
weight = 700
size = 13
"##,
    },
    Preset {
        id: "cpu",
        es: "CPU",
        en: "CPU",
        toml: r##"
[measure.cpu]
type = "cpu"
[widget.cpu_text]
anchor = "center"
width = 260
height = 22
font = "Poppins"
weight = 700
size = 13
text = "CPU  {cpu}"
[widget.cpu_bar]
type = "bar"
source = "cpu"
anchor = "center"
y = 14
width = 260
height = 2
color = "#9FD3AC"
track = "#FFFFFF30"
radius = 1
"##,
    },
    Preset {
        id: "ram",
        es: "Memoria",
        en: "Memory",
        toml: r##"
[measure.ram]
type = "memory"
[widget.ram_text]
anchor = "center"
width = 260
height = 22
font = "Poppins"
weight = 700
size = 13
text = "RAM  {ram}"
[widget.ram_bar]
type = "bar"
source = "ram"
anchor = "center"
y = 14
width = 260
height = 2
color = "#9FD3AC"
track = "#FFFFFF30"
radius = 1
"##,
    },
    Preset {
        id: "battery",
        es: "Batería",
        en: "Battery",
        toml: r##"
[measure.battery]
type = "battery"
[widget.battery]
anchor = "center"
width = 260
height = 28
font = "Poppins"
weight = 700
size = 15
text = "BAT  {battery}"
"##,
    },
    Preset {
        id: "text",
        es: "Texto",
        en: "Text",
        toml: r##"
[widget.text]
anchor = "center"
width = 600
height = 60
font = "Poppins"
size = 32
align = "center"
text = "Hola"
"##,
    },
];

/// Copies a preset into the document as a new group. Existing measures are reused, never replaced.
fn add_preset(doc: &mut DocumentMut, p: &Preset) -> String {
    let src: DocumentMut = p.toml.parse().expect("preset is valid TOML");
    let used = group_ids(doc);
    let group = (1..)
        .map(|n| if n == 1 { p.id.to_string() } else { format!("{}{n}", p.id) })
        .find(|g| !used.contains(g))
        .unwrap();
    for name in names(&src, "measure") {
        if tbl(doc, "measure", &name).is_none() {
            *section(doc, "measure", &name) = tbl(&src, "measure", &name).unwrap().clone();
        }
    }
    for name in names(&src, "widget") {
        let new = if tbl(doc, "widget", &name).is_none() { name.clone() } else { unique(doc, "widget", &name) };
        let mut t = tbl(&src, "widget", &name).unwrap().clone();
        set(&mut t, "group", group.clone());
        *section(doc, "widget", &new) = t;
    }
    group
}

// ---------------------------------------------------------------- groups and geometry

fn group_of(doc: &DocumentMut, widget: &str) -> String {
    tbl(doc, "widget", widget).map_or(widget, |t| gs(t, "group", widget)).to_string()
}

fn group_ids(doc: &DocumentMut) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names(doc, "widget") {
        let g = group_of(doc, &n);
        if !out.contains(&g) {
            out.push(g);
        }
    }
    out
}

fn members(doc: &DocumentMut, group: &str) -> Vec<String> {
    names(doc, "widget").into_iter().filter(|n| group_of(doc, n) == group).collect()
}

/// The widget as the engine will read it, defaults included.
fn widget_cfg(doc: &DocumentMut, name: &str) -> Option<WidgetCfg> {
    let mut one = DocumentMut::new();
    *section(&mut one, "widget", name) = tbl(doc, "widget", name)?.clone();
    config::parse(&one.to_string()).ok()?.widget.remove(name)
}

/// Rectangle of a widget at 100% scaling on a work area of size `area`.
fn place(c: &WidgetCfg, area: egui::Vec2) -> Rect {
    let (w, h) = (c.width as i32, c.height as i32);
    let (x, y) = c.anchor.origin((w, h), (area.x as i32, area.y as i32));
    Rect::from_min_size(pos2((x + c.x) as f32, (y + c.y) as f32), vec2(w as f32, h as f32))
}

fn move_by(doc: &mut DocumentMut, group: &str, dx: i64, dy: i64) {
    for n in members(doc, group) {
        let t = section(doc, "widget", &n);
        let (x, y) = (gi(t, "x", 0) + dx, gi(t, "y", 0) + dy);
        set(t, "x", x);
        set(t, "y", y);
    }
}

fn anchor_name(a: Anchor) -> &'static str {
    use Anchor::*;
    ANCHORS[[TopLeft, Top, TopRight, Left, Center, Right, BottomLeft, Bottom, BottomRight]
        .iter()
        .position(|&x| x == a)
        .unwrap_or(0)]
}

/// Re-anchors a group to one of the nine screen positions, keeping its inner layout.
fn snap_group(doc: &mut DocumentMut, group: &str, anchor: Anchor, ink: Rect, area: egui::Vec2) {
    let (w, h) = (ink.width() as i32, ink.height() as i32);
    let (x, y) = anchor.origin((w, h), ((area.x - 2.0 * MARGIN) as i32, (area.y - 2.0 * MARGIN) as i32));
    let delta = pos2(x as f32 + MARGIN, y as f32 + MARGIN) - ink.min;
    for n in members(doc, group) {
        let Some(c) = widget_cfg(doc, &n) else { continue };
        let target = place(&c, area).translate(delta);
        let (ox, oy) = anchor.origin((c.width as i32, c.height as i32), (area.x as i32, area.y as i32));
        let t = section(doc, "widget", &n);
        set(t, "anchor", anchor_name(anchor));
        set(t, "x", (target.min.x.round() as i32 - ox) as i64);
        set(t, "y", (target.min.y.round() as i32 - oy) as i64);
    }
}

/// Grows or shrinks a whole group around the point of it that touches its anchor.
fn scale_group(doc: &mut DocumentMut, group: &str, factor: f32, area: egui::Vec2) {
    let items: Vec<(String, WidgetCfg)> =
        members(doc, group).into_iter().filter_map(|n| widget_cfg(doc, &n).map(|c| (n, c))).collect();
    let Some(first) = items.first() else { return };
    let bounds = items.iter().fold(Rect::NOTHING, |r, (_, c)| r.union(place(c, area)));
    let (fx, fy) = first.1.anchor.origin((0, 0), (2, 2));
    let pivot = pos2(bounds.min.x + bounds.width() * fx as f32 / 2.0, bounds.min.y + bounds.height() * fy as f32 / 2.0);
    for (n, c) in items {
        let old = place(&c, area);
        let min = pivot + (old.min - pivot) * factor;
        let size = |v: f32| (v * factor).round().max(1.0) as i64;
        let (w, h) = (size(c.width as f32), size(c.height as f32));
        let (ox, oy) = c.anchor.origin((w as i32, h as i32), (area.x as i32, area.y as i32));
        let t = section(doc, "widget", &n);
        set(t, "width", w);
        set(t, "height", h);
        set(t, "x", (min.x.round() as i32 - ox) as i64);
        set(t, "y", (min.y.round() as i32 - oy) as i64);
        let tenth = |v: f32| (v as f64 * factor as f64 * 10.0).round() / 10.0;
        if c.kind != config::WKind::Bar {
            set(t, "size", tenth(c.size));
        }
        if c.spacing != 0.0 {
            set(t, "spacing", tenth(c.spacing));
        }
    }
}

/// Replaces a theme color wherever a widget uses it.
fn recolor(doc: &mut DocumentMut, from: &str, to: &str) {
    for n in names(doc, "widget") {
        let Some(c) = widget_cfg(doc, &n) else { continue };
        let t = section(doc, "widget", &n);
        for (key, value) in [("color", &c.color), ("accent", &c.accent)] {
            if value.eq_ignore_ascii_case(from) && (key == "color" || c.kind == config::WKind::Calendar) {
                set(t, key, to);
            }
        }
    }
}

fn hex(c: &str) -> Color32 {
    let [r, g, b, a] = config::color(c);
    Color32::from_rgba_unmultiplied((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, (a * 255.0) as u8)
}

/// A row of color dots plus a free picker. Returns the chosen color.
fn swatches(ui: &mut Ui, current: &str, options: &[&str]) -> Option<String> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for &o in options {
            let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
            ui.painter().circle(r.center(), 10.0, hex(o), Stroke::new(1.0, Color32::from_gray(110)));
            if o.eq_ignore_ascii_case(current) {
                ui.painter().circle_stroke(r.center(), 12.0, Stroke::new(2.0, ORANGE));
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                picked = Some(o.to_string());
            }
        }
        let mut c = config::color(current);
        if ui.color_edit_button_rgba_unmultiplied(&mut c).changed() {
            let b = |v: f32| (v * 255.0).round() as u8;
            picked = Some(if c[3] >= 0.999 {
                format!("#{:02X}{:02X}{:02X}", b(c[0]), b(c[1]), b(c[2]))
            } else {
                format!("#{:02X}{:02X}{:02X}{:02X}", b(c[0]), b(c[1]), b(c[2]), b(c[3]))
            });
        }
    });
    picked
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).strong().size(13.0).color(Color32::from_gray(170)));
    ui.add_space(2.0);
}

fn texture(ctx: &egui::Context, name: &str, w: i32, h: i32, bgra: &[u8]) -> TextureHandle {
    let rgba: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let image = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &rgba);
    ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
}

/// Smallest rectangle (in pixels) holding everything that was drawn.
fn ink_bounds(w: i32, h: i32, bgra: &[u8]) -> Option<Rect> {
    let mut r = Rect::NOTHING;
    for (i, p) in bgra.as_chunks::<4>().0.iter().enumerate() {
        if p[3] > 40 {
            let (x, y) = ((i as i32 % w) as f32, (i as i32 / w) as f32);
            r.extend_with(pos2(x, y));
            r.extend_with(pos2(x + 1.0, y + 1.0));
        }
    }
    (r.is_positive() && h > 0).then_some(r)
}

// ---------------------------------------------------------------- app

/// The primary monitor, in physical pixels.
#[derive(Clone, Copy)]
struct Screen {
    w: f32,
    h: f32,
    work: Rect,
    scale: f32,
}

fn screen() -> Screen {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN) as f32, GetSystemMetrics(SM_CYSCREEN) as f32);
        let mut r = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut r as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let work = Rect::from_min_max(pos2(r.left as f32, r.top as f32), pos2(r.right as f32, r.bottom as f32));
        Screen { w, h, work, scale: GetDpiForSystem() as f32 / 96.0 }
    }
}

struct Sprite {
    group: String,
    texture: TextureHandle,
    /// Widget box and drawn area, both at 100% scaling relative to the work area.
    rect: Rect,
    ink: Rect,
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Design,
    General,
    Data,
}

struct Settings {
    path: PathBuf,
    doc: DocumentMut,
    saved: String,
    history: Vec<String>,
    stamp: Option<SystemTime>,
    err: Option<String>,
    /// The file on disk cannot be read or parsed: saving would destroy it.
    broken: bool,
    dirty: bool,
    tab: Tab,
    sel: String,
    sel_w: String,
    sel_m: String,
    confirm: bool,
    city: Option<String>,
    screen: Screen,
    gfx: Option<Gfx>,
    engine: Option<(String, Engine)>,
    wallpaper: Option<TextureHandle>,
    backdrop: Option<Backdrop>,
    sprites: Vec<Sprite>,
    drawn: (String, u32, u64),
    drag: egui::Vec2,
}

impl Settings {
    fn new(ctx: &egui::Context) -> Settings {
        let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default();
        let path = dir.join("mote.toml");
        if !path.exists() {
            let _ = std::fs::write(&path, config::DEFAULT_TOML);
        }
        let wallpaper = contrast::wallpaper(1280).map(|(w, h, px)| texture(ctx, "wallpaper", w as i32, h as i32, &px));
        let mut s = Settings {
            path,
            doc: DocumentMut::new(),
            saved: String::new(),
            history: Vec::new(),
            stamp: None,
            err: None,
            broken: false,
            dirty: false,
            tab: Tab::Design,
            sel: String::new(),
            sel_w: String::new(),
            sel_m: String::new(),
            confirm: false,
            city: None,
            screen: screen(),
            gfx: Gfx::new().ok(),
            engine: None,
            wallpaper,
            backdrop: Backdrop::load(),
            sprites: Vec::new(),
            drawn: Default::default(),
            drag: egui::Vec2::ZERO,
        };
        s.load();
        s
    }

    fn mtime(&self) -> Option<SystemTime> {
        std::fs::metadata(&self.path).and_then(|m| m.modified()).ok()
    }

    /// Reads the file. If it does not parse, the previous document stays and the error is shown.
    fn load(&mut self) {
        self.stamp = self.mtime();
        let read =
            config::read(&self.path).and_then(|src| Ok((src.parse::<DocumentMut>().map_err(|e| e.to_string())?, src)));
        self.broken = read.is_err();
        match read {
            Ok((mut doc, src)) => {
                normalize(&mut doc);
                self.doc = doc;
                self.saved = self.doc.to_string();
                self.err = config::parse(&src).err();
            }
            Err(e) => self.err = Some(e),
        }
    }

    fn write(&mut self, src: &str) -> bool {
        if self.broken {
            return false;
        }
        if let Err(e) = config::write(&self.path, src) {
            self.err = Some(format!("mote.toml: {e}"));
            return false;
        }
        self.stamp = self.mtime();
        self.err = config::parse(src).err();
        true
    }

    fn save(&mut self) {
        self.dirty = false;
        let src = self.doc.to_string();
        if src != self.saved && self.write(&src) {
            self.history.push(std::mem::replace(&mut self.saved, src));
        }
    }

    fn undo(&mut self) {
        if self.broken {
            return;
        }
        let Some(previous) = self.history.pop() else { return };
        if let Ok(doc) = previous.parse() {
            if self.write(&previous) {
                self.doc = doc;
                self.saved = previous;
                self.city = None;
            }
        }
    }

    fn lang(&self) -> Lang {
        Lang::resolve(self.doc.get("general").and_then(|g| g.get("language")).and_then(Item::as_str).unwrap_or("auto"))
    }

    fn area(&self) -> egui::Vec2 {
        self.screen.work.size() / self.screen.scale
    }

    fn ink(&self, group: &str) -> Rect {
        self.sprites.iter().filter(|s| s.group == group).fold(Rect::NOTHING, |r, s| r.union(s.ink))
    }

    fn title(&self, group: &str, es: bool) -> String {
        match group {
            "clock" => if es { "Reloj" } else { "Clock" }.into(),
            "system" => if es { "Panel del sistema" } else { "System panel" }.into(),
            _ => PRESETS
                .iter()
                .find(|p| p.id == group)
                .map_or_else(|| group.to_string(), |p| if es { p.es } else { p.en }.into()),
        }
    }

    /// Draws every widget with the engine's own renderer, only when something changed.
    fn render(&mut self, ctx: &egui::Context, px_per_logical: f32) {
        let src = self.doc.to_string();
        let key = (src.clone(), (px_per_logical * 1000.0) as u32, now_ms() / 1000);
        if key == self.drawn {
            return;
        }
        let Some(gfx) = &self.gfx else { return };
        let Ok(cfg): Result<Config, String> = config::parse(&src) else { return };
        let measures = format!("{:?}{}", cfg.measure, cfg.general.language);
        if self.engine.as_ref().is_none_or(|e| e.0 != measures) {
            self.engine = Some((measures, Engine::new(&cfg.measure, Lang::locale_for(&cfg.general.language))));
        }
        let Some((_, engine)) = &mut self.engine else { return };
        engine.update(now_ms());
        let (area, sc) = (self.screen.work.size() / self.screen.scale, self.screen);
        self.sprites.clear();
        for (name, c) in cfg.widget.iter().filter(|(_, c)| c.enabled && c.monitor == 0) {
            let rect = place(c, area);
            let size = (rect.size() * px_per_logical).round();
            let (w, h) = ((size.x as i32).clamp(1, 4096), (size.y as i32).clamp(1, 4096));
            let Ok(surface) = Surface::new(gfx, w, h) else { continue };
            let behind = |x: i32, y: i32| {
                let logical = rect.min.to_vec2() + vec2(x as f32, y as f32) / px_per_logical;
                let p = sc.work.min.to_vec2() + logical * sc.scale;
                self.backdrop.as_ref().map_or(0.0, |b| b.at(p.x as i32, p.y as i32, sc.w as i32, sc.h as i32))
            };
            let behind: Option<&dyn Fn(i32, i32) -> f32> = if cfg.general.adaptive { Some(&behind) } else { None };
            if surface.paint(gfx, c, px_per_logical, &Content::new(c, engine), behind).is_err() {
                continue;
            }
            let mut pixels = surface.pixels().to_vec();
            let ink = ink_bounds(w, h, &pixels).map_or(rect, |r| {
                Rect::from_min_max(
                    rect.min + r.min.to_vec2() / px_per_logical,
                    rect.min + r.max.to_vec2() / px_per_logical,
                )
            });
            // Opacity is applied to the whole window by the engine.
            if c.opacity < 1.0 {
                pixels.iter_mut().for_each(|v| *v = (*v as f32 * c.opacity.max(0.0)) as u8);
            }
            self.sprites.push(Sprite {
                group: group_of(&self.doc, name),
                texture: texture(ctx, name, w, h, &pixels),
                rect,
                ink,
            });
        }
        self.drawn = key;
    }

    /// The desktop in miniature: click to select, drag or use the arrow keys to move.
    fn preview(&mut self, ui: &mut Ui, es: bool) {
        let sc = self.screen;
        let room = ui.available_size() - vec2(0.0, 26.0);
        let k = (room.x / sc.w).min(room.y / sc.h).max(0.05); // points per physical pixel
        let size = vec2(sc.w, sc.h) * k;
        let (outer, bg) = ui.allocate_exact_size(vec2(ui.available_width(), size.y), Sense::click());
        let screen = Rect::from_center_size(outer.center(), size);
        let per = sc.scale * k; // points per logical pixel
        let origin = screen.min + sc.work.min.to_vec2() * k;
        let to_ui = |r: Rect| Rect::from_min_max(origin + r.min.to_vec2() * per, origin + r.max.to_vec2() * per);

        self.render(ui.ctx(), per * ui.ctx().pixels_per_point());
        let painter = ui.painter_at(screen);
        match &self.wallpaper {
            Some(t) => {
                // "Fill" style: cover the screen and crop around the center.
                let image = t.resolution_vec2();
                let zoom = (size.x / image.x).max(size.y / image.y);
                let uv = size / (image * zoom);
                painter.image(t.id(), screen, Rect::from_center_size(pos2(0.5, 0.5), uv), Color32::WHITE);
            }
            None => {
                painter.rect_filled(screen, 0.0, Color32::from_gray(40));
            }
        }
        painter.rect_filled(
            Rect::from_min_max(pos2(screen.min.x, screen.min.y + sc.work.max.y * k), screen.max),
            0.0,
            Color32::from_black_alpha(140),
        );
        for s in &self.sprites {
            painter.image(
                s.texture.id(),
                to_ui(s.rect),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        // Smallest first, so a small piece on top of a big one can still be picked.
        let pointer = ui.ctx().pointer_latest_pos();
        let hit = |p: egui::Pos2| {
            let mut groups: Vec<(String, Rect)> = group_ids(&self.doc)
                .into_iter()
                .map(|g| {
                    let r = to_ui(self.ink(&g));
                    (g, r)
                })
                .collect();
            groups.sort_by(|a, b| a.1.area().total_cmp(&b.1.area()));
            groups.into_iter().find(|(_, r)| r.expand(4.0).contains(p)).map(|(g, _)| g)
        };
        let hovered = pointer.filter(|p| screen.contains(*p)).and_then(hit);
        let resp = ui.interact(screen, bg.id.with("screen"), Sense::click_and_drag());
        if resp.drag_started() || resp.clicked() {
            let start = ui.input(|i| i.pointer.press_origin()).or(pointer);
            let picked = start.and_then(hit).unwrap_or_default();
            if picked != self.sel {
                self.sel_w.clear();
                self.confirm = false;
            }
            self.sel = picked;
            self.drag = egui::Vec2::ZERO;
        }
        if hovered.is_some() {
            ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        }
        let area = self.area();
        if resp.dragged() && !self.sel.is_empty() {
            self.drag += resp.drag_delta() / per;
            // Snap the drawn shape to the center lines and margins.
            let target = self.ink(&self.sel).translate(self.drag);
            let snap = |edges: [f32; 3], guides: [f32; 3]| {
                (0..3).map(|i| (guides[i] - edges[i], guides[i])).find(|(d, _)| d.abs() * per < 7.0)
            };
            let sx = snap([target.min.x, target.center().x, target.max.x], [MARGIN, area.x / 2.0, area.x - MARGIN]);
            let sy = snap([target.min.y, target.center().y, target.max.y], [MARGIN, area.y / 2.0, area.y - MARGIN]);
            let delta = self.drag + vec2(sx.map_or(0.0, |s| s.0), sy.map_or(0.0, |s| s.0));
            let line = Stroke::new(1.0, ORANGE);
            if let Some((_, x)) = sx {
                painter.vline(origin.x + x * per, screen.y_range(), line);
            }
            if let Some((_, y)) = sy {
                painter.hline(screen.x_range(), origin.y + y * per, line);
            }
            let (dx, dy) = (delta.x.round(), delta.y.round());
            if dx != 0.0 || dy != 0.0 {
                move_by(&mut self.doc, &self.sel, dx as i64, dy as i64);
                for s in self.sprites.iter_mut().filter(|s| s.group == self.sel) {
                    s.rect = s.rect.translate(vec2(dx, dy));
                    s.ink = s.ink.translate(vec2(dx, dy));
                }
                // Keep the part of the pointer movement that a snap swallowed.
                self.drag -= vec2(dx, dy);
                self.dirty = true;
            }
        }
        if let Some(g) = hovered.filter(|g| *g != self.sel) {
            painter.rect_stroke(
                to_ui(self.ink(&g)).expand(4.0),
                4.0,
                Stroke::new(1.0, Color32::from_white_alpha(170)),
                StrokeKind::Outside,
            );
        }
        if !self.sel.is_empty() && self.ink(&self.sel).is_positive() {
            painter.rect_stroke(
                to_ui(self.ink(&self.sel)).expand(4.0),
                4.0,
                Stroke::new(2.0, ORANGE),
                StrokeKind::Outside,
            );
            if !ui.ctx().egui_wants_keyboard_input() {
                let step = if ui.input(|i| i.modifiers.shift) { 10 } else { 1 };
                for (key, dx, dy) in
                    [(Key::ArrowLeft, -1, 0), (Key::ArrowRight, 1, 0), (Key::ArrowUp, 0, -1), (Key::ArrowDown, 0, 1)]
                {
                    if ui.input(|i| i.key_pressed(key)) {
                        move_by(&mut self.doc, &self.sel, dx * step, dy * step);
                        self.dirty = true;
                    }
                }
            }
        }
        ui.vertical_centered(|ui| {
            ui.weak(if es {
                "Clic para elegir · arrastra para mover · flechas para afinar (Mayús = 10) · Ctrl+Z deshace"
            } else {
                "Click to pick · drag to move · arrow keys to nudge (Shift = 10) · Ctrl+Z undoes"
            });
        });
    }

    /// Left side: what is on the desktop, and the gallery of things to add.
    fn library(&mut self, ui: &mut Ui, es: bool) {
        let t = |a: &'static str, b: &'static str| if es { a } else { b };
        heading(ui, t("EN TU ESCRITORIO", "ON YOUR DESKTOP"));
        for g in group_ids(&self.doc) {
            ui.horizontal(|ui| {
                let names = members(&self.doc, &g);
                let mut on = names.iter().any(|n| tbl(&self.doc, "widget", n).is_some_and(|w| gb(w, "enabled", true)));
                if ui.checkbox(&mut on, "").on_hover_text(t("Mostrar u ocultar", "Show or hide")).changed() {
                    for n in names {
                        set(section(&mut self.doc, "widget", &n), "enabled", on);
                    }
                    self.dirty = true;
                }
                let title = self.title(&g, es);
                if ui.selectable_label(self.sel == g, title).clicked() {
                    self.sel = g.clone();
                    self.sel_w.clear();
                    self.confirm = false;
                }
            });
        }
        heading(ui, t("AÑADIR", "ADD"));
        egui::Grid::new("gallery").num_columns(2).spacing([6.0, 6.0]).show(ui, |ui| {
            for (i, p) in PRESETS.iter().enumerate() {
                let label = format!("+ {}", if es { p.es } else { p.en });
                if ui.add_sized([96.0, 30.0], egui::Button::new(label)).clicked() {
                    self.sel = add_preset(&mut self.doc, p);
                    self.sel_w.clear();
                    self.dirty = true;
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    }

    /// Right side: friendly controls for the selected group.
    fn inspector(&mut self, ui: &mut Ui, es: bool) {
        let t = |a: &'static str, b: &'static str| if es { a } else { b };
        let group = self.sel.clone();
        let list = members(&self.doc, &group);
        if list.is_empty() {
            heading(ui, t("NADA SELECCIONADO", "NOTHING SELECTED"));
            ui.label(t(
                "Haz clic en un elemento de la vista previa, o añade uno desde la izquierda.",
                "Click something in the preview, or add one from the left.",
            ));
            return;
        }
        ui.add_space(6.0);
        ui.heading(self.title(&group, es));
        let area = self.area();

        self.city_field(ui, es, &list);

        heading(ui, t("TAMAÑO", "SIZE"));
        ui.horizontal(|ui| {
            for (label, factor) in
                [(t("−  Más pequeño", "−  Smaller"), 1.0 / 1.1), (t("+  Más grande", "+  Larger"), 1.1)]
            {
                if ui.button(label).clicked() {
                    scale_group(&mut self.doc, &group, factor, area);
                    self.dirty = true;
                }
            }
        });

        heading(ui, t("POSICIÓN", "POSITION"));
        let current = widget_cfg(&self.doc, &list[0]).map(|c| c.anchor);
        egui::Grid::new("anchors").spacing([4.0, 4.0]).show(ui, |ui| {
            use Anchor::*;
            for (i, a) in
                [TopLeft, Top, TopRight, Left, Center, Right, BottomLeft, Bottom, BottomRight].into_iter().enumerate()
            {
                let fill = if current == Some(a) { ORANGE } else { Color32::from_gray(55) };
                let ink = self.ink(&group);
                if ui.add(egui::Button::new("").fill(fill).min_size(vec2(34.0, 22.0))).clicked() && ink.is_positive() {
                    snap_group(&mut self.doc, &group, a, ink, area);
                    self.dirty = true;
                }
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
        });

        // Which piece the fine controls act on.
        if !list.contains(&self.sel_w) {
            self.sel_w = list[0].clone();
        }
        if list.len() > 1 {
            heading(ui, t("PIEZA", "PIECE"));
            egui::ComboBox::from_id_salt("piece").selected_text(self.sel_w.clone()).width(200.0).show_ui(ui, |ui| {
                for n in &list {
                    ui.selectable_value(&mut self.sel_w, n.clone(), n);
                }
            });
        }
        let name = self.sel_w.clone();
        let Some(c) = widget_cfg(&self.doc, &name) else { return };
        let measures = names(&self.doc, "measure");
        let w = section(&mut self.doc, "widget", &name);
        let mut ch = false;

        heading(ui, t("COLOR", "COLOR"));
        if let Some(color) =
            swatches(ui, &c.color, &TEXT_COLORS.iter().chain(&ACCENTS[..6]).copied().collect::<Vec<_>>())
        {
            set(w, "color", color);
            ch = true;
        }
        if c.kind == config::WKind::Calendar {
            ui.label(t("Acento (mes y hoy)", "Accent (month and today)"));
            if let Some(color) = swatches(ui, &c.accent, &ACCENTS) {
                set(w, "accent", color);
                ch = true;
            }
        }

        if c.kind != config::WKind::Bar {
            heading(ui, t("LETRA", "TYPE"));
            ui.horizontal(|ui| {
                for (label, weight) in
                    [(t("Fina", "Light"), 300), (t("Media", "Regular"), 400), (t("Gruesa", "Bold"), 700)]
                {
                    if ui.selectable_label(c.weight == weight, label).clicked() {
                        set(w, "weight", weight as i64);
                        ch = true;
                    }
                }
            });
            egui::Grid::new("type").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ch |= row_font(ui, w, t("Fuente", "Font"), &c.font);
                ch |= row_flt(ui, w, t("Separación", "Spacing"), "spacing", 0.0, -20.0, 100.0, 0.1);
            });
        }
        if c.kind == config::WKind::Text {
            heading(ui, t("TEXTO", "TEXT"));
            let mut text = c.text.clone();
            if ui.add(TextEdit::multiline(&mut text).desired_rows(1).desired_width(f32::INFINITY)).changed() {
                set(w, "text", text);
                ch = true;
            }
            ui.horizontal(|ui| {
                ui.menu_button(t("Insertar dato", "Insert data"), |ui| {
                    for m in &measures {
                        if ui.button(m).clicked() {
                            set(w, "text", format!("{}{{{m}}}", c.text));
                            ch = true;
                        }
                    }
                });
                let mut upper = c.uppercase;
                if ui.checkbox(&mut upper, t("Mayúsculas", "Uppercase")).changed() {
                    set(w, "uppercase", upper);
                    ch = true;
                }
            });
        }

        ui.add_space(8.0);
        egui::CollapsingHeader::new(t("Ajuste fino", "Fine tuning")).show(ui, |ui| {
            egui::Grid::new("fine").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ch |= row_int(ui, w, "X", "x", 0, -20_000..=20_000);
                ch |= row_int(ui, w, "Y", "y", 0, -20_000..=20_000);
                ch |= row_int(ui, w, t("Ancho", "Width"), "width", c.width as i64, 1..=8192);
                ch |= row_int(ui, w, t("Alto", "Height"), "height", c.height as i64, 1..=8192);
                if c.kind != config::WKind::Bar {
                    ch |= row_flt(ui, w, t("Tamaño de letra", "Font size"), "size", c.size as f64, 1.0, 600.0, 0.5);
                    ch |= row_combo(ui, w, t("Alineación", "Align"), "align", "left", &["left", "center", "right"]);
                    ch |= row_chk(ui, w, t("Sombra", "Shadow"), "shadow", c.shadow);
                }
                ch |= row_flt(ui, w, t("Opacidad", "Opacity"), "opacity", 1.0, 0.0, 1.0, 0.01);
                ch |= row_int(ui, w, t("Monitor (0 = principal)", "Monitor (0 = primary)"), "monitor", 0, 0..=15);
            });
        });
        self.dirty |= ch;

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if ui.button(t("Duplicar", "Duplicate")).clicked() {
                let base = group.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
                let used = group_ids(&self.doc);
                let copy = (2..).map(|n| format!("{base}{n}")).find(|g| !used.contains(g)).unwrap();
                for n in &list {
                    if let Some(mut table) = tbl(&self.doc, "widget", n).cloned() {
                        set(&mut table, "group", copy.clone());
                        let y = gi(&table, "y", 0) + 40;
                        set(&mut table, "y", y);
                        let new = unique(&self.doc, "widget", n);
                        *section(&mut self.doc, "widget", &new) = table;
                    }
                }
                self.sel = copy;
                self.dirty = true;
            }
            if ui.button(RichText::new(t("Quitar", "Remove")).color(Color32::from_rgb(235, 120, 110))).clicked() {
                if let Some(p) = self.doc.get_mut("widget").and_then(Item::as_table_mut) {
                    for n in &list {
                        p.remove(n);
                    }
                }
                self.sel.clear();
                self.dirty = true;
            }
        });
    }

    /// City box, shown when the selection uses a weather measure. Applied when the field is left.
    fn city_field(&mut self, ui: &mut Ui, es: bool, list: &[String]) {
        let weather = names(&self.doc, "measure").into_iter().find(|m| {
            tbl(&self.doc, "measure", m).is_some_and(|t| gs(t, "type", "") == "weather")
                && list.iter().any(|w| {
                    tbl(&self.doc, "widget", w).is_some_and(|t| gs(t, "text", "").contains(&format!("{{{m}}}")))
                })
        });
        let Some(measure) = weather else { return };
        heading(ui, if es { "CIUDAD" } else { "CITY" });
        let saved = tbl(&self.doc, "measure", &measure).map_or("", |t| gs(t, "city", "")).to_string();
        let mut city = self.city.clone().unwrap_or_else(|| saved.clone());
        let field = ui.add(TextEdit::singleline(&mut city).hint_text("Lima, PE").desired_width(f32::INFINITY));
        ui.weak(if es { "Pulsa Enter para aplicar." } else { "Press Enter to apply." });
        if field.lost_focus() && city != saved {
            set(section(&mut self.doc, "measure", &measure), "city", city.trim());
            self.dirty = true;
        }
        self.city = field.has_focus().then_some(city);
    }

    fn measure_tab(&mut self, ui: &mut Ui, es: bool) {
        let t = |a: &'static str, b: &'static str| if es { a } else { b };
        egui::Panel::left("mlist").default_size(190.0).show(ui, |ui| {
            for n in names(&self.doc, "measure") {
                if ui.selectable_label(self.sel_m == n, &n).clicked() {
                    self.sel_m = n.clone();
                    self.confirm = false;
                }
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button(t("+ Nueva", "+ New")).clicked() {
                    let n = unique(&self.doc, "measure", "measure");
                    let m = section(&mut self.doc, "measure", &n);
                    set(m, "type", "time");
                    set(m, "format", "%H:%M");
                    self.sel_m = n;
                    self.dirty = true;
                }
                if !self.sel_m.is_empty() {
                    let label = if self.confirm { t("¿Seguro?", "Sure?") } else { t("Eliminar", "Delete") };
                    if ui.button(label).clicked() {
                        if self.confirm {
                            if let Some(p) = self.doc.get_mut("measure").and_then(Item::as_table_mut) {
                                p.remove(&self.sel_m);
                            }
                            self.sel_m.clear();
                            self.confirm = false;
                            self.dirty = true;
                        } else {
                            self.confirm = true;
                        }
                    }
                }
            });
        });
        egui::CentralPanel::default_margins().show(ui, |ui| {
            if self.sel_m.is_empty() || tbl(&self.doc, "measure", &self.sel_m).is_none() {
                ui.label(t("Selecciona una medida.", "Pick a measure."));
                return;
            }
            let name = self.sel_m.clone();
            let m = section(&mut self.doc, "measure", &name);
            let kind = gs(m, "type", "time").to_owned();
            let mut ch = false;
            ui.label(format!("{{{name}}}"));
            egui::Grid::new("m").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ch |= row_combo(ui, m, t("Tipo", "Type"), "type", "time", &KINDS);
                let k = kind.as_str();
                let fmt_hint = if k == "time" { "%H:%M  %A  %e %B %Y" } else { "{v} %" };
                ch |= row_txt(ui, m, "Format", "format", "", fmt_hint);
                match k {
                    "weather" => {
                        ch |= row_txt(ui, m, t("Ciudad", "City"), "city", "", "Lima, PE");
                        ch |= row_combo(ui, m, t("Unidad", "Unit"), "unit", "celsius", &["celsius", "fahrenheit"]);
                    }
                    "countdown" => {
                        ch |= row_txt(ui, m, t("Fecha objetivo", "Target"), "target", "", "2027-01-01T00:00");
                        ch |= row_txt(ui, m, t("Fecha de inicio", "Start"), "start", "", "2026-01-01");
                        ch |= row_combo(ui, m, t("Unidad", "Unit"), "unit", "full", &["full", "days", "hours"]);
                    }
                    "memory" => {
                        ch |= row_combo(
                            ui,
                            m,
                            t("Unidad", "Unit"),
                            "unit",
                            "percent",
                            &["percent", "used", "free", "total"],
                        )
                    }
                    "disk" => {
                        ch |= row_txt(ui, m, t("Unidad de disco", "Drive"), "drive", "", "C:\\");
                        ch |= row_combo(
                            ui,
                            m,
                            t("Unidad", "Unit"),
                            "unit",
                            "free",
                            &["percent", "used", "free", "total"],
                        );
                    }
                    "network" => ch |= row_combo(ui, m, t("Dirección", "Direction"), "dir", "down", &["down", "up"]),
                    "file" => ch |= row_txt(ui, m, t("Ruta", "Path"), "path", "", "C:\\notes.txt"),
                    "calc" => ch |= row_txt(ui, m, t("Expresión", "Expression"), "expr", "", "cpu * 2"),
                    _ => {}
                }
                ch |= row_flt(ui, m, t("Intervalo (s)", "Interval (s)"), "interval", 0.0, 0.0, 86400.0, 0.1);
                ch |= row_int(ui, m, t("Decimales", "Decimals"), "decimals", 0, 0..=10);
            });
            self.dirty |= ch;
        });
    }

    fn general_tab(&mut self, ui: &mut Ui, es: bool) {
        let t = |a: &'static str, b: &'static str| if es { a } else { b };
        let used = |doc: &DocumentMut, accent: bool| {
            let mut found = names(doc, "widget").into_iter().filter_map(|n| widget_cfg(doc, &n));
            if accent {
                found.find(|c| c.kind == config::WKind::Calendar).map(|c| c.accent)
            } else {
                found.find(|c| c.kind == config::WKind::Text).map(|c| c.color)
            }
        };
        let text = used(&self.doc, false).unwrap_or_else(|| "#FFFFFF".into());
        let accent = used(&self.doc, true).unwrap_or_else(|| "#9FD3AC".into());

        heading(ui, t("COLORES DE TODO EL ESCRITORIO", "COLORS FOR THE WHOLE DESKTOP"));
        ui.label(t("Texto", "Text"));
        if let Some(new) = swatches(ui, &text, &TEXT_COLORS) {
            recolor(&mut self.doc, &text, &new);
            self.dirty = true;
        }
        ui.label(t("Acento", "Accent"));
        if let Some(new) = swatches(ui, &accent, &ACCENTS) {
            recolor(&mut self.doc, &accent, &new);
            self.dirty = true;
        }

        heading(ui, t("COMPORTAMIENTO", "BEHAVIOUR"));
        let g = config::child(self.doc.as_table_mut(), "general");
        let mut ch = false;
        egui::Grid::new("g").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ch |= row_combo(ui, g, t("Idioma", "Language"), "language", "auto", &["auto", "en", "es", "zh"]);
            ch |= row_combo(ui, g, t("Capa", "Layer"), "layer", "bottom", &["bottom", "top"]);
            ch |= row_chk(ui, g, t("Contraste automático", "Auto contrast"), "adaptive", true);
        });
        ui.weak(t(
            "bottom: sobre el escritorio · top: sobre todas las ventanas",
            "bottom: on the desktop · top: above all windows",
        ));
        self.dirty |= ch;

        heading(ui, t("EMPEZAR DE NUEVO", "START OVER"));
        if ui.button(t("Restaurar el diseño original", "Restore the original layout")).clicked() {
            if let Ok(doc) = config::DEFAULT_TOML.parse() {
                self.doc = doc;
                self.sel.clear();
                self.dirty = true;
            }
        }
        ui.weak(t("Puedes deshacerlo con Ctrl+Z.", "Ctrl+Z brings yours back."));
    }
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Pick up edits made in a text editor (checked once a second, only while this window is open).
        if !self.dirty && self.mtime() != self.stamp {
            self.load();
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        let es = self.lang() == Lang::Es;
        let t = |a: &'static str, b: &'static str| if es { a } else { b };
        if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Z)) {
            self.undo();
        }

        egui::Panel::top("tabs").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Design, t("Diseño", "Design"));
                ui.selectable_value(&mut self.tab, Tab::General, "General");
                ui.selectable_value(&mut self.tab, Tab::Data, t("Datos (avanzado)", "Data (advanced)"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!self.history.is_empty(), egui::Button::new(t("Deshacer", "Undo"))).clicked() {
                        self.undo();
                    }
                    if ui.button(t("Abrir mote.toml", "Open mote.toml")).clicked() {
                        let _ = std::process::Command::new("notepad.exe").arg(&self.path).spawn();
                    }
                });
            });
            ui.add_space(4.0);
        });
        if let Some(e) = self.err.clone() {
            egui::Panel::bottom("status")
                .show(ui, |ui| ui.colored_label(Color32::from_rgb(230, 90, 80), e.lines().next().unwrap_or("")));
        }
        match self.tab {
            Tab::Design => {
                egui::Panel::left("library").resizable(false).default_size(220.0).show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| self.library(ui, es));
                });
                egui::Panel::right("inspector").resizable(false).default_size(290.0).show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| self.inspector(ui, es));
                });
                egui::CentralPanel::default_margins().show(ui, |ui| self.preview(ui, es));
            }
            Tab::General => {
                egui::CentralPanel::default_margins().show(ui, |ui| self.general_tab(ui, es));
            }
            Tab::Data => {
                egui::CentralPanel::default_margins().show(ui, |ui| self.measure_tab(ui, es));
            }
        }

        // Write when the pointer is released, so dragging does not rebuild widgets every frame.
        if self.dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.save();
        }
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Mote")
            .with_inner_size([1180.0, 660.0])
            .with_min_inner_size([920.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Mote",
        opts,
        Box::new(|cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            cc.egui_ctx.all_styles_mut(|s| {
                s.spacing.item_spacing = vec2(8.0, 7.0);
                s.spacing.button_padding = vec2(10.0, 5.0);
                s.visuals.selection.bg_fill = Color32::from_rgb(150, 98, 48);
            });
            Ok(Box::new(Settings::new(&cc.egui_ctx)))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_keep_comments_and_roundtrip() {
        let src = "# top\n[widget.a]\n# about x\nx = 5  # trailing\ntext = \"hi\"\n";
        let mut doc: DocumentMut = src.parse().unwrap();
        set(section(&mut doc, "widget", "a"), "x", 9);
        set(section(&mut doc, "widget", "a"), "size", 20);
        let out = doc.to_string();
        assert!(out.contains("# top") && out.contains("# about x") && out.contains("x = 9  # trailing"), "{out}");
        assert!(config::parse(&out).unwrap().widget["a"].x == 9);
        assert_eq!(unique(&doc, "widget", "a"), "a1");
    }

    #[test]
    fn presets_and_group_operations() {
        let mut doc = DocumentMut::new();
        for p in &PRESETS {
            add_preset(&mut doc, p);
            add_preset(&mut doc, p);
        }
        let cfg = config::parse(&doc.to_string()).unwrap();
        for w in cfg.widget.values() {
            for name in w.text.split('{').skip(1).filter_map(|p| p.split('}').next()).chain(w.source.as_deref()) {
                assert!(cfg.measure.contains_key(name), "unknown measure {name}");
            }
        }
        assert!(group_ids(&doc).contains(&"clock2".to_string()));
        assert_eq!(members(&doc, "clock").len(), 2);

        let area = vec2(1536.0, 824.0);
        let bounds = |doc: &DocumentMut| {
            members(doc, "clock").iter().fold(Rect::NOTHING, |r, n| r.union(place(&widget_cfg(doc, n).unwrap(), area)))
        };
        let before = bounds(&doc);
        scale_group(&mut doc, "clock", 2.0, area);
        let after = bounds(&doc);
        assert!(
            (after.width() - before.width() * 2.0).abs() <= 2.0 && (after.center() - before.center()).length() <= 2.0
        );
        snap_group(&mut doc, "clock", Anchor::BottomRight, after, area);
        assert!((bounds(&doc).max - pos2(area.x - MARGIN, area.y - MARGIN)).length() <= 2.0);
        move_by(&mut doc, "clock", -10, 0);
        assert!((bounds(&doc).max.x - (area.x - MARGIN - 10.0)).abs() <= 2.0);
    }
}
