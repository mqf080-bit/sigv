# SIGV Visual Language & Chroma Specification (v1.0 — Locked Baseline)

> **Status**: **LOCKED v1.0**（已由 Stage 1 静态视觉定稿 `design/mockups/static-v1/` + `design/mockups/static/` 反向提炼并校验通过）  
> **Project**: SIGV (`sigv`) — High-efficiency Wayland Desktop Shell for Niri (Rust + Python helpers)  
> **Scope**: 全局视觉宪章、几何母题、OKLCH 动态 6 色取色体系、双极性材质、字体排版、零静止能耗铁律与 Stage 2 动效契约。  
> **Note**: 所有 Shell 表面视觉语言已按本规范锁版；独立设置窗口 `sigv-settings` 当前为探索态（未定档），但未来重设时仍须服从本视觉宪章；未来新增的所有小组件（`sigv-widget-*`）亦必须完全遵循本契约。

---

## 1. 设计总纲（Core Philosophy）

SIGV 的四个核心气质标签：

1. **前卫（Avant-garde）**：瑞士精密仪器 × 当代 Neo-Metro 排版克制美学的融合——一眼即知是属于未来的系统仪控台，彻底告别圆角毛玻璃同质化。
2. **硬朗（Crisp / Hard-edged）**：刀削般的 90° 建筑切线、明确的明暗层次与结构留白，拒绝一切软弱、模糊、讨好式的形态。
3. **干净利落（Clean & Decisive）**：每一像素都承担信息或结构职责，零装饰噪音、零多余投影、零陈旧图标堆砌。
4. **简约风格背后的堆料主义（Hidden Engineering Craft）**：第一眼极简冷静；细审之下，OKLCH 6 色壁纸动态校准、专辑独立取色、1px 极性自适应收口、2px 信号刀锋母题、等宽数字对齐（`tabular-nums`）与核显零静止功耗均达到重工级水准。

### 绝对禁令（Hard Don'ts）
- **严禁圆角**：全局 `border-radius: 0`（无例外；包括所有面板、按钮、滑块槽、播放头、专辑封面、输入框、滚动条、状态徽标、小组件）。
- **严禁复古 Metro 砖块化**：动效只吸收 Windows 8 的**非线性运动质感**，绝不照搬 2012 年高饱和大色块铺底与过时配色。
- **严禁核显杀手特效**：禁止常驻呼吸发光、大半径柔光阴影（soft bloom）、径向渐变光晕、嵌套内部毛玻璃或无意义的静止动画。
- **严禁低对比度灰字**：主文本对比度目标 ≥ 7:1（WCAG AAA 级，实测可达 `13:1–15:1`），次级文本 ≥ 4.5:1。

---

## 2. 几何法则与核心视觉母题（Geometry & Signature Motifs）

| 维度 | v1.0 锁定规范 | 说明 |
|---|---|---|
| **边角** | **绝对 90° 直角** | 全系统 `border-radius: 0px`，不可破例。 |
| **空间网格** | **4px 基础模数** + **6px Bento 统一槽距** | 面板内模块化卡片网格严格采用 `6px` 统一 gutter（如 `sigv-control`、`sigv-widget`）。 |
| **默认外框收口** | **极性自适应 `1px` 细边（`--outline`）** | 解决暗浮层压暗窗、亮浮层压白雪时的边界消融问题（默认 `1px`；同时提供 `0px` 纯无框可选档）。 |
| **核心母题 A** | **`2px` 垂直信号刀锋（Signal Blade）** | 贯穿全系统的标志性精密刻度语言：`sigv-bar` `W4` 游标尺、42px 凹槽滑块、48px OSD 棱镜、媒体播放头、FFT `2px` 峰值帽。 |
| **核心母题 B** | **`4×4px` / `5×5px` 实心定位方块（`■`）** | 取代一切圆点与五角星（`★`），用于激活角标、未读提示、默认/锁定标记、通知来源标识。 |
| **层级切割** | **四阶色阶分域（Tonal Zoning）** | 不靠厚重投影，靠 `--base-a` / `--elev-sub` / `--zone-hi` / `--zone-deep` 四个微阶明度面 + `1px` 结构细线划分空间。 |
| **仪表网格底纹** | **`16×16px` 极细 `1px` 正交标尺线（`--dot-grid`）** | 仅用于遥测/计算等精密仪表面（CPU/RAM 性能区、计算器），纯正交直线（零径向点阵），`wgpu` Quad 友好。 |
| **像素对齐** | **整数物理像素对齐（Pixel Snapping）** | 面向 `wgpu` 渲染，所有线框、刀锋与刻度对齐整数物理像素，杜绝小数缩放发虚。 |
| **图标语言** | **1.5px 几何直角线框 + 单色发行版字形** | `stroke-linecap: square; stroke-linejoin: miter`；启动标识支持 `Symbols Nerd Font` 官方单色发行版标（`/etc/os-release` 映射）及定制 `SIGV Vector`。 |

---

## 3. 动态色彩系统（SIGV Chroma Engine — OKLCH / One UI 启发）

SIGV 采用**壁纸驱动的动态取色体系**（参考 Samsung One UI Color Palette / Android Monet HCT 思想，工程落地采用感知均匀的 **OKLCH** 色彩空间）。

### 3.1 壁纸量化与多候选方案（5-Scheme Selector）
1. 从当前桌面壁纸做色彩量化与显著度评分（避开泥灰与极暗噪点），映射到 OKLCH 空间校准 Chroma 与 Lightness。
2. 对任意壁纸自动产出 **3 组动态候选方案** + **2 组静态工业兜底预设**，共 5 组可切选：
   - 动态 3 组：`VIVID`（主鲜艳重点色，默认）、`ADJACENT`（邻近色相衍生）、`INDUSTRIAL`（低彩克制工业态）
   - 静态 2 组：`OBSIDIAN`（冷曜石默认预设）、`CHALK`（冷纸灰工业预设）
3. 真实测试基准库：仓库 [Wallpapers/](../Wallpapers/) 收录 **29 张真实高分壁纸**，并锁定 6 张跨极端情绪的回归基准壁纸（含高明度雪山强光压测 `pexels-denis-linine-214373-714258.jpg`、`lum=0.65`）。

### 3.2 核心 6 色语义 Token（The 6-Color Palette）

| # | Token | 语义定位 | 视觉职责与占比约束 |
|---|---|---|---|
| **1** | `sig-vivid` (`--v`) | **鲜艳重点色** | 最高优先级信号：2px 刀锋、定位方块、当前工作区、活跃开关高亮、播放主按钮。严格控面（≤ 8% 画面占比）。 |
| **2** | `sig-soft` (`--soft`) | **低饱和度浅色** | 温和承托与激活面洗色：派生 `--tint`（暗底 9.5% 叠加 / 亮底 66% 柔和浅色底），让激活卡片有清晰存在感而不刺眼。 |
| **3** | `sig-secondary` (`--sec`) | **辅助强调色** | 派生自次色或邻近色相：用于亮度滑块、内存分配矩阵、次级通知来源、日历事件像素点。 |
| **4** | `sig-tertiary` (`--ter`) | **对比/警示信号色** | 互补或暖警示色相：用于静音、高负载峰值（>90% Overdrive）、低电量/温控告警、免打扰状态。 |
| **5** | `surface-base` (`--base`) | **主承载底面** | 极低彩度、带微弱壁纸色相基因的中性底（Dark 深石墨 / Light 矿石纸白）。 |
| **6** | `surface-elevated` (`--elev`) | **次级容器与边框基色** | 嵌套卡片与结构分隔基色，与 `surface-base` 形成明确台阶。 |

### 3.3 派生功能 Token（v1.0 实测校准值）

| Token | Dark Mode | Light Mode | 用途 |
|---|---|---|---|
| `--outline` | `rgba(255, 255, 255, 0.092)` | `rgba(14, 18, 26, 0.105)` | 所有浮层与状态栏默认 1px 外缘收口 |
| `--hair-soft` | `rgba(255, 255, 255, 0.068)` | `rgba(12, 16, 22, 0.085)` | 内部结构分隔线、通知条目底线 |
| `--elev-sub` | `rgba(255, 255, 255, 0.045)` | `rgba(12, 16, 24, 0.045)` | 未激活 Bento 卡片默认底面 |
| `--zone-hi` | `rgba(255, 255, 255, 0.036)` | `rgba(12, 16, 24, 0.035)` | 顶层大气域（如 Inbox 顶部天气区、性能区） |
| `--zone-deep` | `rgba(0, 0, 0, 0.28)` | `rgba(12, 16, 24, 0.06)` | 凹槽滑块槽底、日历区、底部脚注条 |
| `--tint` | `rgba(sig-soft, 0.095)` | `rgba(sig-soft, 0.66)` | 激活态卡片 / Bar 触发块浅色底染 |
| `--vfill` / `--sfill` | `rgba(vivid, 0.24)` / `rgba(sec, 0.22)` | `rgba(vivid, 0.18)` / `rgba(sec, 0.17)` | 凹槽推子与 OSD 填充色洗 |
| `--ttint` | `rgba(ter, 0.16)` | `rgba(ter, 0.12)` | 静音 / 告警态背景底染 |
| `--onv` | 自动按对比度择优 `#090b0d` / `#ffffff` | 同左 | 落在 `sig-vivid` 实色块上的前景字/图标 |

### 3.4 局部独立取色特例（Per-Track Album Chroma）
- **`sigv-media`（以及 `sigv-bar` 居中媒体胶囊）** 拥有独立色彩作用域：从当前播放曲目的专辑封面实时提取本地 6 色方案，独立于桌面壁纸运行，并同步驱动底栏居中媒体条的音柱与进度线颜色，形成清晰的母子联动。

### 3.5 双极性 × 双材质（Polarity × Material）
- **Polarity**：`DARK`（默认首选）与 `LIGHT`（矿石冷白）全组件一等公民支持，雪山强光背景必须经受住对比度检验。
- **Material**：
  - `Frosted Blur`（默认）：由 Niri 26.04+ `ext-background-effect` / `layer-rule` 在合成器侧对顶层表面一次性施加 backdrop blur（参考半径 `26px` + 适度增饱和），配合高不透明度底面（Dark ~0.80–0.84，Light ~0.86–0.90）与 `1px` `--outline` 收口。
  - `Matte Solid`：零模糊高不透明哑光实底，极致冷峻与核显极限省电档。

---

## 4. 字体与排版体系（Typography — Locked）

- **UI 主字体（Sans）**：`'IBM Plex Sans', 'Fira Sans', 'Noto Sans CJK SC', sans-serif`
- **浓缩辅助（Condensed）**：`'IBM Plex Sans Condensed', 'Fira Sans Condensed', 'Noto Sans CJK SC', sans-serif`
- **等宽数据 / 快捷键 / 元标签（Mono）**：`'IBM Plex Mono', 'Fira Code', 'Noto Sans Mono CJK SC', monospace`
- **发行版图标字库**：`'Symbols Nerd Font', 'Symbols Nerd Font Mono'`

### 排版铁律
1. **字重张力（ExtraLight vs Medium）**：大号界面标题与核心读数（如 `Controls`、`54px` 时钟、`38px` 温度、`28px` 曲名、`20px–22px` 滑块/遥测数值）采用 **`font-weight: 200`（ExtraLight）+ 紧字距 `-0.02em ~ -0.04em`**；操作项主名采用 `500`（Medium），形成标志性的瑞士编辑感反差。
2. **强制等宽数字**：全局所有动态数值（时钟、百分比、进度、倒计时、遥测、日历）强制 `font-variant-numeric: tabular-nums`（`tnum`），零横向抖动。
3. **四级字号体系**：
   - `Micro / Meta`：`10px–11px`（Mono，大写，`letter-spacing: 0.06em–0.09em`）
   - `Body / Bar`：`12px–13.5px`
   - `Title / Section`：`14px–18px`
   - `Display / Telemetry`：`20px–54px`（ExtraLight 200）

---

## 5. 核显能效与 Rust 渲染纪律（Zero-Idle Engineering Law）

1. **纯轴对齐 Quad 友好**：所有表面、卡片、2px 刀锋、刻度线、32 频段 FFT 柱体、24 格内存矩阵均由轴对齐矩形（Axis-Aligned Quad）构成，直接匹配 `wgpu` 实例化 Quad 管线。
2. **合成器单次模糊**：仅顶层 Wayland `layer-shell` 表面声明 backdrop blur，禁止组件内部二次叠加模糊。
3. **Zero-Poll When Closed / Paused**：
   - 无动效、无外部事件时，帧回调彻底休眠（**0.0% 静止 GPU，0 wakeups/s**）。
   - `sigv-control` 关闭（unmap）即立刻停止 `/proc/stat` 与内存轮询。
   - `sigv-media` 暂停播放或关闭（unmap）即立刻断开 PipeWire FFT 采样与重绘，柱体归零静默。

---

## 6. Stage 2 非线性动效契约（v1.0 — Locked via Motion Lab）

经 Stage 2 桌面模拟与 Motion Lab 实测调优，以下 Win8 启发非线性动效参数已正式锁版（可通过 `desktop-sim` 一键导出 `motion-tokens.json` 直通 Rust `sctk + wgpu` 管线）：

- **美学铁律**：瞬间爆发起步、长尾手术刀减速贴合整数像素线、**严格零回弹（`y1, y2 ∈ [0, 1]`）**、离场比进场干脆、动效结束毫秒级回归 `0.0% GPU · 0 wakeups/s`。
- **默认动效人格（`SIGV Expo`）**：
  - **进场曲线（Enter）**：`cubic-bezier(0.08, 0.57, 0.27, 1.00)` · **`200ms`**
  - **离场曲线（Exit）**：`cubic-bezier(0.53, 0.00, 0.99, 0.36)` · **`155ms`**
  - **展开语法**：`Slide + Clip Curtain`（`14px` 边缘自适应轴向位移 + 90° `clip-path: inset(...)` 幕帘展开 + 快速不透明度入场），内部微交错 `14ms`（硬封顶 ≤ `60ms`，实时输入检索时禁用交错保 0ms 响应）
  - **信号刀锋滑移（Blade Glide）**：`160ms`（`W4` 游标刀锋 / 游标轨道 / `sigv-launcher` Pivot 下划线）
  - **OSD 棱镜**：`115ms` 进场 / `85ms` 离场 / `95ms` 连续值指数追踪（连按防闪烁重置计时）
  - **通知栈（Notify）**：`24px` 右侧切入 + FLIP 垂直补位（悬停暂停 `2px` 倒计时）
  - **日历展开/收起**：`200ms` 展开 / `155ms` 收起（双态零过冲快门）
- **内置可选人格**：`SIGV Expo`（默认）、`Tactical Snap`（`130ms / 80ms`）、`Sculptural Glide`（`260ms / 155ms`）、`Zero Motion`（`0ms / 0ms` 无障碍/极限省电）。
