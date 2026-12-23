//! Measures: small data sources (time, cpu, memory, ...) that update on their own schedule.
//! The engine only does work when something is due, and tells the caller when to wake up next.

use crate::config::{Kind, MeasureCfg};
use crate::i18n::Lang;
use crate::media;
use crate::weather;
use std::collections::BTreeMap;
use std::io::Read;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Value {
    pub text: String,
    /// Raw number, used by `calc` (cpu: 0..100, memory: 0..100, countdown: days, ...).
    pub num: f64,
    /// 0..=1, used by bars.
    pub ratio: f64,
}

// ---------------------------------------------------------------- calendar maths

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dt {
    pub y: i32,
    pub mo: u32,
    pub d: u32,
    pub h: u32,
    pub mi: u32,
    pub s: u32,
}

/// Days since 1970-01-01 (proleptic Gregorian).
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = (y - (m <= 2) as i32) as i64;
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

impl Dt {
    fn days(&self) -> i64 {
        days_from_civil(self.y, self.mo, self.d)
    }
    pub fn secs(&self) -> i64 {
        self.days() * 86400 + (self.h * 3600 + self.mi * 60 + self.s) as i64
    }
    /// 1 = Monday .. 7 = Sunday.
    pub fn iso_weekday(&self) -> u32 {
        (self.days() + 3).rem_euclid(7) as u32 + 1
    }
    pub fn yday(&self) -> u32 {
        (self.days() - days_from_civil(self.y, 1, 1)) as u32 + 1
    }
    pub fn iso_week(&self) -> u32 {
        let w = (self.yday() as i32 - self.iso_weekday() as i32 + 10) / 7;
        if w < 1 {
            weeks_in_year(self.y - 1)
        } else if w as u32 > weeks_in_year(self.y) {
            1
        } else {
            w as u32
        }
    }
}

fn weeks_in_year(y: i32) -> u32 {
    let p = |y: i32| (y + y / 4 - y / 100 + y / 400).rem_euclid(7);
    if p(y) == 4 || p(y - 1) == 3 {
        53
    } else {
        52
    }
}

/// (blank cells before day 1, days in the month), for a Monday-first grid.
pub fn month_grid(t: &Dt) -> (u32, u32) {
    let first = Dt { d: 1, ..*t };
    let next = if t.mo == 12 { days_from_civil(t.y + 1, 1, 1) } else { days_from_civil(t.y, t.mo + 1, 1) };
    (first.iso_weekday() - 1, (next - first.days()) as u32)
}

pub struct Month {
    pub title: String,
    /// Monday first.
    pub weekdays: [String; 7],
    pub offset: u32,
    pub len: u32,
    pub today: u32,
}

/// Parses `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM` or `YYYY-MM-DD HH:MM`.
pub fn parse_dt(s: &str) -> Option<Dt> {
    let s = s.trim();
    let (date, time) = match s.split_once(['T', ' ']) {
        Some((d, t)) => (d, Some(t)),
        None => (s, None),
    };
    let mut p = date.split('-');
    let (y, mo, d) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    let (h, mi) = match time {
        Some(t) => {
            let (h, m) = t.split_once(':')?;
            (h.parse().ok()?, m.parse().ok()?)
        }
        None => (0, 0),
    };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 {
        return None;
    }
    Some(Dt { y, mo, d, h, mi, s: 0 })
}

#[derive(Clone, Copy)]
pub enum Name {
    DayLong,
    DayShort,
    MonthLong,
    MonthShort,
    AmPm,
}

/// strftime subset. Names come from `names` so they follow the Windows locale.
/// %A %a %B %b %d %e %m %Y %y %H %I %M %S %p %j %V %u %F %T %R %%
pub fn format_time(fmt: &str, t: &Dt, names: &dyn Fn(Name, &Dt) -> String) -> String {
    let mut out = String::with_capacity(fmt.len() + 8);
    let mut it = fmt.chars();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let h12 = (t.h + 11) % 12 + 1;
        match it.next() {
            Some('A') => out += &names(Name::DayLong, t),
            Some('a') => out += &names(Name::DayShort, t),
            Some('B') => out += &names(Name::MonthLong, t),
            Some('b') => out += &names(Name::MonthShort, t),
            Some('p') => out += &names(Name::AmPm, t),
            Some('d') => out += &format!("{:02}", t.d),
            Some('e') => out += &t.d.to_string(),
            Some('m') => out += &format!("{:02}", t.mo),
            Some('Y') => out += &t.y.to_string(),
            Some('y') => out += &format!("{:02}", t.y.rem_euclid(100)),
            Some('H') => out += &format!("{:02}", t.h),
            Some('I') => out += &format!("{:02}", h12),
            Some('M') => out += &format!("{:02}", t.mi),
            Some('S') => out += &format!("{:02}", t.s),
            Some('j') => out += &format!("{:03}", t.yday()),
            Some('V') => out += &format!("{:02}", t.iso_week()),
            Some('u') => out += &t.iso_weekday().to_string(),
            Some('F') => out += &format!("{}-{:02}-{:02}", t.y, t.mo, t.d),
            Some('T') => out += &format!("{:02}:{:02}:{:02}", t.h, t.mi, t.s),
            Some('R') => out += &format!("{:02}:{:02}", t.h, t.mi),
            Some('%') => out.push('%'),
            Some(o) => {
                out.push('%');
                out.push(o);
            }
            None => out.push('%'),
        }
    }
    out
}

/// How often a time format needs refreshing, in seconds.
fn time_interval(fmt: &str) -> u64 {
    let has =
        |cs: &str| fmt.match_indices('%').any(|(i, _)| fmt[i + 1..].chars().next().is_some_and(|c| cs.contains(c)));
    if has("ST") {
        1
    } else if has("HIMpR") {
        60
    } else {
        3600 // date only; the next hour boundary also covers midnight
    }
}

// ---------------------------------------------------------------- formatting helpers

pub fn fmt_bytes(b: f64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (b.max(0.0), 0);
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 || v >= 100.0 {
        format!("{:.0} {}", v, U[i])
    } else {
        format!("{:.1} {}", v, U[i])
    }
}

fn apply(fmt: Option<&str>, default: &str, v: &str) -> String {
    fmt.unwrap_or(default).replace("{v}", v)
}

fn remaining_text(secs: i64) -> String {
    let (d, h, m) = (secs / 86400, secs % 86400 / 3600, secs % 3600 / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

fn countdown(cfg: &MeasureCfg, now: &Dt) -> Value {
    let Some(target) = cfg.target.as_deref().and_then(parse_dt) else {
        return Value { text: "?".into(), ..Default::default() };
    };
    let left = (target.secs() - now.secs()).max(0);
    let v = match cfg.unit.as_deref() {
        Some("hours") => (left / 3600).to_string(),
        Some("days") => (left / 86400).to_string(),
        _ => remaining_text(left),
    };
    let ratio = match cfg.start.as_deref().and_then(parse_dt) {
        Some(s) if target.secs() > s.secs() => {
            ((now.secs() - s.secs()) as f64 / (target.secs() - s.secs()) as f64).clamp(0.0, 1.0)
        }
        _ => 0.0,
    };
    Value { text: apply(cfg.format.as_deref(), "{v}", &v), num: left as f64 / 86400.0, ratio }
}

/// `a op b` where operands are numbers or measure names. Division by zero yields 0.
pub fn calc(expr: &str, lookup: &dyn Fn(&str) -> Option<f64>) -> Option<f64> {
    let pos = expr.char_indices().skip(1).find(|(_, c)| "+-*/".contains(*c))?.0;
    let operand = |s: &str| {
        let s = s.trim();
        s.parse::<f64>().ok().or_else(|| lookup(s))
    };
    let (a, b) = (operand(&expr[..pos])?, operand(&expr[pos + 1..])?);
    Some(match expr.as_bytes()[pos] {
        b'+' => a + b,
        b'-' => a - b,
        b'*' => a * b,
        _ => {
            if b == 0.0 {
                0.0
            } else {
                a / b
            }
        }
    })
}

// ---------------------------------------------------------------- engine

enum State {
    None,
    Waiting,
    Cpu { idle: u64, total: u64 },
    Net { bytes: u64, at: u64 },
}

struct Measure {
    cfg: MeasureCfg,
    interval_ms: u64,
    due: u64,
    value: Value,
    state: State,
}

pub struct Engine {
    measures: Vec<(String, Measure)>,
    locale: Option<String>,
}

pub fn now_ms() -> u64 {
    sys::tick()
}

impl Engine {
    pub fn new(cfgs: &BTreeMap<String, MeasureCfg>, locale: Option<&str>) -> Engine {
        let measures = cfgs
            .iter()
            .map(|(name, c)| {
                let secs =
                    c.interval.filter(|&i| i > 0.0).map(|i| (i * 1000.0) as u64).unwrap_or_else(|| match c.kind {
                        Kind::Time => 1000 * time_interval(c.format.as_deref().unwrap_or("%H:%M")),
                        Kind::Cpu | Kind::Network => 2000,
                        Kind::Media => 3000,
                        Kind::Memory | Kind::File => 5000,
                        Kind::Battery => 30_000,
                        Kind::Disk | Kind::Uptime | Kind::Countdown | Kind::Weather => 60_000,
                        Kind::Calc => u64::MAX,
                    });
                let m = Measure {
                    cfg: c.clone(),
                    interval_ms: secs.max(250),
                    due: 0,
                    value: Value::default(),
                    state: State::None,
                };
                (name.clone(), m)
            })
            .collect();
        let mut e = Engine { measures, locale: locale.map(str::to_owned) };
        e.update(now_ms());
        e
    }

    pub fn month(&self) -> Month {
        let now = sys::local_now();
        let locale = self.locale.as_deref();
        let (offset, len) = month_grid(&now);
        Month {
            title: sys::name(Name::MonthLong, &now, locale),
            // 2024-01-01 was a Monday.
            weekdays: std::array::from_fn(|i| {
                let day = Dt { y: 2024, mo: 1, d: 1 + i as u32, h: 0, mi: 0, s: 0 };
                sys::name(Name::DayShort, &day, locale).trim_end_matches('.').to_string()
            }),
            offset,
            len,
            today: now.d,
        }
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.measures.iter().find(|(n, _)| n == name).map(|(_, m)| &m.value)
    }

    /// Replaces `{name}` with the measure's text. Unknown names are left as they are.
    pub fn render(&self, template: &str) -> String {
        let mut out = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(i) = rest.find('{') {
            out.push_str(&rest[..i]);
            let tail = &rest[i + 1..];
            match tail.find('}').and_then(|j| self.get(&tail[..j]).map(|v| (j, v))) {
                Some((j, v)) => {
                    out.push_str(&v.text);
                    rest = &tail[j + 1..];
                }
                None => {
                    out.push('{');
                    rest = tail;
                }
            }
        }
        out.push_str(rest);
        out
    }

    /// Milliseconds (tick domain) at which the next measure is due.
    pub fn next_due(&self) -> Option<u64> {
        self.measures.iter().filter(|(_, m)| m.interval_ms != u64::MAX).map(|(_, m)| m.due).min()
    }

    /// Updates everything that is due. Returns true if any value changed.
    pub fn update(&mut self, now: u64) -> bool {
        let mut changed = false;
        let wall = sys::wall_ms();
        let local = sys::local_now();
        for (_, m) in &mut self.measures {
            if m.interval_ms == u64::MAX || m.due > now {
                continue;
            }
            let v = compute(m, &local, self.locale.as_deref(), now);
            changed |= v != m.value;
            m.value = v;
            // Time measures line up with the wall clock so the minute changes exactly on the minute.
            m.due = if matches!(m.state, State::Waiting) {
                now + 500 // a request is running: look again soon
            } else if m.cfg.kind == Kind::Time {
                now + (m.interval_ms - wall % m.interval_ms) + 20
            } else {
                now.saturating_add(m.interval_ms)
            };
        }
        // calc depends on the others, so it runs last, whenever anything changed.
        let calcs = self.measures.iter().any(|(_, m)| m.cfg.kind == Kind::Calc);
        let nums: Vec<(String, f64)> =
            self.measures.iter().filter(|_| calcs).map(|(n, m)| (n.clone(), m.value.num)).collect();
        for (_, m) in &mut self.measures {
            if m.cfg.kind != Kind::Calc {
                continue;
            }
            let lookup = |n: &str| nums.iter().find(|(k, _)| k == n).map(|(_, v)| *v);
            let num = m.cfg.expr.as_deref().and_then(|e| calc(e, &lookup)).unwrap_or(0.0);
            let d = decimals(&m.cfg);
            let v = Value {
                text: apply(m.cfg.format.as_deref(), "{v}", &format!("{num:.d$}")),
                num,
                ratio: num.clamp(0.0, 1.0),
            };
            changed |= v != m.value;
            m.value = v;
        }
        changed
    }
}

/// Capped: formatting panics on an absurd precision.
fn decimals(c: &MeasureCfg) -> usize {
    c.decimals.unwrap_or(0).min(10)
}

/// First 2000 characters of a text file, without reading the rest of a big one.
fn head(path: &str) -> String {
    let mut bytes = Vec::new();
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(8000).read_to_end(&mut bytes);
    }
    let text = String::from_utf8_lossy(&bytes);
    text.trim_start_matches('\u{feff}').trim().chars().take(2000).collect()
}

fn compute(m: &mut Measure, local: &Dt, locale: Option<&str>, now: u64) -> Value {
    let c = &m.cfg;
    let d = decimals(c);
    match c.kind {
        Kind::Time => {
            let names = |n: Name, t: &Dt| sys::name(n, t, locale);
            Value { text: format_time(c.format.as_deref().unwrap_or("%H:%M"), local, &names), ..Default::default() }
        }
        Kind::Countdown => countdown(c, local),
        Kind::Weather => {
            let lang = Lang::resolve(locale.unwrap_or("auto"));
            let Some(city) = c.city.as_deref().filter(|s| !s.trim().is_empty()) else {
                return Value { text: lang.strings().set_city.into(), ..Default::default() };
            };
            let (data, busy) = weather::get(city, c.unit.as_deref() == Some("fahrenheit"), lang);
            m.state = if busy && data.is_none() { State::Waiting } else { State::None };
            match data {
                Some(w) => {
                    let text = weather::format(c.format.as_deref().unwrap_or("{icon}  {temp}  {desc}"), &w, lang);
                    Value { text, num: w.temp, ratio: 0.0 }
                }
                None => Value {
                    text: if busy {
                        "…"
                    } else if c.format.as_deref() == Some("{icon}") {
                        "☁"
                    } else {
                        lang.strings().no_weather
                    }
                    .into(),
                    ..Default::default()
                },
            }
        }
        Kind::Media => {
            let (track, pending) = media::get();
            m.state = if pending { State::Waiting } else { State::None };
            let text = match track.filter(|t| !t.title.is_empty()) {
                Some(t) => c
                    .format
                    .as_deref()
                    .unwrap_or("{title}\n{artist}")
                    .replace("{title}", &t.title)
                    .replace("{artist}", &t.artist),
                None if pending => "…".into(),
                None => Lang::resolve(locale.unwrap_or("auto")).strings().nothing_playing.into(),
            };
            Value { text, ..Default::default() }
        }
        Kind::Cpu => {
            let (idle, total) = sys::cpu_times();
            let pct = match m.state {
                State::Cpu { idle: i0, total: t0 } if total > t0 => {
                    100.0 * (1.0 - (idle - i0) as f64 / (total - t0) as f64)
                }
                _ => 0.0,
            };
            m.state = State::Cpu { idle, total };
            Value { text: apply(c.format.as_deref(), "{v}%", &format!("{pct:.d$}")), num: pct, ratio: pct / 100.0 }
        }
        Kind::Memory => {
            let (load, total, avail) = sys::memory();
            let (used, free) = (total - avail, avail);
            let (v, num) = match c.unit.as_deref() {
                Some("used") => (fmt_bytes(used), used),
                Some("free") => (fmt_bytes(free), free),
                Some("total") => (fmt_bytes(total), total),
                _ => (format!("{load:.d$}"), load),
            };
            let default = if matches!(c.unit.as_deref(), None | Some("percent")) { "{v}%" } else { "{v}" };
            Value { text: apply(c.format.as_deref(), default, &v), num, ratio: load / 100.0 }
        }
        Kind::Disk => {
            let (free, total) = sys::disk(c.drive.as_deref().unwrap_or("C:\\"));
            let used = total - free;
            let pct = if total > 0.0 { 100.0 * used / total } else { 0.0 };
            let (v, num) = match c.unit.as_deref() {
                Some("used") => (fmt_bytes(used), used),
                Some("total") => (fmt_bytes(total), total),
                Some("percent") => (format!("{pct:.d$}"), pct),
                _ => (fmt_bytes(free), free),
            };
            let default = if c.unit.as_deref() == Some("percent") { "{v}%" } else { "{v}" };
            Value { text: apply(c.format.as_deref(), default, &v), num, ratio: pct / 100.0 }
        }
        Kind::Network => {
            let bytes = sys::net_bytes(c.dir.as_deref() != Some("up"));
            let rate = match m.state {
                State::Net { bytes: b0, at } if now > at && bytes >= b0 => {
                    (bytes - b0) as f64 * 1000.0 / (now - at) as f64
                }
                _ => 0.0,
            };
            m.state = State::Net { bytes, at: now };
            Value { text: apply(c.format.as_deref(), "{v}", &format!("{}/s", fmt_bytes(rate))), num: rate, ratio: 0.0 }
        }
        Kind::Battery => match sys::battery() {
            Some(p) => Value {
                text: apply(c.format.as_deref(), "{v}%", &p.to_string()),
                num: p as f64,
                ratio: p as f64 / 100.0,
            },
            None => Value { text: "--".into(), ..Default::default() },
        },
        Kind::Uptime => {
            let s = (sys::tick() / 1000) as i64;
            Value { text: apply(c.format.as_deref(), "{v}", &remaining_text(s)), num: s as f64, ratio: 0.0 }
        }
        Kind::File => {
            let t = c.path.as_deref().map(head).unwrap_or_default();
            Value { text: apply(c.format.as_deref(), "{v}", &t), num: t.trim().parse().unwrap_or(0.0), ratio: 0.0 }
        }
        Kind::Calc => m.value.clone(),
    }
}

// ---------------------------------------------------------------- Windows calls

mod sys {
    use super::{Dt, Name};
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx};
    use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::SystemInformation::{
        GetLocalTime, GetSystemTimeAsFileTime, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    };
    use windows::Win32::System::Threading::GetSystemTimes;

    pub fn tick() -> u64 {
        unsafe { GetTickCount64() }
    }

    /// Milliseconds since the Unix epoch.
    pub fn wall_ms() -> u64 {
        let ft = unsafe { GetSystemTimeAsFileTime() };
        let t = (ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64;
        (t / 10_000).saturating_sub(11_644_473_600_000)
    }

    pub fn local_now() -> Dt {
        let s = unsafe { GetLocalTime() };
        Dt {
            y: s.wYear as i32,
            mo: s.wMonth as u32,
            d: s.wDay as u32,
            h: s.wHour as u32,
            mi: s.wMinute as u32,
            s: s.wSecond as u32,
        }
    }

    pub fn name(n: Name, t: &Dt, locale: Option<&str>) -> String {
        let st = SYSTEMTIME {
            wYear: t.y as u16,
            wMonth: t.mo as u16,
            wDay: t.d as u16,
            wHour: t.h as u16,
            wMinute: t.mi as u16,
            wSecond: t.s as u16,
            ..Default::default()
        };
        let loc = locale.map(HSTRING::from);
        let loc = loc.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
        let mut buf = [0u16; 64];
        let len = unsafe {
            match n {
                Name::AmPm => GetTimeFormatEx(loc, Default::default(), Some(&st), w!("tt"), Some(&mut buf)),
                _ => {
                    let pic = match n {
                        Name::DayLong => w!("dddd"),
                        Name::DayShort => w!("ddd"),
                        Name::MonthLong => w!("MMMM"),
                        _ => w!("MMM"),
                    };
                    GetDateFormatEx(loc, Default::default(), Some(&st), pic, Some(&mut buf), PCWSTR::null())
                }
            }
        };
        if len > 1 {
            String::from_utf16_lossy(&buf[..len as usize - 1])
        } else {
            String::new()
        }
    }

    fn ft(f: FILETIME) -> u64 {
        (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
    }

    /// (idle, total) CPU time. Kernel time already includes idle time.
    pub fn cpu_times() -> (u64, u64) {
        let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe {
            let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
        }
        (ft(i), ft(k) + ft(u))
    }

    /// (load percent, total bytes, available bytes)
    pub fn memory() -> (f64, f64, f64) {
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut m);
        }
        (m.dwMemoryLoad as f64, m.ullTotalPhys as f64, m.ullAvailPhys as f64)
    }

    /// (free bytes, total bytes)
    pub fn disk(drive: &str) -> (f64, f64) {
        let (mut free, mut total) = (0u64, 0u64);
        let h = HSTRING::from(drive);
        unsafe {
            let _ = GetDiskFreeSpaceExW(PCWSTR(h.as_ptr()), Some(&mut free), Some(&mut total), None);
        }
        (free as f64, total as f64)
    }

    /// Total bytes received (or sent) by the active network adapters.
    pub fn net_bytes(down: bool) -> u64 {
        let mut sum = 0u64;
        unsafe {
            let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut table).is_ok() && !table.is_null() {
                let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
                for r in rows {
                    // The table also lists filter and virtual layers that repeat an adapter's
                    // traffic: count hardware only (bit 0 of the flags). OperStatus 1 = up.
                    if r.OperStatus.0 == 1 && r.InterfaceAndOperStatusFlags._bitfield & 1 != 0 {
                        sum += if down { r.InOctets } else { r.OutOctets };
                    }
                }
                FreeMibTable(table as _);
            }
        }
        sum
    }

    pub fn battery() -> Option<u8> {
        let mut s = SYSTEM_POWER_STATUS::default();
        unsafe { GetSystemPowerStatus(&mut s).ok()? };
        (s.BatteryLifePercent <= 100 && s.BatteryFlag & 128 == 0).then_some(s.BatteryLifePercent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_grids() {
        let g = |s| month_grid(&parse_dt(s).unwrap());
        assert_eq!(g("2026-12-23"), (1, 31)); // starts on Tuesday
        assert_eq!(g("2028-02-10"), (1, 29)); // leap year
        assert_eq!(g("2026-06-01"), (0, 30)); // starts on Monday
    }

    fn en(n: Name, t: &Dt) -> String {
        const D: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
        match n {
            Name::DayLong => D[t.iso_weekday() as usize - 1].into(),
            Name::DayShort => D[t.iso_weekday() as usize - 1][..3].into(),
            Name::MonthLong => ["January", "February", "March"][t.mo as usize - 1].into(),
            Name::MonthShort => ["Jan", "Feb", "Mar"][t.mo as usize - 1].into(),
            Name::AmPm => if t.h < 12 { "AM" } else { "PM" }.into(),
        }
    }

    fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> Dt {
        Dt { y, mo, d, h, mi, s: 7 }
    }

    #[test]
    fn weekdays_and_weeks() {
        assert_eq!(dt(2026, 12, 22, 0, 0).iso_weekday(), 2); // Tuesday
        assert_eq!(dt(1970, 1, 1, 0, 0).iso_weekday(), 4); // Thursday
        assert_eq!(dt(2026, 12, 22, 0, 0).iso_week(), 52);
        assert_eq!(dt(2021, 1, 3, 0, 0).iso_week(), 53); // belongs to the previous ISO year
        assert_eq!(dt(2024, 12, 30, 0, 0).iso_week(), 1); // belongs to the next ISO year
        assert_eq!(dt(2024, 3, 1, 0, 0).yday(), 61); // leap year
    }

    #[test]
    fn time_formats() {
        let t = dt(2026, 3, 5, 15, 4);
        assert_eq!(format_time("%A %e %B %Y", &t, &en), "Thursday 5 March 2026");
        assert_eq!(format_time("%I:%M %p|%H:%M:%S|%F|100%%|%Q", &t, &en), "03:04 PM|15:04:07|2026-03-05|100%|%Q");
        assert_eq!(format_time("%I", &dt(2026, 1, 1, 0, 0), &en), "12");
    }

    #[test]
    fn intervals() {
        assert_eq!(time_interval("%H:%M:%S"), 1);
        assert_eq!(time_interval("%H:%M"), 60);
        assert_eq!(time_interval("%A %d"), 3600);
        assert_eq!(time_interval("100%%"), 3600);
    }

    #[test]
    fn countdown_text_and_ratio() {
        let cfg = MeasureCfg {
            kind: Kind::Countdown,
            target: Some("2026-12-25T00:00".into()),
            start: Some("2026-12-15".into()),
            ..Default::default()
        };
        let v = countdown(&cfg, &Dt { s: 0, ..dt(2026, 12, 20, 12, 0) });
        assert_eq!(v.text, "4d 12h");
        assert!((v.ratio - 0.55).abs() < 1e-9);
        let past = countdown(&cfg, &dt(2027, 1, 1, 0, 0));
        assert_eq!(past.text, "0m");
        let bad = countdown(&MeasureCfg::default(), &dt(2026, 1, 1, 0, 0));
        assert_eq!(bad.text, "?");
    }

    #[test]
    fn calc_expressions() {
        let look = |n: &str| (n == "x").then_some(50.0);
        assert_eq!(calc("x / 100", &look), Some(0.5));
        assert_eq!(calc("-3 + 5", &look), Some(2.0));
        assert_eq!(calc("x / 0", &look), Some(0.0));
        assert_eq!(calc("nope + 1", &look), None);
    }

    #[test]
    fn bytes() {
        assert_eq!(fmt_bytes(512.0), "512 B");
        assert_eq!(fmt_bytes(1536.0), "1.5 KB");
        assert_eq!(fmt_bytes(150.0 * 1024.0 * 1024.0), "150 MB");
    }

    #[test]
    fn hostile_values() {
        let c =
            MeasureCfg { kind: Kind::Uptime, interval: Some(1e300), decimals: Some(usize::MAX), ..Default::default() };
        let mut e = Engine::new(&BTreeMap::from([("a".to_string(), c)]), None);
        e.update(now_ms()); // neither the huge interval nor the precision may panic
        assert_eq!(decimals(&MeasureCfg { decimals: Some(99), ..Default::default() }), 10);
        assert_eq!(head("Z:/does/not/exist"), "");
    }

    #[test]
    fn template_rendering() {
        let mut cfgs = BTreeMap::new();
        cfgs.insert("up".to_string(), MeasureCfg { kind: Kind::Uptime, ..Default::default() });
        let e = Engine::new(&cfgs, None);
        assert!(e.render("{up} {nope} {").contains("{nope} {"));
        assert!(!e.render("{up}").contains('{'));
    }
}
