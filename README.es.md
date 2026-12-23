# Mote

[English](README.md) | Español | [简体中文](README.zh-CN.md)

[![ci](https://github.com/magthx/mote/actions/workflows/ci.yml/badge.svg)](https://github.com/magthx/mote/actions/workflows/ci.yml)

Un motor de widgets de escritorio diminuto para Windows. Mote muestra texto y barras de progreso en tu escritorio (la fecha, una cuenta atrás, CPU y memoria, batería, lo que puedas describir en unas líneas de TOML) y después se queda dormido.

- Un único ejecutable de 1,7 MB, fuentes incluidas. Sin instalador, sin runtime y sin dependencias que instalar.
- Unos 12 MB de memoria privada y menos de 1% de CPU. Mote no tiene ningún bucle de sondeo: duerme hasta que toca la siguiente medida, o hasta que llega un mensaje o un cambio de configuración.
- Un único `mote.toml` legible. Guardas el archivo y los widgets se actualizan al instante.
- Inglés, español y chino: la interfaz, y los nombres de días y meses, siguen el idioma de Windows.
- Escrito en Rust sobre las APIs Win32, Direct2D y DirectWrite.

![El diseño por defecto, dibujado por el motor de Mote](docs/screenshot.png)

## Inicio rápido

1. Compílalo (ver [Compilación](#compilación)).
2. Ejecuta `mote.exe`. Se crea un `mote.toml` junto al programa y aparece un punto en la bandeja del sistema.
3. Haz clic derecho en el ícono para elegir skins y distribuciones, abrir los ajustes o salir.

`mote-settings.exe`, junto a él, es un editor visual: arrastra widgets sobre una vista previa de tu escritorio, cambia colores y fuentes, y deshaz.

Para iniciarlo con Windows, pon un acceso directo a `mote.exe` en la carpeta que abre `shell:startup`.

## Configuración

Un widget muestra texto construido con medidas con nombre. Este es el archivo completo de un reloj:

```toml
[measure.reloj]
type = "time"
format = "%H:%M"

[widget.reloj]
anchor = "top-right"
x = -64
y = 56
font = "Segoe UI Light"
size = 72
color = "#F4E6D3"
align = "right"
text = "{reloj}"
```

`{reloj}` se sustituye por el valor de la medida llamada `reloj`. El archivo que trae Mote muestra más, y en [`examples/`](examples) hay dos diseños completos. Todas las opciones tienen un valor por defecto, así que una configuración puede ser muy corta.

### Medidas

| `type` | Muestra | Opciones útiles |
|---|---|---|
| `time` | Fecha y hora | `format`: `%A %a %B %b %d %e %m %Y %y %H %I %M %S %p %j %V %u %F %T %R` |
| `countdown` | Tiempo que falta hasta una fecha | `target`, `start` (para barras), `unit` = `days`, `hours` o `full` |
| `cpu` | Uso de CPU | `interval`, `decimals` |
| `memory` | RAM | `unit` = `percent`, `used`, `free`, `total` |
| `disk` | Espacio en disco | `drive`, `unit` = `free`, `used`, `total`, `percent` |
| `network` | Velocidad de bajada o subida | `dir` = `down` o `up` |
| `battery` | Nivel de batería | |
| `uptime` | Tiempo desde el arranque | |
| `file` | Contenido de un archivo de texto | `path` |
| `calc` | `a + b`, `a - b`, `a * b`, `a / b` sobre medidas o números | `expr`, `decimals` |
| `weather` | Clima actual ([Open-Meteo](https://open-meteo.com/), CC BY 4.0, uso no comercial) | `city`, `unit` = `celsius` o `fahrenheit` |
| `media` | Lo que se está reproduciendo | `format` con `{title}` `{artist}` |

Todas las medidas aceptan `format` (una plantilla con `{v}`, salvo `time`), `interval` en segundos y `decimals`.

### Widgets

Los skins funcionan como en Rainmeter: márcalos en el menú de la bandeja, arrástralos para colocarlos y haz clic derecho para quitarlos. Puedes añadir los tuyos en `skins\*.toml`. Un widget con `action` ejecuta un programa al hacer clic, así que revisa los skins de terceros antes de usarlos.

`type` es `text` (por defecto), `calendar` (mes actual) o `bar` (se llena según el ratio de la medida `source`). La posición se define con `anchor` (`top-left`, `top`, `top-right`, `left`, `center`, `right`, `bottom-left`, `bottom`, `bottom-right`), `x`, `y` y `monitor`. El estilo, con `font`, `size`, `weight`, `color` (`#RRGGBB` o `#RRGGBBAA`), `opacity`, `align`, `spacing`, `uppercase` y `shadow`. Los tamaños están en píxeles al 100% de escala y siguen el DPI de cada monitor.

### General

```toml
[general]
language = "auto"   # auto | en | es | zh
layer = "bottom"    # bottom | top
```

`bottom` (por defecto) mantiene los widgets justo encima del escritorio y debajo de cualquier otra ventana, así que nunca estorban y se ven siempre que se ve el escritorio, también tras "Mostrar escritorio". `top` los mantiene por encima de otras ventanas.

## Rendimiento

Medido en Windows 11 con la configuración por defecto (19 widgets; CPU, memoria y red actualizándose cada pocos segundos):

| | |
|---|---|
| `mote.exe` | 1,7 MB (la mitad son fuentes) |
| `mote-settings.exe` | 5,4 MB, solo mientras está abierto |
| Memoria privada | unos 12 MB |
| CPU | menos de 1% de un núcleo |
| Red | ninguna, salvo que configures el clima |

El renderizado es por software a propósito: Mote no mantiene recursos de GPU y solo dibuja cuando el texto de un widget cambia de verdad.

## Compilación

Requiere una versión estable reciente de Rust y las herramientas de compilación de MSVC.

```
cargo test --all-features
cargo build --release --all-features
```

Los binarios quedan en `target/release/`.

## Limitaciones

- Solo Windows 10 y 11.
- Los widgets viven en el escritorio, así que una aplicación o juego a pantalla completa los tapa, igual que tapa el escritorio. Usa `layer = "top"` si quieres verlos sobre esas ventanas.
- Sin plugins, imágenes ni animaciones. Es deliberado.

## Licencia

MIT
