# Mote

English | [Español](README.es.md) | [简体中文](README.zh-CN.md)

[![ci](https://github.com/magthx/mote/actions/workflows/ci.yml/badge.svg)](https://github.com/magthx/mote/actions/workflows/ci.yml)

A tiny desktop widget engine for Windows. Mote puts text and progress bars on your desktop (the date, a countdown, CPU and memory, battery, anything you can describe in a few lines of TOML) and then goes back to sleep.

- One 1.7 MB executable, fonts included. No installer, no runtime, no dependencies to install.
- About 12 MB of private memory and under 1% CPU. Mote has no polling loop: it sleeps until the next measure is due, and until a message or a config change arrives.
- A single readable `mote.toml`. Save the file and the widgets update instantly.
- English, Spanish and Chinese: interface, and day and month names follow your Windows language.
- Written in Rust against the Win32, Direct2D and DirectWrite APIs.

![The default layout, rendered by the Mote engine](docs/screenshot.png)

## Quick start

1. Build it (see [Building](#building)).
2. Run `mote.exe`. A `mote.toml` is created next to it and a small dot appears in the system tray.
3. Right-click the tray icon to pick skins and layouts, open the settings, or quit.

`mote-settings.exe`, placed next to it, is a visual editor: drag widgets on a live preview of your desktop, change colors and fonts, undo.

To start it with Windows, put a shortcut to `mote.exe` in the folder opened by `shell:startup`.

## Configuration

A widget shows text built from named measures. This is the whole file for a clock:

```toml
[measure.clock]
type = "time"
format = "%H:%M"

[widget.clock]
anchor = "top-right"
x = -64
y = 56
font = "Segoe UI Light"
size = 72
color = "#F4E6D3"
align = "right"
text = "{clock}"
```

`{clock}` is replaced by the value of the measure called `clock`. The file that ships with Mote shows more, and [`examples/`](examples) has two complete layouts. Every option has a default, so a config can be tiny.

### Measures

| `type` | Shows | Useful options |
|---|---|---|
| `time` | Date and time | `format`: `%A %a %B %b %d %e %m %Y %y %H %I %M %S %p %j %V %u %F %T %R` |
| `countdown` | Time left until a date | `target`, `start` (for bars), `unit` = `days`, `hours` or `full` |
| `cpu` | CPU usage | `interval`, `decimals` |
| `memory` | RAM | `unit` = `percent`, `used`, `free`, `total` |
| `disk` | Disk space | `drive`, `unit` = `free`, `used`, `total`, `percent` |
| `network` | Download or upload rate | `dir` = `down` or `up` |
| `battery` | Battery level | |
| `uptime` | Time since boot | |
| `file` | Contents of a text file | `path` |
| `calc` | `a + b`, `a - b`, `a * b`, `a / b` over measures or numbers | `expr`, `decimals` |
| `weather` | Current weather | `city`, `unit` = `celsius` or `fahrenheit` |
| `media` | What is playing | `format` with `{title}` `{artist}` |

All measures accept `format` (a template containing `{v}`, except `time`), `interval` in seconds, and `decimals`.

### Widgets

Weather: a `weather` measure with `city` (`"Lima"` or `"Santiago, CL"`), `unit` (`celsius`/`fahrenheit`) and a `format` using `{icon} {temp} {desc} {city} {high} {low}`. [Weather data by Open-Meteo.com](https://open-meteo.com/) (CC BY 4.0); its free API is for non-commercial use.

Skins work like Rainmeter: click the tray icon and tick the ones you want; drag them on the desktop to place them; right-click one to unload it. **Lock positions** makes them click-through again. Layouts (tray > Layouts) replace the whole config and keep your city and language. Add your own skins as `skins\*.toml` and layouts as `layouts\*.toml` next to the exe. The `reproduciendo` skin shows what Windows reports as playing (`type = "media"`), and `accesos` is a launcher bar: any widget with `action` (and `args`) runs it when clicked. A skin file from someone else can therefore start programs on click: read it first. `background` (with `radius`) draws a panel behind a widget.

`type` is `text` (default), `bar` (filled according to the `source` measure's ratio) or `calendar` (current month, `accent` colors its name and today). Position with `anchor` (`top-left`, `top`, `top-right`, `left`, `center`, `right`, `bottom-left`, `bottom`, `bottom-right`), `x`, `y`, and `monitor`. Style with `font`, `size`, `weight`, `color` (`#RRGGBB` or `#RRGGBBAA`), `opacity`, `align`, `spacing`, `uppercase`, `shadow`. With `adaptive = true` (default, under `[general]`) widgets switch to dark ink over bright parts of the wallpaper. Poppins (SIL OFL, `assets/Poppins-OFL.txt`) is bundled (weights 300, 400 and 600). Sizes are in pixels at 100% scaling and follow each monitor's DPI.

### General

```toml
[general]
language = "auto"   # auto | en | es | zh
layer = "bottom"    # bottom | top
```

`bottom` (the default) keeps widgets directly above the desktop and below every other window, so they never get in the way and are visible whenever the desktop is, including after Show Desktop. `top` keeps them above other windows.

## Performance

Measured on Windows 11 with the default configuration (19 widgets; CPU, memory and network updating every few seconds):

| | |
|---|---|
| `mote.exe` | 1.7 MB (about half is bundled fonts) |
| `mote-settings.exe` | 5.4 MB, only runs while open |
| Private memory | about 12 MB |
| CPU | under 1% of one core |
| Network | none, unless a weather city is set |

Software rendering is used on purpose: Mote holds no GPU resources and draws only when a widget's text actually changes.

## Building

Requires a recent stable Rust toolchain and the MSVC build tools.

```
cargo test --all-features
cargo build --release --all-features
```

The binaries are `target/release/mote.exe` and `mote-settings.exe`.

## How it works

| File | Responsibility |
|---|---|
| [`main.rs`](src/main.rs) | Win32 windows, tray, dragging, timers and system events |
| [`measure.rs`](src/measure.rs) | Data sources and the scheduler that wakes only when one is due |
| [`render.rs`](src/render.rs) | Direct2D and DirectWrite drawing into layered windows |
| [`contrast.rs`](src/contrast.rs) | Wallpaper luminance, to keep text readable |
| [`skins.rs`](src/skins.rs) | Loading, moving and merging skins without losing comments |
| [`settings.rs`](src/settings.rs) | The visual editor (egui) |
| [`config.rs`](src/config.rs) | TOML model and atomic, non-destructive file access |

The engine is event-driven: one timer set for the next due measure, a directory change notification for the config, and window messages. Slow sources (weather, media) run on their own threads.

## Limitations

- Windows 10 and 11 only.
- Widgets live on the desktop, so a full-screen app or game covers them, as it covers the desktop itself. Use `layer = "top"` if you want them over such windows.
- No plugins, images or animations. This is deliberate.

## License

MIT
