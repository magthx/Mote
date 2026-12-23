//! Mote Settings: a visual editor for mote.toml. It only edits the file (keeping comments and
//! layout, via toml_edit); the engine's file watcher applies every change live. Closing this
//! window frees everything, so the engine itself stays tiny.
#![windows_subsystem = "windows"]
#![allow(dead_code)]

#[path = "config.rs"]
mod config;
#[path = "i18n.rs"]
mod i18n;

use config::WidgetCfg;
use eframe::egui::{self, Color32, DragValue, Rect, Sense, TextEdit, Ui};
use i18n::Lang;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use toml_edit::{DocumentMut, Item, Table, Value};

const ANCHORS: [&str; 9] =
    ["top-left", "top", "top-right", "left", "center", "right", "bottom-left", "bottom", "bottom-right"];
const KINDS: [&str; 11] =
    ["time", "countdown", "cpu", "memory", "disk", "network", "battery", "uptime", "file", "calc", "weather"];
const FONTS: [&str; 10] = [
    "Julius Sans One", "Segoe UI", "Segoe UI Light", "Segoe UI Semibold", "Bahnschrift", "Calibri", "Consolas", "Cascadia Code",
    "Arial", "Georgia",
];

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
    let s = doc.entry(sect).or_insert_with(|| {
        let mut t = Table::new();
        t.set_implicit(true);
        Item::Table(t)
    });
    let s = s.as_table_mut().expect("section is a table");
    s.entry(name).or_insert_with(|| Item::Table(Table::new())).as_table_mut().expect("entry is a table")
}

fn tbl<'a>(doc: &'a DocumentMut, sect: &str, name: &str) -> Option<&'a Table> {
    doc.get(sect)?.get(name)?.as_table()
}

fn names(doc: &DocumentMut, sect: &str) -> Vec<String> {
    doc.get(sect).and_then(Item::as_table).map(|t| t.iter().map(|(k, _)| k.to_string()).collect()).unwrap_or_default()
}

fn unique(doc: &DocumentMut, sect: &str, base: &str) -> String {
    let have = names(doc, sect);
    (1..).map(|n| format!("{base}{n}")).find(|n| !have.contains(n)).unwrap()
}

// ---------------------------------------------------------------- form rows (each returns "changed")

fn row_int(ui: &mut Ui, t: &mut Table, label: &str, k: &str, d: i64) -> bool {
    ui.label(label);
    let mut v = gi(t, k, d);
    let c = ui.add(DragValue::new(&mut v)).changed();
    if c {
        set(t, k, v);
    }
    ui.end_row();
    c
}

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
        egui::ComboBox::from_id_salt("fonts").selected_text("▾").width(10.0).show_ui(ui, |ui| {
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

// ---------------------------------------------------------------- app

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Widgets,
    Measures,
    General,
}

struct Settings {
    path: PathBuf,
    doc: DocumentMut,
    stamp: Option<SystemTime>,
    err: Option<String>,
    dirty: bool,
    tab: Tab,
    sel_w: String,
    sel_m: String,
    confirm: bool,
    drag: (f32, f32),
    screen: (f32, f32),
}

fn screen_size() -> (f32, f32) {
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    unsafe {
        let s = GetDpiForSystem() as f32 / 96.0;
        (GetSystemMetrics(SM_CXSCREEN) as f32 / s, GetSystemMetrics(SM_CYSCREEN) as f32 / s)
    }
}

impl Settings {
    fn new() -> Settings {
        let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default();
        let path = dir.join("mote.toml");
        if !path.exists() {
            let _ = std::fs::write(&path, config::DEFAULT_TOML);
        }
        let mut s = Settings {
            path,
            doc: DocumentMut::new(),
            stamp: None,
            err: None,
            dirty: false,
            tab: Tab::Widgets,
            sel_w: String::new(),
            sel_m: String::new(),
            confirm: false,
            drag: (0.0, 0.0),
            screen: screen_size(),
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
        let src = std::fs::read_to_string(&self.path).unwrap_or_default();
        match src.parse::<DocumentMut>() {
            Ok(d) => {
                self.doc = d;
                self.err = config::parse(&src).err();
            }
            Err(e) => self.err = Some(e.to_string()),
        }
    }

    /// Atomic write (temp + rename) so the engine's watcher never sees half a file.
    fn save(&mut self) {
        self.dirty = false;
        let src = self.doc.to_string();
        let tmp = self.path.with_extension("toml.tmp");
        if std::fs::write(&tmp, &src).and_then(|_| std::fs::rename(&tmp, &self.path)).is_err() {
            self.err = Some("could not write mote.toml".into());
            return;
        }
        self.stamp = self.mtime();
        self.err = config::parse(&src).err();
    }

    fn lang(&self) -> Lang {
        Lang::resolve(self.doc.get("general").and_then(|g| g.get("language")).and_then(Item::as_str).unwrap_or("auto"))
    }

    fn widget_list(&mut self, ui: &mut Ui, es: bool) {
        let t = |a: &'static str, b: &'static str| if es { a } else { b };
        for n in names(&self.doc, "widget") {
            ui.horizontal(|ui| {
                let w = section(&mut self.doc, "widget", &n);
                let mut on = gb(w, "enabled", true);
                if ui.checkbox(&mut on, "").changed() {
                    set(w, "enabled", on);
                    self.dirty = true;
                }
                if ui.selectable_label(self.sel_w == n, &n).clicked() {
                    self.sel_w = n.clone();
                    self.confirm = false;
                }
            });
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("+ Nuevo", "+ New")).clicked() {
                let n = unique(&self.doc, "widget", "widget");
                let w = section(&mut self.doc, "widget", &n);
                set(w, "text", "Hello");
                set(w, "size", 32);
                set(w, "x", 100);
                set(w, "y", 100);
                self.sel_w = n;
                self.dirty = true;
            }
            if !self.sel_w.is_empty() {
                if ui.button(t("Duplicar", "Duplicate")).clicked() {
                    if let Some(mut c) = tbl(&self.doc, "widget", &self.sel_w).cloned() {
                        let y = gi(&c, "y", 0) + 30;
                        set(&mut c, "y", y);
                        let n = unique(&self.doc, "widget", &self.sel_w);
                        if let Some(p) = self.doc.get_mut("widget").and_then(Item::as_table_mut) {
                            p.insert(&n, Item::Table(c));
                        }
                        self.sel_w = n;
                        self.dirty = true;
                    }
                }
                let label = if self.confirm { t("¿Seguro?", "Sure?") } else { t("Eliminar", "Delete") };
                if ui.button(label).clicked() {
                    if self.confirm {
                        if let Some(p) = self.doc.get_mut("widget").and_then(Item::as_table_mut) {
                            p.remove(&self.sel_w);
                        }
                        self.sel_w.clear();
                        self.confirm = false;
                        self.dirty = true;
                    } else {
                        self.confirm = true;
                    }
                }
            }
        });
    }

    /// Miniature of the screen: click a widget to select it, drag it to move it.
    fn minimap(&mut self, ui: &mut Ui) {
        let (sw, sh) = self.screen;
        let w = ui.available_width().min(380.0);
        let k = w / sw;
        let (area, _) = ui.allocate_exact_size(egui::vec2(w, sh * k), Sense::hover());
        ui.painter().rect_filled(area, 4.0, Color32::from_gray(28));
        let d = WidgetCfg::default();
        for n in names(&self.doc, "widget") {
            let Some(t) = tbl(&self.doc, "widget", &n) else { continue };
            if !gb(t, "enabled", true) {
                continue;
            }
            let (ww, wh) = (gi(t, "width", d.width as i64) as f32, gi(t, "height", d.height as i64) as f32);
            let a = gs(t, "anchor", "top-left");
            let x = if a.ends_with("left") || a == "left" {
                0.0
            } else if a.ends_with("right") || a == "right" {
                sw - ww
            } else {
                (sw - ww) / 2.0
            } + gi(t, "x", 0) as f32;
            let y = if a.starts_with("top") {
                0.0
            } else if a.starts_with("bottom") {
                sh - wh
            } else {
                (sh - wh) / 2.0
            } + gi(t, "y", 0) as f32;
            let r = Rect::from_min_size(area.min + egui::vec2(x, y) * k, egui::vec2(ww, wh) * k).intersect(area);
            let sel = n == self.sel_w;
            let resp = ui.interact(r, ui.make_persistent_id(&n), Sense::click_and_drag());
            let (fill, line) = if sel {
                (Color32::from_rgba_unmultiplied(242, 163, 84, 90), Color32::from_rgb(242, 163, 84))
            } else {
                (Color32::from_rgba_unmultiplied(160, 160, 160, 40), Color32::from_gray(120))
            };
            ui.painter().rect(r, 2.0, fill, egui::Stroke::new(1.0, line), egui::StrokeKind::Inside);
            ui.painter().text(r.left_top() + egui::vec2(3.0, 1.0), egui::Align2::LEFT_TOP, &n, egui::FontId::proportional(10.0), Color32::WHITE);
            if resp.clicked() || resp.drag_started() {
                self.sel_w = n.clone();
                self.confirm = false;
            }
            if resp.dragged() && sel {
                let dl = resp.drag_delta() / k;
                self.drag.0 += dl.x;
                self.drag.1 += dl.y;
                let (ix, iy) = (self.drag.0.trunc(), self.drag.1.trunc());
                self.drag.0 -= ix;
                self.drag.1 -= iy;
                let t = section(&mut self.doc, "widget", &n);
                set(t, "x", gi(t, "x", 0) + ix as i64);
                set(t, "y", gi(t, "y", 0) + iy as i64);
                self.dirty = true;
            }
        }
    }

    fn widget_form(&mut self, ui: &mut Ui, es: bool) {
        let t = |a: &'static str, b: &'static str| if es { a } else { b };
        self.minimap(ui);
        ui.add_space(6.0);
        if self.sel_w.is_empty() || tbl(&self.doc, "widget", &self.sel_w).is_none() {
            ui.label(t("Selecciona un widget de la lista.", "Pick a widget from the list."));
            return;
        }
        let measures = names(&self.doc, "measure");
        let d = WidgetCfg::default();
        let name = self.sel_w.clone();
        let w = section(&mut self.doc, "widget", &name);
        let mut ch = false;
        let is_bar = gs(w, "type", "text") == "bar";
        let is_cal = gs(w, "type", "text") == "calendar";

        egui::CollapsingHeader::new(t("Contenido", "Content")).default_open(true).show(ui, |ui| {
            egui::Grid::new("content").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ch |= row_combo(ui, w, t("Tipo", "Type"), "type", "text", &["text", "bar", "calendar"]);
                if is_bar {
                    ui.label(t("Fuente de datos", "Source"));
                    let mut cur = gs(w, "source", "").to_owned();
                    let old = cur.clone();
                    egui::ComboBox::from_id_salt("source").selected_text(cur.clone()).show_ui(ui, |ui| {
                        for m in &measures {
                            ui.selectable_value(&mut cur, m.clone(), m);
                        }
                    });
                    if cur != old {
                        set(w, "source", cur);
                        ch = true;
                    }
                    ui.end_row();
                    ch |= row_color(ui, w, t("Color de fondo", "Track color"), "track", &d.track);
                    ch |= row_flt(ui, w, t("Radio", "Radius"), "radius", d.radius as f64, 0.0, 200.0, 0.5);
                } else if is_cal {
                    ch |= row_color(ui, w, t("Color de acento", "Accent color"), "accent", &d.accent);
                } else {
                    ch |= row_txt(ui, w, t("Texto", "Text"), "text", "", "{clock}");
                    ui.label(t("Insertar medida", "Insert measure"));
                    egui::ComboBox::from_id_salt("insert").selected_text("{ }").show_ui(ui, |ui| {
                        for m in &measures {
                            if ui.selectable_label(false, m).clicked() {
                                let s = format!("{}{{{}}}", gs(w, "text", ""), m);
                                set(w, "text", s);
                                ch = true;
                            }
                        }
                    });
                    ui.end_row();
                    ch |= row_chk(ui, w, t("Mayúsculas", "Uppercase"), "uppercase", d.uppercase);
                }
            });
        });
        egui::CollapsingHeader::new(t("Posición", "Position")).default_open(true).show(ui, |ui| {
            egui::Grid::new("pos").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ch |= row_combo(ui, w, t("Ancla", "Anchor"), "anchor", "top-left", &ANCHORS);
                ch |= row_int(ui, w, "X", "x", 0);
                ch |= row_int(ui, w, "Y", "y", 0);
                ch |= row_int(ui, w, t("Ancho", "Width"), "width", d.width as i64);
                ch |= row_int(ui, w, t("Alto", "Height"), "height", d.height as i64);
                ch |= row_int(ui, w, t("Monitor (0 = principal)", "Monitor (0 = primary)"), "monitor", 0);
            });
        });
        egui::CollapsingHeader::new(t("Apariencia", "Appearance")).default_open(true).show(ui, |ui| {
            egui::Grid::new("look").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                if !is_bar {
                    ch |= row_font(ui, w, t("Fuente", "Font"), &d.font);
                    ch |= row_flt(ui, w, t("Tamaño", "Size"), "size", d.size as f64, 1.0, 600.0, 0.5);
                    ch |= row_int(ui, w, t("Grosor (100-900)", "Weight (100-900)"), "weight", d.weight as i64);
                    ch |= row_combo(ui, w, t("Alineación", "Align"), "align", "left", &["left", "center", "right"]);
                    ch |= row_flt(ui, w, t("Espaciado", "Spacing"), "spacing", 0.0, -20.0, 100.0, 0.1);
                }
                ch |= row_color(ui, w, "Color", "color", &d.color);
                ch |= row_flt(ui, w, t("Opacidad", "Opacity"), "opacity", 1.0, 0.0, 1.0, 0.01);
                ch |= row_chk(ui, w, t("Sombra", "Shadow"), "shadow", d.shadow);
            });
        });
        self.dirty |= ch;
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
                    "memory" => ch |= row_combo(ui, m, t("Unidad", "Unit"), "unit", "percent", &["percent", "used", "free", "total"]),
                    "disk" => {
                        ch |= row_txt(ui, m, t("Unidad de disco", "Drive"), "drive", "", "C:\\");
                        ch |= row_combo(ui, m, t("Unidad", "Unit"), "unit", "percent", &["percent", "used", "free", "total"]);
                    }
                    "network" => ch |= row_combo(ui, m, t("Dirección", "Direction"), "dir", "down", &["down", "up"]),
                    "file" => ch |= row_txt(ui, m, t("Ruta", "Path"), "path", "", "C:\\notes.txt"),
                    "calc" => ch |= row_txt(ui, m, t("Expresión", "Expression"), "expr", "", "cpu * 2"),
                    _ => {}
                }
                ch |= row_flt(ui, m, t("Intervalo (s)", "Interval (s)"), "interval", 0.0, 0.0, 86400.0, 0.1);
                ch |= row_int(ui, m, t("Decimales", "Decimals"), "decimals", 0);
            });
            self.dirty |= ch;
        });
    }

    fn general_tab(&mut self, ui: &mut Ui, es: bool) {
        let t = |a: &'static str, b: &'static str| if es { a } else { b };
        let g = section_one(&mut self.doc, "general");
        let mut ch = false;
        egui::Grid::new("g").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ch |= row_combo(ui, g, t("Idioma", "Language"), "language", "auto", &["auto", "en", "es", "zh"]);
            ch |= row_combo(ui, g, t("Capa", "Layer"), "layer", "bottom", &["bottom", "top"]);
        });
        ui.add_space(8.0);
        ui.weak(t(
            "bottom: sobre el escritorio, bajo todas las ventanas · top: sobre todas las ventanas",
            "bottom: above the desktop, below all windows · top: above all windows",
        ));
        self.dirty |= ch;
    }
}

fn section_one<'a>(doc: &'a mut DocumentMut, name: &str) -> &'a mut Table {
    doc.entry(name).or_insert_with(|| Item::Table(Table::new())).as_table_mut().expect("table")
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

        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Widgets, "Widgets");
                ui.selectable_value(&mut self.tab, Tab::Measures, t("Medidas", "Measures"));
                ui.selectable_value(&mut self.tab, Tab::General, "General");
            });
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                match &self.err {
                    Some(e) => ui.colored_label(Color32::from_rgb(230, 90, 80), e.lines().next().unwrap_or("")),
                    None => ui.weak(t("Los cambios se aplican al instante.", "Changes apply instantly.")),
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t("Abrir mote.toml", "Open mote.toml")).clicked() {
                        let _ = std::process::Command::new("notepad.exe").arg(&self.path).spawn();
                    }
                });
            });
        });
        egui::CentralPanel::default_margins().show(ui, |ui| match self.tab {
            Tab::Widgets => {
                egui::Panel::left("wlist").default_size(190.0).show(ui, |ui| self.widget_list(ui, es));
                egui::CentralPanel::default_margins()
                    .show(ui, |ui| egui::ScrollArea::vertical().show(ui, |ui| self.widget_form(ui, es)).inner);
            }
            Tab::Measures => self.measure_tab(ui, es),
            Tab::General => self.general_tab(ui, es),
        });

        // Write when the pointer is released, so dragging a slider does not rebuild widgets every frame.
        if self.dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.save();
        }
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Mote")
            .with_inner_size([880.0, 600.0])
            .with_min_inner_size([720.0, 460.0]),
        ..Default::default()
    };
    eframe::run_native("Mote", opts, Box::new(|_| Ok(Box::new(Settings::new()))))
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
}
