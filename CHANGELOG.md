# Changelog

## LiquidPlayer v1.1.0

### 简体中文

这是一次围绕**流畅度、玻璃质感与日常顺手度**的体验升级：

- **启动更快，打开即播**：优化初始化与字体加载流程，冷启动打开视频从原先的十多秒缩短至两三秒内。
- **主页 120Hz 滑动丝滑跟手**：解决片库列表滚动掉帧卡顿的问题，滚轮与触控板滑动更顺畅自然。
- **系统亚克力透底回归 & 顶栏柔光流动**：修复 Windows 11 原生亚克力透明效果失效的问题，消除按钮边缘发灰与顶栏细微像素凸起；为顶部导航栏加入克制柔和的淡冰蓝白（原生）/ 淡冰粉（糖果）流光，其余区域保持干净通透。
- **播放界面全元素智能黑白反色**：播放视频时，除了播放按钮，顶栏视频标题、格式标签、开关、时间、倍速、进度/音量条及所有图标都会根据画面明暗自动整体切换深浅色，亮景暗景都清晰易读。
- **二级菜单模糊与播放队列体验优化**：补齐糖果主题打开设置等弹窗时的背景高斯模糊；在播放视频时打开侧边播放队列不再糊掉画面，保留顶底控制栏并支持滚轮顺滑浏览列表。
- **新增版本更新检测**：可在「设置 → 常规 / 关于」开启自动检测或手动检查新版本，内置多线路回退，国内网络也能稳定获取更新提示。

---

### English

A focused quality-of-life update bringing **faster startup, smoother scrolling, and cleaner glass visuals**:

- **Much Faster Startup**: Streamlined GPU pipeline and font initialization cuts cold-start video playback from ~15s down to just 2–3 seconds.
- **Smooth 120Hz Library Scrolling**: Eliminated home grid scrolling stutter with smoother wheel and touchpad response.
- **Restored Win11 Native Acrylic & Subtle Navbar Light Flow**: Fixed Windows 11 native Acrylic passthrough, cleaned up button shadow halos and 1–2px navbar edge artifacts, and added a gentle pale ice-blue (Native) / soft ice-sakura (Candy) light flow strictly inside the top navigation bar.
- **Adaptive Black/White Contrast Across Playback UI**: Video title, format badge, theme switch, timestamps, speed pill, sliders, and icons now switch uniformly between light and dark ink based on underlying video brightness.
- **Smarter Secondary-Menu Blur & Scrollable Playlist Queue**: Added missing backdrop Gaussian blur for Candy theme modals; opening the side playlist queue during playback now keeps the video crisp, preserves playback controls, and supports smooth wheel scrolling.
- **Built-In Update Checker**: Check for new releases automatically or manually in *Settings → General / About* with multi-CDN fallback.

---

## LiquidPlayer v1.0.0

### 简体中文

- 实时液态玻璃光学 + Win11 原生 DWM 亚克力透底。
- 修复二级菜单（设置 / 播放列表 / 媒体详情）黑板问题，升级为 13 点双环预乘高斯模糊。
- 精修**糖果**主题：柔和冰青蓝 / 薄荷青 / 樱粉紫棱镜边，去红噪块、去过曝白边、去奶糖发白。
- 修复任务栏与窗口图标丢失。
- 所有开关支持点击弹性动画与左右拖动；效率视图新增右键液态玻璃菜单（资源管理器定位 + ffprobe 媒体详细信息）。
- 新增中英文自动跟随系统首选语言切换（也可用环境变量 `LIQUID_PLAYER_LANG=en` / `zh` 指定）。
- 升级高颜值双语 `README.md` 与 `README_ZH.md`。

### English

- Real-time Liquid Glass optics blended with Windows 11 native DWM Acrylic translucency.
- Fixed secondary-menu Gaussian blur (Settings / Playlist / Media Details) — real 13-tap premultiplied blur over content while keeping Acrylic transparent.
- Refined **Candy** glass theme with soft ice-blue / mint-cyan / sakura-violet prism edges, eliminating glare and dark-scene chroma noise.
- Restored embedded taskbar & window icon.
- Added draggable, spring-animated switches and right-click Liquid Glass context menu (Reveal in Explorer + ffprobe media inspector).
- Added automatic **English / Simplified Chinese** localization following OS display language (override with `LIQUID_PLAYER_LANG=en` or `zh`).
- Upgraded bilingual `README.md` and `README_ZH.md`.
