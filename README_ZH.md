<div align="center">

# LiquidPlayer

**基于 Rust 原生构建的液态玻璃媒体播放器。**

从零编写，融合 `wgpu` 实时光学渲染、`libmpv` 硬解引擎与物理阻尼动效 — 干净、通透、轻量、无广告。

<p>
  <img alt="Rust 2021" src="https://img.shields.io/badge/Rust-2021-orange?style=flat-square&logo=rust" />
  <img alt="wgpu" src="https://img.shields.io/badge/Graphics-wgpu%20%7C%20DX12%20%2F%20Vulkan-3b82f6?style=flat-square" />
  <img alt="libmpv" src="https://img.shields.io/badge/Engine-libmpv%20%2F%20FFmpeg-22c55e?style=flat-square" />
  <img alt="License: MIT" src="https://img.shields.io/badge/License-MIT-a855f7?style=flat-square" />
  <img alt="Platform" src="https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-0ea5e9?style=flat-square" />
</p>

[English](README.md) · **简体中文**

</div>

---

你是否已经受够了各大播放器越做越臃肿、广告与弹窗满屏？  
面对 VLC 这样简单强大、但界面还停留在上个时代的播放器，有没有想过换一个既干净、又赏心悦目的替代品？

现在 **LiquidPlayer** 来了。它用 **Rust** 编写，把通透的液态玻璃视觉和轻巧的高性能解码揉在一起，让你以更优雅的方式打开每一部影片、每一张唱片。

---

## 核心亮点

- **真实液态玻璃光学 + Win11 原生亚克力**  
  结合 DirectComposition 亚克力透明背板、光学边缘折射、色散描边与衰减高斯阴影；打开设置、播放列表、媒体详情等二级菜单时，底层界面会呈现柔和通透的实时高斯模糊。
- **双主题与全屏波浪切换**  
  支持 **原生 / 糖果** 两种玻璃风格及 **白天 / 黑夜** 外观，切换时带全屏波浪过渡动效；所有开关均支持点击弹性动画与左右平滑拖动。
- **高性能硬解与宽格式兼容**  
  基于 `libmpv` / FFmpeg，优先 D3D11 硬件零拷贝互通，并自动降级至 DX12 / OpenGL / 软解，不挑设备。流畅支持 4K/8K 高帧率 H.265、10-bit / 12-bit、HDR10+，以及 FLAC / WAV / ALAC / APE / DSF / DFF / MP3 / AAC / OGG / Opus 等音频格式。
- **效率片库 + 3D 唱片氛围双模式**  
  - **效率视图**：卡片停留 300ms 自动预览前 10 秒（不污染续播记录）；右键调出液态玻璃菜单，支持「在文件资源管理器中打开」与 `ffprobe` 媒体详细信息面板。  
  - **3D 唱片氛围**：按 `Tab` 切换，黑胶唱片弹性启停，封面流丝滑滑动，氛围光跟随封面取色。
- **中英文界面自动跟随系统**  
  启动时自动读取操作系统首选语言切换简体中文 / 英文（也可通过环境变量 `LIQUID_PLAYER_LANG=en` 或 `zh` 临时指定）。
- **克制顺手的桌面体验**  
  无边框圆角窗口、单实例唤起（双击新文件直接进已有窗口播放）、断点续播、偏好持久化、拖入音视频/文件夹/外挂字幕即播，以及音频源码直通 / WASAPI 独占 / 实验性 HDR 直出选项。

---

## 工程架构

采用清晰的三 Crate Workspace 结构，平台相关代码已做条件编译隔离，方便后续移植 Linux 与 macOS：

| Crate | 职责 |
| :--- | :--- |
| `crates/liquid-glass` | `wgpu` 合成器、`liquid-rust` 光学桥接、WGSL 着色器（亚克力光场、糖果玻璃、高斯模糊、波浪过渡、卡片阴影）、`glyphon` 文字渲染与阻尼弹簧物理 |
| `crates/mpv-bridge` | `libmpv` 生命周期、D3D11 共享纹理互通、播放状态、音轨/字幕切换、运行时音视频参数热更新与徽标格式化 |
| `apps/liquid-player` | `winit` 无边框窗口、DWM 亚克力与任务栏图标集成、效率/唱片 UI、设置弹窗、右键菜单与 `ffprobe` 探针、自动 i18n、单实例 IPC |

---

## 下载与构建（Windows）

前往 [Releases](../../releases) 下载最新版本：
- **安装版**：免管理员权限，自动登记常见音视频格式，安装后可在 Windows「默认应用」中一键设为默认播放器。
- **便携版**：将 `liquid-player.exe` 与 `libmpv-2.dll` 放在同目录即可直接运行。

### 从源码构建

1. 安装 **Rust** 工具链（Windows 需 MSVC / Windows SDK）；
2. 将 `libmpv-2.dll` 放入 `vendor/mpv/`（或输出目录 `target/release/`）；
3. 执行：

```powershell
cargo check --workspace
cargo test --workspace
cargo build --release -p liquid-player
```

如需在中文系统上直接预览英文界面（或反之）：

```powershell
$env:LIQUID_PLAYER_LANG = "en"
.\target\release\liquid-player.exe
```

使用 Inno Setup 6 编译 [`packaging/LiquidPlayer.iss`](packaging/LiquidPlayer.iss) 可生成简体中文安装程序。

---

## 常用快捷键

| 按键 / 手势 | 功能 |
| :--- | :--- |
| `Tab` | 在「效率视图」与「唱片氛围」间切换；播放中按 `Tab` 返回片库 |
| `Space` | 播放 / 暂停 |
| `←` / `→` | 快退 / 快进 5 秒（唱片模式下切换上一张 / 下一张） |
| `↑` / `↓` 或滚轮 | 调节音量 / 滚动列表与设置 |
| `F` 或双击画面 | 切换全屏（`Esc` 退出全屏或关闭当前弹窗） |
| `O` 或直接拖入 | 打开音视频、文件夹或 `.srt` / `.ass` 外挂字幕 |
| `T` | 切换 **原生 / 糖果** 玻璃主题 |
| `A` / `S` / `M` | 切换音轨 / 切换字幕 / 静音 |
| `PageUp` / `PageDown` | 播放上一部 / 下一部 |
| 效率视图右键卡片 | 弹出液态玻璃菜单（资源管理器定位 / 查看详细信息） |

---

## 路线图

- [x] 实时液态玻璃光学与 Win11 原生亚克力透底
- [x] 效率片库 / 3D 唱片双视图、悬停预览、单实例与格式关联
- [x] 二级菜单实时高斯模糊、可拖动弹性开关与右键媒体详情
- [x] 中英文界面自动跟随系统语言
- [ ] Linux 与 Android 平台适配
- [ ] Win7 等老旧系统兼容适配
- [ ] 更完整的媒体库、局域网 SMB（NAS）与 URL 视频播放

---

## 开源致谢与协议

本项目基于 [MIT License](LICENSE) 开源，感谢以下优秀项目：

- [mpv](https://mpv.io/) 与 [FFmpeg](https://ffmpeg.org/)：音视频解复用与解码核心
- [wgpu](https://wgpu.rs/)、[winit](https://github.com/rust-windowing/winit) 与 [glyphon](https://github.com/grovesNL/glyphon)：图形渲染、窗口与文本布局
- [`al1h3n/liquid-rust`](https://github.com/al1h3n/liquid-rust)、`bilalgursen`、`Antalik Distortion Waves` (MIT)、`glimm` (MIT)：光学玻璃与波浪过渡参考实现

---

## 支持一下（学生党碎碎念）

我还是个学生，平时写代码和用 AI（哈基米套餐）确实挺贵的。  
如果 **LiquidPlayer** 刚好合你胃口、帮到了你，欢迎点个 Star，也可以在爱发电请我喝杯奶茶，帮我续续套餐～

- **爱发电主页**：<https://afdian.com/a/aihei555>

---

**P.S.** 由于这个版本特别强大，就算作是正式版 v1.0 了！（喜）后续考虑跨平台适配以及考虑对低系统 Win7 做适配，并且加入媒体库功能，支持局域网 SMB 一类的协议方便从 NAS 播放视频以及 URL 视频播放（真的有人用吗。。。）如果有问题欢迎提交 Issues。Orz
