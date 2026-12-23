# Mote

[English](README.md) | [Español](README.es.md) | 简体中文

[![ci](https://github.com/magthx/mote/actions/workflows/ci.yml/badge.svg)](https://github.com/magthx/mote/actions/workflows/ci.yml)

轻量的 Windows 桌面小部件：时钟、日期、天气、系统监控、日历等。使用 Rust 编写。

![Mote 默认布局](docs/screenshot.png)

## 功能

- **轻量：** 一个小巧的程序，不打扰你工作。
- **可视化编辑器：** 拖动小部件，更改颜色和字体，支持撤销。
- **皮肤：** 从托盘图标开启或关闭，也可以自己制作。
- **任何壁纸上都清晰：** 在明亮区域文字会自动变深。
- **支持中文、英语和西班牙语**（编辑器为英语和西班牙语）。

## 开始使用

```
cargo build --release --all-features
```

需要 Windows 10 或 11、[Rust](https://rustup.rs/) 和 MSVC 构建工具。编译后运行 `target/release` 中的 `mote.exe`。右键单击托盘图标即可选择皮肤或打开设置。

若要随 Windows 启动，请在 `shell:startup` 文件夹中放入 `mote.exe` 的快捷方式。

## 自定义

使用设置窗口，或编辑 `mote.toml`：保存后立即生效。全部选项见[配置指南](docs/configuration.md)（英文）。

他人制作的皮肤可能在单击时运行程序，使用前请先检查。

## 许可证

[MIT](LICENSE)。天气数据来自 [Open-Meteo](https://open-meteo.com/)（CC BY 4.0，免费版仅限非商业用途）。内置字体：Poppins 和 Great Vibes（SIL OFL）。
