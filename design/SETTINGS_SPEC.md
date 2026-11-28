# SIGV Settings — Full Desktop Control Center Specification (v1.0)

> **Surface**: `sigv-settings`（独立 Wayland 应用窗口，CLI：`sigv settings` 或从 `sigv-launcher` / `sigv-control` 呼出）  
> **Scope**: **全功能桌面控制中心**——一站式覆盖系统连接与音频（Wi-Fi / VPN / Bluetooth / PipeWire）、硬件与 Niri 合成器（多屏拓扑与缩放 / 输入与键位 / 电源与温控）、SIGV Shell 全配置（壁纸 OKLCH 工坊 / 8 大表面 / 未来小组件 / Win8 非线性动效与核显能效）以及 TOML/KDL 配置治理。  
> **Design Spine**: 100% 继承 [LANGUAGE.md](./LANGUAGE.md)（v1.0 Locked）与 [SURFACES.md](./SURFACES.md)（v1.0 Locked）——严格 `0px` 直角、`2px` 信号刀锋、`■` 定位方块、`1px` `--outline`、OKLCH 6 色动态色彩、Dark/Light × Blur/Matte、`SIGV Expo` 零回弹动效与零静止功耗。

---

## 1. 为什么放弃 v0.9 `SIGV Studio` 的旧骨架？

v0.9 探索版的顶部 7 项超大 Pivot 栏 + 左侧固定 444px 壁纸舞台在扩展为**全功能桌面控制中心**时存在三个结构性瓶颈：
1. **导航容量不足**：系统级 + Shell 级共 11 个核心域，横向 Giant Pivot 必然溢出且难以扫视。
2. **固定预览挤压正文**：Wi-Fi 列表、PipeWire 分应用混音、多屏拓扑画布、Niri 键位表、TOML 治理页都需要宽敞的主操作区，左侧硬塞 444px 壁纸图既浪费空间又削弱工具效率。
3. **缺少高频工具心智**：缺全局 `Ctrl+K` 瞬搜直达、缺“已修改项标记与单条重置”、缺底层 `sigv/*.toml` & `niri/config.kdl` 的双向透明感。

因此 v1.0 确立为**「建筑化三段式工作台（Architectural Three-Pane Workbench）」**——兼具高密度工程工具效率与 SIGV 独有的冷峻瑞士先锋辨识度（彻底区别于圆润卡片式的 GNOME Settings / KDE System Settings / macOS System Settings）。

---

## 2. 空间骨架：建筑化三段式工作台

- **推荐窗口基准尺寸**：`1280×800px`（支持响应至 `1120×720px` 及更大桌面，最小宽不挤压 3 栏；窗框遵循 `1px solid var(--outline)` + `0px` 直角，无传统圆角标题栏按钮，右上使用极简 0px 窗口控制符）。

### 左栏：极窄建筑索引轨 + 全局检索（`236px` 固定宽，`--zone-deep`，右缘 `1px solid var(--hair-soft)`）
1. **顶标区**：单色 `SIGV` 标识 + `SETTINGS` Mono 字标 + 紧凑极性/材质快切（可选或放于 Appearance，保持左栏极致干净）。
2. **全局检索槽（`Ctrl+K` / `/`）**：全宽 `0px` 凹槽输入框，支持按任意中文/英文关键词直达具体配置项（如搜 `vrr`、`blur`、`ldac`、`pipewire`、`bezier`、`80%`、`keybind`），键盘 `↑↓` + `Enter` 直接跳转并高亮目标条目！
3. **四组清晰架构分域（11 个标准一级域）**：
   - 每个分组用 `10px` Mono 大写抬头 + 极淡结构距切分；
   - 每行高 `34px`，**左侧选中态采用紧贴左缘的全高 `2px` `sig-vivid` 信号刀锋** + `--tint` 浅染（拒绝圆角胶囊高亮）；
   - **右侧实时微状态读数（Live Rail Telemetry）**：每项右侧用 `10px` Mono 静默显示当前真实状态（如 `Atlas 5G`、`2 on`、`68%`、`2×`、`Expo`、`0%`），让整条左侧导航本身成为一块一目了然的系统仪控总览。
4. **底栏配置健康角标**：`NIRI 26.04 · 4 TOML OK` 或 `2 UNSAVED / HOT-RELOAD`。

### 中栏：核心参数与可视化编排主画布（弹性自适应宽度，`min-width: 520px`，内部独立滚动）
1. **吸顶编辑式页头（Editorial Sticky Header）**：
   - 保留 SIGV 标志性的 **`28px ExtraLight (200)` 大号页面标题** + 独立占满整行的 Mono 语义副标（零省略号截断）；
   - 右侧动作组极度纯粹：**`Modified (N)` 变更计数标记**、**`↺ Reset Page`**、以及 **右栏情境检查器切换组（`STAGE` / `CONFIG` / `HIDE`）**——**不放冗余的窗口最大化/窗口化按钮或独立明暗切换按钮**（Niri 下窗口形态由原生快捷键控制，明暗切换归位至 `Appearance`）；
   - 多子模块页面（如 `Surfaces`、`Network`、`Input & Keybinds`）在页头底部挂接**二级 Pivot 子轨道**（`2px` 滑移 `sig-vivid` 刀锋下划线）。
2. **统一 SIGV 原生控件词典（严禁退回通用浏览器/GNOME 表单）**：
   - **6px Bento 卡片网格**：用于硬件总览、快捷模式、壁纸/色板、小组件编排；
   - **Hairline 列表行（`1px` `--hair-soft` 底线分隔）**：用于 Wi-Fi 列表、蓝牙设备、PipeWire 混音流、Niri 键位表、规则列表——密度高、扫描快、极度干净利落；
   - **SIGV 专属交互原子**：`0px` 方形开关（`.sw0`）、等宽全幅分段轨（`.seg0`）、自定义 `0px` 下拉选择器（`.sel0`）、**三区分离精密凹槽推子（Recessed Meter Fader：左定宽标签槽｜中独立 0%–100% 标尺凹槽与 `2px` 刀锋｜右定宽 ExtraLight 读数槽，全量程零刀锋劈字）**；
   - **变更溯源与单条重置（Power-User Craft）**：任意被用户改离默认值的控件，左侧亮起细微 `2px` `sig-secondary` 修改标线，悬停显现一键复位图标 `↺`，随时撤回单条配置。

### 右栏：按需滑出的情境检查器（`360px` 宽，左缘 `1px solid var(--hair-soft)`，可一键折叠释放主画布）
- 顶部双模切换：**`LIVE STAGE`**（情境实时预览/诊断）与 **`CONFIG DIFF`**（底层 TOML / KDL 透视）+ 明确右向折叠按钮 **`→|`**（绝不用易与关闭窗口混淆的 `×`）。
- **随页面自动变形的情境内容（绝不死板塞同一张壁纸图！）**：
  - `Appearance` / `Surfaces` / `Widgets` / `Motion & Eco` → **`LIVE STAGE`**：真实壁纸 + 1:1 对应表面实景预览（`Motion & Eco` 内直接可点“试播进/离场”且带 `0.25×` 慢放！）；
  - `Displays` → **显示器信号诊断 + 实时生成的 `niri/config.kdl` `output` 片段**；
  - `Network` / `Bluetooth` / `Audio` → **实时连接/链路诊断面板**（IPv4/IPv6/Gateway/DNS/5GHz 信道、蓝牙电量与 LDAC/AAC 编解码、PipeWire 采样率/量子 `48kHz · 256` 与电平表）；
  - `Input & Keybinds` / `Power & Thermal` / `System & Config` → 默认可收起把宽屏让给表格，展开则显示实时 `niri/config.kdl` / `power.toml` 差异预览！
- **`CONFIG DIFF` 模式（全站通用杀手锏）**：
  - 实时展示当前页面对应的 `~/.config/sigv/*.toml` 或 `~/.config/niri/config.kdl` 结构化配置；
  - 用户在中栏点改任意开关/推子，右侧对应配置行实时高亮（`2px` `sig-vivid` 左侧变更线）并标出 `HOT-RELOAD APPLIED`；支持一键复制片段或重置文件。

---

## 3. 十一大一级功能域全谱图（Information Architecture）

### Group 01 · CONNECTIVITY & AUDIO（连接与音频）

| # | 导航项 | 右栏微状态示例 | 核心内容与交互设计要点 |
|---|---|---|---|
| 1 | **`Network`** | `Atlas 5G` | 顶部当前连接 Hero Bento 卡（信号 4 格、频段、实时速率、IP/网关简览）+ 二级子页：`Wi-Fi`（可扫描/连接/忘记/查看密码的 Hairline 列表，含加密标志与 0px 信号柱）、`Ethernet`、`VPN`（Tailscale 出口节点 + WireGuard 隧道开关）、`Proxy`。 |
| 2 | **`Bluetooth`** | `2 active` | 顶部适配器主开关 + 可发现态 + `Scan` 触发；已连接/已配对设备清单（显示精准电量槽、**音频编解码切换 `LDAC / AAC / SBC`**、一键断开/移除）；下方可用新设备扫描列表 + 配对按钮。 |
| 3 | **`Audio`** | `68%` | PipeWire 声学控制台：主输出设备选择 + **42px 凹槽推子**（含 >90% Overdrive 与静音告警）；输入设备选择 + 42px 麦克风增益推子 + 实时输入电平微条（仅在此页活跃，离开即停 Zero-Poll）+ 降噪开关；**分应用混音流（Per-App Streams）**：Spotify / Firefox / Ghostty / Discord 各自独立紧凑凹槽推子与输出路由下拉；底部输出配置档（Profile / PipeWire Quantum）。 |

### Group 02 · HARDWARE & NIRI（硬件与合成器）

| # | 导航项 | 右栏微状态示例 | 核心内容与交互设计要点 |
|---|---|---|---|
| 4 | **`Displays`** | `2× · 165Hz` | **旗舰级可视化多屏直角拓扑画布**（`16×16px` `1px` 正交标尺底纹）：支持点击选中或拖拽对齐多台显示器（如 `eDP-1 1920×1080 120Hz` + `DP-1 2560×1440 165Hz`），每块屏清晰标注缩放、方向、主屏标志与 **`sigv-bar` 挂载指示条**。下方选中屏精调面板：分辨率、刷新率、分数缩放（`1.0× / 1.25× / 1.5× / 1.75× / 2.0×`）、旋转、**VRR（On / On-Demand / Off）**、夜间护眼色温、以及 SIGV 多屏策略（Bar 跟随焦点屏 / 仅主屏 / 全屏挂载）。同步输出标准 Niri `output` KDL 预览。 |
| 5 | **`Input & Keybinds`** | `US · 拼` | 二级子页：`Keybinds`（**Niri & SIGV 联合快捷键表**：按分类过滤 Compositor / Windows / Workspaces / SIGV Shell、实时搜索、冲突检测提示、点击键帽录入新组合键）、`Keyboard & IME`（重复延迟/速率 42px 推子、布局切换、Fcitx5 关联）、`Pointer & Touchpad`（灵敏度推子、Accel Profile `Flat / Adaptive`、自然滚动、轻触点击、三指手势）。 |
| 6 | **`Power & Thermal`** | `82% · Bal` | 电池大读数 Hero 卡（`82% ExtraLight` + 充放电功率 `11.4W` + 健康度 `94%` + 循环次数 + 温度）+ 电源档位分段（`PowerSave / Balanced / Performance`）+ **电池充电阈值保护（80% Conservation Mode 开关与滑块）** + 息屏/锁屏/自动休眠阶梯定时 + 核显能效看门狗摘要（与 SIGV Zero-Idle 联动）。 |

### Group 03 · SIGV SHELL（SIGV 专属精工域）

| # | 导航项 | 右栏微状态示例 | 核心内容与交互设计要点 |
|---|---|---|---|
| 7 | **`Appearance`** | `W01 · Dark` | **壁纸库与 One UI OKLCH 色彩工坊**：完整 29+ 壁纸网格（支持按亮/暗筛选 + 拖拽上传本地新壁纸实时提取 OKLCH 6 色）、5 套候选方案卡（`VIVID / ADJACENT / INDUSTRIAL / OBSIDIAN / CHALK`）、**6 色语义标尺与微调（单色相偏移/彩度上限调节 + 保存为命名预设）**、极性（`Dark / Light` + 随日出日落自动切换开关）、材质（`Frosted Blur / Matte Solid` + 42px 模糊半径推子）、轮廓（`1px / 0px`）、字体与比例。右栏 `LIVE STAGE` 实时联动渲染壁纸 + OSD + Notify + 6 色 WCAG 对比度读数。 |
| 8 | **`Surfaces`** | `8 active` | 统一收拢 8 大锁定表面的深度配置，顶部二级 Pivot 子轨切分：**`Bar & Tray`**（Bottom/Top/Left 48px 边缘、发行版单色标、`W4` 滑动游标视窗槽数、居中媒体胶囊、托盘常驻项管理）、**`Control C2`**（可视化模块化开关 + 排序编排 + `Zero-Poll When Closed`）、**`Inbox`**（周/月默认态、天气源、日历底槽插件、免打扰时段）、**`Media & OSD`**（专辑独立取色开关、32 频段 PipeWire FFT 开关与灵敏度、MPRIS2 优先级、OSD 锚点与过载告警阈值）、**`Launcher & Notify`**（空态 Bento 置顶管理、通知自动消失时长与免打扰应用黑白名单）。右栏 `LIVE STAGE` 自动切换为当前子页对应的 **1:1 真实表面实时预览**！ |
| 9 | **`Widgets`** | `3 slots` | **未来小组件架构中枢**（落地 `SURFACES.md §3`）：分为两部分——① **面板槽位组件（Panel Slots）**：管理插入 `sigv-control`、`sigv-inbox` 日历底槽、`sigv-bar` 的扩展模块；② **独立桌面/浮层小组件（Standalone `sigv-widget-*`）**：卡片式浏览/启停桌面常驻或热键呼出的小组件（如 `Clock & Solar`、`System Telemetry`、`Pomodoro`、`Synced Lyrics`、`Python Custom Script`），清晰显示挂载层（`background` / `overlay`）、数据驱动源（Rust Native vs Python Socket）、**遮挡自动休眠开关（Zero-Idle Guard）** 与位置锚点。 |
| 10 | **`Motion & Eco`** | `SIGV Expo` | 把 Stage 2 `Motion Lab` 正式升格为设置一等公民：4 套动效人格一键选（`SIGV Expo / Tactical Snap / Sculptural Glide / Zero Motion`）、**内嵌零回弹 SVG Cubic-Bezier 曲线可视化编辑器**、进/离场时长与轴向位移 42px 推子、展开语法（`Slide + Clip Curtain / Slide + Fade / Pure Clip`）、内部微交错上限、**现场试播按钮（含 `1.0× / 0.5× / 0.25×` 慢放验证）**，直接驱动右栏 `LIVE STAGE` 表面实时演示！下方附核显 Zero-Idle 实时预算核验表。 |

### Group 04 · SYSTEM（系统与治理）

| # | 导航项 | 右栏微状态示例 | 核心内容与交互设计要点 |
|---|---|---|---|
| 11 | **`System & Config`** | `Niri 26.04` | 系统与环境总览（发行版、内核、CPU/iGPU、Niri 26.04 与 `ext-background-effect` 协议检测结果、SIGV 版本）；**Niri 集成自检器**（一键检测 `layer-rule` 模糊规则与 IPC Socket 连通性，并生成可复制 KDL 片段）；配置文件治理表（`theme.toml` / `bar.toml` / `controls.toml` / `motion.toml` / `widgets.toml` / `niri/config.kdl` 热重载状态、修改时间、一键导出备份包与恢复出厂）。 |

---

## 4. 工程与能效约束（Design-for-Rust）

1. **所有控件 100% 轴对齐 Quad 友好**：`0px` 直角、无圆角开关球、无高斯柔光阴影，未来可直接用 Rust（`sctk + wgpu` / `Slint` / `iced`）以极低内存与零静止 GPU 实现。
2. **动态采样按页启停（Page-Scoped Zero-Poll）**：
   - `Audio` 麦克风电平表仅停留在 `Audio` 页时采样；
   - `Network` Wi-Fi 扫描与 `Bluetooth` 发现按需触发、限时自动停止；
   - 窗口失焦或最小化时彻底休眠全部动态预览，静止 0% 核显占用。
3. **双向配置诚实性**：每一项设置都能映射到清晰的 `~/.config/sigv/*.toml` 键或 `~/.config/niri/config.kdl` 节点，绝不做无落脚点的虚假装饰开关。
