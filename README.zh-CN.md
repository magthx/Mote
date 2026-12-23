# Mote

[English](README.md) | [Español](README.es.md) | 简体中文

一个小巧的 Windows 桌面小部件引擎。Mote 可以在桌面上显示文字和进度条（日期、倒计时、CPU 和内存、电池，以及任何你能用几行 TOML 描述的内容），然后进入休眠。

- 单个 380 KB 的可执行文件。无需安装程序，无需运行时，也无需安装任何依赖。
- 约 8 MB 私有内存，CPU 占用几乎为 0%。Mote 没有轮询循环：它会一直休眠，直到下一项数据需要更新，或收到消息、配置发生变化。
- 一个易读的 `mote.toml`。保存文件后，小部件立即更新。
- 支持英语、西班牙语和中文：界面语言以及星期和月份名称都跟随 Windows 的显示语言。
- 使用 Rust 编写，基于 Win32、Direct2D 和 DirectWrite 接口。

## 快速开始

1. 在 [Releases](../../releases) 页面下载 `mote.exe`。
2. 运行它。程序旁会生成一个 `mote.toml`，系统托盘中会出现一个小圆点。
3. 右键单击托盘图标，可以重新加载、打开配置文件或退出。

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

所有数据项都支持 `format`（包含 `{v}` 的模板，`time` 除外）、以秒为单位的 `interval` 和 `decimals`。

### 小部件

`type` 为 `text`（默认）或 `bar`（按 `source` 数据项的比例填充）。位置由 `anchor`（`top-left`、`top`、`top-right`、`left`、`center`、`right`、`bottom-left`、`bottom`、`bottom-right`）、`x`、`y` 和 `monitor` 决定。样式由 `font`、`size`、`weight`、`color`（`#RRGGBB` 或 `#RRGGBBAA`）、`opacity`、`align`、`spacing`、`uppercase` 和 `shadow` 决定。尺寸以 100% 缩放下的像素为单位，并会随每个显示器的 DPI 缩放。

### 通用设置

```toml
[general]
language = "auto"   # auto | en | es | zh
layer = "desktop"   # desktop | bottom | top
```

`desktop` 会把小部件附着在桌面上，位于壁纸之上、图标之下，因此使用“显示桌面”时依然可见。如果 Windows 不允许，Mote 会回退到 `bottom`（位于所有窗口之下）。使用 `top` 可让小部件始终显示在其他窗口之上。

## 性能

在 Windows 11 上使用默认配置测得（三个小部件，CPU 和内存每隔几秒更新一次）：

| | |
|---|---|
| 可执行文件 | 380 KB |
| 私有内存 | 约 8 MB |
| CPU | 约 0% |
| 磁盘和网络 | 无 |

Mote 有意采用软件渲染：不占用任何 GPU 资源，只在小部件的文字真正变化时才重新绘制。

## 构建

需要较新的稳定版 Rust 工具链和 MSVC 构建工具。

```
cargo test
cargo build --release
```

生成的程序位于 `target/release/mote.exe`。

## 限制

- 仅支持 Windows 10 和 11。
- 附着到桌面的方式取决于你的 Windows 版本的壳层结构。如果小部件没有出现，请设置 `layer = "bottom"`。
- 没有插件、图片或动画。这是有意为之。

## 许可证

MIT
