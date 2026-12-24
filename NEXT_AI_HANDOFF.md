# 木笺 · Woodnote 给下一任 AI 的交接

> 先读 `README.md`、`CHANGELOG.md`、本文件、`git log -8`、当前源码与测试。不要只凭 CHANGELOG/旧聊天认为功能都完成了；下面明确区分“已发布且实测”“只有自动测试”“根本没做”。

## 0. 用户与当前基线（2026-12-24）

- 用户中文交流，要求真做、真测、看真实截图/结果；不接受拿“核心库完成”“只优化一点”当功能完成，也不接受只写交接把未完成工作甩给下一任。上一任已因提前发布半成品被批评。**要么把用户批准的项做完并验收，要么如实说明卡在哪里。**
- 仓库 `E:\Woodnote`，GitHub `mwell3671/woodnote`，Gitee `mwell3671/woodnote`。两边 `main` 与交接提交应一致；本交接落盘时基线 commit `0409d62`，版本 `v0.4.0-preview.4`，工作树干净。
- 产品是 Rust 原生 Win32/GDI+ 小工具，无 webview，单 exe 约 1.38MB。真实台账 `E:\应用\木笺\data\catalog.tsv`（14 列）和程序 `E:\应用\木笺\木笺.exe` 是用户资产：只读测试，不替换日常 exe，不写真实 data。用户目前日常 exe 曾查到是很旧的 `0.2.0-preview.2`；要测新功能必须运行新 release 或隔离副本，并核对文件版本。不要把用户的旧版观感当成新代码反馈，也不要在未确认时覆盖日常 exe。
- 本机 Rust：`RUSTUP_HOME=E:\dev\rust\rustup`、`CARGO_HOME=E:\dev\rust\cargo`、cargo `E:\dev\rust\cargo\bin\cargo.exe`、rc `E:\Windows Kits\10\bin\10.0.26100.0\x64\rc.exe`。用户程序可能锁 `target\release`，构建 release 用独立 `--target-dir E:\dev\rust\tmp\...`。App 测试用 `--data-dir` 临时目录和独立 `LOCALAPPDATA`，截图脚本可参考 `E:\dev\rust\tmp\wcap.ps1`。
- 敏感信息：GitHub/Gitee 凭据在 Windows 凭据管理器/GCM，绝不打印或写文件。更新私钥在 `C:\Users\11431\.woodnote\update_signing_ed25519.pem`，只由 `tools/sign_update.ps1` 使用，绝不复制内容到仓库/聊天/交接。GitHub 走本机代理 `127.0.0.1:7890`，Gitee 直连。

## 1. 当前 `v0.4.0-preview.4` 到底是什么状态

### 已完成并有证据

- **离线分类**：`src/classify.rs` 规则 + `src/app_catalog.rs` 静态常见软件目录（名称、exe、AUMID、Steam AppID），不联网。旧 13 列台账升级到 14 列 `folder_locked`；首次整理旧待分类一次，手工移动锁定，刷新不覆盖分类/备注。真实台账 192 条旧分类在同一集合补目录后 192/192 一致，但这是按 miss 补的同集合回归，非独立泛化率，别宣传 100% 普适。之前盲目测自动覆盖 54.7%、严格一致 86.7%，5 条 `cmd/powershell` 宿主误判已修；OBS Steam AppID1905180→影音。真实数据是只读复制测试。
- **首字母视图**：右上 `分组·自分类/首字母`，`GroupingMode` 存 `settings.tsv group_mode`，`src/grouping.rs` 用 `pinyin_data.rs` 静态首字母和覆盖，字母树是临时 clone，不写 `catalog.tsv/folders.tsv`；特殊收纳格保留；首字母禁止移动/编辑，画布自动排列不动手工快照，折叠另存 `alpha_collapsed.txt`。最终候选已截图验菜单、A/B、搜微信落 W、切回自分类。
- **三种互斥不交叉**：`fan.rs::place_ordered_repel` 根中心有序扇区，`physics::edge_controls` 静态 bend=0。`repel_branches_never_cross_or_run_through_unrelated_cards` 用实际锚点/控制点采样，查非共端边不相交、不穿无关卡。Tidy 未改。**不交叉已过，但稀疏未完成，见 §2.2。**
- **拖文件夹弹簧链（preview.4最新）**：`Jelly.drag_links` 记父子相对偏移；只有拖拽锚点跟指针，子/孙按临界阻尼 `2*sqrt(NODE_K)`、按深度顺序积分，并把每级在拖动轴上的进度限制不超过父级，避免后代/末端反超；松手恢复 NODE_C 回弹，落空/取消回双方原 target，成功 reparent 后 sync 到新 layout；单拖软件和编辑模式不变。`cargo test --all-targets` 本轮共 **130 passed**，含正向/反向/斜向连续拖动逐帧顺序、回原位、换父。**尚未做真实鼠标连续拖动录像目视确认，也没有 preview.3/4 的真实 OTA 证据**（历史 preview.1→2 和 preview.2→? 记录仅历史），所以交付下任后应亲自用新 release 做手势验收。
- **本地分类快捷方式核心库**：`src/local_groups.rs` 已完成并由 `lib.rs` 导出；公开 `local_groups_root`、`export`、`read`、`apply` 和报告类型。真实 COM `IShellLinkW` `.lnk`：导出/刷新、只清自己生成且过期项、筛选可启动本地目标、按 target+args 匹配、报告 moves/additions/missing/conflicts/duplicates/invalid/issues；apply 保留 notes/pinned/folder_locked 只改普通条目 folder_id，缺失不删，冲突不应用。5 个隔离测试在 130 总数内通过。`App::export_local_groups(&self)`、`App::read_local_groups(&mut self)` 已加在 `src/app.rs`（后者 apply 后 rebuild+save_catalog）。**但还没有任何界面入口/确认框/资源管理器打开/结果汇总，用户目前无法使用。** 详细确认需求见 §2.1，切勿误写成已完成。

### 发布/验证现状

- GitHub public normal Release `v0.4.0-preview.4` 已建（draft=false/prerelease=false，4 assets）。本地成品 [Woodnote-v0.4.0-preview.4-win-x64.exe](E:\Woodnote\dist\Woodnote-v0.4.0-preview.4-win-x64.exe)，大小 1,380,352，SHA256 `61c0ff32c69a92fe6664bc51bbd36b6c98fd458d311d4f40346811ba2b9edc67`；签名清单哈希见 `updates/woodnote-update.txt`。GitHub/Gitee main/tag 同步（提交时）。preview.4 的 OTA **未实测**，CI 最终状态需自己 `gh run list -R mwell3671/woodnote`。preview.3/4 都只是预览，不能宣称稳定完成。
- 更新机制背景：旧 preview.5/6 的更新器没有正确设置 native-tls connector、发不出 HTTPS；preview.7 起已修（`src/update.rs::https_agent`）。GitHub `/releases/latest` 排除 prerelease，所以公开预览也必须是 normal Release。发布四资产：zip、版本化 exe、裸 `woodnote.exe`、签名 `woodnote-update.txt`；同步 `updates/woodnote.exe` 和 `updates/woodnote-update.txt` 到 main，Gitee raw 作备用。本次交接只写文档，不再发新二进制。

## 2. 真正未完成、需要继续做到验收的工作

### 2.1 本地分类快捷方式文件夹（用户已确认口径）

1. **入口位置**：左侧文件夹树区域顶部/附近放紧凑菜单「本地分类 ▾」，至少两动作分开：「打开本地分类文件夹」「读取本地更改」。不要把打开和读取做成同一个会互相覆盖的按钮。
2. **打开流程**：先检测是否存在外部未读改动（可在 `local_groups` 增加基线/待读检测，比较当前生成的快捷方式/清单和磁盘实际；`read` 的 moves/additions/missing/invalid/conflicts 也可辅助）。若有则用现成主题确认框询问是否覆盖外部改动并按当前台账重写；选否取消。确认或首次无目录则 `App::export_local_groups` /底层 `export`，然后用系统资源管理器打开 `local_groups_root(&paths.dir)`。报告 failures 必须显式提示，不能静默。
3. **读取流程**：调用 `App::read_local_groups`。moved/added>0 且保存成功重建视图；缺失只显示数量不动记录，冲突保留原目录并提示数量；损坏/未知目录/不完整报告要显示 issue，不假装全部应用。成功后写基线，下次打开才按最新台账重写。若没有本地目录，读取应友好说明先打开生成。
4. **导出筛选**：仅正常、可启动、目标真实本地软件（普通 Exe/Shortcut/便携/可解析 Steam），Store/Other/系统组件、仅安装记录、待确认 deep_unclaimed、dormant、hidden 不铺。镜像非保护自定义文件夹层级；名字冲突去重不覆盖别人的非受管文件；不要误删用户自己放入的非本应用快捷方式（核心库已有 manifest，请读实现确认边界）。
5. **测试**：隔离 temp data，不用真实 data：导出真实 lnk→用文件操作移动 A→B、添加新 lnk、删一个旧 lnk、同软件放两份目录、放坏文件→调用读取/界面读取；断言分类 moved、新 added、缺失/冲突不破坏，notes/pinned/folder_locked/手工布局保留。再用 release 在隔离窗口实际点菜单、看资源管理器打开路径和 UI 显示。
6. 潜在缺口：agent 报告 Steam 导出依赖本机真实客户端/清单；分类重命名/删除后旧空目录不会自动清；`App::read_local_groups` 目前只保存 catalog，是否需调整导出基线由下任接入时检查。别重启已完成的核心库。

### 2.2 互斥模式“密集均匀、一屏尽量铺开”（至今未完成）

- 当前 preview.4 `fan.rs` 只把一级台阶档位细调，真实 217 项全开数字：包围盒约 `68668×58381`→`56820×48545`，1240×760 适配倍率 `0.0130→0.0157`，缩放后间隙约 `0.21px→0.25px`，穿卡0。**卡片仍远小于可读、空白很大，必须继续做，不得写成完成。**
- 历史失败尝试（不要重复）：
  1. preview.1 软体斥力/自由扇区：卡片不重叠但枝线穿过别枝；preview.2 改根中心有序扇区+统一外扩，零交叉但极大半径/稀疏。
  2. 给深层子节点用 `slot % rings` 或“离父中线近的内环、外层包两侧”的同心多环：卡片不重叠，不跨枝；但父到外圈/同环兄弟的直线会穿过同枝其他卡片，真实截图更散。已撤回，不在当前代码。
  3. 局部子树打包原型曾达倍率 0.2165（比当前0.0157大约14倍），但边穿卡/不交叉不能过，已撤回。不要直接复活无约束原型当成品。
- 建议下任方向：保留 preview.2 的零交叉/零卡片重叠/不穿无关卡作为硬约束，把每棵子树先做成紧凑局部形状（有序局部排布），再作为刚性块按兄弟顺序围绕父节点贴靠/径向台阶摆；块间用真实卡片/保守轮廓测交和间隙均匀分配，避免根中心统一大圆。左/右镜像，中心绕根有序紧凑铺开，Tidy 不改。无需强求所有217张字可读，但应明显比0.0157大、可以看清分枝和卡片，截图+数值都验收；400 卡极端需记录极限。若还达不到，不可发布“半成品进度版”声称完成。

## 3. 用户明确暂缓/可选，不要擅自做

- 桌面透明图标下共存/任务栏旁把手模式：用户明确暂缓，未实现。
- 联网 AI 分类：只讨论建议，未实现；用户未给 API key。建议未来用户自带 key、手动触发、默认只发未分类软件名/发布者等元数据、先预览再应用，绝不把 key 写前端/聊天。
- `preview` 去后缀：不是按日期；等用户实际长期使用稳定后才直接发 `0.4.0`。当前还有未完成功能，不能去掉 preview。

## 4. 发布流程（用户已授权每完成版公开预览）

1. `Cargo.toml` 版本；`Cargo.lock`；README 当前版本/测试数/大小同步；CHANGELOG 只写实际已验收，未完成如实写。`NEXT_AI_HANDOFF.md` 更新当前事实。
2. `cargo fmt --all -- --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test --all-targets`、`cargo build --release --target-dir 临时`。历史最新自动测试总数130（本交接不改代码），下任改后以当场输出为准。
3. 打包到 `dist`：版本化exe、zip（含木笺.exe/README/CHANGELOG/LICENSE/NEXT_AI_HANDOFF）、`dist/update/woodnote.exe`、`dist/update/woodnote-update.txt`。`tools/sign_update.ps1` 参数 Version/GithubUrl/GiteeUrl/ExePath/OutputPath，GitHub URL `.../releases/download/vX/woodnote.exe`，Gitee `raw/main/updates/woodnote.exe`。
4. 复制 `updates/woodnote.exe`、`updates/woodnote-update.txt` 进仓库；git add明确文件、commit、annotated tag、push origin via proxy、push gitee。写明确真实 release notes。
5. `gh release create vX ... --verify-tag --latest`（不可 prerelease/draft），四资产。匿名 curl 验 GitHub latest feed 和 Gitee raw feed、exe SHA256一致，`gh release view` draft/prerelease false，CI success。
6. 真 OTA：独立 temp app 放上一公开版 exe、独立 LOCALAPPDATA 和 data marker，启动不手动下载；等自动下载弹窗，读哈希/签名通过文字，用 Win32 BM_CLICK 点“是(&Y)”（id6），确认旧进程退出、新进程 version/hash等于公开包、marker/设置/台账仍在；然后记录 CHANGELOG/HANDOFF并清 temp。历史 preview.2 OTA脚本/思路可复用但不要拿历史结果冒充新版本实测。

## 5. 沟通和验收红线

- 用户说“按你的做/你定”后停止反复确认，直接完整做完。不要问“要不要继续”来把半成品交回去。
- 不要在任务未完成时写“已发布”作为结束；不要把限制隐藏到小字。失败/未验证要首句说明。
- 真实台账只读复制；不杀用户日常进程；不替换 `E:\应用\木笺\木笺.exe` 除非用户明确要求。测试完清自己 temp。
- 多 Agent 被用户要求使用，但子会话可能继承 plan mode 卡住；主 Agent 要发明确执行指令并自己复核 diff/测试/截图，不转述自述当证据。文件写作用 disjoint scope；交付前主 Agent 自己跑全量测试和真实 UI/OTA。交接文档只作会话快满备份，不是代替完成。
