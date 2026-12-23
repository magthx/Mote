# Mote configuration

[Back to the README](../README.md)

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

`{clock}` is replaced by the value of the measure called `clock`. The file that ships with Mote shows more, and [`examples/`](../examples) has two complete layouts. Every option has a default, so a config can be tiny.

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

`type` is `text` (default), `bar` (filled according to the `source` measure's ratio) or `calendar` (current month, `accent` colors its name and today). Position with `anchor` (`top-left`, `top`, `top-right`, `left`, `center`, `right`, `bottom-left`, `bottom`, `bottom-right`), `x`, `y`, and `monitor`. Style with `font`, `size`, `weight`, `color` (`#RRGGBB` or `#RRGGBBAA`), `opacity`, `align`, `spacing`, `uppercase`, `shadow`. With `adaptive = true` (default, under `[general]`) widgets switch to dark ink over bright parts of the wallpaper. Poppins (SIL OFL, [licence](../assets/Poppins-OFL.txt)) is bundled (weights 300, 400 and 600). Sizes are in pixels at 100% scaling and follow each monitor's DPI.

### General

```toml
[general]
language = "auto"   # auto | en | es | zh
layer = "bottom"    # bottom | top
```

`bottom` (the default) keeps widgets directly above the desktop and below every other window, so they never get in the way and are visible whenever the desktop is, including after Show Desktop. `top` keeps them above other windows.
