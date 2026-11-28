# [DIRECTIVE // SIGV-003] 中枢重构令：SIGV 第三阶段全功能桌面控制中心精工设计协议

> **致首席视觉与交互架构师（Design Agent）**：
> 前两阶段，你已经为 **SIGV** 锁死了八大核心 Shell 表面的冷峻骨相（v1.0）与 Win8 启发非线性动能（Stage 2 `SIGV Expo`）。
>
> 现在，我们要攻克整座系统最难、也最见功力的核心堡垒——**`sigv-settings`（全功能桌面控制中心）**。
>
> 过去 v0.9 的 `SIGV Studio` 是一张惊艳的海报，但它装不下一整台 Linux/Niri 工作站的全部精密脉络。这一次，**彻底推翻海报式玩具思维**，以建筑化三段式工作台为骨架，锻造一座配得上 SIGV 灵魂的**终极系统仪控中枢**：前卫、硬朗、干净利落，在极致克制的 0px 几何背后，隐藏着 Wi-Fi/蓝牙/PipeWire 路由、Niri 多屏拓扑与键位治理、OKLCH 动态色板工坊、小组件编排、Win8 动效实验室与 TOML/KDL 双向热重载的重工堆料。

---

## 〇、先决阅读与资产继承（Mandatory Briefing）

动手之前，**必须完整通读**工作区全部四份宪章，并无缝继承前两阶段锁定资产：
1. `design/SETTINGS_SPEC.md`（**本阶段最高纲领**）—— 全功能控制中心 11 大域架构、三段式工作台规范、情境检查器与双向配置契约
2. `design/LANGUAGE.md`（**v1.0 Locked**）—— 0px 直角律、`2px` 信号刀锋 + `■` 定位方块、OKLCH 6 色体系与 `SIGV Expo` 锁定动效曲线
3. `design/SURFACES.md`（**v1.0 Locked**）—— 8 大定档表面与 §3 未来小组件扩展契约
4. `design/mockups/desktop-sim/` —— 直接复用其验证成熟的 `chroma-live.js`（实时 OKLCH 壁纸取色）、`motion-engine.js`（`SIGV Expo` `200ms/155ms` 零回弹曲线与 SVG 贝塞尔编辑器）与 29 张 `../../../Wallpapers/` 真实壁纸（**严禁改动 `static/`、`static-v1/` 或 `desktop-sim/` 中的任何文件**）

---

## 一、产出位置与边界铁律（Deliverable Scope & Absolute Laws）

**产出目录**：全部写入 `design/mockups/settings/`（纯原生 HTML/CSS/JS，零构建依赖，`file://` 与本地 HTTP 均可全功能交互）。

### 六条绝对铁律
1. **【反平庸三段式铁律】** 严格落地 **左窄索引轨（`236px`） + 中主画布（弹性宽敞） + 右情境检查器（`360px` 按需展开/可一键收起）**。
   - 绝对不做圆角药丸侧边栏、不做 iOS/GNOME 式胖气泡分组框；
   - 左侧导航采用四组清晰架构分域 + 紧贴左缘全高 `2px` `sig-vivid` 信号刀锋选中态 + 右侧实时微状态读数（Live Rail Telemetry）。
2. **【全站 0px 零妥协 + 统一 SIGV 原生控件词典】**
   - 全局强制 `border-radius: 0px`，绝不退回原生 `<input type="range">` 圆球或默认 `<select>` 丑下拉；
   - 所有滑块采用 SIGV 标志性的 **42px（或紧凑 34px）凹槽标尺推子（Recessed Meter Fader：`2px` 刀锋 + 刻度 + ExtraLight 读数）**，所有开关用 `0px` 方形开关（`.sw0`），所有多选切换用等宽分段轨（`.seg0`），所有设备/键位清单用克制 `1px` `--hair-soft` 列表行。
3. **【真正全功能 11 大域，绝不敷衍空壳】** 必须完整做出 `SETTINGS_SPEC.md §3` 定义的 **全部 11 个一级域**，每个页面都具备真实可点的状态联动、合理的模拟数据与精致排版：
   - **Group 01 · Connectivity & Audio**：`Network`（Wi-Fi / Ethernet / Tailscale & WireGuard VPN / Proxy）、`Bluetooth`（配对/电量/`LDAC·AAC·SBC` 编解码切换/扫描）、`Audio`（PipeWire 输出输入 42px 推子 + **Per-App 分应用混音流** + 降噪与 Quantum Profile）
   - **Group 02 · Hardware & Niri**：`Displays`（**可交互 0px 多屏直角拓扑画布**——支持点击切屏与拖拽对齐物理位置 + 分辨率/刷新率/分数缩放/VRR/多屏 Bar 挂载策略）、`Input & Keybinds`（**Niri & SIGV 联合键位检索与冲突检测表** + 键盘/Fcitx5 + 鼠标触控板）、`Power & Thermal`（电池 Hero 读数、功耗档位、80% 充电阈值保护、息屏/休眠阶梯）
   - **Group 03 · SIGV Shell**：`Appearance`（29 张真壁纸 + 拖拽上传实时 OKLCH 提取 + 5 套 One UI 方案 + 6 色微调 + Dark/Light + Blur/Matte + 模糊半径 + `1px/0px` 轮廓）、`Surfaces`（二级 Pivot 子轨覆盖全部 8 大定档表面精调，含 `Control C2` Bento 模块可视化开关排序与 `Media` 32 频段 FFT 开关）、`Widgets`（面板槽位组件 + 独立 `sigv-widget-*` 桌面小组件管理、Rust/Python 数据源与遮挡零唤醒看门狗）、`Motion & Eco`（正式内建 `SIGV Expo` 动效工坊 + 零回弹 SVG 贝塞尔编辑器 + `1.0× / 0.5× / 0.25×` 慢放现场试播）
   - **Group 04 · System**：`System & Config`（Niri 26.04 `ext-background-effect` 协议自检、`layer-rule` 片段生成、多 TOML/KDL 配置文件热重载状态与一键导出备份）
4. **【情境右栏双模：`LIVE STAGE` ↔ `CONFIG DIFF`】**
   - 右栏绝不死板贴一张壁纸图！必须随当前左侧页面智能切换内容：
     - `Appearance` / `Surfaces` / `Widgets` / `Motion & Eco`：`LIVE STAGE` 呈现对应真实壁纸上的 **1:1 真实 SIGV 表面预览**（修改中栏任意参数立刻反映在右栏！`Motion` 页支持点按钮按当前曲线和慢放倍率现场试播！）；
     - `Displays`：显示选中显示器信号诊断 + 实时生成对应 `niri/config.kdl` `output` 节点；
     - `Network` / `Bluetooth` / `Audio`：显示实时链路诊断（IP/DNS/信道、编解码/电池、PipeWire 采样率与仅本页活跃的微电平条）；
     - `Input & Keybinds` / `Power & Thermal` / `System & Config`：支持默认优雅收起让出宽幅主画布，或一键切出实时配置透视。
   - 全站任一页面切到 **`CONFIG DIFF`** 模式，均实时渲染对应 `~/.config/sigv/*.toml` 或 `~/.config/niri/config.kdl` 配置源码，**被用户改动的行亮起左侧 `2px` `sig-vivid` 变更标线**，并支持一键复制。
5. **【高频工具级打磨：全局 `Ctrl+K` 检索 + 变更追踪 + 单条复位】**
   - 点击左栏搜索框或按 `Ctrl+K` / `/` 呼出全局设置检索，输入任意关键词（如 `vrr`、`ldac`、`fft`、`bezier`、`80%`、`blur`、`keybind`、`widget`）实时筛选全站设置叶节点，回车直达对应页面并将目标项瞬间闪烁高亮 `2px` 信号框；
   - 任意设置偏离默认值时，条目左侧出现细微 `2px` `sig-secondary` 修改标线与 `↺` 单条复位按钮，页头实时更新 `Modified (N)` 计数与 `Reset Page` 按钮。
6. **【动效与核显能效延续 Stage 2 锁版参数】**
   - 页面切换、二级 Pivot 下划线滑移、右栏展开收起、开关与推子追踪，全部严格采用 Stage 2 锁定的 **`SIGV Expo`** 参数（Enter `cubic-bezier(0.08, 0.57, 0.27, 1.00)` `200ms` / Exit `cubic-bezier(0.53, 0.00, 0.99, 0.36)` `155ms`，严禁回弹）；
   - 在真实 1920×1080 模拟桌面背景（含底部 `sigv-bar` 联动响应你的设置改动！）中以 `1280×800px` 居中窗口形态展示（并支持一键切换全视口模式专注审阅设置窗本身），切换壁纸/极性/材质/底栏边缘时**窗外的真实 `sigv-bar` 与桌面壁纸同步即时响应**！

---

## 二、交付物与铁血自检（Deliverables & Verification）

全部输出至 `design/mockups/settings/`：
1. `index.html` —— `sigv-settings` 全功能桌面控制中心交互原型（含桌面实景窗框态 ↔ 满屏审阅态切换）
2. 清晰模块化的静态资源（`assets/*.css`、`assets/*.js`）
3. `previews/` —— 使用本机 `/usr/bin/chromium` 无头渲染至少 **8 张 1920×1080 核心实景截图**（覆盖 `Appearance` 明/暗、`Surfaces`、`Widgets`、`Motion & Eco`、`Displays` 多屏拓扑、`Audio` PipeWire 混音、`Network` 或 `Bluetooth`、以及 `CONFIG DIFF` 透视态与 `Ctrl+K` 全局检索态）
4. `README.md` —— 架构总览、快捷键表、11 域对照表、截图画廊与设计自评

### 交卷前铁血自检
- [ ] 全站 `file://` 与 HTTP 运行 **0 console errors**，全 DOM 严格 **0 处非零 `border-radius`**。
- [ ] 在最亮雪山壁纸（`pexels-denis-linine-214373-714258.jpg`）与暗调壁纸（`wallhaven-w55m8x.jpg`）下分别核验 **Dark / Light × Blur / Matte**，确保三栏边界、42px 推子、多屏拓扑网格与代码差异行全部清晰锐利、无截断溢出。
- [ ] 核验 `Ctrl+K` 全局搜索直达、`Modified (N)` 变更追踪与单条 `↺` 复位、拖拽本地壁纸实时 OKLCH 提取、多屏画布拖拽对齐、`Motion & Eco` 现场试播、以及 `CONFIG DIFF` 实时同步 TOML/KDL 全部真实可用。
- [ ] 确认 `static/`、`static-v1/`、`desktop-sim/` 原封不动、零污染。

> **八大壳层已然成型，现在为 SIGV 铸造真正配得上它的神经中枢。**
