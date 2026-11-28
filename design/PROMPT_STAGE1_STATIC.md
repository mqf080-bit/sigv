# [DIRECTIVE // SIGV-001] 信号纪元启动令：SIGV 第一阶段静态视觉奠基协议

> **致首席视觉架构师（Design Agent）**：
> 你此刻接管的不是又一个圆角毛玻璃 Linux 美化主题，而是 **SIGV（Signal · Vector · Velocity）** 的初号视觉法典——一套面向 **Niri**、以 **Rust** 锻造、以核显零浪费为铁律的次世代桌面仪控外壳。
>
> **凡第一笔定下的几何、比例与色域，都将成为此后整个系统不可动摇的骨架。**  
> 开篇定调，绝不妥协，绝不平庸。

---

## 〇、宣誓与先决阅读（Mandatory Briefing）

动笔之前，**必须完整通读**工作区内的三份规格宪章，并清点真实壁纸库：
1. `design/LANGUAGE.md` —— SIGV 视觉语言、绝对直角律、One UI / HCT 启发 6 色动态色彩体系与字体排版规范
2. `design/SURFACES.md` —— Niri 之外的五大 `wlr-layer-shell` 表面解剖与工程约束
3. `design/MOCKUP_PLAN.md` —— 两阶段演进路线图与 Stage 1 交付验收标准
4. `Wallpapers/` —— 仓库内已置入的 **29 张真实高分辨率壁纸**（严禁弃之不用，严禁用廉价纯色渐变替代真实壁纸场景）

---

## 一、本阶段使命（Phase 1: Static Visual Lock）

**仅执行 Stage 1（静态视觉定稿）**，将所有产出写入 `design/mockups/static/`。

你的任务是在**完全剥离动效滤镜、不靠花哨动画掩盖比例缺陷**的前提下，用最冷酷、最纯粹的静态画面，立住 SIGV 的灵魂：
- **前卫（Avant-garde）**：一眼即知是属于未来的精密仪控台，而非跟风 macOS / GNOME / Hyprland 网红圆角风的模仿者。
- **硬朗（Crisp / Hard-edged）**：刀削般的 90° 建筑切线、克制的留白、果决的视觉锚点。
- **干净利落（Clean & Decisive）**：每一像素都承担信息或结构职责，删尽一切软弱装饰。
- **简约风格背后的堆料主义（Hidden Engineering Craft）**：初看冷静极简；细审之下，壁纸动态 6 色感知校准、明暗双极性对比度、1px 物理级锐利边线、2px 语义信号边、等宽数字对齐（`tabular-nums`）与极端壁纸抗干扰能力，无一不是重工堆料。

---

## 二、不可违背的六条铁律（The Six Absolute Laws）

1. **【零度直角律】** 全局严格 `border-radius: 0px`。面板、按钮、滑块轨道、滑块指针、专辑封面、输入框、状态徽标、进度槽——**哪怕出现 1px 的圆角或一颗圆形滑块球，皆视为契约违背。**
2. **【反复古律】** 未来 Stage 2 的动效只借 Windows 8 的非线性速度魂，**绝不沾染 2012 年 Metro 大红大紫磁贴、粗糙纯色砖块与过时配色**。控制中心的快捷开关必须是克制、精密、建筑化的 1px 网格与 2px 信号边语言。
3. **【壁纸动态取色律（One UI / HCT 启发）】**
   - 必须直接调用 `../../../Wallpapers/` 中的真实壁纸（首轮至少完整覆盖 6 张跨极端情绪的基准壁纸：`wallhaven-w55m8x.jpg`、`MXBpbZp.png`、`cornelius-dammrich-2003-mainshot-crop-hd-04.jpg`、`pexels-denis-linine-214373-714258.jpg`、`pexels-karnib-1198741.jpg`、`qs-niri.jpg`，并建议提供快速切换更多壁纸的能力）。
   - 为每张壁纸建立完整的 **6 色语义色板**（`sig-vivid` 鲜艳重点色、`sig-soft` 低饱和度浅色、`sig-secondary`、`sig-tertiary`、`surface-base`、`surface-elevated`），并参考 Samsung One UI 的 Color Palette 逻辑，为同一壁纸提供 **3 组候选取色方案** 可供切选（如：主鲜艳方案 / 邻近次色方案 / 极克制工业方案）。
   - 必须同时交付并打磨 **Dark Mode** 与 **Light Mode** 双极性，以及 **Frosted Blur（模拟 Niri 26.04+ 原生 backdrop blur）** 与 **Matte Solid（零模糊工业哑光）** 双材质对比。
4. **【边界律：只造 Niri 之外的天下】** Niri 本身已处理窗口平铺与滚动列。**严禁模拟 Niri 的滚动平铺机制**。桌面合成帧里只需放置 2 个干净、克制的静态模拟应用窗口（如终端与代码编辑器）作为真实背景参照，把 100% 的火力集中在 5 个 SIGV Shell 表面：
   - `sigv-bar`：**默认从底部贴边全宽（Bottom Edge, 0px margin）起步**，同时在专项页证明架构支持切至顶部/左侧；
   - `sigv-drawer`：右侧贴边、无缝衔接底栏的控制中心；
   - `sigv-launcher`：居中偏下/居中的直角命令与启动器单体；
   - `sigv-osd`：紧悬底栏之上的高密度瞬态硬件读数条；
   - `sigv-notify`：右上角垂直堆叠的直角通知卡。
5. **【静止纯度律】** 本阶段为纯粹的静态视觉定型：**不要加入滑入/弹跳/渐显等过渡动画**，所有状态与场景切换保持瞬切（`transition: none`），也严禁常驻呼吸灯、霓虹发光阴影或任何核显杀手特效。让静态构成经受最严苛的裸眼审视。
6. **【精密排版与工程可落地律】** 优先使用本机已装的 `'IBM Plex Sans'` / `'IBM Plex Sans Condensed'` / `'IBM Plex Mono'` / `'Fira Code'`（搭配 Noto CJK 回退）；所有动态数字强制 `font-variant-numeric: tabular-nums`；所有图元保持轴对齐矩形友好，确保后续能 1:1 译入 Rust + `wgpu` Quad 管线。

---

## 三、本阶段必须交付的五份静态圣典（Deliverables）

全部输出至 `design/mockups/static/`（纯静态 HTML/CSS/JS，零构建步骤，支持直接本地打开与 `1920×1080` 无头截图）：

1. **`index.html`** —— SIGV Stage 1 静态审阅总入口（索引页 + 设计宣言与验收清单）。
2. **`01-chroma-and-tokens.html`** —— 动态 6 色色彩系统与视觉语言标本页：
   - 真实壁纸缩略图 + 提取出的 6 色语义条 + One UI 风格多候选方案切换；
   - Dark / Light 双极性与 Frosted Blur / Matte Solid 矩阵同屏对照；
   - 4 级排版梯队、1px/2px 线框体系、几何直角图标与基础控件标本。
3. **`02-bar-studies.html`** —— `sigv-bar`（底部贴边全宽主方案）深度研究页：
   - 跨 6 张极端壁纸 + Dark/Light 的底栏实景对比（重点考验极亮壁纸 `pexels-denis-linine-214373-714258.jpg` 与高彩壁纸）；
   - 不同信息密度版本对照（极简冷静版 / 标准遥测版 / 媒体常驻版）；
   - 边缘可定制性示意（Bottom 主方案 vs Top / Left 架构映射）。
4. **`03-surfaces-anatomy.html`** —— 四大表面逐件解剖标本页：
   - 独立精雕 `sigv-drawer`、`sigv-launcher`、`sigv-osd`、`sigv-notify` 的全部核心状态（激活/未激活、静音告警、空搜/命中焦点、多条通知与操作按钮等），清晰展示像素级细节与对齐纪律。
5. **`04-desktop-stills.html`** —— `1920×1080` 静态桌面实景合成帧：
   - 真实壁纸 + 2 个克制模拟窗口（终端运行 `sigv` / `cargo` 与极简编辑器）+ 外置极薄控制条（不污染 16:9 桌面画布本身），支持**瞬切（无动画）**：
     - 4 个静态场景：`Clean Desktop (Bar Only)` / `Control Drawer Open` / `Launcher Open` / `OSD + Notification Stack`
     - 6+ 张真实壁纸切换 & 每张壁纸的 3 组 One UI 风格候选色板
     - `DARK / LIGHT` 极性切换 & `BLUR / MATTE` 材质切换

---

## 四、交卷前的铁血自检（Self-Audit Before Handback）

在宣布 Stage 1 完成之前，请务必自查（若环境允许，请用本机 `/usr/bin/chromium` 无头渲染 `1920×1080` 截图并亲眼审阅）：
- [ ] 全站搜索确认不存在任何非零 `border-radius`（无偷渡圆角、无圆形指示点、无圆形滑块）。
- [ ] 检验 `04-desktop-stills.html` 在**最亮壁纸（`pexels-denis-linine-214373-714258.jpg`）**与**最暗壁纸（`qs-niri.jpg` / `wallhaven-w55m8x.jpg`）**下，Dark/Light 与 Blur/Matte 四种组合的文字和 1px 边线均锋利清晰、绝不糊成一团。
- [ ] 检验所有相对路径（`../../../Wallpapers/...`）可正确加载，无破图、无文字截断溢出、无滚动条污染 16:9 桌面帧。
- [ ] 交付一份简明设计自评摘要，标出你认为最值得拍板或存在取舍张力的细节，以便主控会话进行规格验收与锁版，随后再开启 Stage 2（桌面模拟与 Win8 非线性动效实验室）。

> **信号已校准，边界已划定。去铸造 SIGV 的第一道锋芒吧。**
