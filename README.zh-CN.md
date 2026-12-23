# Mote

[English](README.md) | [Español](README.es.md) | 简体中文

[![ci](https://github.com/magthx/mote/actions/workflows/ci.yml/badge.svg)](https://github.com/magthx/mote/actions/workflows/ci.yml)

一个小巧的 Windows 桌面小部件引擎。Mote 可以在桌面上显示文字和进度条（日期、倒计时、CPU 和内存、电池，以及任何你能用几行 TOML 描述的内容），然后进入休眠。

- 单个 1.7 MB 的可执行文件（含字体）。无需安装程序，无需运行时，也无需安装任何依赖。
- 约 12 MB 私有内存，CPU 占用低于 1%。Mote 没有轮询循环：它会一直休眠，直到下一项数据需要更新，或收到消息、配置发生变化。
- 一个易读的 `mote.toml`。保存文件后，小部件立即更新。
- 支持英语、西班牙语和中文：界面语言以及星期和月份名称都跟随 Windows 的显示语言。
- 使用 Rust 编写，基于 Win32、Direct2D 和 DirectWrite 接口。

![默认布局，由 Mote 引擎渲染](docs/screenshot.png)

## 快速开始

1. 编译程序（见[构建](#构建)）。
2. 运行 `mote.exe`。程序旁会生成一个 `mote.toml`，系统托盘中会出现一个小圆点。
3. 右键单击托盘图标，可以选择皮肤和布局、打开设置或退出。

放在同一目录下的 `mote-settings.exe` 是可视化编辑器（界面为英语或西班牙语）。

若要随 Windows 启动，请在 `shell:startup` 打开的文件夹中放入 `mote.exe` 的快捷方式。

## 配置

小部件显示由具名数据项（measure）组成的文字。下面是一个时钟的完整配置文件：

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

`{clock}` 会被名为 `clock` 的数据项的值替换。Mote 自带的配置文件展示了更多用法，[`examples/`](examples) 中还有两个完整的布局。所有选项都有默认值，因此配置可以非常简短。

### 数据项

| `type` | 显示内容 | 常用选项 |
|---|---|---|
| `time` | 日期和时间 | `format`：`%A %a %B %b %d %e %m %Y %y %H %I %M %S %p %j %V %u %F %T %R` |
| `countdown` | 距某个日期的剩余时间 | `target`、`start`（用于进度条）、`unit` = `days`、`hours` 或 `full` |
| `cpu` | CPU 使用率 | `interval`、`decimals` |
| `memory` | 内存 | `unit` = `percent`、`used`、`free`、`total` |
| `disk` | 磁盘空间 | `drive`、`unit` = `free`、`used`、`total`、`percent` |
| `network` | 下载或上传速率 | `dir` = `down` 或 `up` |
| `battery` | 电池电量 | |
| `uptime` | 开机时长 | |
| `file` | 文本文件内容 | `path` |
| `calc` | 对数据项或数字做 `a + b`、`a - b`、`a * b`、`a / b` 运算 | `expr`、`decimals` |
| `weather` | 当前天气（[Open-Meteo](https://open-meteo.com/)，CC BY 4.0，仅限非商业用途） | `city`、`unit` = `celsius` 或 `fahrenheit` |
| `media` | 正在播放的内容 | `format`，支持 `{title}` `{artist}` |

所有数据项都支持 `format`（包含 `{v}` 的模板，`time` 除外）、以秒为单位的 `interval` 和 `decimals`。

### 小部件

皮肤的用法类似 Rainmeter：在托盘菜单中勾选，拖动即可摆放，右键可卸载。自定义皮肤放在 `skins\*.toml`。带 `action` 的小部件在单击时会运行程序，使用他人的皮肤前请先检查内容。

`type` 为 `text`（默认）、`calendar`（当月日历）或 `bar`（按 `source` 数据项的比例填充）。位置由 `anchor`（`top-left`、`top`、`top-right`、`left`、`center`、`right`、`bottom-left`、`bottom`、`bottom-right`）、`x`、`y` 和 `monitor` 决定。样式由 `font`、`size`、`weight`、`color`（`#RRGGBB` 或 `#RRGGBBAA`）、`opacity`、`align`、`spacing`、`uppercase` 和 `shadow` 决定。尺寸以 100% 缩放下的像素为单位，并会随每个显示器的 DPI 缩放。

### 通用设置

```toml
[general]
language = "auto"   # auto | en | es | zh
layer = "bottom"    # bottom | top
```

`bottom`（默认）让小部件紧贴在桌面之上、位于所有其他窗口之下，因此不会妨碍你工作，只要桌面可见它们就可见，包括使用“显示桌面”之后。`top` 则让它们显示在其他窗口之上。

## 性能

在 Windows 11 上使用默认配置测得（19 个小部件，CPU、内存和网络每隔几秒更新一次）：

| | |
|---|---|
| `mote.exe` | 1.7 MB（约一半为内置字体） |
| `mote-settings.exe` | 5.4 MB，仅在打开时运行 |
| 私有内存 | 约 12 MB |
| CPU | 低于单核的 1% |
| 网络 | 无（除非设置了天气城市） |

Mote 有意采用软件渲染：不占用任何 GPU 资源，只在小部件的文字真正变化时才重新绘制。

## 构建

需要较新的稳定版 Rust 工具链和 MSVC 构建工具。

```
cargo test --all-features
cargo build --release --all-features
```

生成的程序位于 `target/release/`。

## 限制

- 仅支持 Windows 10 和 11。
- 小部件位于桌面层，因此全屏应用或游戏会遮住它们，就像遮住桌面本身一样。如果希望在这些窗口之上也能看到，请使用 `layer = "top"`。
- 没有插件、图片或动画。这是有意为之。

## 许可证

MIT
