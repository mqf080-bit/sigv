# SIGV UI Mockup Roadmap & Design Agent Brief (v1.0)

本路线图采用两阶段推进：**Stage 1 静态视觉定稿（已完成并锁版核心 Shell）→ Stage 2 桌面模拟与非线性动效原型（准备启动）**。  
唯一权威规格见同目录 [LANGUAGE.md](./LANGUAGE.md)（v1.0 Locked）与 [SURFACES.md](./SURFACES.md)（v1.0 Locked）。

---

## Stage 1：静态视觉探索与组件定稿 —— ✅ 核心 Shell 已定档（v1.0）

- **归档基线**：`design/mockups/static-v1/`（含 15 张 1920×1080 实景预览）
- **当前最新静态工作目录**：`design/mockups/static/`（已合入 1px 极性自适应外框、底栏媒体胶囊专辑独立色同步、32 频段 PipeWire FFT 与独立 2px MPRIS2 进度条拆分、`SIGV Studio` 文案与卡片重心收口）

### Stage 1 锁版验收结果
- [x] **全局 0px 零妥协**：自动化扫描通过，无任何非零 `border-radius`。
- [x] **静止纯度**：零过渡动画、零常驻发光特效、全轴对齐 `wgpu` Quad 友好。
- [x] **壁纸动态 6 色体系**：覆盖 `Wallpapers/` 29 张真实壁纸与 6 张极端基准壁纸（含高光雪山压测），5 套候选方案 + Dark/Light × Blur/Matte 全通过。
- [x] **8 大核心 Shell 表面全部定档**：`sigv-bar`（Bottom 默认 + `W4` 游标尺）、`sigv-control`（`C2` Bento + 42px 凹槽推子 + Zero-Poll 示波/内存矩阵）、`sigv-inbox`（天气 + 日照轨道 + 可展开月历 + 通知）、`sigv-media`（`M1` 专辑独立取色 + 32 频段实时 FFT + 独立 2px 进度条）、`sigv-tray`（`T2`）、`sigv-launcher`（640px 双行命令台）、`sigv-osd`（48px 凹槽棱镜）、`sigv-notify`（344px 通知栈）。
- [ ] **`sigv-settings` 暂不定档（Draft）**：保留现有 `SIGV Studio` 作为探索参考，不阻塞 Stage 2；后续另开专项打磨设置界面。
- [x] **小组件扩展契约已预留**：`SURFACES.md §3` 已建立面板槽位与独立 `sigv-widget-*` 扩展规范。

### 顺带转入 Stage 2 顺手打磨的 3 项微细节（非阻塞）
1. `sigv-inbox` 动态沙盒接入真实/可调时钟，消除静态稿中 `00:15` 与白天太阳图标的时间错位（随日出/日落自动切太阳/月相几何图标）。
2. `sigv-control` 左下角 6 色色板条补 `1px` 极细边框，避免暗色/亮色第 5、6 中性色块融进底栏。
3. 视手感统一 `sigv-bar` 左下 Start 按钮激活态（实色块 vs `--tint` + 2px 信号刃）及 `sigv-launcher` 焦点行左缘标记（小方块 vs 全高 2px 刀锋）。

---

## Stage 2：桌面模拟与非线性动效原型（Desktop Simulation & Motion Lab）—— ✅ 已完成并锁版动效参数

- **交付目录**：`design/mockups/desktop-sim/`（全原生 HTML/CSS/JS，零构建，0 console errors，0 处非零 `border-radius`）
- **已验证并锁版**：
  - [x] 8 大定档核心表面完整交互闭环 + 3 边缘（`Bottom / Top / Left 48px`）镜像锚定与动效向量自动反转；
  - [x] 针对 Niri 动态多工作区的定宽 5 槽 `W4` 滑动游标视窗（Sliding Vernier Aperture）；
  - [x] 客户端 Canvas 实时 OKLCH 壁纸拖拽/上传取色引擎（含 29 张内置壁纸、极端黑白/霓虹图 WCAG 对比度底线锁档与 `chroma-tokens.json` 导出）；
  - [x] Win8 启发非线性动效体系锁版（默认 `SIGV Expo`：Enter `cubic-bezier(0.08, 0.57, 0.27, 1.00)` `200ms` / Exit `cubic-bezier(0.53, 0.00, 0.99, 0.36)` `155ms`，严格零回弹 `y ∈ [0,1]`，支持 `0.25×` 慢放与 `motion-tokens.json` 导出）；
  - [x] Stage 1 遗留 3 处微细节全部闭环（昼夜几何太阳/月相联动、6 色条 `1px` 细框、`sigv-launcher` 左缘全高 `2px` 刀锋与 Start 激活语法统一）；
  - [x] Zero-Idle 物理诚实律验证通过（`sigv-control` 关闭停轮询、`sigv-media` 暂停/关闭归零静默、`IDLE · 0.0% GPU · 0 WAKEUPS/S`）。

---

## Stage 3：设置界面专项精细化设计（`sigv-settings`）—— ✅ 已完成并总锁版（v1.0 + V1.1 精修通过）

- **交付目录**：`design/mockups/settings/`（全原生 HTML/CSS/JS，11 张 1920×1080 实景预览，25/25 CDP 断言通过，0 console errors，0 处非零 `border-radius`）
- **核心达成**：
  - [x] 全功能桌面控制中心（4 组 11 大域：Network / Bluetooth / Audio PipeWire · Displays Niri 多屏拓扑 / Input & Keybinds 冲突检测 / Power & Thermal · Appearance OKLCH 工坊 / Surfaces 8 表面 / Widgets 扩展中枢 / Motion & Eco · System & Config）；
  - [x] 建筑化三段式工作台（`236px` 实时遥测左轨 + `Ctrl+K` 全局检索 ｜ 中栏纯粹 Niri 化编辑页头与三区分离精密 `.mfader` 推子 ｜ `360px` `→|` 可折叠情境右栏 `LIVE STAGE` ↔ `CONFIG DIFF`）；
  - [x] V1.1 全部 5 项像素精修 + 去冗余页头按钮验收全绿（零裁切、零刀锋劈字、零副标题截断、完整 C2 遥测微缩预览与壁纸库整行收口）。

---

## 下一阶段：Rust 工程架构选型与 `sigv` 骨架搭建 —— 🔜 Ready to Start

设计三部曲（Stage 1 静态视觉 → Stage 2 桌面模拟与 Win8 动效 → Stage 3 全功能设置中心）已全部锁定为 **v1.0 设计基线**，可正式切入 Rust 渲染底座选型（`sctk + wgpu` 自研管线 vs `Slint` vs `iced`）、Wayland `wlr-layer-shell` + Niri IPC / `ext-background-effect` 协议验证及 Python 辅助脚本解耦架构设计。
