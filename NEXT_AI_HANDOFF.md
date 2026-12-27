# 木笺 · Woodnote 交接（2026-12-27，会话交接）

本文件只记录事实与已确认口径，供下一会话接手。视觉改版尚未从 HTML 样稿移植到 Rust。

## 1. Git 现状

- `origin/main` 与 `gitee/main` 都停在 `62db402`。`62db402` 是 `v0.5.0-preview.1` 发布后的文档收尾提交（发布代码为 `6d9666d`，tag 为 `v0.5.0-preview.1`）。公开版本仍是 `v0.5.0-preview.1`，本轮未改版本号、README、CHANGELOG。
- 本地 `main` 比远端多 1 个已提交但未推送的代码提交：`e5ce585`，提交信息 `feat: apply woodnote design system to overview, outline and toolbar`。它包含第一轮 GDI+ 设计系统改版；源码没有再改。
- 本地 `main` 上另有本交接提交，提交信息 `docs: hand off mock-based visual port`，只包含 `NEXT_AI_HANDOFF.md` 和 `design-review/mock/` 下的 `.html`、`.css`、`.svg` 文件。没有推送。
- 未提交/未跟踪：整个 `design-review/` 目录除上述样稿源码外仍未纳入 Git，包括 `design-review/mock/*.png` 截图、`design-review/round-0/`、`design-review/round-1/`、`design-review/round-2/` 评审产物。工作区没有其它未提交的 Rust 修改。

## 2. 已完成

### 设计 token 与字体

- `docs/DESIGN.md`：木笺设计规范（纸、墨、朱砂颜色分层；八种传统颜料；圆角、描边、阴影；字号阶梯）。
- `src/ui/theme.rs`：配色 token、八种分类颜料映射、圆角与字号常量，以及对比度、颜料色差、朱砂区分等测试。
- `src/ui/display_font.rs`、`tools/build_display_font.py`、`assets/fonts/`：从本机 Noto Serif SC 生成的内嵌展示宋体子集（`woodnote-serif.ttf`，29,976 字节，148 字符，字体族名 `Woodnote Serif`，附 OFL 许可）。只给固定文案使用；动态文件夹名/软件名仍用 Microsoft YaHei UI。

### GDI+ 底层

- `src/gdi.rs`：第二个字体族与私有字体集、ClearType 按物理像素绘字、程序内生成木纹平铺与路径渐变柔影、虚线笔、圆角折线；4 项像素级测试覆盖字体、子像素、木纹、柔影。
- `src/winapp/chrome.rs`：顶栏布局纯函数与不重叠测试；`src/winapp/menu.rs`：自绘弹出菜单模型、排版、子菜单翻转、键盘导航与命中测试。

### 第一轮 GDI+ 改版（已被样稿取代，只作为基础）

- `e5ce585` 修改了 `src/winapp/render.rs`、`input.rs`、`mod.rs`、`gdi.rs`、`theme.rs` 并新增 `display_font.rs`、`chrome.rs`、`menu.rs`，引入了：顶栏「朱印 + Woodnote Serif 木笺 + 字体层级」、新的状态栏/画布控制条、自绘纸面菜单（替换原生菜单与旧分组下拉）、画布木案/墨印根节点/纸白卡片/颜料色脊/墨色路线、纸本目录版文件夹树。
- 该版本在 `E:\dev\rust\tmp\woodnote-design-target\release\woodnote.exe` 构建过，大小 1,538,560 字节；记录到 `cargo test --all-targets` 153 passed（库 138 + bin 15），`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --all -- --check` 通过。这些测试只说明既有功能与新增基础测试通过，不代表视觉已按最终样稿完成。
- 由于之后审美方向与样稿确定，上述第一轮 GDI+ 的布局/视觉只能作为可复用的底层，不作为最终移植目标。

### 五张 HTML 样稿（已获认可，视觉唯一基准）

位于 `E:\Woodnote\design-review\mock\`（`.html`/`.css`/`.svg` 已随本交接提交；PNG 截图在工作区未跟踪）：

- `overview.html` / `overview.png`：生命模式总览（居中的书页构图：墨印居中，左右两翼各五张分类纸笺）。
- `outline.html` / `outline.png`：文件夹树（纸本目录页）。
- `toolbar.html` / `toolbar.png`：顶栏与「更多」纸面菜单展开态。
- `expanded.html` / `expanded.png`：展开一个分类「开发与数据」（使用 `examples/seed_demo.rs` 该分类 8 个软件；左侧九项收成紧凑纸笺，右侧展开纸叶）。
- `dense.html` / `dense.png`：217 项全开（使用 `dense_217_fixture` 数量 28/14/11/9/26/15/12/22/37/43 与 `Ledger App 000`–`Ledger App 216`，语义缩小的十列纸签）。
- 共用 `mock.css`、`grain.svg`。三张总览/目录/顶栏样稿展示 54 条 `seed_demo.rs` 数据；字体为样稿内引用 `assets/fonts/woodnote-serif.ttf` 与 Microsoft YaHei UI。五张样稿均在 1240×760 下用 Chrome 无头截图并由人眼审看通过。

## 3. 已定决策（移植口径，先确认再动手）

1. **视觉以 `design-review/mock/` 五张样稿为准**：颜色、字体、边框、投影、墨印根节点、颜料书脊、纸纹全部照样稿；样稿是视觉目标，不是重新设计。
2. **只借视觉，不改玩法**：`src/ui/physics.rs`、`src/ui/fan.rs`、`src/ui/repel.rs` 的布局与物理逻辑不改。拖拽归类、弹簧回弹、展开扇出等既有行为保留。
3. **展开一个分类仍然是子卡片从父卡片扇出、弹簧连线、拖拽归类照旧**。`expanded.html` 的“一张大纸列表”方案**不采用**；那张样稿只用于认可视觉语言，不可据此重做交互或把展开区域改成静态列表。
4. **217 项密集画面允许采用样稿的“分类竖列 + 小纸签”做法**，作为缩小后的语义显示；这属于第二步移植，需在不改 `physics.rs`、`fan.rs`、`repel.rs` 布局物理逻辑的前提下确定渲染/显示层实现。
5. **装饰全部保留（2026-12-27 更正，优先于旧的删减口径）**：装饰性图标、眉题、小字（`WOODNOTE`、`CATALOGUE`、分类卡上的英文编号眉题、根印与卡片上的朱印、`展开中` 朱印等）都是样稿视觉的一部分，全部按样稿保留，不得以“没有信息量”为由删减任何一处；此前按旧规则删掉的装饰必须补回。
6. **方向与入口**：向左、向右排布保留功能不删，但本轮不做它们的新样稿；**默认布局改为居中**（就是已认可总览的构图）；向左、向右的入口收进「更多 → 布局」里。左右排布只套用新颜色与字体，不重新设计布局。注意：已认可的三张早期样稿里布局胶囊仍显示“向右 · 互斥”，新补的展开/密集样稿显示“居中 · 互斥”；移植以本条最终文字口径为准。

## 4. 下一步（分两步移植到 GDI+）

- **第一步**：把 **生命模式总览、文件夹树、顶栏** 按 `overview.html` / `outline.html` / `toolbar.html` 量出的数值（颜色、字体族/字号/字重、边框、硬投影、间距、圆角、颜料书脊、墨印、纸纹等）1:1 移植到 GDI+；同步落实默认居中、左右入口进「更多 → 布局」；装饰性图标、眉题、小字与朱印全部按样稿保留，不作任何删减。保留 `physics.rs/fan.rs/repel.rs` 逻辑不改。完成后跑 `cargo test --all-targets` 与 `cargo clippy --all-targets -- -D warnings`（须通过），用隔离数据在真实窗口截图，并录制一段“展开一个分类 + 拖拽文件夹/节点”的真实操作录像，发用户看。**用户看过并认可后**才可进行第二步。
- **第二步**：再搬展开画面与密集画面。展开画面仅套视觉（子卡片扇出 + 弹簧连线 + 拖拽归类不变）；217 密集画面可用“分类竖列 + 小纸签”的语义显示方案，但不得修改预定不改的三个布局/物理模块。完成后同样过 `cargo test --all-targets` 与 clippy，并再提供真实窗口截图/录像供验收。
- 每一步都需要真实窗口截图与操作录像，测试通过只是底线；不要以核心代码或静态样稿代替界面验收。

## 5. 未验证与风险

- 五张样稿只是静态 HTML/CSS，在 Chrome 无头下截图认可；**尚未移植到 Rust/GDI+，没有任何新画面在真实窗口验证过**。样稿里的数值与效果需重新在 GDI+ 实测还原。
- 样稿是静态的，**动效未定义**：弹簧时长、阻尼、展开节奏、拖拽轨迹等没有样稿数值；只能沿用既有物理，并在真实录像里验证手感与顺序。第一步尚未录像。
- **纸纹**（样稿用 SVG fractalNoise + CSS 叠层）、硬投影/柔边、手绘感贝塞尔枝线、Woodnote Serif 在 GDI+ 私有字体集/文字渲染下的还原度与性能**都没测过**；可能需要 GDI+ 纹理位图/预渲染或调整参数，注意不能牺牲单 exe 轻量与静止 CPU/内存特性。
- 密集画面“竖列 + 小纸签”的语义缩放/选中聚焦/悬停高亮、以及在不改 `fan.rs`/`repel.rs` 的前提下如何只改显示层，尚未设计或验证。
- `expanded.html` 的大纸叶布局不可按字面移植；需要在不改玩法前提下保留扇出弹簧，仅套其视觉元素（此为已定边界，避免误读）。
- 第一轮 GDI+ 代码（`e5ce585`）中的布局与视觉（如顶栏位置、卡片尺寸、胶囊控件等）与最终样稿有差异，不能误以为已达标；例如早期样稿/代码曾显示“向右 · 互斥”胶囊，新口径要求默认居中且左右入口收进「更多 → 布局」。

## 6. 红线

- `E:\应用\木笺\data` 只读，绝不改写；不替换 `E:\应用\木笺\木笺.exe`；所有试跑、截图、录像只用独立临时 `--data-dir`/`LOCALAPPDATA`（演示数据 `seed_demo.rs` 或 `dense_217_fixture`）。
- **先不发版、不改版本号、不推送**；当前只做本地提交与交接，是否发布后续等用户明确要求。不要打印或写入任何 token、私钥内容。
- 子 Agent 使用 **`deepseek-v4.1-flash`**；需要协作时按此模型派发。
