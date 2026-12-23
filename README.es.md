# Mote

[English](README.md) | Español | [简体中文](README.zh-CN.md)

[![ci](https://github.com/magthx/mote/actions/workflows/ci.yml/badge.svg)](https://github.com/magthx/mote/actions/workflows/ci.yml)

Widgets de escritorio ligeros para Windows: reloj, fecha, clima, monitor del sistema, calendario y más. Hecho en Rust.

![El diseño por defecto de Mote](docs/screenshot.png)

## Características

- **Ligero:** un solo programa pequeño que no estorba.
- **Editor visual:** arrastra los widgets, cambia colores y fuentes, y deshaz.
- **Skins:** activa o quita piezas desde el ícono de la bandeja, o crea las tuyas.
- **Legible sobre cualquier fondo:** el texto se oscurece sobre zonas claras.
- **Español, inglés y chino** (el editor está en español e inglés).

## Cómo empezar

```
cargo build --release --all-features
```

Necesitas Windows 10 u 11, [Rust](https://rustup.rs/) y las herramientas de compilación de MSVC. Después ejecuta `mote.exe` desde `target/release`. Haz clic derecho en su ícono de la bandeja para elegir skins o abrir los ajustes.

Para iniciarlo con Windows, pon un acceso directo a `mote.exe` en la carpeta `shell:startup`.

## Personalización

Usa la ventana de ajustes o edita `mote.toml`: los cambios se aplican al guardar. La [guía de configuración](docs/configuration.md) (en inglés) explica todas las opciones.

Los skins de otras personas pueden ejecutar programas al hacer clic, así que revísalos antes de usarlos.

## Licencia

[MIT](LICENSE). Datos del clima de [Open-Meteo](https://open-meteo.com/) (CC BY 4.0, gratis para uso no comercial). Fuentes incluidas: Poppins y Great Vibes (SIL OFL).
