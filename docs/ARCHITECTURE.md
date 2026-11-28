# SIGV Systems & Rendering Architecture (v1.0)

> **Status**: Architecture Baseline v1.0（基于 `design-v1.0` 全三阶段锁版规格制定）  
> **Target Environment**: Linux · Wayland · **Niri 26.04+**（原生支持 `ext-background-effect-v1` 背景模糊）  
> **Verified Dev Toolchain**: `rustc 1.98.1` · `cargo 1.98.1` · `niri 26.04 (8ed0da4)` · `Python 3.14.10` · `uv 0.13.9` · `libpipewire-0.3 1.6.12` · `wayland-client 1.26.0` · `fontconfig 2.18.4` · `xkbcommon 1.13.2` · `dbus-run-session`

---

## 1. 总体架构决策与五大工程铁律

SIGV 采用 **「共享无头 Rust 核心 + 分层混用 UI + 事件驱动 Python 辅助脚本」** 架构（方案 ④ + `sigv-settings` 前端延后决策方案 A）：

1. **Headless Core Crates（渲染无关核心域）**：配置治理、OKLCH 动态取色、Win8 非线性动效求解、Niri/CLI/Python IPC、D-Bus 与 PipeWire 系统总线全部下沉为纯 Rust 无头库，零 GUI 依赖、可独立单元测试。
2. **常驻 Shell 守护进程（`sigv-daemon`）**：托管 8 大已定档 `wlr-layer-shell` 表面及未来 `sigv-widget-*` 小组件。采用 **极简自研渲染管线（`sctk + calloop + wgpu 纯 0px Instanced Quad + taffy + cosmic-text + resvg`）**，追求最低常驻内存、100% Wayland/Niri 协议掌控与极限核显能效。
3. **独立按需配置进程（`sigv-settings`）**：平时不常驻（0 内存），打开时直接复用同一套无头 Core Crates。**前端框架选型延后至核心域与常驻 8 层跑通后拍板**（首选候选 `Slint`，备选 `iced` 或复用自研组件层）。
4. **Python 事件驱动辅助层（`helpers/`）**：通过受管 `uv` 虚拟环境与 Unix Socket JSON-Lines 协议接入，承担长尾外部生态（天气、CalDAV/农历、歌词、自定义小组件），绝不承担热路径渲染或盲轮询。

### 五大不可违背的工程铁律
- **【Zero-Idle RC6 铁律】**：无动效、无活跃音视流时，禁止请求 `wl_surface::frame` 且禁止提交 Swapchain，确保 iGPU 立即回落 RC6 深度休眠（**0.0% 静止 GPU · 0 wakeups/s**）。
- **【Surface 懒生命周期铁律】**：桌面静止时仅常驻 1 个 `38px` 高的 `sigv-bar` GPU 表面；`sigv-control` / `sigv-inbox` / `sigv-media` / `sigv-tray` / `sigv-launcher` / `sigv-osd` / `sigv-notify` 均在关闭（unmap）时销毁对应 GPU Surface 释放显存。
- **【0px 纯 Quad 与物理像素对齐】**：全局 `border-radius: 0` 消除圆角 SDF 与矢量光栅化负担，所有图元坐标按物理像素取整（`x.round()`），杜绝小数缩放边缘发虚。
- **【Map/Page-Scoped 零轮询】**：`/proc` 遥测仅在 `sigv-control` 展开时轮询；PipeWire 32 频段 FFT 仅在 `sigv-media` 展开且 MPRIS2 为 `Playing` 时开启音频捕获流；暂停或关闭瞬间断开流与定时器。
- **【辅助脚本故障隔离】**：Python 脚本崩溃、阻塞或输出畸形 JSON 绝不允许影响 `sigv-daemon` 主循环，由守护进程做超时熔断、退避重启与可见性休眠调度。

---

## 2. Cargo Workspace 与模块拓扑

```mermaid
flowchart TD
    subgraph CORE["Headless Core Crates (UI-Agnostic)"]
        CFG["sigv-config (TOML + Niri KDL + inotify)"]
        CHR["sigv-chroma (72-bin OKLCH + WCAG Lock)"]
        MOT["sigv-motion (SIGV Expo Bezier + Zero-Idle)"]
        IPC["sigv-ipc (Niri Socket + CLI + Python JSONL)"]
        SYS["sigv-sys (zbus D-Bus + PipeWire FFT + /proc)"]
    end

    subgraph RENDER["Minimal Quad Engine"]
        REN["sigv-render (sctk + calloop + wgpu Quad + taffy + cosmic-text + resvg)"]
    end

    subgraph BINS["Binaries & Plugins"]
        DMN["sigv-daemon (8 Layer-Shell Surfaces + sigv-widget-*)"]
        CLI["sigv (CLI Client)"]
        SET["sigv-settings (On-Demand Control Center — UI TBD)"]
        PY["helpers/ (Python 3.14 + uv .venv Plugins)"]
    end

    DMN --> REN
    DMN --> CFG
    DMN --> CHR
    DMN --> MOT
    DMN --> IPC
    DMN --> SYS

    REN --> CHR
    REN --> MOT

    SET --> CFG
    SET --> CHR
    SET --> MOT
    SET --> IPC
    SET --> SYS

    CLI --> IPC
    PY <-->|"Unix Socket JSON-Lines"| IPC
```

### 目录与 Crate 职责规划

| 路径 | 职责边界 | 核心依赖方向 |
|---|---|---|
| `crates/sigv-config` | `~/.config/sigv/*.toml`（6 份模块化配置）与 `~/.config/niri/config.kdl` 读写、叶节点 Diff、默认值复位、`inotify` 热重载 | `serde`, `toml`, `kdl`, `notify` |
| `crates/sigv-chroma` | 纯 Rust 72-bin OKLCH 壁纸/专辑 6 色提取、暖中性去泥化、最差模糊背景 WCAG 锁档（≥7:1 AAA）、5 套候选方案与 `chroma-tokens.json` 导入导出 | `image`, `palette` (或自写轻量 sRGB↔OKLCH), `serde_json` |
| `crates/sigv-motion` | `SIGV Expo`（`200ms/155ms`）等 4 套人格预设、`y ∈ [0,1]` 严格零回弹 Cubic-Bezier 求解器、轴向位移/裁切幕帘、微交错调度与 Zero-Idle 活跃计数 | 零重依赖（纯数学 + `std::time::Instant`） |
| `crates/sigv-ipc` | Niri IPC Socket 客户端（事件流 + 动作发送 + **`CompositorBackend` Trait 与 `--mock-niri` 实现**）、CLI 控制协议、Python Helper 双向 JSON-Lines 协议 | `serde`, `serde_json`, Unix Domain Socket |
| `crates/sigv-sys` | 统一系统抽象：D-Bus（Notifications / MPRIS2 / SNI Tray / NetworkManager / BlueZ / UPower / PowerProfiles）、PipeWire 音量与按需 32 频段 FFT、Zero-Poll `/proc` | `zbus`, `pipewire`, `rustfft`, `tokio` (后台异步桥) |
| `crates/sigv-render` | 极简 0px 渲染内核：`sctk + calloop`、35 行 WGSL Instanced Quad 管线、`taffy` 布局、`cosmic-text` + `swash` 文字图集、`resvg` 图标缓存、Wayland 协议封装 | `smithay-client-toolkit`, `calloop`, `wgpu`, `taffy`, `cosmic-text`, `resvg`, `wayland-protocols` |
| `crates/sigv-daemon` | 单进程常驻守护进程：驱动 8 大锁定表面 + 未来 `sigv-widget-*`、管理生命周期懒建/销毁与 Zero-Idle 监控指标 | 聚合 `sigv-render` + 全部 Core Crates |
| `crates/sigv-cli` | 极速轻量 CLI（`sigv toggle control`、`sigv osd vol +5`、`sigv chroma set <img >`、`sigv status`、`sigv reload`），纯 Unix Socket 无 GPU 依赖，启动 `<5ms` | `clap`, `sigv-ipc` |
| `crates/sigv-settings` | 独立按需桌面控制中心（先建接口边界占位，M6 依据实战体验选定 `Slint` / `iced` / 自研前端） | 消费全部 Core Crates |
| `helpers/` | 受管 `uv` Python 辅助脚本（Open-Meteo 天气、CalDAV 日程、歌词、自定义小组件模板） | `pyproject.toml`, `helpers/.venv` |
| `dev/` | KDE 嵌套 Niri 启动脚手架、隔离运行时沙盒、私有 D-Bus Mock 服务集群与自动化回归校验 | `niri-dev.kdl`, `run-nested-niri.sh`, `mock-bus/` |

---

## 3. 极简 0px 渲染内核（`sigv-render`）

### 3.1 为什么砍掉 `vello` 与圆角 SDF？
SIGV v1.0 锁定了**全局绝对 `0px` 直角**，全套界面（含 42px 三区凹槽推子、2px 垂直信号刀锋、1px `--outline`、16×16px 正交标尺线、24 柱 CPU 示波、24 格内存矩阵、32 频段 FFT 柱体 + 2px 峰值帽）**100% 由轴对齐矩形构成**。

因此 `sigv-render` 无需重型 Compute Shader 矢量引擎，仅需 **1 条极简 `wgpu` Instanced Quad 渲染管线（`quad.wgsl`）** 支持 4 类批处理图元：
1. **Solid / Alpha Quad**：实色块、四阶色阶分域、`1px` 边线、`2px` 信号刀锋、刻度线与柱状图（预乘线性 RGBA）。
2. **Clip Rect / GPU Scissor**：原生硬件 Scissor 裁切，零额外 Pass 即可实现 90° `Slide + Clip Curtain` 幕帘展开与内部滚动裁切。
3. **Glyph Atlas Quad**：由 `cosmic-text` + `swash` 按需光栅化至 R8/RGBA8 图集纹理，原生支持 `IBM Plex Sans (ExtraLight 200 / Medium 500)`、`IBM Plex Mono (tnum)`、`Symbols Nerd Font (U+F300..U+F375)` 与 `Noto Sans CJK SC` 混排回退。
4. **Image / Icon Quad**：专辑封面、通知缩略图、托盘图标与 `resvg` 离线按当前缩放倍率光栅化一次的 1.5px 几何直角 SVG 图标（存入共享纹理图集）。

单个复杂表面（如 `sigv-control` 或 `sigv-media`）在单次 Render Pass 中仅需 **1–3 次 Instanced Draw Call** 即可完成全部绘制，GPU 单帧耗时 `<0.3ms`。

### 3.2 布局引擎与交互管线（`Element` → `taffy` → `PaintList / HitList`）
为避免手写坐标维护噩梦与浏览器级 Retained DOM 的过度复杂，`sigv-render` 采用**按脏触发的声明式布局管线**（约 400–600 行核心骨架），与 Stage 1–3 的 CSS Flexbox/Grid 规格 1:1 映射：

1. **声明式 Builder 与按脏重建**：
   - 提供轻量链式 Builder（`row()` / `col()` / `grid()` / `text()` / `canvas()` / `spacer()`），界面代码可按设计稿结构直接表达，无需裸调 `taffy.new_leaf` 样板代码；
   - 仅当某个表面被标为 `dirty_layout`（状态变更或尺寸更新）时，才为**该单个表面**重建声明式节点树并调用 `taffy` 解算（单表面 20–120 节点耗时 `<50 µs`）；静止时零布局开销，纯 Hover 变色则跳过 `taffy` 直接重刷 Quad。
2. **`taffy` × `cosmic-text` 测量缓存 & 高频图元隔离**：
   - 文本叶子通过 `taffy.compute_layout_with_measure` 接入 `cosmic_text::Buffer` 测量折行与截断（容器默认 `min_width: 0` 防止长文本溢出），并在测量阶段缓存已 shape 好的 `Buffer` 供 Paint 阶段直接复用，杜绝重复排版；
   - 32 频段 FFT、24 柱 CPU 示波、24 格内存矩阵、三区 `.mfader` 刻度线等高频/密集图元不拆入 `taffy` 树，而是以单个 `Canvas` 叶子让 `taffy` 计算外接 `Rect`，Paint 时直接循环推 Instanced Quad（60fps FFT 期间零 layout 重算）。
3. **动态高度与动效期零 Swapchain 重建**：
   - `sigv-bar` 采用合成器 `configure` 传入的确定尺寸；动态高度浮层（`sigv-control`、`sigv-inbox` 周/月日历、`sigv-notify`）以 `(Definite(w), MaxContent)` 解算真实高度并 clamp 到屏幕可用区（超出则启用内部 `scroll_y`），尺寸变化时再调 `layer_surface.set_size`；
   - `200ms / 155ms` 的 `Slide + Clip Curtain` 动效期间**不逐帧改窗口尺寸**，而是按最终目标尺寸建好 Surface，仅每帧更新顶点轴向位移与 GPU 硬件 Scissor 裁切框。
4. **三边缘参数化镜像（`EdgeSpec`）**：
   - `Bottom / Top / Left 48px` 由统一 `EdgeSpec` 驱动：`Left` 模式下 `sigv-bar` 根容器自动将 `Row` 翻为 `Column`、`border_top` 映为 `border_right`，浮层锚点、轴向位移与 90° 裁切方向自动镜像，避免维护三套布局代码。
5. **边界物理像素对齐（Edge-Snapping）**：
   - `taffy` 全程使用逻辑像素（`f32`）解算，进 GPU 前对矩形左右/上下边界做端点取整：`px0 = (x * s).round()`、`px1 = ((x + w) * s).round()`、`pw = px1 - px0`，彻底消除 1.25× / 1.5× 小数缩放下相邻 0px 直角块之间的 1 物理像素裂缝；`1px` `--outline` 与 `2px` 刀锋保底 `max(1.0, (thick * s).round())`。
6. **单趟产出 `PaintList + HitList` 与指针捕获**：
   - 布局完成后单次前序遍历产出绘制指令表 `PaintList` 与交互命中表 `HitList`（携带稳定 `WidgetId`、`Rect` 与祖先 `ClipRect`）；
   - 点击/Hover 逆序扫描 `HitList` 命中；三区 `.mfader` 推子按下 `.mf-track` 时锁定 `captured_drag = Some((id, track_rect))`，拖出轨道外依然精确按 `(pointer_x - track.x) / track.w` 1:1 映射。

### 3.3 Wayland / Niri 协议栈
基于 `smithay-client-toolkit`（`sctk`）+ `calloop` 单主线程事件循环（所有后台总线通过 `calloop::channel` 投递状态差分）：

| 协议 | 用途 | 关键实现细节 |
|---|---|---|
| `zwlr_layer_shell_v1` | 8 大 Shell 表面与 `sigv-widget-*` 挂载 | `sigv-bar` 设 exclusive zone（38px/48px）；浮层设 `Overlay`/`Top` 层；独立桌面小组件挂 `Background` 层 |
| `ext_background_effect_v1` | **Niri 26.04 原生背景模糊** | 通过 `wayland-scanner` 生成/启用协议绑定，在表面 mapped 时声明矩形 blur region；与用户 `niri/config.kdl` `layer-rule` 协同并在 `matte` 模式下即时撤销 |
| `wp_fractional_scale_v1` + `wp_viewporter` | 高清分数缩放（1.25× / 1.5× / 1.75× / 2×） | 缓冲区按 `ceil(logical * scale)` 分配物理像素，渲染顶点与 `1px`/`2px` 刀锋严格按物理像素对齐 |
| `zwp_text_input_v3` | **Fcitx5 中文输入法原生支持** | M3 阶段在 `sigv-launcher` 落地极简 ~200 行单行输入闭环（`preedit` / `commit` / `done` 原子提交 + `set_cursor_rectangle` 候选框跟随 + `unicode-segmentation` 安全退格 + 静态不闪烁 `2px` 刀锋光标） |
| `wl_surface::frame` | **Zero-Idle 帧驱动闸门** | 仅当 `MotionClock::has_active()` 或存在活跃高频可视化（如播放中的 FFT）时请求下一帧回调；结束帧落定后立即停表 |

### 3.4 `xdg-desktop-portal` 协同与沙盒隔离注意项
在 Niri Wayland 环境下，Shell 与 `xdg-desktop-portal` 的协同直接影响应用深浅色同步、文件选择器与录屏能力：
- **极性联动（Dark / Light）**：SIGV 切换深浅色主题时，通过 `gsettings`（`org.gnome.desktop.interface color-scheme`）或配置通道同步通知 `xdg-desktop-portal-gtk` 广播 `org.freedesktop.appearance.color-scheme`（`1` = `prefer-dark`、`2` = `prefer-light`），保证 GTK / Qt / Electron / 浏览器应用随 SIGV 即时切换极性。
- **原生文件选框与外链打开（`ashpd`）**：`sigv-settings` 选本地壁纸、导入/导出 `chroma-tokens.json` / `motion-tokens.json` 与打开外部链接统一走 `org.freedesktop.portal.FileChooser` / `OpenURI`（零 GTK 依赖，自动适配桌面门户后端）。
- **Niri 门户分流与生产部署**：目标机文档（M7）明确提供 `~/.config/xdg-desktop-portal/niri-portals.conf` 推荐配置（`ScreenCast` / `Screenshot` 走 `gnome`，`FileChooser` / `Settings` 走 `gtk`，并确认 `XDG_CURRENT_DESKTOP=niri` 与 `WAYLAND_DISPLAY` 导入 `systemd --user` / D-Bus 激活环境）。
- **KDE 宿主机隔离红线**：`dev/sandbox.sh` 与嵌套 Niri 调试环境必须通过独立 `dbus-run-session` 与临时 `XDG_CONFIG_HOME` 隔离，**禁止覆盖宿主机 KDE 的 `xdg-desktop-portal-kde` 进程与全局 `gsettings` 状态**。

---

## 4. 关键子系统设计

### 4.1 动态色彩引擎（`sigv-chroma`）
- 忠实移植并加速 Stage 1/2 已验证的 `extract_chroma.py` / `chroma-live.js` 算法：
  - 下采样至 `160×90` → 线性 RGB 转 OKLCH → 72-bin 色相显著度聚类 → 暖中性去泥化 → 针对最差半透模糊背景（纯白/纯黑透底）求解 Tone 锁定 **WCAG AAA（≥7:1 主文本对比度）**；
  - 输出 6 色语义色板（`sig-vivid / sig-soft / sig-secondary / sig-tertiary / surface-base / surface-elevated`）+ 5 组方案（`VIVID / ADJACENT / INDUSTRIAL / OBSIDIAN / CHALK`）。
- 4K 壁纸后台线程求解目标耗时 **`<15ms`**，与 `sigv-media` 专辑封面共享同一求解器但保持独立局部色域。

### 4.2 非线性动效引擎（`sigv-motion`）
- 内置 Stage 2 实测锁定的 4 套人格（默认 **`SIGV Expo`**：Enter `cubic-bezier(0.08, 0.57, 0.27, 1.00)` `200ms` / Exit `cubic-bezier(0.53, 0.00, 0.99, 0.36)` `155ms`，强制校验 `y1, y2 ∈ [0.0, 1.0]` 杜绝回弹）。
- 统一管理轴向位移（自动随 `Bottom / Top / Left` 镜像）、90° Scissor 幕帘进度、封顶 ≤`60ms` 微交错、`160ms` 信号刀锋滑移、`115/85/95ms` OSD 棱镜追踪，并支持 `Zero Motion (0ms)` 与全局慢放调试倍率。

### 4.3 系统总线与 PipeWire 32 频段 FFT（`sigv-sys`）
- **D-Bus（`zbus`）**：运行在独立轻量 `tokio` 运行时线程，订阅属性变更信号（Zero-Poll），将精简强类型事件通过 `calloop::channel` 推送到 UI 主线程：
  - `org.freedesktop.Notifications`（`sigv-notify` + `sigv-inbox` 历史）
  - `org.mpris.MediaPlayer2`（多播放器优先级切换、播放状态、位置与封面）
  - `org.kde.StatusNotifierWatcher` + `DBusMenu`（`sigv-bar` 常驻托盘 + `sigv-tray` 展开条）
  - `NetworkManager` / `BlueZ` / `UPower` / `PowerProfiles`
- **PipeWire 音频与 FFT**：
  - 独立 PipeWire `MainLoop` 线程同时管理默认 Sink/Source 音量、分应用节点列表与静音态；
  - 32 频段 FFT 捕获流默认处于**断开/非激活态**；仅当 `sigv-media` 处于 `mapped` 且 MPRIS2 为 `Playing` 时激活 monitor stream，每帧做 1024 点 Hann 窗 `rustfft` → 32 对数频段映射 + 重力峰值帽衰减 → 通过无锁双缓冲原子发布给渲染线程。一暂停或关闭立刻 `stream.set_active(false)` 并归零。
- **Niri IPC 抽象（`CompositorBackend` Trait）**：
  - `NiriBackend`：连接 `$NIRI_SOCKET` 监听 `EventStream`（工作区、列/窗口焦点、显示器拓扑），驱动 `W4` 5 槽滑动游标视窗与 Launcher `>` 指令；
  - `MockCompositorBackend`：当无 `NIRI_SOCKET` 或显式传入 `--mock-niri` 时启用，支持 CLI 动态注入模拟工作区/窗口，便于在 KDE 桌面或 CI 环境下独立调试。

### 4.4 Rust ↔ Python 辅助脚本与小组件协议
- **环境隔离**：`helpers/pyproject.toml` + `uv sync` 生成项目内专属 `helpers/.venv`，`sigv-daemon` 通过配置项（默认 `helpers/.venv/bin/python`）拉起脚本，绝不依赖系统全局 Python 包。
- **通信协议**：**JSON-Lines over Unix Domain Socket**（`$SIGV_RUNTIME_DIR/widgets.sock`）：
  ```jsonc
  // Helper -> Daemon: 注册数据源与槽位归属
  {"type":"register","id":"weather-openmeteo","slot":"inbox.weather","capabilities":["push"]}
  // Helper -> Daemon: 事件驱动推送状态（仅变更时发送）
  {"type":"data","id":"weather-openmeteo","payload":{"temp_c":14,"cond":"clear","hourly":[...]}}
  // Daemon -> Helper: 可见性/遮挡状态广播（核心 Zero-Idle 护栏！）
  {"type":"visibility","id":"weather-openmeteo","visible":false,"occluded":true}
  // Daemon -> Helper: 用户交互动作回传
  {"type":"action","id":"caldav-agenda","action":"open_event","arg":"ev-01"}
  ```
- **监督策略**：支持指数退避重启（上限 5 次熔断并弹 `sigv-notify` 提示）、单条消息大小限制与心跳超时清理。

---

## 5. KDE (Wayland) 调试流与全隔离虚拟测试环境（Virtual Harness）

开发机运行 KDE Plasma (Wayland) 且已安装 **`niri 26.04`**，整个开发调试采用**双通道 + 四层隔离沙盒**，保证零风险不伤宿主机、可自动化回归：

### 5.1 两种实时视觉调试通道
1. **通道 A（主战场）：KDE 内嵌真 Niri 26.04 窗口**
   - 通过 `dev/niri-dev.kdl` 以 Niri 原生 `winit` 嵌套后端启动一个独立 `1920×1080` 窗口（自动映射 `Mod = Alt`，不与 KDE `Super` 冲突）；
   - `dev/run-nested-niri.sh` 自动抓取该嵌套实例的 `WAYLAND_DISPLAY` 与 `NIRI_SOCKET` 并写入沙盒环境变量文件；
   - 保持嵌套 Niri 窗口常开，宿主机终端执行 `dev/reload-daemon.sh` 即可 1 秒内用最新编译产物替换嵌套窗口里的 `sigv-daemon`，真实验证 `layer-shell`、`ext-background-effect-v1` 模糊、`W4` 滑动游标与 `Fcitx5` 输入法。
2. **通道 B（极速单件调试）：KWin Wayland 直跑 + `--mock-niri`**
   - KWin Wayland 原生支持 `zwlr_layer_shell_v1` 与 `ext_background_effect_v1`，开发单个表面（如 `sigv-osd` / `sigv-bar` 像素对齐）时可直接跑 `sigv-daemon --mock-niri --only bar,osd`，无需启嵌套合成器。

### 5.2 四层全隔离虚拟测试环境（`dev/`）
1. **临时运行时与配置目录隔离**：每次启动测试沙盒自动创建 `/tmp/sigv-dev-XXXX/`，重定向 `XDG_CONFIG_HOME` 与 `SIGV_RUNTIME_DIR`，拷贝干净的测试用 `sigv/*.toml` 与 `niri-dev.kdl`，绝不污染宿主机 `~/.config/`。
2. **受管 Python `.venv`**：用本机 `uv 0.13.9` 管理 `helpers/.venv` 与 `dev/mock-bus/.venv`，一键同步全部测试与脚本依赖。
3. **私有 D-Bus 虚拟总线（`dbus-run-session` + `dev/mock-bus/`）**：
   - 在独立 Session Bus 上运行轻量 Python Mock 服务（`dbus-next`），完整仿真 MPRIS2、UPower、NetworkManager、BlueZ、SNI 托盘与 Notifications；
   - 配套注入脚本 `dev/sigv-dev.py` 实现场景化测试：
     - `emit battery 8`（验证低电告警与图标变色）
     - `emit media track 2` / `emit media pause`（验证专辑独立取色 + FFT 归零静默）
     - `emit notify critical`（验证通知栈 FLIP 补位与悬停暂停倒计时）
     - `emit tray add clash`（验证托盘动态增删）
     - `emit audio vol 94`（验证 `>90%` Overdrive 过载刀锋）
4. **自动化契约与 Zero-Idle 硬断言（`dev/verify_harness.py`）**：
   - 校验所有 Python Helper 脚本的 JSON-Lines 契约、异常退出恢复及 `visible: false` 强制休眠；
   - 读取 `sigv-daemon --metrics-sock` 实时渲染遥测，在自动化流程完成「打开表面 → 200ms 动效 → 关闭表面 → 静置 3 秒」后，硬断言静止窗口期内 **`frames_submitted == 0 && wakeups == 0`**。

---

## 6. `sigv-settings` 延后选型接口契约（方案 A）

为保证 `sigv-settings` 未来可以零返工接入任意前端（`Slint` / `iced` / 复用 `sigv-render`）：
- 所有配置读写、默认值对比（`Modified (N)`）、单条复位、TOML/KDL 生成与 Diff 全部封装在 **`sigv-config`**；
- 所有系统读写控制（Wi-Fi/蓝牙/PipeWire/Niri 显示器/电源）全部封装在 **`sigv-sys` + `sigv-ipc`**；
- `sigv-settings` 仅作为薄 UI 展示层消费上述 Crates，并通过 Unix Socket 触发 `sigv-daemon` 实时热重载与预览同步。
