# SIGV Engineering Implementation Plan (v1.0)

> **当前阶段**：设计三部曲（`design-v1.0`）与技术架构蓝图（[ARCHITECTURE.md](./ARCHITECTURE.md)）已锁定，**尚未搭建代码骨架**。  
> **实施策略**：按「先测试沙盒 → 再无头核心 → 再自研渲染最小闭环 → 逐个解锁 8 表面 → Python 小组件运行时 → `sigv-settings` 前端选型与实装 → 目标机能效验收」分 8 个里程碑稳步推进，每一步都有明确的 KDE 嵌套 Niri / 虚拟沙盒验收门槛。

---

## 里程碑总览（M0 — M7）

| 里程碑 | 核心目标 | 验收硬指标（Exit Gate） |
|---|---|---|
| **M0** | Cargo Workspace 骨架 + 嵌套 Niri & 虚拟测试沙盒 | KDE 内一键拉起嵌套 `niri 26.04` 窗口；`dbus-run-session` + Python Mock Bus 与 `uv` `.venv` 跑通；`cargo check --workspace` 全绿 |
| **M1** | 无头核心域（`sigv-config` / `sigv-chroma` / `sigv-motion` / `sigv-ipc`） | Rust OKLCH 取色对比 Stage 1/2 `chroma-data.js` 通过 WCAG AAA 单元测试；`SIGV Expo` 曲线求解器通过零回弹与 JSON 导出测试；Niri IPC 在真嵌套 Niri 内收到工作区事件；Python Helper JSON-Lines 契约测试全过 |
| **M2** | `sigv-render` 0px Quad 管线 + `sigv-bar` 第一帧闭环 | 嵌套 Niri 26.04 内渲染真实 `sigv-bar`（Bottom/Top/Left 三边缘、`W4` 5 槽滑动游标视窗、单色发行版标、实时时钟、`ext-background-effect-v1` 模糊 + `1px` `--outline`）；**首次通过 Zero-Idle 硬断言（静置 3 秒 `frames == 0, wakeups == 0`）** |
| **M3** | 瞬态表面、动效时钟与中文输入（`sigv-osd` / `sigv-notify` / `sigv-launcher` + W4 滚轮滑移） | `sigv-render` 接入 `SIGV Expo` 活跃帧调度（完帧即归零静止）；补齐 `sigv-bar` **W4 鼠标滚轮/触控板防抖切位 + 160ms `ws-blade`/`ws-track` 同步滑移 + `enter-pos/neg` 编号进场与溢出计数按钮（对齐 `sim.js`）**；`sigv-osd` 48px 凹槽棱镜连按防闪烁与 >90% 过载；接管 D-Bus 桌面通知实现 `sigv-notify` 栈与 FLIP 补位；`sigv-launcher` 接通 `zwp_text_input_v3`（Fcitx5 中文输入实测可用）、应用模糊搜、`>` Niri IPC 与 `=` 计算器 |
| **M4** | 核心交互浮层与实时音视（`sigv-control` / `sigv-media` / `sigv-tray` / `sigv-inbox`） | `sigv-control` C2 Bento + 42px 推子 + Zero-Poll CPU/MEM 示波（关闭即停采样）+ NM/BlueZ/UPower 联调；`sigv-media` 专辑独立 OKLCH 取色 + PipeWire 32 频段 FFT（暂停/关闭瞬间零唤醒）；`sigv-tray` T2 SNI 托盘；`sigv-inbox` 周/月展开日历与通知收件箱 |
| **M5** | Python 辅助脚本与 `sigv-widget-*` 扩展运行时 | 实装首批官方 Python Helper（Open-Meteo 天气、CalDAV 日程、歌词、自定义小组件模板）；验证 `visibility` 遮挡休眠与崩溃退避重启；跑通全量虚拟沙盒回归套件 |
| **M6** | `sigv-settings` 前端拍板与 11 域控制中心实装 | 基于 M0–M5 实战反馈拍板 `sigv-settings` 前端（`Slint` / `iced` / 自研）；按 [SETTINGS_SPEC.md](../design/SETTINGS_SPEC.md) 落地三段式工作台、11 大域、`Ctrl+K` 检索、多屏 Niri KDL 同步、`CONFIG DIFF` 与 `xdg-desktop-portal`（`ashpd`）文件选框/深浅色极性联动 |
| **M7** | 目标新机能效实测与发布收口 | 目标机真机实测 `intel_gpu_top` / `powertop`（验证静止 RC6 深度休眠与核显低温）；`systemd --user` 单元、Niri `config.kdl` + `niri-portals.conf`（`xdg-desktop-portal`）集成文档与 Arch `PKGBUILD` |

---

## 细化执行节奏（优先启动区：M0 → M2）

### M0：Workspace 骨架与虚拟测试沙盒（零 UI 风险起步）
1. 初始化根 `Cargo.toml`（Workspace 成员 9 个 crate，统一 `workspace.dependencies`、`edition = "2024"` 或 `2021` 与严格 clippy 规则）；
2. 建立 `dev/` 开发测试基础设施：
   - `dev/niri-dev.kdl`：专供 KDE 嵌套窗口运行的精简 Niri 26.04 配置（1920×1080 窗口、`layer-rule` 模糊、防冲突 `Alt` 键位）；
   - `dev/run-nested-niri.sh` & `dev/reload-daemon.sh`：一键拉起嵌套 Niri + 捕获 `WAYLAND_DISPLAY` / `NIRI_SOCKET` + 秒级热替换 `sigv-daemon`；
   - `dev/sandbox.sh`：隔离 `/tmp/sigv-dev-XXXX` 配置与运行时目录 + 启动 `dbus-run-session`；
   - `dev/mock-bus/`（由 `uv` 管理 `.venv`）：基于 `dbus-next` 的虚拟 MPRIS2 / UPower / NM / BlueZ / SNI / Notify 服务 + `dev/sigv-dev.py` 场景注入器；
   - `helpers/pyproject.toml`：建立受管 Python 辅助脚本环境与最小心跳测试脚本 `helpers/ping_widget.py`。

### M1：无头核心 Crates（先写逻辑与单测，再接像素）
1. `sigv-config`：定义 `theme.toml`、`bar.toml`、`controls.toml`、`motion.toml`、`widgets.toml` Schema、`niri/config.kdl` 解析与热重载监控；
2. `sigv-chroma`：纯 Rust 72-bin OKLCH 提取 + WCAG AAA 对比度求解，直接拿本地 `Wallpapers/` 6 张极端基准图跑基准测试（断言耗时 `<20ms` 且对比度达标）；
3. `sigv-motion`：实现 `SIGV Expo`（`0.08, 0.57, 0.27, 1.00` / `0.53, 0.00, 0.99, 0.36`）求解、时间轴与 Zero-Idle 活跃计数；
4. `sigv-ipc`：实现真 `NiriBackend`、`MockCompositorBackend`、CLI Socket 与 Python JSON-Lines 服务端，跑通 `dev/verify_harness.py` 首批协议与休眠断言。

### M2：`sigv-render` 首帧与 `sigv-bar` 实机点亮
1. 搭建 `sctk + calloop + wgpu` 35 行 `quad.wgsl` 管线 + 声明式 `Element → taffy → PaintList/HitList` 布局引擎（含 `cosmic-text` 测量缓存与 Edge-Snapping 像素对齐）+ `resvg` 图标图集；
2. 接入 `zwlr_layer_shell_v1`、`ext_background_effect_v1`（Niri 26.04 模糊）与 `wp_fractional_scale_v1`；
3. 在 KDE 嵌套 Niri 窗口内点亮完整 `sigv-bar`（`W4` 5 槽滑动游标视窗、发行版单色标、底/顶/左三边缘热切、真实壁纸 OKLCH 换色、`sigv-cli` 远程控制）；
4. 接入 `--metrics-sock`，在嵌套 Niri 内首次跑过 **Zero-Idle 硬断言**，确立后续 7 个浮层的性能护栏。

---

## 当前状态与下一步

- **已完成**：
  - Design Phase v1.0 全锁版（Git tag `design-v1.0`）
  - 技术架构蓝图 [ARCHITECTURE.md](./ARCHITECTURE.md)（含布局引擎、极简输入法闭环与 `xdg-desktop-portal` 规范）
  - **M0（Workspace 骨架 + KDE 嵌套 Niri & 虚拟测试沙盒）**：9-crate Cargo Workspace、`dev/niri-dev.kdl`、隔离沙盒与私有 D-Bus Mock 集群、`helpers/.venv` + 自动化契约/Zero-Idle 校验全通过
  - **M1（无头核心 Crates）**：`sigv-chroma`（纯 Rust 72-bin OKLCH + WCAG AAA 锁档 + 魔数格式嗅探，6 张真实 4K/24MP 基准壁纸实测 3.35–4.70ms）、`sigv-motion`（4 套 Stage 2 人格 + 零回弹贝塞尔求解器 + `motion-tokens.json`）、`sigv-config`（6 份模块化 TOML + 原子落盘 + 叶节点 Diff + Niri KDL 检查 + Linux `inotify` 零轮询监听）、`sigv-ipc`（真 `NiriBackend` Socket + `EventStream` 零轮询线程并接入 `sigv-daemon`/`sigv` CLI）
  - **M2（`sigv-render` 0px Instanced Quad 引擎 + 1:1 `sigv-bar` 与内置 `wl_shm` 壁纸实机点亮）**：64 行 `quad.wgsl` 批处理管线（Wayland 非 sRGB 预乘保障深浅色毛玻璃一致性）、R8/RGBA 双纹理图集（`cosmic-text` + `resvg`）、声明式 `Element → taffy → PaintList/HitList` 布局与 Edge-Snapping、`zwlr_layer_shell_v1` + `ext_background_effect_v1` 模糊 + `wp_fractional_scale_v1` + `wp_viewporter` + Zero-Idle 帧闸门、后台单次解码异步壁纸工作线程 + `wl_shm` 静态 `Layer::Background`（`builtin | awww | none`）、1:1 锁版 `sigv-bar`（Bottom/Top/Left 三边缘、真 W4 徕卡游标尺与滚轮基础切位、`sigv theme` / `sigv bar` 瞬切 CLI；嵌套 Niri 26.04 实测静置 3 秒 Δframes=0、wakeups=0）
  - **M3（瞬态表面、`SIGV Expo` 活跃动效时钟、W4 滚轮滑移、D-Bus 通知与 Fcitx5 中文输入）**：`sigv-render` 扩展多表面按需惰性创建/销毁（退出完帧即释放 GPU Swapchain 与 VRAM）、GPU Scissor 90° `Slide + Clip Curtain` + Wayland `ext_background_effect_v1` 模糊区逐帧交集同步裁切、`layout_dirty`/`paint_dirty` 动画零重排缓存、`wl_surface::frame` 活跃动画时钟、`get_keyboard_with_repeat` + `zwp_text_input_v3`（Fcitx5 预编辑下划线与光标坐标跟随实机验收通过）与严格先 GPU 后 `wl_display` 析构顺序；`sigv-bar` 落地 `W4` 140ms 滚轮防抖、160ms 刀锋滑移与动态工作区追加槽位重锚；实装 `sigv-osd`（48px 3-Quad 凹槽棱镜、95ms 追踪、1400ms 自动消隐、>90% 过载与 `MUTE`）、`sigv-notify`（原生 `zbus 5` `org.freedesktop.Notifications` D-Bus 守护、实时衰减 `2px` 进度条、悬停暂停 Zero-Idle、逐卡进退场 + FLIP 补位与动态 `blur_rects`）、`sigv-launcher`（固定 `TopCenter 640×468` 四模式命令舱、`.desktop` 中英检索、`>` Niri IPC、递归下降 `=` 计算器）；25/25 单测 + 隔离沙盒 4/4 + 嵌套 Niri 26.04 & Fcitx5 中文输入全验收通过
  - **M4（全 8 表面闭环：`sigv-control` / `sigv-media` / `sigv-tray` / `sigv-inbox` 与事件驱动 `sigv-sys`）**：`sigv-sys` 落地零轮询 `/proc/stat`+`/proc/meminfo` 按需采样（仅展开控制中心时 1Hz 采集，收起零唤醒）、`wpctl`/`brightnessctl` 隔离安全桥接与 `zbus 5` 事件驱动 D-Bus 客户端（`UPower`/`NetworkManager`/`BlueZ`/`StatusNotifierWatcher`/`MPRIS2`，严格 `Type::Signal` 过滤 + 快照 Diff 防重绘风暴）；`sigv-render` 新增 `RgbaImage` 图集、`bg_canvas`/`bg_image` 背景层、`ShapeCache` 文本排版缓存、缓存式模糊/输入区同步（Matte 模式显式提交空 `wl_region` 阻止 Niri 回退全图模糊）、`PointerDrag` 拖拽与四层 0px 光标原点快门点击动效；实装 1:1 Stage 2 `sigv-control`（紧凑 `396×496` C2 Bento + 全幅 `42px` 凹槽推子 + 全幅 16×16 网格 CPU/MEM 示波器 + 6 色 OKLCH 切换）、`sigv-media`（M1 Per-Track Album Chroma 独立专辑取色 + 全幅 `388×220` 封面角标浮叠 + 边缘对齐 32 频段频谱 + Shuffle/Repeat）、`sigv-tray`（15px 线框 SVG 横条）、`sigv-inbox`（气温柱状图+日照轨+昼夜图标、固定防闪层 + 200ms 周/月卷帘、动态贴合高度与 2px 滚动条像素级滚动、点击信号刀锋与微交错级联取消动效）、`sigv-notify` 固定高度零 swapchain 重建与 `sigv-bar` 精确中轴居中媒体胶囊；31/31 单测 + 4/4 隔离沙盒 + 嵌套 Niri 26.04 实机全验收通过
  - **M5（Python 官方 Helper 与 `sigv-widget-*` 扩展运行时）**：实装零轮询阻塞监督器 `HelperSupervisor`（按需拉起 `helpers/.venv` 脚本、指数退避重启、健康运行 ≥30s 复位计数、达上限熔断并弹 `Critical` `sigv-notify` 告警、64KiB 消息长度护栏与自动可见性/工作区遮挡休眠广播）；实装动态 `sigv-widget-*` Wayland Layer-Shell 宿主（0px 建筑卡片、2px 信号刀锋、进度轨与可点击动作回传 `DaemonToHelper::Action`）；升级 `sigv-inbox` 接入实时 `inbox.weather` 天气流与 `inbox.agenda` 日程圆点 + `.cal-slot` 底部日程条与 `+` 快捷新增按钮；交付增强版零依赖 SDK (`helpers/sigv_helper.py`) 及 4 个官方 Helper（`weather_openmeteo.py`、`agenda_local.py`、`lyrics_widget.py`、`custom_widget_template.py`）；35/35 单测 + 6/6 全量隔离沙盒回归（含自动拉起、遮挡休眠、崩溃指数退避熔断告警与 Zero-Idle）全通过
  - **Design Freeze v2.0 + `sigv-render` v2 设计框架基座（Git tag `design-v2.0` + v2 Framework Checkpoint）**：锁定 [LANGUAGE_V2.md](../design/LANGUAGE_V2.md)、[SURFACES_V2.md](../design/SURFACES_V2.md) 与 [design/v2-lab/index.html](../design/v2-lab/index.html)；在 `crates/sigv-render` 落地 `128×128` 静态 R8 矿物颗粒着色器（`quad.wgsl` `mode = 3`）、6 套英雄时钟字体预设（`DisplayFontPreset`，默认 `01 · Editorial Serif`）、统一 `V2Tokens` / `V2Metrics`、可复用建筑组件库 `kit.rs`（`surface_frame`、`4px` 微角标、`7px +` 准星、`▪ ▪ ■`、摩斯刻度、`hairline_row`、`switch_0px`、`seg_rail`、`recessed_fader_42`、`pixel_aperture_artwork`）、全局 `Concept 03 · Offset Wireframe Snap` 机械点击状态机，以及无头离屏 `wgpu` PNG 自检渲染器（`snapshot.rs`）；37/37 单测 + Dark/Light 离屏 PNG 视觉复检 + Release 构建 + 6/6 隔离沙盒回归全通过
- **下一步**：完整接力路线与分阶段任务已写入 [V2_HANDOFF.md](./V2_HANDOFF.md)；上下文压缩（`/compact`）后直接从 **v2 Phase 1（Floating `sigv-bar` Form A/B + 6 浮层 v1→v2 对齐）** 继续推进。
