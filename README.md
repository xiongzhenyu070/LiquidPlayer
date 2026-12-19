<div align="center">

# LiquidPlayer

**A refined, native Rust media player with real-time Liquid Glass optics.**

Built from scratch with `wgpu`, `libmpv`, and closed-form spring physics — no bloat, no ads, no legacy UI.

<p>
  <img alt="Rust 2021" src="https://img.shields.io/badge/Rust-2021-orange?style=flat-square&logo=rust" />
  <img alt="wgpu" src="https://img.shields.io/badge/Graphics-wgpu%20%7C%20DX12%20%2F%20Vulkan-3b82f6?style=flat-square" />
  <img alt="libmpv" src="https://img.shields.io/badge/Engine-libmpv%20%2F%20FFmpeg-22c55e?style=flat-square" />
  <img alt="License: MIT" src="https://img.shields.io/badge/License-MIT-a855f7?style=flat-square" />
  <img alt="Platform" src="https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-0ea5e9?style=flat-square" />
</p>

**English** · [简体中文](README_ZH.md)

</div>

---

Tired of bloated media players filled with pop-ups, ads, and cluttered toolbars?  
Or love how clean and reliable VLC is, while wishing it looked like a modern native app?

**LiquidPlayer** pairs true optical Liquid Glass rendering with hardware-accelerated playback in a lightweight Rust desktop app — designed so every video and album feels calm, fluid, and effortless to open.

---

## Highlights

- **Real-Time Liquid Glass Optics & Win11 Native Acrylic**  
  Combines DirectComposition Acrylic transparency with optical edge refraction, dispersion, rounded elevation shadows, and live Gaussian backdrop blur behind secondary menus (Settings, Playlist, Media Details).
- **Dual Visual Themes & Wave Transitions**  
  Switch seamlessly between **Native** and **Candy** glass styles and **Light / Dark** modes with animated full-screen refraction wave transitions. Every switch supports both bouncy clicks and smooth drag gestures.
- **High-Refresh, Hardware-Accelerated Playback**  
  Powered by `libmpv` / FFmpeg with D3D11 → GPU interop and automatic fallback to DX12 / OpenGL / software decoding. Smoothly plays 4K/8K high-frame-rate H.265, 10-bit/12-bit, HDR10+, and lossless audio (FLAC, WAV, ALAC, APE, DSF, DFF, MP3, AAC, OGG, Opus).
- **Grid Library + 3D Vinyl CoverFlow**  
  - **Grid View**: Hover any card for 300ms to auto-preview the first 10 seconds without polluting resume history; right-click for a Liquid Glass menu to reveal the file in Explorer or inspect full `ffprobe` media details.  
  - **3D Vinyl View**: Press `Tab` for elastic disc spinning, cover flow navigation, and album-tinted ambient lighting.
- **Automatic System Language Detection**  
  Automatically switches UI between **Simplified Chinese** and **English** based on your OS preferred display language (override anytime via `LIQUID_PLAYER_LANG=en` or `zh`).
- **Thoughtful Desktop Integration**  
  Frameless rounded window, single-instance handoff, resume playback, persistent preferences, drag-and-drop for media/folders/subtitles, and optional audio passthrough / WASAPI exclusive / HDR output settings.

---

## Architecture

A clean three-crate Rust workspace keeps platform code isolated for future Linux and macOS ports:

| Crate | Responsibility |
| :--- | :--- |
| `crates/liquid-glass` | `wgpu` compositor, `liquid-rust` optical bridge, WGSL shaders (Acrylic prepare/merge, Candy glass, Gaussian blur, theme wave, card shadows), `glyphon` text, closed-form spring physics |
| `crates/mpv-bridge` | Safe `libmpv` lifecycle, D3D11 shared texture interop, playback state, track switching, runtime AV options (passthrough / WASAPI / HDR), metadata & badge formatting |
| `apps/liquid-player` | `winit` frameless window, DWM Acrylic & icon integration, Grid/Vinyl UI, settings modal, context menu + `ffprobe` probe, auto i18n, persistence, single-instance IPC |

---

## Getting Started (Windows)

Download the latest release from [Releases](../../releases):
- **Installer**: Run the setup wizard (no admin privileges required; registers common media formats so you can choose LiquidPlayer in Windows *Default Apps*).
- **Portable**: Keep `liquid-player.exe` and `libmpv-2.dll` in the same folder and launch directly.

### Build from Source

1. Install **Rust** (MSVC toolchain & Windows SDK on Windows).
2. Place `libmpv-2.dll` into `vendor/mpv/` (or next to the built binary in `target/release/`).
3. Run:

```powershell
cargo check --workspace
cargo test --workspace
cargo build --release -p liquid-player
```

To preview English UI on a Chinese system (or vice versa):

```powershell
$env:LIQUID_PLAYER_LANG = "en"
.\target\release\liquid-player.exe
```

Optional installer packaging uses Inno Setup 6 with [`packaging/LiquidPlayer.iss`](packaging/LiquidPlayer.iss).

---

## Keyboard Shortcuts

| Shortcut / Gesture | Action |
| :--- | :--- |
| `Tab` | Toggle **Grid** / **3D Vinyl** view (or return to library while playing) |
| `Space` | Play / Pause |
| `←` / `→` | Seek ±5s (or switch discs in Vinyl view) |
| `↑` / `↓` / Scroll | Adjust volume / scroll library & settings |
| `F` or Double-click | Toggle fullscreen (`Esc` exits fullscreen / closes active overlay) |
| `O` or Drag & Drop | Open media files, folders, or `.srt` / `.ass` subtitles |
| `T` | Switch **Native** / **Candy** glass theme |
| `A` / `S` / `M` | Cycle audio track / cycle subtitles / mute |
| `PageUp` / `PageDown` | Previous / Next item in playlist |
| Right-click (Grid) | Liquid Glass context menu (Reveal in Explorer / Media Details) |

---

## Roadmap

- [x] Real-time Liquid Glass optics + Win11 native Acrylic translucency
- [x] Grid & 3D Vinyl views, hover preview, single-instance & file associations
- [x] Secondary-menu Gaussian blur, draggable animated switches & right-click media inspector
- [x] Automatic English / Simplified Chinese localization
- [ ] Linux & Android platform ports
- [ ] Windows 7 legacy compatibility
- [ ] Full media library, LAN / SMB (NAS) playback & URL streaming

---

## Open-Source Credits & License

Released under the [MIT License](LICENSE). Built with gratitude on top of:

- [mpv](https://mpv.io/) & [FFmpeg](https://ffmpeg.org/) — decoding & playback core
- [wgpu](https://wgpu.rs/), [winit](https://github.com/rust-windowing/winit), & [glyphon](https://github.com/grovesNL/glyphon) — graphics, windowing, and text rendering
- [`al1h3n/liquid-rust`](https://github.com/al1h3n/liquid-rust), `bilalgursen`, `Antalik Distortion Waves` (MIT), & `glimm` (MIT) — optical glass and wave transition inspirations

---

## Support the Project

I'm a student building LiquidPlayer in my spare time, and keeping development and AI coding tools running adds up.  
If LiquidPlayer feels great to use and you'd like to support future updates, a Star or a small coffee on Afdian means a lot!

- **Afdian**: <https://afdian.com/a/aihei555>

---

**P.S.** Since this release turned out super solid, let's officially call it **v1.0**! Next up: cross-platform ports, considering legacy Windows 7 compatibility, a fuller media library, LAN/SMB playback for NAS users, and direct URL streaming (does anyone actually use that...?). Feel free to open an Issue if you run into anything. Orz
