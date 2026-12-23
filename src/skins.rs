//! Rainmeter-style skins. A skin is a group of widgets that is loaded, moved and unloaded as one;
//! several can be on screen. They come from the shipped layouts and from `skins\*.toml`.
//! Layouts (`layouts\*.toml`) are whole configs that replace everything.

use crate::config;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, Table};

const BUILT_IN: [(&str, &str); 3] = [
    ("divisor", config::DEFAULT_TOML),
    ("costa", include_str!("../skins/costa.toml")),
    ("esquina", include_str!("../skins/esquina.toml")),
];

/// Writes the shipped skins that are missing and returns every skin, sorted by name.
pub fn list(dir: &Path) -> Vec<PathBuf> {
    let skins = dir.join("layouts");
    let _ = std::fs::create_dir_all(&skins);
    for (name, toml) in BUILT_IN {
        let path = skins.join(format!("{name}.toml"));
        if !path.exists() {
            let _ = std::fs::write(path, toml);
        }
    }
    let mut out: Vec<PathBuf> = std::fs::read_dir(skins)
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect())
        .unwrap_or_default();
    out.sort();
    out
}

fn city_of(cfg: &str) -> Option<String> {
    config::parse(cfg).ok()?.measure.into_values().filter_map(|m| m.city).find(|c| !c.is_empty())
}

/// `skin` with the language of `current` and the city, where the skin leaves them unset.
fn personalize(skin: &str, current: &str, city: Option<&str>) -> String {
    let Ok(cfg) = config::parse(current) else { return skin.to_string() };
    let quoted = |s: &str| toml::Value::String(s.to_string()).to_string();
    let mut out = skin.replace("language = \"auto\"", &format!("language = {}", quoted(&cfg.general.language)));
    if let Some(city) = city {
        out = out.replace("city = \"\"", &format!("city = {}", quoted(city)));
    }
    out
}

/// Replaces `config` with `skin`.
pub fn apply(config: &Path, skin: &Path) -> std::io::Result<()> {
    let text = std::fs::read_to_string(skin)?;
    let current = match std::fs::read_to_string(config) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        r => r?, // never overwrite a file we could not back up
    };
    let dir = config.parent().unwrap_or(Path::new("."));
    // A skin without weather has nowhere to hold the city, so remember it next to the skins.
    let memory = dir.join("layouts").join("city.txt");
    let skins = list(dir);
    let city = city_of(&current).or_else(|| std::fs::read_to_string(&memory).ok());
    if let Some(c) = &city {
        std::fs::write(&memory, c)?;
    }
    let same = |a: &str, b: &str| a.replace('\r', "") == b.replace('\r', "");
    let known = skins
        .iter()
        .any(|p| std::fs::read_to_string(p).is_ok_and(|s| same(&personalize(&s, &current, city.as_deref()), &current)));
    if !known && !current.is_empty() {
        let free = (1..).map(|n| dir.join("layouts").join(format!("personal-{n}.toml"))).find(|p| !p.exists()).unwrap();
        std::fs::write(free, &current)?;
    }
    config::write(config, &personalize(&text, &current, city.as_deref()))
}

fn toml_files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect())
        .unwrap_or_default();
    out.sort();
    out
}

fn group(name: &str, widget: &Item) -> String {
    widget.get("group").and_then(Item::as_str).unwrap_or(name).to_string()
}

/// (skin name, TOML that holds it). A file in `skins\` is one skin, named after the file.
pub fn modules(dir: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for source in BUILT_IN.iter().map(|(_, s)| *s).chain([include_str!("../skins/extras.toml")]) {
        let Ok(doc) = source.parse::<DocumentMut>() else { continue };
        for (name, widget) in doc.get("widget").and_then(Item::as_table).into_iter().flat_map(|t| t.iter()) {
            let skin = group(name, widget);
            if !out.iter().any(|(n, _)| *n == skin) {
                out.push((skin, source.to_string()));
            }
        }
    }
    let _ = std::fs::create_dir_all(dir.join("skins"));
    for path in toml_files(&dir.join("skins")) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if let Ok(mut doc) = std::fs::read_to_string(&path).unwrap_or_default().parse::<DocumentMut>() {
            for (_, widget) in table(&mut doc, "widget").iter_mut() {
                set(widget, "group", name.as_str());
            }
            out.retain(|(n, _)| *n != name);
            out.push((name, doc.to_string()));
        }
    }
    out
}

fn table<'a>(doc: &'a mut DocumentMut, key: &str) -> &'a mut Table {
    config::child(doc.as_table_mut(), key)
}

/// Sets `widget.key`. A skin file may hold anything, so a widget that is not a table is skipped.
fn set(widget: &mut Item, key: &str, v: impl Into<toml_edit::Value>) {
    if let Some(t) = widget.as_table_like_mut() {
        t.insert(key, toml_edit::value(v));
    }
}

/// Skins with at least one widget on screen.
pub fn loaded(config: &str) -> Vec<String> {
    let Ok(cfg) = config::parse(config) else { return Vec::new() };
    cfg.widget
        .into_iter()
        .filter(|(_, w)| w.enabled)
        .map(|(n, w)| if w.group.is_empty() { n } else { w.group })
        .collect()
}

/// Shows or hides `skin`. Hiding only sets `enabled = false`, so positions and edits survive.
pub fn toggle(config: &str, skin: &str, source: &str) -> Result<String, String> {
    let show = !loaded(config).iter().any(|s| s == skin);
    let city = city_of(config);
    let mut doc: DocumentMut = config.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    let widgets = table(&mut doc, "widget");
    let mut present = false;
    for (name, widget) in widgets.iter_mut() {
        if group(name.get(), widget) == skin {
            set(widget, "enabled", show);
            present = true;
        }
    }
    if present || !show {
        return Ok(doc.to_string());
    }

    // First time: copy its widgets and the measures they use.
    let src: DocumentMut = source.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    let mut new: Vec<(String, Table)> = src
        .get("widget")
        .and_then(Item::as_table)
        .into_iter()
        .flat_map(|t| t.iter())
        .filter(|(n, w)| group(n, w) == skin)
        .filter_map(|(n, w)| w.as_table().map(|t| (n.to_string(), t.clone())))
        .collect();
    for (name, measure) in src.get("measure").and_then(Item::as_table).into_iter().flat_map(|t| t.iter()) {
        let placeholder = format!("{{{name}}}");
        let used = new.iter().any(|(_, w)| {
            w.get("text").and_then(Item::as_str).is_some_and(|t| t.contains(&placeholder))
                || w.get("source").and_then(Item::as_str) == Some(name)
        });
        let Some(mut measure) = measure.as_table().filter(|_| used).cloned() else { continue };
        if measure.contains_key("city") {
            if let Some(c) = &city {
                measure["city"] = toml_edit::value(c.as_str());
            }
        }
        // A different measure already has this name: keep both.
        let key = |t: &Table| {
            (
                t.get("type").and_then(Item::as_str).map(str::to_string),
                t.get("format").and_then(Item::as_str).map(str::to_string),
            )
        };
        let measures = table(&mut doc, "measure");
        let mut target = name.to_string();
        if measures.get(name).and_then(Item::as_table).is_some_and(|old| key(old) != key(&measure)) {
            target = format!("{name}_{skin}");
            for (_, w) in &mut new {
                if let Some(text) =
                    w.get("text").and_then(Item::as_str).map(|t| t.replace(&placeholder, &format!("{{{target}}}")))
                {
                    w["text"] = toml_edit::value(text);
                }
                if w.get("source").and_then(Item::as_str) == Some(name) {
                    w["source"] = toml_edit::value(target.as_str());
                }
            }
        }
        if !measures.contains_key(&target) {
            measures.insert(&target, Item::Table(measure));
        }
    }
    let widgets = table(&mut doc, "widget");
    for (mut name, mut widget) in new {
        while widgets.contains_key(&name) {
            name = format!("{name}_{skin}");
        }
        widget.set_position(None); // append at the end of the file
        widget["enabled"] = toml_edit::value(true);
        widgets.insert(&name, Item::Table(widget));
    }
    Ok(doc.to_string())
}

/// Adds (dx, dy), in pixels at 100% scaling, to every widget of `skin`.
pub fn shift(config: &str, skin: &str, dx: i64, dy: i64) -> Result<String, String> {
    let mut doc: DocumentMut = config.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    for (name, widget) in table(&mut doc, "widget").iter_mut() {
        if group(name.get(), widget) == skin {
            for (key, delta) in [("x", dx), ("y", dy)] {
                let old = widget.get(key).and_then(Item::as_integer).unwrap_or(0);
                set(widget, key, old.saturating_add(delta));
            }
        }
    }
    Ok(doc.to_string())
}

pub fn set_locked(config: &str, locked: bool) -> Result<String, String> {
    let mut doc: DocumentMut = config.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    table(&mut doc, "general")["locked"] = toml_edit::value(locked);
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_keeps_city_and_edits() {
        let dir = std::env::temp_dir().join(format!("mote-skins-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("mote.toml");
        let mine = "[general]\nlanguage = \"es\"\n[measure.w]\ntype = \"weather\"\ncity = \"Lima\"\n";
        std::fs::write(&cfg, mine).unwrap();
        let skins = list(&dir);
        for s in &skins {
            config::parse(&std::fs::read_to_string(s).unwrap()).unwrap();
        }
        apply(&cfg, &dir.join("layouts/costa.toml")).unwrap();
        apply(&cfg, &dir.join("layouts/esquina.toml")).unwrap();
        apply(&cfg, &dir.join("layouts/costa.toml")).unwrap();
        let now = config::parse(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(now.general.language, "es");
        assert!(now.measure.values().any(|m| m.city.as_deref() == Some("Lima")));
        assert_eq!(std::fs::read_to_string(dir.join("layouts/personal-1.toml")).unwrap(), mine);
        assert!(!dir.join("layouts/personal-2.toml").exists()); // untouched skins are not saved again
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn malformed_skins_do_not_panic() {
        let dir = std::env::temp_dir().join(format!("mote-malformed-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("skins")).unwrap();
        std::fs::write(dir.join("skins/bad.toml"), "[widget]\na = 1\n").unwrap();
        modules(&dir);
        assert!(shift("[widget]\na = 1\n", "a", 1, 1).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn skins_load_move_and_unload() {
        let dir = std::env::temp_dir().join(format!("mote-modules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let all = modules(&dir);
        let source = |n: &str| all.iter().find(|(name, _)| name == n).unwrap().1.clone();
        let mut cfg = config::DEFAULT_TOML.replace("city = \"\"", "city = \"Lima\"");
        assert!(!loaded(&cfg).contains(&"clima-tarjeta".to_string()));
        cfg = toggle(&cfg, "clima-tarjeta", &source("clima-tarjeta")).unwrap();
        cfg = toggle(&cfg, "reloj-fino", &source("reloj-fino")).unwrap();
        let parsed = config::parse(&cfg).unwrap();
        for w in parsed.widget.values() {
            for name in w.text.split('{').skip(1).filter_map(|p| p.split('}').next()) {
                assert!(parsed.measure.contains_key(name), "{name}");
            }
        }
        // same name, different format: both survive, and the city is carried over
        assert_eq!(parsed.widget["card_text"].text, "{weather_clima-tarjeta}");
        assert_eq!(parsed.measure["weather_clima-tarjeta"].city.as_deref(), Some("Lima"));

        let moved = shift(&cfg, "reloj-fino", 10, -5).unwrap();
        assert_eq!(config::parse(&moved).unwrap().widget["hour_reloj-fino"].x, 10);
        assert_eq!(config::parse(&moved).unwrap().widget["hour"].x, parsed.widget["hour"].x);

        for extra in ["reproduciendo", "accesos"] {
            cfg = toggle(&cfg, extra, &source(extra)).unwrap();
        }
        let parsed = config::parse(&cfg).unwrap();
        assert_eq!(parsed.widget["dock_trash"].args, "shell:RecycleBinFolder");
        assert_eq!(parsed.measure["media"].format.as_deref(), Some("{title}\n{artist}"));

        let hidden = toggle(&moved, "reloj-fino", "").unwrap();
        assert!(!loaded(&hidden).contains(&"reloj-fino".to_string()));
        let back = toggle(&hidden, "reloj-fino", "").unwrap();
        assert_eq!(config::parse(&back).unwrap().widget["hour_reloj-fino"].x, 10);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
