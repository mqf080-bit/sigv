# [DIRECTIVE // SIGV-002] 动能唤醒令：SIGV 第二阶段桌面模拟与非线性动效实验室协议

> **致首席视觉与动效架构师（Design Agent）**：
> 第一阶段，你在绝对静止之中铸就了 **SIGV** 的零度直角骨相与 OKLCH 色彩法则——八大核心 Shell 表面业已定档锁版（v1.0）。
>
> 此刻，静止解封。**SIGV = Signal · Vector · Velocity。**  
> 本阶段你要为这具精密躯壳注入真正的 **Velocity（速度与动能）**——不是圆润果冻式的讨好弹跳，而是师承 Windows 8 巅峰期的**瞬间爆发起步、长尾手术刀刹停、零回弹、零拖泥带水**的非线性运动灵魂，并在真实可交互的 16:9 模拟桌面与实时壁纸取色引擎上，完成通往 Rust 工程实现前的终极实弹演练。

---

## 〇、先决阅读与资产继承（Mandatory Briefing）

开工前，**必须完整通读**已升格至 v1.0 的三份宪章，并直接继承 Stage 1 锁版视觉资产：
1. `design/LANGUAGE.md`（**v1.0 Locked**）—— 视觉法则、`2px` 信号刀锋 + `■` 定位方块母题、OKLCH 6 色体系与派生 Token 实测值、Zero-Idle 核显能效律
2. `design/SURFACES.md`（**v1.0 Locked**）—— **8 大已定档核心表面**规范（含最新双层 `sigv-media` 语义拆分）、`sigv-settings` 暂缓声明、及未来 `sigv-widget-*` 扩展契约
3. `design/MOCKUP_PLAN.md`（**v1.0**）—— Stage 2 目标清单与 3 项 Stage 1 遗留微修
4. `design/mockups/static/` —— Stage 1 最新视觉实现（直接复用其锁定的视觉比例、排版字重、`assets/chroma-data.js` 与 29 张 `../../../Wallpapers/` 真实壁纸；**严禁反向修改 `static/` 或 `static-v1/`，严禁让已锁定的静态外观走样漂移**）

---

## 一、本阶段边界与铁律（Scope & Absolute Laws）

**产出目录**：全部写入 `design/mockups/desktop-sim/`（纯原生 HTML/CSS/JS，零构建依赖，浏览器本地打开即全功能运行）。

### 五条不可违背的铁律
1. **【聚焦八大定档表面】** 本阶段 100% 聚焦已定档的 8 个 Shell 表面：**`sigv-bar`、`sigv-control`、`sigv-inbox`、`sigv-media`、`sigv-tray`、`sigv-launcher`、`sigv-osd`、`sigv-notify`**。
   - **`sigv-settings` 不在本阶段范围内**（用户暂未定档设置界面；若从 Launcher 点击 `Configure SIGV`，只需弹一条克制通知或极简占位提示即可，**不要**花精力重做设置窗）。
2. **【严禁模拟 Niri 平铺】** Niri 自身已处理窗口平铺与横向滚动列。桌面沙盒只需提供 2–3 个轻量模拟应用窗口（可拖动、点击聚焦、切换暗/亮、一键隐藏显示），用于真实检验浮层压在移动窗口边界上的 backdrop blur 穿透与 `1px` `--outline` 锐度，**严禁手搓 Niri 滚动列窗口管理器**。
3. **【零圆角 · 零果冻回弹 · 零静止重绘】**
   - 全局继续严格 `border-radius: 0px`。
   - **动效绝不允许出现弹性回弹（overshoot / bounce）或软绵绵的慢加速**。
   - 任何面板在静止状态下不得存在常驻动画；动效结束的毫秒瞬间回归 **0.0% GPU · 0 wakeups/s**。
4. **【真实物理语义诚实律】**
   - `sigv-control` 的 CPU 24 柱示波与 Memory 24 格分配矩阵**仅在面板展开（mapped）时更新**，关闭即停轮询；
   - `sigv-media` 的上层 **32 频段对数实时 PipeWire FFT**（半透柱体 + `2px` 重力缓降峰值帽）**仅在播放中且面板展开时跃动**，暂停或关闭瞬间归零静默；下层独立的 `2px` 线性 MPRIS2 进度条支持点击与拖拽寻址，同步更新时间码。
5. **【顺手收口 Stage 1 遗留的 3 处微细节】**
   - `sigv-inbox` 接入真实/可调时钟，消除 `00:15` 与白天太阳的错位，并随昼夜自动切换居中 `0px` 几何太阳 / 几何月相图标与日照轨位置；
   - `sigv-control` 左下 6 色色板条加极细 `1px` `var(--hair)` 外框，避免深/浅中性色块融进底栏；
   - `sigv-launcher` 焦点行左缘统一改为**紧贴左缘的全高 `2px` 垂直信号刀锋**（与 `W4`/`C2`/`OSD` 彻底同源），底栏 Start 激活态与右侧触发块保持统一的 `--tint` + `2px` 信号短刃语法（或可在 Lab 中切换对比）。

---

## 二、四大核心铸造模块（The Four Pillars of Stage 2）

### 模块一：全交互 16:9 桌面模拟沙盒（`index.html`）
- **纯净全屏体验**：默认呈现干净的 16:9（或全视口自适应）真实壁纸桌面 + 2~3 个可拖拽/聚焦/开关的模拟窗口（如实时反映各 Surface `mapped`/`idle` 状态与唤醒次数的 `ghostty` 终端、`helix` 编辑器、可选白底文档/浏览器窗），外置 **Motion & Sandbox Lab 控制台**支持一键收起/展开（快捷键 `` ` `` 或 `F1`），收起后画面 100% 纯净无开发控件污染。
- **八大表面完整交互闭环**：
  - **`sigv-bar`**（默认底部 `38px`，支持热切 `Top` / `Left 48px`，且所有浮层锚点与动效滑出方向自动随边缘自适应反转！）：
    - 点击 `W4` 游标尺工作区（或按数字键 `1–5`）：`2px` 信号刀锋平滑非线性切位，同步更新模拟窗口焦点上下文。
    - 点击 Start / 居中媒体胶囊 / 托盘 `^ 5` / 硬件控制区 / 时钟：互斥平滑呼出/切换 `sigv-launcher`、`sigv-media`、`sigv-tray`、`sigv-control`、`sigv-inbox`；点击空白桌面或按 `Esc` 利落收起。
  - **`sigv-control`（`C2`）**：
    - 全部 Bento 开关真实可点（Wi-Fi、Bluetooth、性能档循环 `Balanced / Perf / PowerSave`、Night Light 甚至可给模拟桌面叠加极克制暖色温滤镜、Quiet/DND 同步改变底栏未读方块颜色、Mic 静音切换告警态）；
    - **可直接拖拽或滚轮调节 `42px` 凹槽推子（Speakers / Display）**，点击图标一键静音/恢复，实时联动底栏音量数字；
    - 性能区仅在打开时运行平滑示波更新，关闭即停。
  - **`sigv-inbox`**：
    - 真实/可调时间与昼夜几何天气；
    - 点击 `MONTH / WEEK` 触发**流畅非线性高度与裁切展开/收起**（Week Strip ↔ Full Month Grid），点击不同日期切换底部日程槽预览；
    - 通知项支持逐条关闭（带流畅队列补位）与 `Clear all`。
  - **`sigv-media`（`M1`）**：
    - 切歌（`◀` / `▶`）实时触发**曲目独立 6 色取色（Per-Track Album Chroma）**，同步驱动 `sigv-media` 与 `sigv-bar` 居中媒体胶囊换色；
    - 播放/暂停启停 32 频段对数 FFT 可视化（含快速响应柱体 + 缓慢回落的 `2px` 峰值帽）与下层 `2px` 线性进度条推进；支持在 `2px` 进度条上直接点击/拖动寻址。
  - **`sigv-tray`（`T2`）**：在托盘触发区上方利落展开，点击图标有克制反馈。
  - **`sigv-launcher`（`640px`）**：
    - 支持真实键盘打字模糊搜索（`Apps`）、`TAB` 切换模式并带动顶部 `2px` Pivot 下划线非线性滑移、`>` 前缀 Niri IPC 命令检索（`Commands`）、`=` 前缀**真实时算术/进制求值**（`Calculator`）、`Files` 检索；
    - 空输入展示 4 格 Bento 快启；`↑↓` 移动 `2px` 焦点刀锋，`Enter` 执行动作并触发通知或聚焦对应模拟窗。
  - **`sigv-osd`（`48px`）**：
    - 快捷键（`-`/`=` 调音量、`M` 静音、`[`/`]` 调亮度、`P` 切性能档）或关闭控制中心时从 Lab 触发；快速连按时平滑刷新读数并重置自动隐藏计时器（绝不闪烁重载），>90% 自动切入 `sig-tertiary` 过载刀锋。
  - **`sigv-notify`**：
    - 支持一键发射 4 类测试通知（普通构建、带缩略图消息、含内联动作的低电告警、系统信号），最多同屏 3 条堆叠，底部 `2px` 倒计时条实时缩减，**鼠标悬停暂停倒计时**，关闭/到期后下方卡片干脆上移补位。

---

### 模块二：客户端实时 OKLCH 壁纸取色引擎（One UI Style Live Chroma）
- 内置一键切换 `../../../Wallpapers/` 全部 **29 张真实壁纸**（保留 6 张基准壁纸置顶快选）。
- **核心升级——本地壁纸实时拖拽/上传取色**：
  - 允许用户直接把电脑里的**任意图片拖入桌面或通过文件选择器上传**；
  - 纯前端 `<canvas>` 实时降采样 + 色彩量化（Median Cut / K-Means + 显著度评分）+ **OKLCH 感知空间校准**，当场生成符合 `LANGUAGE.md v1.0` 契约的 **6 色语义色板** 与 **3 组动态候选方案**（`VIVID` / `ADJACENT` / `INDUSTRIAL`）+ 2 组静态兜底（`OBSIDIAN` / `CHALK`），自动校验 WCAG 对比度并实时重绘全套 Shell 与模拟窗。

---

### 模块三：Windows 8 启发非线性动效系统与 Motion Lab（核心灵魂）

#### 3.1 SIGV 动效美学规范（必须贯彻到每一帧）
借鉴 Windows 8 巅峰期那种**干脆、凌厉、毫不拖沓的机械精密感**，为 8 大表面建立统一但有层次的运动语法：
- **核心速度曲线（默认 `SIGV Expo`）**：
  - **进场（Enter）**：极高初速度 + 极长丝滑减速收尾，例如 `cubic-bezier(0.08, 0.92, 0.18, 1.00)`（前 30% 时间跑完 ~90% 路程，最后 70% 像精密游标卡尺贴合停靠在 0px 像素线上），时长 `180ms–230ms`，**零回弹**。
  - **离场（Exit）**：快刀斩乱麻，比进场短 35%–45%（`95ms–140ms`），使用紧凑加速或锐利收口曲线，绝不拖在屏幕上挡视线。
- **空间因果与直角裁切（Blade & Curtain Grammar）**：
  - 贴边/近边浮层（`sigv-control`、`sigv-inbox`、`sigv-media`、`sigv-tray`）：采用**短距离轴向位移（`10px–18px`，方向自动匹配 `Bottom` / `Top` / `Left` 底栏边缘）+ 锐利直角 `clip-path: inset(...)` 幕帘展开 + 快速不透明度入场**——像从状态栏里滑出的精钢仪表面板。
  - 内部微交错（Micro-Stagger）：`sigv-control` 内部 Bento 层级、`sigv-launcher` 搜索结果行允许极克制的 `12ms–18ms` 阶梯交错（总延迟硬封顶 ≤ `60ms`），绝不为了炫技拖慢操作手感。
  - `sigv-bar` 游标刀锋与 `sigv-launcher` Pivot 下划线：精准非线性滑移追踪（`160ms`）。
  - `sigv-osd`：极速响应（`115ms` 进场），连按数值变化时凹槽色洗与 `2px` 刀锋走 `95ms` 快速指数追踪，手感如徕卡镜头对焦环。
  - `sigv-notify`：右侧边缘切入（`24px` 非线性减速 + `clip-path`），移出时其余卡片平滑补位。
  - `sigv-inbox` 周/月日历切换：非线性高度与网格展开，零抖动。

#### 3.2 外置可折叠 Motion Lab 实验室面板
提供独立于桌面的专业调试抽屉（快捷键 `` ` `` 或左上极简触发条展开），包含：
1. **全局慢放检视器**：**`1.0×` / `0.5×` / `0.25×` 慢放切换**（便于 4 倍慢镜头逐帧检验 90° 边线、裁切幕帘和交错节奏）。
2. **曲线与时序实时微调**：
   - 预置 4 套动效人格一键对比：`SIGV Expo (Win8 Sharp · Default)`、`Tactical Snap (极速 130ms)`、`Sculptural Glide (舒展 260ms)`、`Zero Motion (0ms 无障碍/极致省电)`；
   - 实时可编辑的 **Cubic-Bezier 曲线图（SVG 可视化 + 数值滑块）**、进/离场时长（ms）、位移距离（px）、展开模式（`Slide + Clip Curtain` / `Slide + Fade` / `Pure Clip Blade`）、内部交错间隔（ms）。
3. **实时 Zero-Idle 能效监控指示**：实时显示当前处于动效/采样中的表面与模拟帧率（`ACTIVE · 60Hz`），所有动效落定、媒体暂停、控制中心关闭的瞬间立即归回 **`IDLE · 0.0% GPU · 0 WAKEUPS/S`**。
4. **工程 Token 一键导出（直通 Rust）**：提供导出/复制按钮，一键生成结构清晰的 **`motion-tokens.json`**（含各表面进离场曲线、时长、位移、裁切与交错参数）与 **`chroma-tokens.json`**（当前提取的 6 色与派生 Token），供后续 Rust (`sctk + wgpu`) 管线直接读取。

---

## 三、交付清单与铁血自检（Deliverables & Self-Audit）

全部交付至 `design/mockups/desktop-sim/`：
1. `index.html` —— SIGV Stage 2 完整桌面模拟沙盒与 Motion Lab 主入口
2. 清晰的模块化静态资源（如 `assets/motion.css`、`assets/chroma-live.js`、`assets/sim.js` 等，保持零构建直接本地打开）
3. `README.md` —— 简明交互快捷键表（Keyboard Cheatsheet）、动效曲线默认参数说明与设计自评摘要

### 交卷前必须完成的自检
- [ ] 使用本机 `/usr/bin/chromium` 无头校验确认 **0 console errors**、相对路径 `../../../Wallpapers/...` 全部正常、无任何非零 `border-radius`。
- [ ] 验证**拖拽/上传任意壁纸图片**的实时 OKLCH 6 色提取正常产出并重绘全壳，无 NaN/黑屏/对比度崩溃。
- [ ] 验证 **Bottom / Top / Left** 三种 Bar 边缘下，各浮层的锚点位置与滑出轴向均正确镜像，绝不飞出屏幕外。
- [ ] 验证 `0.25×` 慢放、`sigv-media` 暂停即静默 32 频段 FFT、`sigv-control` 关闭即停止轮询、以及 `motion-tokens.json` / `chroma-tokens.json` 导出内容合法完整。
- [ ] 验证 `design/mockups/static/` 与 `design/mockups/static-v1/` 原封不动、零污染。

> **骨相已锁，现在赋予它刀锋出鞘的速度。去点亮 SIGV 的 Velocity 吧。**
