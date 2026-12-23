//! Current weather from Open-Meteo (no API key; data CC BY 4.0). Requests run on their own thread
//! and are cached per city, so config reloads never block the UI or repeat a request.

use crate::i18n::Lang;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Data::Json::{JsonArray, JsonObject};
use windows::Win32::Networking::WinHttp::*;

const FRESH: Duration = Duration::from_secs(15 * 60);
const RETRY: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub place: String,
    pub temp: f64,
    pub high: f64,
    pub low: f64,
    pub code: u32,
    pub day: bool,
}

#[derive(Clone)]
struct Entry {
    at: Instant,
    busy: bool,
    failed: bool,
    last: Option<Weather>,
}

static CACHE: Mutex<BTreeMap<String, Entry>> = Mutex::new(BTreeMap::new());

/// Last known weather and whether a request is running. Starts a new request when stale.
pub fn get(city: &str, fahrenheit: bool, lang: Lang) -> (Option<Weather>, bool) {
    let key = format!("{city}\u{1}{fahrenheit}\u{1}{lang:?}");
    let Ok(mut cache) = CACHE.lock() else { return (None, false) };
    let entry = cache.get(&key).cloned();
    let stale = entry.as_ref().is_none_or(|e| !e.busy && e.at.elapsed() >= if e.failed { RETRY } else { FRESH });
    let mut entry = entry.unwrap_or(Entry { at: Instant::now(), busy: false, failed: false, last: None });
    if stale {
        entry.busy = true;
        cache.insert(key.clone(), entry.clone());
        let city = city.to_string();
        std::thread::spawn(move || {
            let result = fetch(&city, fahrenheit, lang);
            if let Ok(mut cache) = CACHE.lock() {
                if let Some(e) = cache.get_mut(&key) {
                    (e.at, e.busy, e.failed) = (Instant::now(), false, result.is_none());
                    e.last = result.or(e.last.take());
                }
            }
        });
    }
    (entry.last, entry.busy)
}

/// `City` or `City, CC` (two-letter country code to pick between namesakes).
fn fetch(city: &str, fahrenheit: bool, lang: Lang) -> Option<Weather> {
    let (name, country) = match city.rsplit_once(',') {
        Some((n, c)) if c.trim().len() == 2 => (n.trim(), format!("&countryCode={}", encode(&c.trim().to_uppercase()))),
        _ => (city.trim(), String::new()),
    };
    let language = match lang {
        Lang::En => "en",
        Lang::Es => "es",
        Lang::Zh => "zh",
    };
    let geo = https_get(
        "geocoding-api.open-meteo.com",
        &format!("/v1/search?count=1&language={language}&name={}{country}", encode(name)),
    )?;
    let (place, lat, lon) = parse_place(&geo)?;
    let unit = if fahrenheit { "&temperature_unit=fahrenheit" } else { "" };
    let forecast = https_get(
        "api.open-meteo.com",
        &format!(
            "/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code,is_day\
             &daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=1{unit}"
        ),
    )?;
    parse_forecast(&forecast, place)
}

fn parse_place(json: &str) -> Option<(String, f64, f64)> {
    let root = JsonObject::Parse(&HSTRING::from(json)).ok()?;
    let first: JsonObject = root.GetNamedArray(&"results".into()).ok()?.GetObjectAt(0).ok()?;
    Some((
        first.GetNamedString(&"name".into()).ok()?.to_string_lossy(),
        first.GetNamedNumber(&"latitude".into()).ok()?,
        first.GetNamedNumber(&"longitude".into()).ok()?,
    ))
}

fn parse_forecast(json: &str, place: String) -> Option<Weather> {
    let root = JsonObject::Parse(&HSTRING::from(json)).ok()?;
    let now = root.GetNamedObject(&"current".into()).ok()?;
    let daily = root.GetNamedObject(&"daily".into()).ok()?;
    let today = |key: &str| {
        let list: JsonArray = daily.GetNamedArray(&key.into()).ok()?;
        list.GetNumberAt(0).ok()
    };
    let number = |key: &str| now.GetNamedNumber(&key.into()).ok();
    Some(Weather {
        place,
        temp: number("temperature_2m")?,
        high: today("temperature_2m_max")?,
        low: today("temperature_2m_min")?,
        code: number("weather_code")? as u32,
        day: number("is_day")? != 0.0,
    })
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn https_get(host: &str, path: &str) -> Option<String> {
    let valid = |h: *mut core::ffi::c_void| (!h.is_null()).then(|| Handle(h));
    unsafe {
        let session =
            valid(WinHttpOpen(w!("Mote"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 10_000).ok()?;
        let connection = valid(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = valid(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let mut body = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read).ok()?;
            // Replies are about 1 KB; the cap only guards against a runaway response.
            if read == 0 || body.len() > 64 * 1024 {
                break;
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }
        String::from_utf8(body).ok()
    }
}

/// Monochrome symbol and short description for a WMO weather code.
pub fn describe(code: u32, day: bool, lang: Lang) -> (&'static str, &'static str) {
    let (icon, en, es, zh) = match code {
        0 => (if day { "☀" } else { "☾" }, "Clear", "Despejado", "晴"),
        1 | 2 => ("⛅", "Partly cloudy", "Parcialmente nublado", "多云"),
        3 => ("☁", "Overcast", "Nublado", "阴"),
        45 | 48 => ("≡", "Fog", "Niebla", "雾"),
        51..=57 => ("☂", "Drizzle", "Llovizna", "毛毛雨"),
        61..=67 | 80..=82 => ("☂", "Rain", "Lluvia", "雨"),
        71..=77 | 85 | 86 => ("❄", "Snow", "Nieve", "雪"),
        95..=99 => ("⚡", "Thunderstorm", "Tormenta", "雷雨"),
        _ => ("", "", "", ""),
    };
    (
        icon,
        match lang {
            Lang::En => en,
            Lang::Es => es,
            Lang::Zh => zh,
        },
    )
}

/// Fills `{icon} {temp} {desc} {city} {high} {low}`.
pub fn format(template: &str, w: &Weather, lang: Lang) -> String {
    let (icon, desc) = describe(w.code, w.day, lang);
    let deg = |v: f64| format!("{}°", v.round() as i64);
    template
        .replace("{icon}", icon)
        .replace("{temp}", &deg(w.temp))
        .replace("{desc}", desc)
        .replace("{high}", &deg(w.high))
        .replace("{low}", &deg(w.low))
        .replace("{city}", &w.place)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_replies_and_formats() {
        let geo = r#"{"results":[{"name":"Lima","latitude":-12.04,"longitude":-77.03}]}"#;
        assert_eq!(parse_place(geo), Some(("Lima".into(), -12.04, -77.03)));
        assert_eq!(parse_place("{}"), None);
        let reply = r#"{"current":{"temperature_2m":21.4,"weather_code":2,"is_day":1},
                        "daily":{"temperature_2m_max":[24.6],"temperature_2m_min":[-0.2]}}"#;
        let w = parse_forecast(reply, "Lima".into()).unwrap();
        assert_eq!(format("{temp} {desc} {city} {high}/{low}", &w, Lang::Es), "21° Parcialmente nublado Lima 25°/0°");
        assert_eq!(parse_forecast("<html>", "x".into()), None);
        assert_eq!(encode("São Paulo&x=1"), "S%C3%A3o%20Paulo%26x%3D1");
    }
}
