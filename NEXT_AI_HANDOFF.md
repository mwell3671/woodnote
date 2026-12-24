# 木笺 · 下一任 AI 交接

先读 `README.md`、`CHANGELOG.md`、本文件、`git log -5` 和当前测试，再动代码。用户用中文沟通，要求真实验证、不要只改文案或牺牲外观的占位优化。

## 现状

- 项目 `E:\Woodnote`；GitHub `mwell3671/woodnote`，Gitee `mwell3671/woodnote`。Rust 原生 Win32/GDI+，无 webview。
- 当前公开版 `v0.4.0-preview.3`。功能：离线规则分类+内置常见软件目录、旧待分类一次性整理和 `folder_locked` 手工锁、右上角“自分类/首字母”临时视图、左右/中心整齐与互斥、拖拽 Jelly 物理、自动更新、自定义标题栏和背景。
- preview.3 只完成“生命模式拖文件夹为真实弹簧链”；**紧凑互斥仍没完成，保持 preview.2 的不交叉大扇区，217 项全开仍稀。不要声称已密集化。**
- 最近实验：`fan.rs` 给深层子节点做多环减半径，虽卡片不重叠、枝线不跨枝，但同枝连线会穿过兄弟卡，真实截图也更散，已整体撤回。下一步应从完整子树的紧致占位/轮廓打包入手，不能简单减半径、缩卡片或恢复自由斥力。验收必须保留 `repel_branches_never_cross_or_run_through_unrelated_cards` 的曲线/卡片相交测试，并比较真实 217 项包围盒和截图。

## 物理关键约定

`src/ui/physics.rs` 的 `Jelly`：生命模式拖文件夹只有锚点 follows pointer；`drag_links` 保存父子起始相对偏移，后代用同一 `NODE_K/NODE_C` 追 `parent.pos + offset`，所以子/孙逐级滞后加速。**临时拉伸不写 target：落空/取消全部回原位；成功 reparent 后 sync_layout 保留速度并去新布局的自然位置。** 编辑模式仍直接摆自然位置。优化保留：静置 `active=false`，边退休，不常驻 CPU。仓内 `tests：122` 通过，含 `folder_drag_pulls_descendants_through_the_spring_chain_not_rigidly`。

## 工具/纪律

- PowerShell 设 `RUSTUP_HOME=E:\dev\rust\rustup`、`CARGO_HOME=E:\dev\rust\cargo`，cargo `E:\dev\rust\cargo\bin\cargo.exe`，rc 在 Windows Kits。用户程序可能锁 `target\release`，用临时 `--target-dir`。
- 真实台账 `E:\应用\木笺\data` 只读；绝不做破坏测试或替换 `E:\应用\木笺\木笺.exe`。测试用 `--data-dir` 独立副本和独立 `LOCALAPPDATA`。
- 不打印或写 token/密码/更新私钥；签名脚本 `tools/sign_update.ps1` 用仓外私钥。GitHub 走本机代理，Gitee 直连。公开 Release 必须非 draft、非 prerelease，否则 releases/latest 看不到。发布 zip/版本化exe/裸woodnote.exe/签名清单，同步 `updates/` 双源，再匿名验哈希和真实 OTA。
- 未做/暂缓：桌面图标下透明共存模式（用户明确暂缓）；联网 AI 分类可选后续（建议用户自带 key，只手动触发、只发未分类元数据）；preview 去后缀等用户实际验收稳定后直接发 `0.4.0`。
