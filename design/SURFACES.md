# SIGV Shell Surfaces & Extension Architecture (v1.0)

> **Scope Boundary**：**Niri 负责窗口管理与横向滚动列布局**。SIGV 专注于 **Niri 之外的桌面 Shell 层**（Wayland `wlr-layer-shell` 独立表面 + 可选应用窗口 + 未来小组件生态）。任何 Mockup 与原型均**不模拟 Niri 窗口平铺机制**。

---

## 0. 定档状态总览（Surface Lock Matrix）

在 Stage 1 实战迭代中，原 v0.1 单体大抽屉方案已演进为更轻盈、更符合 Wayland 独立表面生命周期的 **8 表面架构**，外加未定档的设置端与预留的小组件扩展层：

| Surface Namespace | 类型 | 默认锚点与几何 | 当前状态 |
|---|---|---|---|
| **`sigv-bar`** | Layer Shell | 底部贴边全宽 `38px`（支持 `Top` / `Left 48px`） | **LOCKED v1.0** |
| **`sigv-control`** | Layer Shell | 右下浮动动态高度 `396px`（`C2` 建筑化 Bento） | **LOCKED v1.0** |
| **`sigv-inbox`** | Layer Shell | 右下浮动动态高度 `392px`（天气 + 可展开月历 + 通知） | **LOCKED v1.0** |
| **`sigv-media`** | Layer Shell | 底栏中轴上方 `388px`（`M1` 专辑独立取色 + 32 频段 FFT + 进度条） | **LOCKED v1.0** |
| **`sigv-tray`** | Layer Shell | 托盘触发区正上方 `46px` 横向极简图标条（`T2`） | **LOCKED v1.0** |
| **`sigv-launcher`** | Layer Shell | 居中 `640px` 宽幅双行命令台（顶部 Pivot 模式切换） | **LOCKED v1.0** |
| **`sigv-osd`** | Layer Shell | 底栏中轴上方 `48px` 凹槽标尺棱镜（与 `C2` 推子同源） | **LOCKED v1.0** |
| **`sigv-notify`** | Layer Shell | 右上角 `344px` 垂直堆叠通知卡（最多 3 条） | **LOCKED v1.0** |
| **`sigv-settings`** | App Window | 全功能桌面控制中心（建筑化三段式工作台 `1280×800px`） | **LOCKED v1.0（见 [SETTINGS_SPEC.md](./SETTINGS_SPEC.md)）** |
| **`sigv-widget-*`** | Layer / Slot | 未来可扩展桌面小组件与面板插件槽 | **RESERVED（架构预留）** |

---

## 1. 已定档的 8 大 Shell 表面规范（Locked v1.0）

### 1.1 `sigv-bar`（主状态栏）
- **锚定与形态**：默认 **底部贴边全宽（Bottom, 0px margin）**，高度 `38px`，顶缘 `1px` `--outline` 锐利切线；架构支持镜像切至 `Top` 及 `Left 48px` 竖栏。
- **三段式结构**：
  1. **起始区（Start）**：
     - **Start 触发块**：单色发行版标志（`Symbols Nerd Font` 映射 `/etc/os-release`，支持 EndeavourOS / Arch / NixOS / Fedora / Tux）或自定义 `SIGV Vector`。
     - **`W4` Leica 游标尺工作区指示（Niri IPC 只读映射 + 滑动游标视窗）**：当前工作区采用 **`2px` 垂直 `sig-vivid` 信号刀锋 + 粗体等宽编号（如 `▌02`）**；有窗口工作区为 `12px` 中性刻度线；空工作区为 `6px` 淡刻度线。针对 Niri 动态多工作区（>5 个），采用**定宽 5 槽滑动游标视窗（Sliding Vernier Aperture）**（横栏锁定 `130px`、左栏锁定 `124px`），双侧提供溢出计数与已占提示，支持点击/数字键/滚轮切位且绝不挤压状态栏布局。
     - **聚焦窗口身份**：应用名（Medium）+ 截断窗口标题（Muted）。
  2. **中央区（Center）**：
     - 无媒体播放时保持纯粹留白。
     - 播放媒体时呈现居中媒体胶囊：3 柱微音柱 + `曲名 — 艺人` + 精简进度细线；**直接继承当前曲目的 Per-Track Album Chroma**（与 `sigv-media` 色彩母子联动），点击呼出 `sigv-media`。
  3. **终结区（End）**：
     - **输入法与托盘区**：Fcitx5 IME 徽标（如 `拼` / `EN`）+ 固定常驻 SNI 图标 + 折叠计数触发器（`^ 5`，点击展开 `sigv-tray`）。
     - **快捷硬件组**：Wi-Fi、音量数值、电池百分比（点击整体呼出 `sigv-control`）。*注：CPU/GPU/RAM 高频遥测已刻意移出常驻底栏，交由 `sigv-control` 按需轮询，保障核显零静止浪费。*
     - **时间日期与未读信号**：等宽时间 `00:15` + 简短日期 `Fri 27` + `5×5px` 未读/DND 信号方块（点击呼出 `sigv-inbox`）。
  - **激活态统一语法**：打开对应浮层时，底栏对应触发区叠加 `--tint` 浅染 + 贴合内缘的 `24×2px` `sig-vivid` 信号短刃。

---

### 1.2 `sigv-control`（`C2` 建筑化 Bento 控制中心）
- **锚定与形态**：右下浮动（距右 `16px`，距底栏上沿 `14px`），宽 `396px`，**动态高度**并受视口上限约束（超出自动内部滚动），`1px` `--outline` 收口。
- **模块化结构（统一 `6px` Bento 槽距，由 `controls.toml` 驱动显隐与排序）**：
  1. **顶栏**：`28px ExtraLight` 标题 `Controls` + 电池与续航状态 + 4 枚锐利电源动作键（Lock / Suspend / Reboot / Power，Power 使用 `sig-tertiary` 警示色）。
  2. **非对称连接头（`1.56fr : 1fr`）**：左侧 `Atlas 5G` 2×1 Hero 卡片（带实时 4 格信号柱与速率副标题），右侧 `Bluetooth` 1×1 卡片（右上 `5×5px` 激活方块）。
  3. **快捷开关行（4×1 紧凑方格）**：`Balanced`（性能档）/ `Night` / `Quiet` / `Mic`，激活态 `--tint` + 右上 `4×4px` 定位方块，静音/警戒切 `--ttint` + `sig-tertiary`。
  4. **42px 凹槽标尺推子（Recessed Meter Faders）**：音量（`Speakers`）与亮度（`Display`）全宽通高 `42px` 凹槽，左侧半透色洗填充（`--vfill` / `--sfill`）+ 末端 **`2px` 垂直信号刀锋** + 底部微刻度线 + 右侧 `20px ExtraLight` 等宽读数（静音切告警态 `MUTE`）。
  5. **性能监测域（Two-Tone `1px` 正交标尺底纹）**：
     - 左：**CPU 24 柱实时示波器**（按负载分段映射中性 / `sig-vivid` / `sig-tertiary`）+ 温度与主频元信息。
     - 右：**Memory 24 格左起三态分配矩阵**（已用高柱 `sig-secondary` / 缓存中柱半透 / 空闲低柱）+ 已用/缓存容量。
     - **零轮询铁律**：面板关闭（unmap）瞬间彻底停止 `/proc/stat` 与内存采样。
  6. **底部色板与快捷极性条**：左侧 6 色提取色块标尺，右侧 `Dark/Light` 与 `Blur/Matte` 文字切换。

---

### 1.3 `sigv-inbox`（时间、天气、可展开日历与通知收件箱）
- **锚定与形态**：右下浮动，宽 `392px`，动态高度并限制在视口内（底部通知列表可独立内部滚动），`1px` `--outline`。
- **三段分域结构**：
  1. **顶部大气域（`--zone-hi`）**：
     - 左：`54px ExtraLight` 精准大时钟 + 日期。
     - 右：数学质心居中的 `0px` 几何天气图标 + `38px ExtraLight` 温度 + 最高/最低温。
     - 中下：**12 小时阶梯温度柱曲线**（当前时段 `sig-vivid`，高温时段 `sig-secondary`）+ **日照轨道（Solar Daylight Rail）**（`日出 ↑ ──■── ↓ 日落` + 日照时长）。
  2. **可展开日历桥接区（`--zone-deep`）**：
     - **默认日常态**：紧凑单周条（**Week Strip**），7 列等分，当日高亮 `sig-vivid` 反色块，有日程日期底部亮起 `3×3px` 事件像素点。
     - **点击展开态**：完整月历网格（**Full Month Grid**），含翻月导航、`Today` 快速归位与底部 **可扩展日程/插件槽（Agenda / CalDAV / 农历 / 番茄钟预留位）**。
  3. **底部通知收件箱**：`Notifications` 抬头 + `Clear all` + 可滚动极简通知列表（`1px` `--hair-soft` 底线分隔，源色方块 + 时间 + 标题 + 摘要，**彻底抛弃老式 Android 笨重拆分布局按钮**）。

---

### 1.4 `sigv-media`（`M1` 专辑独立取色海报 + 实时频谱与独立进度条）
- **锚定与形态**：居中悬浮于底栏媒体胶囊正上方（距底栏上沿 `14px`），宽 `388px`，`1px` `--outline`。
- **Per-Track Independent Album Chroma**：每首曲目从封面图独立提取本地 6 色语义色板，完全独立于桌面壁纸，同时联动底栏居中媒体胶囊。
- **结构拆解（清晰分离“实时听觉反馈”与“播放进度控制”）**：
  1. **封面海报区（`388×320px`，绝对 0px 直角）**：左上深底来源徽标（如 `■ SPOTIFY` / `■ MPD`），右上本地提取色块标尺。
  2. **曲目信息区**：`28px ExtraLight` 曲名 + 艺人 + 专辑年份。
  3. **双层音视控制区（v1.0 明确语义拆分）**：
     - **上层 — 32 频段实时 PipeWire FFT 音频可视化**：底部对齐的 32 根纯 `0px` 垂直矩形柱体，按对数频率（低频 → 中频 → 高频）分布；半透明柱体填充 + 顶部 **`2px` 实色峰值帽（Peak Cap）**；**暂停或面板关闭时立刻归零静默、零 GPU 重绘**。
     - **下层 — 独立 MPRIS2 线性进度条**：清晰独立的 **`2px` 水平线性轨道** + 垂直信号播放头 + 左右对齐 `tabular-nums` 时间码（`01:42` / `04:18`），支持直接点击/拖拽寻址，杜绝“伪全曲预解码波形”的语义歧义。
  4. **底栏播放控制**：上一曲 / `52×42px` `sig-vivid` 主播放暂停块 / 下一曲 + 右侧随机与播放列表/音源快捷开关。

---

### 1.5 `sigv-tray`（`T2` 极简横向图标条）
- **锚定与形态**：紧悬于底栏托盘触发器上方，高 `46px`，宽度自适应图标数量，`1px` `--outline`。
- **结构**：单行轻量水平图标条，绝不堆砌冗余标题与厚重网格；通过微底块区分常驻/折叠托盘应用图标，点击即交互。

---

### 1.6 `sigv-launcher`（`640px` 宽幅双行命令台）
- **锚定与形态**：水平居中偏视觉中心，宽 `640px`，`1px` `--outline`。
- **结构**：
  1. **顶部模式 Pivot 栏**：`Apps` / `Commands` / `Calculator` / `Files`（`TAB` 快捷切换，当前模式底部 `2px` `sig-vivid` 刀锋下划线）。
  2. **独立宽幅搜索行**：清晰放大镜图标 + `28px` 级大号输入区（无挤迫感）。
  3. **多模式主体**：
     - `Apps`（有搜索词）：大气 `58px` 双行应用行，配 `34×34px` `0px` 图标块、运行状态标注（如 `Running on Workspace 02`）、`Ctrl+↵ Column` / `↵ Focus` 快捷键提示；空输入时呈现 4 格 Bento 置顶快启。
     - `Commands`（`>` 前缀）：直连 Niri IPC 命令与键帽提示。
     - `Calculator`（`=` 前缀）：`1px` 正交标尺底纹内联计算器（支持进制/比例速算）。
  4. **底部快捷键脚注栏**：`↑↓ Select · ↵ Open · Ctrl+↵ New Column · Esc` + 命中计数。

---

### 1.7 `sigv-osd`（`48px` 凹槽标尺棱镜）
- **锚定与形态**：底部居中、紧悬 `sigv-bar` 上方，高 `48px`，`1px` `--outline`。
- **结构**：与 `sigv-control` `C2` 凹槽推子完全同源的**纯 3-Quad 构造**（底槽 + 半透色洗填充 + `2px` 垂直刀锋），左侧图标与名称，右侧 `ExtraLight` 大号等宽读数；支持音量（`vivid`）、亮度（`secondary`）、静音/超频过载（>90% `tertiary`）及即时档位切换态。

---

### 1.8 `sigv-notify`（右上角浮动通知栈）
- **锚定与形态**：右上角距边 `20px`，宽 `344px`，垂直间距 `10px`，同屏最多 3 条，`1px` `--outline`。
- **结构**：顶部来源方块与时间 + 右上 `×`；主体含可选 `46×46px` `0px` 缩略图、粗体标题、最多 2 行正文；动作按钮采用**极简内联文本链接**（如 `Suspend now →`）取代笨重双按钮底栏；最底缘 `2px` 自动消失倒计时进度条。

---

## 2. 独立应用窗口：`sigv-settings`（全功能桌面控制中心）

- **定位升级**：从早期轻量 Shell 配置窗正式升级为 **全功能桌面控制中心**——一站式统管系统连接与音频（Network / Bluetooth / PipeWire Audio）、硬件与 Niri 合成器（Displays 多屏拓扑 / Input & Niri Keybinds / Power & Thermal）、SIGV Shell 全配置（Appearance OKLCH 工坊 / 8 大 Surfaces / 未来 Widgets / Win8 Motion & Eco）以及 TOML/KDL 配置治理。
- **空间架构**：放弃 v0.9 横向 Giant Pivot + 固定大舞台，确立为 **建筑化三段式工作台**（左极窄 live-telemetry 索引轨 + `Ctrl+K` 全局检索、中宽敞编辑式 Bento/Hairline 主画布、右按需折叠的 `LIVE STAGE / CONFIG DIFF` 情境检查器）。
- **完整规格**：详见专项宪章 **[SETTINGS_SPEC.md](./SETTINGS_SPEC.md)**（Stage 3 交付目录：`design/mockups/settings/`）。

---

## 3. 未来可扩展小组件架构契约（`sigv-widget-*` Extension Spec）

为支持未来随时新增个性化桌面/面板小组件（包括由 Rust 原生渲染或 Python 辅助脚本喂数的轻量组件），在 v1.0 架构层提前锁死两类扩展承载与统一契约：

### 3.1 两类小组件形态
1. **嵌入式槽位组件（Panel Slot Widgets）**：
   - `sigv-control` Bento 槽位：遵循 `1×1`（方形开关）、`2×1`（宽幅摘要卡，如 Tailscale / VPN / 录屏 / 功耗墙 / GPU 遥测）、`2×Full`（42px 凹槽标尺条）三种标准尺寸，通过 `controls.toml` 声明编排。
   - `sigv-inbox` 日历底部插件槽：单行高密度扩展槽（如 CalDAV 日程、专注番茄钟、农历节气、快捷待办）。
   - `sigv-bar` 自定义模块槽：遵循 `38px` 高度与等宽数字对齐的轻量状态片段。
2. **独立桌面 / 浮层小组件（Standalone `sigv-widget-*` Surfaces）**：
   - 作为独立 `wlr-layer-shell` 表面挂载在 `background`（桌面常驻层）或 `overlay`（按热键呼出的 Dashboard 层），例如：大号时钟天气卡、系统遥测仪、歌词条、Git/CI 监控、任务清单、快捷键备忘卡。

### 3.2 统一小组件设计契约（所有未来小组件必须遵守）
1. **几何继承**：严格 `0px` 直角、`6px` 内部网格间距、默认 `1px` `--outline`（桌面常驻底层小组件可额外支持无框纯排版模式）、`2px` 信号刀锋与 `4–5px` 定位方块。
2. **色彩自动适配**：默认直接消费全局 6 色 OKLCH Token（自动响应壁纸换色、`Dark/Light`、`Blur/Matte`）；仅在组件自带强视觉媒资时（如专辑/图集）才允许声明局部独立取色。
3. **排版纪律**：标题/核心数值使用 `IBM Plex Sans ExtraLight 200`，元标签与动态读数使用 `IBM Plex Mono` + `tabular-nums`。
4. **Rust + Python 数据解耦与零能耗红线**：
   - Python 辅助脚本仅作为**事件驱动的数据提供者**（通过本地 Unix Socket / JSON 行流推送状态变更，严禁脚本直接起 GUI 或高频盲轮询）。
   - 独立小组件被全屏窗口遮挡或处于隐藏态时，自动挂起定时器与渲染提交，保持静止 0% 核显占用。
