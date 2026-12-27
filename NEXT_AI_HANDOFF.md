# 木笺 · Woodnote 交接（2026-12-27 会话收尾）

本文件只记录当前事实、已定口径与下一步任务，供新会话直接执行。视觉基准为 `design-review/mock/` 的样稿数值；所有装饰图标、眉题、英文小字、朱印都是样稿视觉的一部分，全部保留，不得删减。

## 0. 本机环境与工具

- 仓库：`E:\Woodnote`，Rust + Win32 + GDI+ 纯自绘、单 exe（无 WebView）。内嵌展示宋体族名为 `Woodnote Serif`（`assets/fonts/woodnote-serif.ttf`，子集）。
- Rust 工具链不在默认 PATH，命令前设置：
  - `CARGO_HOME=E:\dev\rust\cargo`
  - `RUSTUP_HOME=E:\dev\rust\rustup`
  - cargo 路径：`E:\dev\rust\cargo\bin\cargo.exe`（离线加 `--offline`）
- 窗口 `WM_NCCALCSIZE` 自绘无边框：外层 `1260×780` 对应客户区 `1240×760`（`ui_scale=1`）。要 1:1 对照样稿坐标，把窗口外层调到 `1260×780`（或设置 `window_w=1260, window_h=780`）。
- 用 `fl_bash` 起后台进程会在命令退出时被作业对象连带杀掉；GUI 试跑必须用 `pwsh` 工具里的 `Start-Process` 启动。
- 截图与读图：若当前模型已开启「图片输入」，CUA `window.getScreenshot()` 与 `read_image` 均可用；若未开启，CUA 截图会被桥接拒绝，可用 `PrintWindow(hwnd, hdc, 2)` 落盘。

## 1. Git 与基线状态

- 本地 `main` 比远端（`origin/main`、`gitee/main` 停在 `62db402`）多出的已提交基线（**均未推送**）：
  - `e5ce585`：`feat: apply woodnote design system to overview, outline and toolbar`（第一轮 GDI+ 底层与基础改版）
  - `1e33d58`：`docs: hand off mock-based visual port`（五张 HTML 样稿与旧交接）
  - `9b96491`：`feat: port overview, outline and toolbar to mock design`（第一步 GDI+ 移植：顶栏、目录树、菜单、总览、默认居中、装饰保留更正）
  - 本次第二步提交：`53423079bde12bab2622d89b87d86fabffce69bc`（短 hash `5342307`），提交信息 `feat: add paper folio and dense canvas views with menu fixes`（包含 `src/winapp/paper_folio.rs`、`paper_fan.rs`、`dialogs_paper.rs`、`examples/dense_217_fixture.rs` 及对应代码/测试改动）
  - 另有本次交接文档提交 `docs: record handoff for usability polish`（只含 `NEXT_AI_HANDOFF.md`）。
- 验证基线（收尾提交前实测）：`cargo test --all-targets --offline` 全过（库 146 + bin 18，共 164 passed / 0 failed）；`cargo clippy --all-targets --offline -- -D warnings` 通过（exit 0）。
- 未跟踪内容：只有 `design-review/` 下的样稿 PNG 和各轮评审截图/录像目录（`round-0/` 至 `round-4/`）。**不要提交 `design-review/` 里的 PNG 与评审产物**，也不要清理或 `reset` 别人的改动。
- 版本号仍是 `0.5.0-preview.1`（`Cargo.toml`），README、CHANGELOG、LICENSE 本轮未改。已跑最新 release 构建（`E:\Woodnote\target\release\woodnote.exe`）。

## 2. 现状与已完成（已实测）

### 视觉与入口

- 新顶栏、文件夹树目录页、自绘纸面菜单、「更多」弹层、设置弹窗、关闭/重置/本地提示确认框、备注与行内改名编辑器均已套纸面样式（墨线硬边、硬投影、纸纹、`WARM` token、内嵌展示宋体仅用于覆盖到的固定字样）。
- 装饰保留：根印 `WOODNOTE`、根印与卡片朱印、分类英文眉题、目录页 `WOODNOTE / CATALOGUE`、`选中`/`展开中` 朱印全部保留。

### 默认纸叶样式与可选枝图

- 默认画布样式为「纸叶」（`settings.canvas_render = CanvasRender::Paper`，`settings.tsv` 键 `canvas_render` 持久化，新装默认 `paper`）；「枝图」为 `branch`。入口在「更多 → 画布样式」子菜单，切换即生效并写入设置。
- 纸叶（`src/ui/presentation.rs` 设置真实节点坐标，绘制在 `src/winapp/paper_folio.rs` / `paper.rs` 的 `draw_dense_canvas_v2`）：
  - 全部收起：总览（10 个一级分类时精确走 `qualifies` 的 5+5 两翼构图；真实扫描多出「仅安装记录」等导致一级分类为 11 个时走紧凑自适应卡片围绕根印）。
  - 展开一个分类：大纸叶（`FOLIO_RECT = (776,128,416,514)`）+ 另一侧紧凑纸笺轨道（`RAIL_X=48`，`350×52`）+ 居中墨印。纸叶逐行列软件名与备注/发布者，右上大号计数、「展开中」朱印。
  - 展开 ≥2 个分类或开枝：分类竖列 + 小纸签（`draw_dense_canvas_v2`）。
- **纸叶（大纸叶）模式的交互口径**：
  - 单击左侧收起分类纸笺切换当前展开的大纸叶；
  - 双击当前纸叶分类合回总览；
  - 纸叶行支持左键选中、右键上下文菜单、`F2` 编辑备注；
  - 支持把软件行拖出纸叶（拖出的卡片脱离纸叶裁剪显示）丢到左侧分类纸笺或根节点换分类，落点有朱砂虚线框，松手后由既有 `effective_drop` 判定归类；
  - 行数超出纸叶可视高度时，用滚轮或拖动空白木案推画布查看后面的行（行在纸叶内裁剪，外推即可滚入）。
- 枝图模式：保留原有弹簧扇出、拖拽归类、弹簧回弹手感，子卡套用 `paper_fan.rs` 纸笺皮肤；实测切换与展开正常。

### 已完成的三项 bug 修复

1. **文件夹树滚动后行索引错位**：
   - `WinApp.outline_hits` 类型为 `Vec<(usize, String, f32, f32, f32, f32)>`（真实 `core.rows` 下标、key、x、y、w、h），只收录完整可见行。
   - 统一通过 `outline_row_hit` / `outline_target_from_hits`（`src/winapp/input.rs`）取真实下标或 key，左键、右键、双击、悬停、拖拽目标不再用可见列表位置去索引完整 `rows`。
   - 已有单测覆盖滚动到 35%/50%/85% 后行命中与右键菜单类型；实机在中段右键文件夹/软件、原位重命名、双击改 `folders.tsv` 展开位均验证通过。
2. **子菜单 7px 空隙鼠标够不着**：
   - `PopupMenu::hover_at`（`src/winapp/menu.rs`）新增 `in_open_menu_region`，把主面板、子菜单面板及两者间隙（支持向左或向右弹出）都视为菜单区域，仅在移到另一主菜单行或真正离开整个区域时切换/关闭。
   - 单测 `crossing_the_gap_keeps_the_grouping_submenu_open_and_its_first_item_clickable` 双向覆盖；实机 1px 步进跨隙点击「分组方式」和「布局」子菜单项均成功执行。
3. **合枝/开枝栏下方画布提前裁剪**：
   - 画布裁剪与命中上界统一为 `super::CANVAS_CLIP_TOP`（`src/winapp/mod.rs`，等于 `chrome::BAR_H = 56`）；实时缓存与非缓存路径都在画完树之后重画控件与状态栏，控件只在自身纸面处遮挡树。
   - `GdiPlus` 增加 `base_clip` 与 `restore_clip()`：局部 `set_round_clip` 和 `set_local_clip_rect` 用 `CombineModeIntersect`，卡片内部裁剪后调 `restore_clip()` 恢复视口裁剪，不再用 `reset_clip()` 冲掉画布上界。实机把纸叶/轨道推过 `y=56` 验证：顶栏干净，树顶到顶栏下沿才被裁，松手点选正常。

### 展示字体现状（重要约束）

- `src/ui/display_font.rs` 的内嵌宋体是子集（`assets/fonts/woodnote-serif.ttf`，字符清单 `assets/fonts/display_chars.txt`），目前只覆盖 `Display` 枚举固定文案；测试 `every_display_string_is_covered_by_the_embedded_subset` 会校验。
- 英文眉题 `WOODNOTE`、`WOODNOTE / CATALOGUE`、数字计数和 `Display` 之外的字样如果用 `draw_display_text` 画，字符不在子集内时 GDI+ 会用后备字形或缺字；新增宋体字样必须先核对/扩充子集（见任务 D 注意事项）。

## 3. 新会话立即要做的 4 件事（优先级从高到低）

### A. 卡顿优化（不改外观，绝不把卡片画糊）

- 现状实测：进程静止时 CPU 为 0、内存约 37MB；卡顿发生在拖拽/平移/弹簧动画。
- 原因：
  - `scene_can_be_cached` 在 camera/jelly/drag/pan/resize 活跃时为 `false`，于是每 ~15ms 全量重画卡片渐变、纸纹、圆角路径与 ClearType 文字；
  - `draw_dense_canvas_v2`（`src/winapp/paper.rs`）忽略 `view_top`/`view_bottom`（代码里写了 `let _ = (w, view_top, view_bottom);`），屏幕外的行也照样画。
- **严格红线（必须逐条遵守）**：
  - 只缓存卡片纸纹、渐变、阴影等**纯装饰底板**，按当前 DPI 与物理像素尺寸生成；
  - 文字、圆角边框、色脊、选中态全部实时画；
  - **禁止任何 LOD / 占位 / 简化卡片替换，禁止拉伸旧缓存图，禁止半像素贴图导致发虚**；
  - 停稳后的最终静止帧必须直接走**未缓存的原始完整绘制路径**重画一次；
  - 加自动化对比测试：同尺寸静止帧用原始路径与缓存路径各画一次，确认尺寸一致、无文字偏移、无大面积像素差异；
  - 密集绘制（`draw_dense_canvas_v2`）补可视范围（`view_top`/`view_bottom`）剔除；
  - 再减少状态栏文案等无关字段变化触发的整幅背景缓存（`FrameCacheKey` / `rebuild_frame_cache`）重建。
- 验收仍守：外观与现状 1:1（用户已认可当前纸叶视觉），`cargo test --all-targets` 与 clippy 全过，真实窗口拖拽/开枝手感实测。

### B. 首字母模式下纸叶/枝图无区别、开枝线团先揉作一团

- 原因：
  - `src/ui/presentation.rs` 里 `qualifies` 写死 `layout.nodes.len() == 11`，`folio_qualifies` / `dense_qualifies` 写死一级分类数 `10..=12`（`apply_folio`/`apply_dense` 内部几何也按 10 列位置）。首字母分组有 A–Z 和 `#` 共二十多组，Paper 与 Branch 都退回旧扇形布局，导致两种样式看起来一样。
  - `category_kicker`（`src/winapp/paper.rs`）目前按序号硬编码十个英文分类名（`01 / OFFICE & STUDY` 等），自定义分类或字母分类会出现名不副实的眉题。
- 要求：
  - 纸叶与枝图在任何一级分类数量（包括 27 个字母分组）下都要有真正不同且可读的表现；去掉 `10..=12` 的硬编码门槛，改为按数量自适应的几何（纸叶、轨道、密集竖列坐标都要随实际分类数计算，不能只在 10 个时好看）；
  - 眉题必须与真实分类对应：字母分组用字母本身（如 `A`、`#`），自定义/其它分类用该分类名或合适的短标识，**不要套 `OFFICE & STUDY` 这类无关英文**；默认的十个真实分类可继续保留已认可的英文眉题；
  - 拖拽归类规则和弹簧手感本身保留；
  - 展开/开枝过渡不能让所有卡片同时穿过中心挤成一团（可用分支错峰、目标方向直接展开、限制连线中途弯度等办法），既有布局与物理测试门槛不降。

### C. 右键「复制文件地址 / 打开文件所在位置」体验

- 机制与实测数据：
  - `launch::file_location` 只对真实存在的文件/目录返回 `Some`；`StoreApp` 固定返回 `None`；`build_context_menu`（`src/winapp/input.rs`）用 `enabled_if(located)` 禁用这两项。
  - 真实扫描 408 项中：99 个普通 exe 全部有有效路径；51 个 StoreApp 固定无普通路径；244 个 Other 里有 192 个 target 不是现存路径；Steam 要有安装目录。
- 真实误导点：
  - Other 菜单第一行叫「打开所在位置」（`build_context_menu` 里 `item.kind == ItemKind::Other` 分支），command 却是 `C::Launch`；
  - 对 Other，`input.rs` 的 `run_menu_command` 会调 `open_selected_location` → `launch::open_location`，无文件位置时回退打开 `ms-settings:installed-apps`（Windows「安装的应用」设置页），不是软件所在文件夹，用户以为点了没反应。
- 修法：
  - 普通 exe 必须实测「复制文件地址」真的进剪贴板、「打开文件所在位置」真的弹出 Explorer 并选中对应文件；
  - 无本地路径时不要给用户无反馈的死项；菜单文案明确区分（例如 Other 的 Windows 回退项写成「在系统安装列表中查看」）；禁用项或替代项要让用户知道为什么没有普通文件位置（可在菜单文案或状态栏说明）。

### D. 作者署名与「关于木笺」

- 在「更多」菜单里加「关于木笺」菜单项，弹出纸面风格的信息框（沿用现有 `dialogs_paper.rs` 弹窗皮肤），显示「木笺 · by mwell3671」和当前版本号，位置居中偏下或不抢画布视觉；不改动现有菜单其它项的行为。
- README 作者、`LICENSE` 的 Copyright 行、`build.rs` 生成的 exe 版本信息（`winresource` 的版权/作者字段）统一为 `mwell3671`，三者一致不冲突；构建后用 PowerShell `(Get-Item ...).VersionInfo` 检查 `FileCopyright` / `CompanyName` 等字段。
- **字体子集注意**：内嵌展示字体是子集。信息框里的「木笺 · by mwell3671」和版本号含拉丁字母与小写，若用 `Woodnote Serif` 会出现缺字方框——要么直接用常规 UI 字体（`draw_text_aligned` Microsoft YaHei UI），要么更新 `tools/build_display_font.py` 字符清单重新生成子集，并同步更新许可与 `display_chars.txt` 覆盖测试。

## 4. 留待用户决定、不要擅自改

- 首字母模式目前代码故意禁止拖拽归类（`src/app.rs` 提示「首字母分组仅用于浏览，请先切回自分类再编辑」等分支），因为 A–Z 是按名字自动算出来的。
- 默认保持「禁止跨字母拖拽归类」。如果用户之后要求拖动，也只能讨论「只调整卡片位置、不改字母归属」的方案，**不能悄悄改变字母分组语义**。

## 5. 后续核心方向（Backlog，本轮先不做）

- 用户认为软件核心是**检索、自动分类和直观展示所有软件**。UI 打磨完成后下一步先测量再改：
  1. 真实扫描有多少进「待分类」、明显错分有哪些、九个默认分类是否合理；
  2. 检索目前匹配哪些字段（名称/备注/发布者/分类等），是否支持拼音/首字母、相关性排序和键盘上下选择/回车启动。
- **未测量前不重写分类、不接外部 API。**

## 6. 红线与发版约定

- `E:\应用\木笺\data` 只读，绝不改写；不替换 `E:\应用\木笺\木笺.exe`。
- 真实窗口验证一律用全新临时 `--data-dir` 与独立 `LOCALAPPDATA`（不加 `--no-scan` 可做全新真实扫描；要干净演示可用 `seed_demo` 或 `dense_217_fixture`）。**不要跑全盘深挖**。
- 不推送、不发版、不改版本号、不触发自动更新（试跑设置里设 `auto_update=0`）。
- 用户已倾向下一次发版用 `0.6.0-preview.1`，但**只在用户明确说「准备发版」时**才连同 `README.md` / `CHANGELOG.md` 一起改并走 release 流程。
- 子 Agent 默认不派；确有必要时只派互不重叠文件的任务，先用 `list_subagent_models` 查可用路由（此前可用路由为 `provider=workbuddy, model=deepseek-v4.1-flash`），各自交付由主 Agent 统一合并与验收，干完即收不空转。
