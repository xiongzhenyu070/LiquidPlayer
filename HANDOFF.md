# LiquidPlayer 多 AI 交接日志 (`HANDOFF.md`)

> 按时间倒序追加，最新记录放最上面。每条控制在 3–5 行内。

## 2026-12-25 | Antigravity | `main` (release v1.1.0)
- **改动**：版本号升至 `1.1.0`（`Cargo.toml` / `Cargo.lock` / `packaging/LiquidPlayer.iss` / `version.json`），新增双语面向用户的 `CHANGELOG.md`，合入 `ai/antigravity/acrylic-flow-boot` 到 `main`，打包并发布 GitHub Release `v1.1.0`（含 `LiquidPlayer-Setup-1.1.0.exe`）。
- **验证**：`cargo test --workspace` 全绿、`cargo build --release` 0 warning、smoke test 正常、本机 `%LOCALAPPDATA%\Programs\LiquidPlayer\liquid-player.exe` 与安装包均已更新至 `v1.1.0`。

## 2026-12-25 | Antigravity | `ai/antigravity/acrylic-flow-boot` (round 2: UI polish, 120Hz scroll, luma probe, multi-source updater)
- **改动**：① 移除 `liquid-rust` 融球容器 `overlay_container` 改独立 `z_order`，根治顶栏 `[效率视图 | 唱片氛围]` 上下 1–2px 凸起；恢复 `acrylic_prepare.wgsl` `alpha=0.0` 彻底消除 `+ 打开视频` 外圈 45px 灰雾阴影，收束悬停光效为 Fluent 2 边缘微光，仅在顶栏增强淡冰蓝白（原生）/淡冰粉（糖果）双丝带流光；② 新增异步 `32×18` GPU `LumaProbe`（`luma_probe.rs`）+ 5 点采样，实现视频标题/徽章/开关/时间/倍速/进度条/HUD/图标按元素整体黑白对比切换；③ 修复主页 120Hz 滑动 5 大瓶颈（`text.rs` 改 `HashMap<TextCacheKey>` 防中文全量重排、Hero 接近顶栏渐隐、糖果去双遍卡片渲染、滚动暂停悬停预载与字体合并、DPI 临界阻尼 `SpringConfig::SCROLL`）；④ 补齐糖果模式 `fs_backdrop_blur` + 景深暗角，分级模糊（弹窗 `1.0` 并淡出 Hero 悬浮按钮及右下角避让 HUD 提示；主页队列 `0.48`；播放中队列 `0.0` 不糊视频且保留顶底栏），播放队列支持滚轮滑动；⑤ 新增原生 WinHTTP 多源更新检测（`updater.rs` + `version.json`，自定义→`testingcf.jsdelivr`→`cdn.jsdelivr`→GitHub API→`data.jsdelivr`）。
- **验证**：`cargo test --workspace` 24/24 全绿、`cargo build --release` 0 warning；Home/Video smoke 正常（`DynamicDxc`、`dxc_active=true`、`d3d11va` 零拷贝、0 `wgpu` 校验错误）；TopMost 实测官方亚克力黑白底透光差 `native/light +77.5`、`candy/light +76.3`，顶栏流光 1.4s 变化 `11~80/255` 且顶栏外背景 `bg_bot_max=0` / `left_margin_max=0`；截图确认无凸起、无灰雾、糖果设置模糊及提示避让干净；已同步 `%LOCALAPPDATA%\Programs\LiquidPlayer\liquid-player.exe`（SHA256 一致）并重建 `dist/LiquidPlayer-Setup-1.0.0.exe`（51.67 MB）。
- **下一步**：待用户实机确认后合入 `main` 并 `git push`；未触碰 `main`。

## 2026-12-25 | Antigravity | `ai/antigravity/acrylic-flow-boot`
- **改动**：① 根治官方 Win11 `DWMSBT_TRANSIENTWINDOW` 亚克力被挡死问题：`winit` 启用 `.with_no_redirection_bitmap(true)`（`WS_EX_NOREDIRECTIONBITMAP`，去 GDI 重定向位图）+ 恢复可见建窗（去 `.with_visible(false)`）+ 零管线首帧透明清屏 `present_initial_transparent_frame` + `WM_NCACTIVATE` 转发 `LPARAM(-1)` + Win10 无 `DWMWA_SYSTEMBACKDROP_TYPE` 时自动回退不透明极光底；② `acrylic_prepare.wgsl` 输出 `alpha=1.0` + `acrylic_merge.wgsl` 增加 `lens_presence` 门控避免空区白雾，清理糖果死分支与 `bridge.w`；③ 按用户审美把流光严格收束到顶部导航栏胶囊（原生极淡蓝白、糖果极淡冰白/粉白），主页背景/卡片/其他控件全部静态通透；④ 清理三份 `boot.rs`（仅显式设置 `LIQUID_BOOT_LOG` 才写盘且加锁防交错）、`config.rs` 去 UTF-8 BOM + 单测、删 `playback.rs` `if false` 残渣。
- **验证**：`cargo check/test/release` 全绿（0 warning，20/20 tests）；`DynamicDxc` 无回退；TopMost 聚焦实测四模式真实亚克力透光差（黑→青→白）：`native/light` +76/+78、`native/dark` +42/+45、`candy/light` +84/+84、`candy/dark` +74/+75；1.2s 流光像素差全部仅出现在顶部导航栏（`bg_margin_diff=0`）；右上角无系统 `×` 叠影；Inno 打包 `dist/LiquidPlayer-Setup-1.0.0.exe`。
- **下一步**：待用户实机确认后合入 `main` 并 `git push`；未触碰 `main`。

## 2026-12-24 | Muse | `ai/muse/boot-optimize` acrylic minimal revert + DWM timing A/B
- **改动**：回退 `349b4b5` accent acrylic（删未公开 SetWindowCompositionAttribute，恢复官方 DWMWA_SYSTEMBACKDROP_TYPE+DWMSBT_TRANSIENTWINDOW，window_fx.rs 与 main 一致）；ambient bg_alpha 恢复 select(0.34,0.24) 并清过时注释；acrylic_merge Home 阈值恢复 smoothstep(0.18,0.68,s.a)；两处 show 路径（mod.rs show_window_once、render.rs first-present）在 set_visible(true) 后补调 apply_window_rounding/theme。
- **验证**：cargo test --workspace 全绿，release 成功，覆盖安装 hash 一致。黑/白底窗实测（candy，浅/深）：Responding=True，t_first_glass 923/632ms、t_window_shown 959/667ms 不回退；但玩家区平均亮度黑白底差仅 0.3/0.4，仍近乎不透。main exe 同法差 5.5（均值 131.8→137.3）。A/B 改 with_visible(true) 可见后上 DWM：均值升至 110.7 但差仍 0.3，时序不是透色根因，A/B 改动已撤回。截图 shots/revert-{light,dark}-on-{black,white}.png、main-light-on-{black,white}.png、ab-visible-light-on-{black,white}.png。
- **遗留**：官方亚克力在本机仍不实时透色（用户深色 Word 上白色问题未真正解决），需继续排查输出 alpha/合成链；未合并 main、未 push。
## 2026-12-24 | Muse | `ai/muse/boot-optimize` accent acrylic (349b4b5, later reverted)
- **改动**：以未公开 SetWindowCompositionAttribute accent acrylic 低 alpha tint（浅 22%/深 38%）替代 DWMSBT_TRANSIENTWINDOW，ambient alpha 降至 0.12/0.20；截图深色透上。
- **遗留**：修过头，下一条已最小回退官方 API。
## 2026-12-24 | Muse | `ai/muse/boot-optimize` restore v1.0.0 acrylic (b30e4fe)
- **改动**：三份 shader 恢复 1.0.0 数值（浅色 tint/alpha、蓝白光场、merge 空区全强度），保留流光运动，糖果 palette 提亮；覆盖安装，浅/深截图正常。
- **遗留**：用户实测深色 Word 上仍白色不透传，引出 349b4b5 与后续回退排查。
## 2026-12-24 | Muse | `ai/muse/boot-optimize` Gemini round 2: deferred fonts, pipeline tiers
- **改动**：字体全量扫描默认 deferred（`LIQUID_FONT_FULL_SCAN=deferred|immediate|blocking|off`，默认 deferred）：DirectWrite 共享工厂解析系统 UI 家族到文件（注册表兜底、首帧 6 faces），全量枚举推迟到首视频帧后（主页无视频则 shown 8s idle）低优先级线程增量合并，定向失败不再同步全扫；管线分级 Tier-0 只编首屏（native SDR: ambient/card_glass/ui_overlay/liquid-rust，主页加 card；Candy/HDR 加 WGSL glass/blur 链），Tier-1（card/blur/backdrop/glass/acrylic/sweep）首帧后低优先级后台预热+按需 ensure；surface 零尺寸永不 configure（resize/reconfigure 守卫、编译期 resize 不丢）；error_scope 仅 renderer-init（`LIQUID_WGPU_ERROR_SCOPE=off` 可关 A/B），不进热路径。
- **验证**：check/test(20)/release 全绿；同视频 deferred 热 t_first_glass 553-608ms/t_first_video 1419-1524ms（上一轮热 759-809/1685-1815），blocking 热字体全扫 17.1ms/t_first_glass 662ms，DirectWrite 解析 1.6-2.2ms/3 文件；Tier-1 预热后台 211-436ms、首视频前装好；主页 2765 帧/20s 满帧流光、两图 2s 差 471,726px、深色亚克力不淡白（shots/home-iter2-1.png）。Inno 覆盖安装 exe 11,560,448B、config hash 未变，安装版 t_first_glass 539-571ms（视频）/645ms（主页），截图 shots/home-iter2-installed.png。
- **遗留**：未合并 main、未 push；blocking 冷全扫未清 OS 缓存实测（热 17ms，冷为旧 4.2s 量级）；糖果主题未真机截图（不改用户 config）。
## 2026-12-24 | Muse | `ai/muse/boot-optimize` Gemini iteration: Wait flow, error scope, timing marks
- **改动**：主页流光去 Poll 改 Wait/WaitUntil + RedrawRequested 末尾条件 redraw（VSync 满帧），最小化/尺寸0停渲染，失焦主页流光降频 100ms tick，dt 钳制 0.05s；liquid_glass under_luma 含除法采样 mix 改 if/else（纯常量嵌套 mix 保留）；renderer-init 用 push_error_scope(Validation)+guard.pop() 捕获 wgpu 校验错误走 RendererFailed，DXC->FXC 重建前显式 drop mpv/zero-copy/renderer/GpuContext(Surface)；计时单次硬口径 t_first_glass_present/t_window_shown/t_ui_ready/t_first_video_present（boot::mark_once）。
- **验证**：check/test(18)/release 全绿（1 既有 warning）；Inno 覆盖安装（exe 11,509,760B，config 未碰）；同视频冷1（安装后首跑）t_first_glass 6518ms/t_window_shown 6602ms 无首视频帧（字体后台扫描 5.76s 同期），热2 t_first_glass 809/759ms、t_window_shown 850/791ms、t_first_video_present 1815/1685ms；主页 smoke 1584 帧/12s（Wait 驱动满帧流光），截图 shots/home-gemini-iter.png。
- **遗留**：未合并 main、未 push；冷1 异常慢待 Gemini 复核（DXC 缓存/字体扫描竞争嫌疑）。
## 2026-12-24 | Muse | `ai/muse/boot-optimize` performance wrap-up + install
- **验证**：cargo check/test --workspace 全绿（18 tests，1 个既有 font_boot warning）；release 绿；Inno 打包 dist/LiquidPlayer-Setup-1.0.0.exe（51,621,205B，含 DXC dll+licences）覆盖安装到 Local\Programs\LiquidPlayer（exe 11,498,496B + dxcompiler 22,462,304B + dxil 2,070,824B），config.json sha256 安装前后一致未碰。
- **计时**（安装版+DXC，同视频 2026-02-16 13-28-29.mp4）：冷1 shown_first_present 1011ms / 首视频帧 2717ms；热2 shown 1023/996ms / 首视频帧 2086/2046ms。主页 smoke 满帧流光（144Hz，约 1550 帧/12s 主页、播放页不抢）。
- **截图**：shots/home-flow-dark.png（PrintWindow，原生+深色，深底未洗白；2s 间隔两图 30,029px 变化证流光在动、幅度克制）。
- **遗留**：未合并 main、未 push；糖果主题流光未真机截图（不改用户 config），shader 已随 DXC 编译通过。
## 2026-12-24 | Muse | `ai/muse/boot-optimize` DXC crash root-cause + FXC isolation
- **根因**：不是崩溃挂死，是 `card_glass_pipeline`（及随后 `liquid_glass`）DXC 编译报 E_INVALIDARG 0x80070057，wgpu fatal panic 杀 renderer-init。探针二分定位：标量嵌套 `select(select(..),select(..),bool)` 让 naga 生成 DXC 拒绝的 HLSL（FXC 接受）；三处改等价 `mix(..,f32(bool))`（card_glass bright_damp、liquid_glass under_luma/candy_self_floor），探针与真机 DXC 均过。vendor dll 原是 v1.8.2505 与 README 钉的 v1.10.2611 不符，已换钉版（hash/签名与 README 一致，Valid/Microsoft）。
- **隔离**：GpuContext 记 dxc_active；RendererFailed 且 DXC 在用时进程内强制 `WGPU_DX12_COMPILER=fxc` 重建 GPU+renderer 一次（spawn_renderer 抽 helper 共用），FXC 再失败才退出。故意回退坏 shader 实测：DXC 失败→自动 FXC 重建→shown 4597ms、smoke 干净退出。
- **验证**：DXC 同视频 shown 1446/980/1083ms、首视频帧 3537/2019/2201ms（liquid_rust_new 229-449ms、pipeline_glass 119-204ms）；无 DXC(FXC) 主页 shown 3226/4338/4295ms（liquid_rust_new 1761-2465ms）。DXC 随包：.gitignore 忽略 dll/zip、iss skipifsourcedoesntexist 带 dll+三份 licence。
- **遗留**：未合并 main、未 push。
## 2026-12-24 | Muse | `ai/muse/boot-optimize` home full-rate flow
- **改动**：主页可见且非播放页时持续满帧重绘（about_to_wait Poll+request_redraw，render keep_animating 同步续帧；Occluded/最小化停，播放页不抢；swapchain AutoVsync/Fifo 即面板率上限、无人工限帧）。主题进光场 uniform：ambient extra.z=theme、acrylic bridge.w 打包 is_home+2*is_candy（merge 解包）；ambient 极光原生蓝白/糖果冰蓝薄荷樱花紫与封面色 62% 混，acrylic_prepare 光球改 Lissajous 漂移+对角 sheen、糖果分支冰蓝/樱花/薄荷，原生蓝白/钴蓝紫青；幅度克制、深色底保持深（merge 主页空玻璃 0.25 强度未动）。
- **验证**：cargo check --workspace 绿（1 个既有 font_boot warning），release 绿；主页 smoke 9s：shown_first_present 3335ms、rendered_frames=791（144Hz 面板，流光满帧实证）。
- **遗留**：未合并 main、未 push；糖果主题真机截图待性能收尾步一并验。
## 2026-12-23 | Muse | `ai/muse/boot-optimize` acrylic ghost fix
- **改动**：统一 `go_home()` 回主页路径（按钮/Tab/Esc）清 `active_play_idx`、`live_video_colors`、预览候选并抑制刚播项立即再预览，标题钉回 LiquidPlayer；新增 `has_live_video` 状态门控 ambient/zero-copy/预览卡；renderer `clear_live_video` 连 CPU 上传纹理一起清（不只 zero-copy ring）；预览卡 rect+scissor 裁剪（带单测）；`acrylic_merge` 用 bridge.w 区分主页（smoothstep 0.38–0.88）/播放页（0.10–0.55）阈值；主页 ambient 0.42 不拉高（预览时 0.48）。附 `LIQUID_DEMO_HOME_CYCLES` 程序化回归钩子。
- **验证**：check/test/release 全绿；播放↔主页 5 循环日志每轮 title="LiquidPlayer"、active=None、has_live=false；主页截图无残影；同一视频 shown 2818/2808/3049ms、首视频帧 3540/3293/3543ms。
- **遗留**：未合并 main、未 push。

## 2026-12-23 | Muse | `ai/muse/boot-optimize` white-window A+B+C
- **改动**：窗口 `with_visible(false)` 隐藏创建，显示前上 DWM 亚克力+圆角+主题；渲染器全部管线编译移后台线程（`LiquidRenderer::new_parts` 只吃 cloneable wgpu Device/Queue/targets），主线程泵消息；renderer 就绪后直接驱动首帧 present（隐藏窗收不到 RedrawRequested），真液态玻璃首帧 present 后才 show，1.5s 超时兜底防永不显示；FilesPicked 在 renderer 就绪前排队+show 后补焦点。
- **验证**：cargo check/test --workspace 全绿，release 同一视频 3 跑：shown_first_present 2874/3099/2981ms、首视频帧 3606/3587/3486ms，采样 Responding 全 True、无白闪路径（show 在 present 之后）。
- **遗留**：未合并 main、未 push；boot 日志并发写偶有行交错（诊断日志，非功能问题）。

## 2026-12-23 | Muse | `ai/muse/boot-optimize` step 1
- **改动**：DX12 编译器探测——exe 同目录/cwd 有 dxcompiler.dll 时显式 DynamicDxc，否则 Dx12Compiler::Auto（静态 DXC/PATH/FXC 自动回退，WGPU_DX12_COMPILER 可覆盖）；sweep/acrylic×2 管线懒编译（首次触发时编，resize 只重建已存在管线的 bind group）；Candy/HDR 启动不预编 liquid_rust、首次切原生 SDR 时懒编；liquid_glass/ui_overlay 两份 eval_vector_icon 太阳/齿轮三角循环改预计算方向常量。未碰 PipelineCache、未写死显卡厂商。
- **验证**：cargo check/test --workspace 全绿（含 DXC 探测单测），release 同一视频冷1热2：首帧 present 冷 3866 / 热 2779、2942ms，首视频帧 4900 / 3288、3565ms；Candy 首帧 1294ms、HDR(scRGB) 1327ms（liquid_rust 延后），Candy→原生 sweep 时懒编 liquid_rust 1641ms+sweep 48ms；本机无 dxcompiler.dll，日志确认 Auto/FXC 回退不崩。
- **遗留**：随包 dxcompiler.dll+dxil.dll 需发版时放入 exe 同目录即可自动启用（本机无 DLL 未能实测 DXC 路径）；未合并 main、未 push。
## 2026-12-23 | Muse | `ai/muse/boot-optimize` step 3
- **改动**：mpv 异步初始化——渲染器就绪立刻 request_redraw 出真液态玻璃首帧，首帧呈现后后台线程初始化 libmpv、经 UserEvent::MpvReady 挂回；带文件拉起先出真界面+玻璃转圈、就绪无缝 loadfile。未就绪操作排队（播放/字幕/音量/静音/倍速/暂停/seek/音轨/字幕轨/AV 设置），回主页取消排队播放，关窗后到达的引擎直接 drop 不挂回。附小修：first_video_frame_zero_copy 一次性标记。
- **验证**：cargo check/test --workspace 全绿，release 同一视频冷1热2：首帧 present 冷 2737ms / 热 2836、2971ms，mpv 就绪挂回 2935 / 3051、3259ms，首个 zero-copy 视频帧 3577 / 3426、3614ms，mpv_frame_gen=733 正常播放（基线热首帧 present 3109/3298ms、首视频帧 3384/3764ms）。
- **遗留**：liquid_rust 管线编译仍占首帧大头（step 1 处理 DXC/懒管线）；未合并 main、未 push。
## 2026-12-23 | Muse | `ai/muse/boot-optimize` step 2
- **改动**：字体定向加载——SystemParametersInfoW 取系统 UI 字体面名、注册表 Fonts 表解析文件，只加载该家族进空 fontdb；完整字库后台线程扫描、首帧后按帧预算增量合并并清文本缓存重排；定向失败回退同步全扫。不打包字体、不写死盘符/字体名。
- **验证**：cargo check/test --workspace 全绿，release 同一视频冷1热2：request_redraw 冷 4627ms / 热 3279、3456ms（基线冷 15266 / 热 2962、3169；冷为编译后首跑、系统缓存未清）；字体定向加载 2.5-5.4ms，后台合并 256 faces 完成，中文 UI 家族 Microsoft YaHei UI。
- **遗留**：mpv 仍同步初始化（step 3 处理）；未合并 main、未 push。
## 2026-12-23 Muse ai/muse/boot-timing
- 启动链全段 Instant 计时埋点（boot.rs x3，LIQUID_BOOT_LOG），release 实测冷15.3s/热3.0s到首帧请求；头号管线编译无缓存，冷字体扫描4.2s，mpv冷3.3s热0.17s。报告在 Muse workspace proactivity/liquid-boot-timing-20261223。
- 验证：release 编译通过，视频拉起播放 zero-copy 首帧确认。未合并 main。

## 2026-12-19 | Antigravity | `ai/antigravity/v0.2-polish` (merged into `main`)
- **改动**：① 修复二级菜单 `fs_downsample`/`fs_backdrop_blur` 黑板问题（保留预乘 Alpha + 13 点双环高斯模糊，极淡 scrim）；② 恢复并精修糖果主题（冰蓝/薄荷青/樱粉紫柔和棱镜边，去红噪块、去常驻爆闪、去奶糖发白，修 `"原生/糖果"` 对比度）；③ 启用 `image/ico` 内嵌任务栏图标并保留 `WS_SYSMENU`；④ 新增零依赖 `i18n.rs`（自动跟随系统首选语言切换中/英文，支持 `LIQUID_PLAYER_LANG` 覆盖）并全面接入 UI/弹窗/提示文案；⑤ 重写高颜值双语 `README.md` 与 `README_ZH.md`。
- **验证**：`cargo check --workspace` 与 `cargo test --workspace` 全绿（含新增 `i18n` 单测），实机 `--release` 验收通过。
- **下一步**：待用户确认后 `git push` 至 GitHub，并规划 `v0.2.0` 正式打包发版。

## 2026-12-19 | Antigravity | `ai/antigravity/v0.2-polish`
- **改动**：① 柔化 `acrylic_prepare`/`acrylic_merge` 虚拟光场并把 `card_glass` 卡片阴影改为带边界衰减的高斯阴影（消除方框裁边）；② 二级菜单（播放列表/设置/媒体详情）统一接入 `pass1d_secondary_backdrop_blur` 实时高斯模糊遮罩；③ 所有开关支持点击弹跳与拖拽切换，拖拽/按压增强 `liquid-rust` 折射与高光；④ 效率视图新增右键液态玻璃菜单（资源管理器定位 + `ffprobe` 媒体详细信息弹窗）。
- **验证**：`cargo check --workspace` 零错误零警告，`cargo test --workspace` 全绿（14 passed, 0 failed）。
- **下一步**：实机验收 `--release` 效果，确认后合入 `main`。

## 2026-12-18 | Gemini | `ai/gemini-web/v0.2-display-acrylic`
- **改动**：① `context.rs` 为 DX12 启用 DirectComposition（`DxgiFromVisual.with_env()`），打通 Win11 原生 DWM Acrylic 透明通道；② `present_mode` 优先 `Mailbox` + `desired_maximum_frame_latency = 1` + 动态读取 `monitor_hz`，解除帧率上限；③ `physics.rs` 升级为闭式解析阻尼弹簧（含 Apple `from_apple(duration, bounce)` 与 `launch_to` 启动弹簧）。
- **验证**：`cargo test --workspace` 全绿（14 passed, 0 failed，含 60/144/240/360Hz 帧率无关性与启动弹簧测试）；实机 `--smoke-test-ms 1500` 确认 `backend=DirectX 12, present_mode=Mailbox, alpha_mode=PreMultiplied, transparent_active=true, monitor_hz=Some(120.0)`。
- **下一步**：等用户实机看一眼真·亚克力透底手感后，在独立 Worktree 2（`ai/gemini-web/v0.2-glass-motion`）引入 `al1h3n/liquid-rust`、拆前景图标层并落地三层 UI 与全交互高级动效。

## 2026-12-18 | Gemini | `ai/gemini/work`
- **改动**：初始化多 AI 协作规范 `AGENTS.md` 与交接日志 `HANDOFF.md`，并在 `D:\projects\_worktrees\liquid-glass\gemini` 挂载独立 worktree（已通过目录联接复用主目录 `vendor/mpv/libmpv-2.dll`）。
- **状态**：未触碰 `main`（仍停留在 `v0.1.9` / `7f51b3e`）。
- **下一步**：等用户确认后可将 `AGENTS.md` 与 `HANDOFF.md` 合入 `main`，供所有 AI 自动继承。

