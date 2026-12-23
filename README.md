# Mote

English | [Español](README.es.md) | [简体中文](README.zh-CN.md)

[![ci](https://github.com/magthx/mote/actions/workflows/ci.yml/badge.svg)](https://github.com/magthx/mote/actions/workflows/ci.yml)

Lightweight desktop widgets for Windows: clock, date, weather, system monitor, calendar and more. Written in Rust.

![The default Mote layout](docs/screenshot.png)

## Features

- **Light:** a single small program that stays out of the way.
- **Visual editor:** drag widgets around, change colors and fonts, undo.
- **Skins:** turn pieces on and off from the tray icon, or make your own.
- **Readable on any wallpaper:** text darkens over bright areas.
- **English, Spanish and Chinese** (the editor is in English and Spanish).

## Getting started

```
cargo build --release --all-features
```

You need Windows 10 or 11, [Rust](https://rustup.rs/) and the MSVC build tools. Then run `mote.exe` from `target/release`. Right-click its icon in the system tray to choose skins or open the settings.

To start it with Windows, put a shortcut to `mote.exe` in the `shell:startup` folder.

## Customizing

Use the settings window, or edit `mote.toml`: changes apply as soon as you save. See the [configuration guide](docs/configuration.md) for every option.

Skins made by others can run programs when clicked, so check them before using them.

## License

[MIT](LICENSE). Weather data by [Open-Meteo](https://open-meteo.com/) (CC BY 4.0, free for non-commercial use). Bundled fonts: Poppins and Great Vibes (SIL OFL).
