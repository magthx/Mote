//! Configuration model (TOML). Everything has a default so a config can be tiny.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use toml_edit::{Item, Table};

pub const DEFAULT_TOML: &str = include_str!("../mote.toml");

#[derive(Deserialize, Debug, Default)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub measure: BTreeMap<String, MeasureCfg>,
    pub widget: BTreeMap<String, WidgetCfg>,
}

#[derive(Deserialize, Debug)]
#[serde(default)]
pub struct General {
    /// auto | en | es | zh
    pub language: String,
    pub layer: Layer,
    /// true: widgets ignore the mouse. false: drag them to move, right-click for their menu.
    pub locked: bool,
    /// Dark ink over bright parts of the wallpaper.
    pub adaptive: bool,
}

impl Default for General {
    fn default() -> Self {
        General { language: "auto".into(), layer: Layer::Bottom, adaptive: true, locked: false }
    }
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    /// Just above the desktop, below every other window. (`desktop` is accepted as an alias.)
    #[serde(alias = "desktop")]
    Bottom,
    /// Above normal windows.
    Top,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Time,
    Countdown,
    Cpu,
    Memory,
    Disk,
    Network,
    Battery,
    Uptime,
    File,
    Calc,
    Weather,
    /// What is playing: `format` takes `{title}` and `{artist}`.
    Media,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct MeasureCfg {
    #[serde(rename = "type")]
    pub kind: Kind,
    /// time: strftime-like pattern. Others: a template containing `{v}`.
    pub format: Option<String>,
    /// countdown: `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM` (local time).
    pub target: Option<String>,
    /// countdown: start date, only used to compute a 0..1 ratio for bars.
    pub start: Option<String>,
    /// disk: drive such as `C:\`.
    pub drive: Option<String>,
    /// file: path to read.
    pub path: Option<String>,
    /// calc: `a + b`, `a - b`, `a * b` or `a / b`; operands are measure names or numbers.
    pub expr: Option<String>,
    /// weather: `City` or `City, CC`.
    pub city: Option<String>,
    /// weather: celsius | fahrenheit. memory/disk: percent | used | free | total. countdown: days | hours | full.
    pub unit: Option<String>,
    /// network: down | up.
    pub dir: Option<String>,
    /// Seconds between updates. Sensible defaults per type.
    pub interval: Option<f64>,
    pub decimals: Option<usize>,
}

impl Default for MeasureCfg {
    fn default() -> Self {
        MeasureCfg {
            kind: Kind::Time,
            format: None,
            target: None,
            city: None,
            start: None,
            drive: None,
            path: None,
            expr: None,
            unit: None,
            dir: None,
            interval: None,
            decimals: None,
        }
    }
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WKind {
    Text,
    Bar,
    /// Current month, weeks starting on Monday, today circled.
    Calendar,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct WidgetCfg {
    #[serde(rename = "type")]
    pub kind: WKind,
    pub enabled: bool,
    /// Program, folder or URL opened on click, with `args`.
    pub action: String,
    pub args: String,
    /// Skin this widget belongs to: moved, loaded and unloaded together.
    pub group: String,
    /// Text template. `{name}` is replaced by the measure called `name`.
    pub text: String,
    /// bar: measure whose ratio fills the bar.
    pub source: Option<String>,
    pub anchor: Anchor,
    /// Offset from the anchor, in pixels at 100% scaling.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Monitor index, 0 is the primary one.
    pub monitor: usize,
    pub font: String,
    pub size: f32,
    pub weight: u32,
    pub color: String,
    pub opacity: f32,
    pub align: Align,
    /// Extra space between letters, in pixels at 100% scaling.
    pub spacing: f32,
    pub uppercase: bool,
    pub shadow: bool,
    /// Panel drawn behind the widget (empty = none). Rounded by `radius`.
    pub background: String,
    /// bar: background color and corner radius.
    pub track: String,
    pub radius: f32,
    /// calendar: month name and today.
    pub accent: String,
}

impl Default for WidgetCfg {
    fn default() -> Self {
        WidgetCfg {
            kind: WKind::Text,
            enabled: true,
            action: String::new(),
            args: String::new(),
            group: String::new(),
            text: String::new(),
            source: None,
            anchor: Anchor::TopLeft,
            x: 0,
            y: 0,
            width: 400,
            height: 100,
            monitor: 0,
            font: "Segoe UI".into(),
            size: 24.0,
            weight: 400,
            color: "#FFFFFF".into(),
            opacity: 1.0,
            align: Align::Left,
            spacing: 0.0,
            uppercase: false,
            shadow: true,
            background: String::new(),
            track: "#FFFFFF30".into(),
            radius: 4.0,
            accent: "#9FD3AC".into(),
        }
    }
}

impl Anchor {
    /// Top-left corner of a `w` x `h` box on an `aw` x `ah` area, before the x/y offsets.
    pub fn origin(self, (w, h): (i32, i32), (aw, ah): (i32, i32)) -> (i32, i32) {
        use Anchor::*;
        let x = match self {
            TopLeft | Left | BottomLeft => 0,
            Top | Center | Bottom => (aw - w) / 2,
            TopRight | Right | BottomRight => aw - w,
        };
        let y = match self {
            TopLeft | Top | TopRight => 0,
            Left | Center | Right => (ah - h) / 2,
            BottomLeft | Bottom | BottomRight => ah - h,
        };
        (x, y)
    }
}

/// The config text. A missing file means the default one; any other failure is reported, so
/// that a file which cannot be read (e.g. saved as ANSI) is never overwritten.
pub fn read(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DEFAULT_TOML.to_string()),
        r => r.map_err(|e| format!("{}: {e}", path.display())),
    }
}

/// Atomic write (temp + rename): neither a crash nor the file watcher ever sees half a file.
pub fn write(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

/// `parent[key]` as a standard table: created if missing, converted if it was written inline.
pub fn child<'a>(parent: &'a mut Table, key: &str) -> &'a mut Table {
    let item = parent.entry(key).or_insert_with(|| {
        let mut t = Table::new();
        t.set_implicit(true);
        Item::Table(t)
    });
    if !item.is_table() {
        *item = Item::Table(std::mem::take(item).into_table().unwrap_or_default());
    }
    item.as_table_mut().expect("just made a table")
}

pub fn parse(src: &str) -> Result<Config, String> {
    toml::from_str(src).map_err(|e| e.to_string())
}

/// `#RGB`, `#RRGGBB` or `#RRGGBBAA` to (r, g, b, a) in 0..=1. Invalid input is opaque white.
pub fn color(s: &str) -> [f32; 4] {
    let h = s.trim().trim_start_matches('#');
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    let nib = |i: usize| u8::from_str_radix(h.get(i..i + 1)?, 16).ok().map(|n| n * 17);
    let (r, g, b, a) = match h.len() {
        3 => (nib(0), nib(1), nib(2), Some(255)),
        6 => (byte(0), byte(2), byte(4), Some(255)),
        8 => (byte(0), byte(2), byte(4), byte(6)),
        _ => (None, None, None, None),
    };
    match (r, g, b, a) {
        (Some(r), Some(g), Some(b), Some(a)) => {
            [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0]
        }
        _ => [1.0, 1.0, 1.0, 1.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_default_is_valid() {
        let c = parse(DEFAULT_TOML).expect("default config must parse");
        assert!(!c.widget.is_empty());
        for w in c.widget.values() {
            // every {placeholder} must name a measure
            for name in placeholders(&w.text) {
                assert!(c.measure.contains_key(name), "unknown measure {name}");
            }
        }
    }

    #[test]
    fn examples_are_valid() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let c = parse(&std::fs::read_to_string(&path).unwrap()).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            for w in c.widget.values() {
                for name in placeholders(&w.text).into_iter().chain(w.source.as_deref()) {
                    assert!(c.measure.contains_key(name), "{path:?}: unknown measure {name}");
                }
            }
        }
    }

    #[test]
    fn empty_config_is_valid() {
        assert!(parse("").is_ok());
    }

    #[test]
    fn unknown_key_type_is_reported() {
        assert!(parse("[measure.a]\ntype = \"nope\"").is_err());
    }

    #[test]
    fn unreadable_files_are_not_replaced_by_the_default() {
        let path = std::env::temp_dir().join(format!("mote-read-{}.toml", std::process::id()));
        assert_eq!(read(&path).unwrap(), DEFAULT_TOML); // missing
        std::fs::write(&path, b"text = \"caf\xe9\"").unwrap(); // ANSI
        assert!(read(&path).is_err());
        write(&path, "\u{feff}[general]\nlocked = true\n").unwrap(); // Notepad's BOM is fine
        assert!(parse(&read(&path).unwrap()).unwrap().general.locked);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn inline_tables_become_editable() {
        let mut doc: toml_edit::DocumentMut = "widget = { a = { x = 1 } }".parse().unwrap();
        child(child(doc.as_table_mut(), "widget"), "a")["x"] = toml_edit::value(2);
        assert_eq!(parse(&doc.to_string()).unwrap().widget["a"].x, 2);
    }

    #[test]
    fn colors() {
        assert_eq!(color("#000000"), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(color("#fff"), [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(color("#FF000080")[3], 128.0 / 255.0);
        assert_eq!(color("garbage"), [1.0, 1.0, 1.0, 1.0]);
    }

    fn placeholders(t: &str) -> Vec<&str> {
        t.split('{').skip(1).filter_map(|p| p.split('}').next()).collect()
    }
}
