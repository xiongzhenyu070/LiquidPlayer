# LiquidPlayer

你是否已经受够了各大播放器越做越臃肿、广告与杂乱弹窗满屏，早已审美疲劳？  
面对 VLC 这样简单强大、但界面还停留在上个时代的播放器，有没有想过找一个既干净、又顺眼的替代品？

现在 **LiquidPlayer** 来了。它用 **Rust** 从零编写，把通透的液态玻璃视觉和轻巧的高性能解码揉到一起，让你以更优雅的方式打开手里的每一部影片、每一张唱片。

---

## 核心特性

- **通透的液态玻璃界面**：实时边缘折射、高光描边、微色散与高斯模糊；支持「白天 / 黑夜」与「原生 / 糖果」双套主题切换，切换时带全屏波浪过渡动效，全部交互由弹性物理驱动。
- **轻巧高性能播放引擎**：基于 `libmpv` / FFmpeg 硬件加速与高帧率图形渲染，流畅支持 4K/8K 高帧率 H.265、10-bit / 12-bit、HDR10+ 等视频格式，以及 FLAC / WAV / MP3 / AAC / OGG / DSF / DFF / APE 等常见音频格式。显卡或驱动不支持高效图形后端时会自动降级兼容，不挑设备。
- **效率片库 + 3D 唱片氛围双模式**：
  - 默认「效率视图」支持预选自动预览（停留 300ms 起播前 10 秒，不污染续播记录）；
  - 一键切换或按 `Tab` 进入「唱片氛围」，体验黑胶唱片弹性启停与封面流切换。
- **开箱即用的桌面体验**：自绘无边框圆角窗口、单实例唤起（双击新文件直接进已有窗口播放）、31 种常见音视频格式关联、断点续播与完整设置持久化。
- **面向跨平台设计**：`v0.1.0` 首发 Windows，平台相关代码已做条件编译隔离，后续将逐步适配 Linux 与 macOS。

---

## 下载与安装（Windows）

前往 [Releases](../../releases) 下载简体中文安装程序 **`LiquidPlayer-Setup-0.1.0.exe`**：
- 免管理员权限（默认安装到当前用户目录）；
- 自动配置开始菜单快捷方式并登记 31 种常见音视频格式，安装完成后可直接在系统「默认应用」中一键设为默认播放器；
- 便携绿色运行也可直接将 `liquid-player.exe` 与 `libmpv-2.dll` 放在同目录使用，或使用 `packaging/install.ps1` / `packaging/uninstall.ps1`。

## 常用快捷键

| 按键 / 手势 | 功能 |
| :--- | :--- |
| `Tab` | 在「效率视图」与「唱片氛围」间切换；播放中按 `Tab` 返回片库 |
| `Space` | 播放 / 暂停 |
| `←` / `→` | 快退 / 快进 5 秒（唱片模式下切换上一张 / 下一张） |
| `↑` / `↓` 或滚轮 | 调节音量 / 列表滚动 |
| `F` 或双击画面 | 切换全屏（`Esc` 退出全屏） |
| `O` 或直接拖入窗口 | 打开音视频、文件夹或 `.srt` / `.ass` 外挂字幕 |
| `A` / `S` / `M` | 切换音轨 / 切换字幕 / 静音 |

## 从源码构建

1. 安装 **Rust** 工具链（Windows 需 MSVC / Windows SDK）；
2. 准备 `libmpv-2.dll` 放入 `vendor/mpv/` 或构建输出目录 `target/release/`；
3. 在仓库根目录执行：

```bash
cargo test --workspace
cargo build --release
```

如需打包简体中文安装程序，可用 Inno Setup 6 编译 [`packaging/LiquidPlayer.iss`](packaging/LiquidPlayer.iss)。

## 开源致谢与协议

本项目基于 [MIT License](LICENSE) 开源，核心功能与视觉实现站在以下优秀开源项目的基础上：

- [mpv](https://mpv.io/) / [FFmpeg](https://ffmpeg.org/)：音视频解复用与硬件解码核心
- [wgpu](https://wgpu.rs/) / [winit](https://github.com/rust-windowing/winit) / [glyphon](https://github.com/grovesNL/glyphon)：跨平台现代图形后端、窗口与文本渲染
- `bilalgursen`、`Antalik Distortion Waves` (MIT)、`glimm` (MIT)：液态玻璃光学与波浪过渡参考实现

---

## 支持一下（学生党碎碎念）

我还是个学生，平时写代码和用 AI（哈基米套餐）确实挺贵的。  
如果 **LiquidPlayer** 刚好合你胃口、帮到了你，或者你喜欢这种干净克制的播放器，欢迎点个 Star，也可以在爱发电请我喝杯奶茶，帮我续续套餐～

- **爱发电主页**：<https://afdian.com/a/aihei555>
