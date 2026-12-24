use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::folders::{FolderTree, F_INBOX, F_INSTALLED_ONLY, F_PENDING, F_SYSTEM};
use crate::model::{AppItem, ItemKind};
use crate::tsv::{read_tsv, write_tsv_atomic};

const HEADER: [&str; 14] = [
    "id",
    "kind",
    "name",
    "folder_id",
    "target",
    "args",
    "notes",
    "hidden",
    "pinned",
    "status",
    "version",
    "publisher",
    "source",
    "folder_locked",
];
const PREVIOUS_HEADER: [&str; 13] = [
    "id",
    "kind",
    "name",
    "folder_id",
    "target",
    "args",
    "notes",
    "hidden",
    "pinned",
    "status",
    "version",
    "publisher",
    "source",
];
const LEGACY_HEADER: [&str; 6] = ["名称", "分类", "类型", "目标或AppID", "来源", "别名或备注"];

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub items: Vec<AppItem>,
}

impl Catalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, id: &str) -> Option<&AppItem> {
        self.items.iter().find(|x| x.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut AppItem> {
        self.items.iter_mut().find(|x| x.id == id)
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.items.iter().position(|x| x.id == id)
    }

    pub fn insert_or_replace(&mut self, item: AppItem) {
        if let Some(existing) = self.get_mut(&item.id) {
            *existing = item;
        } else {
            self.items.push(item);
        }
    }

    pub fn remove(&mut self, id: &str) -> Option<AppItem> {
        let i = self.index_of(id)?;
        Some(self.items.remove(i))
    }

    pub fn move_item(&mut self, id: &str, new_folder: &str) -> bool {
        let Some(item) = self.get_mut(id) else {
            return false;
        };
        item.folder_id = new_folder.to_string();
        true
    }

    /// Move every item sitting directly in `old_folder` into `new_folder`.
    /// Returns the number of moved items. Subfolders keep their own items.
    pub fn move_folder_items(&mut self, old_folder: &str, new_folder: &str) -> usize {
        let mut n = 0;
        for item in &mut self.items {
            if item.folder_id == old_folder {
                item.folder_id = new_folder.to_string();
                item.folder_locked = true;
                n += 1;
            }
        }
        n
    }

    pub fn set_notes(&mut self, id: &str, notes: &str) -> bool {
        if let Some(i) = self.get_mut(id) {
            i.notes = notes.to_string();
            true
        } else {
            false
        }
    }

    pub fn set_hidden(&mut self, id: &str, hidden: bool) -> bool {
        if let Some(i) = self.get_mut(id) {
            i.hidden = hidden;
            true
        } else {
            false
        }
    }

    pub fn claim_deep(&mut self, id: &str, folder: &str) -> bool {
        let Some(i) = self.get_mut(id) else {
            return false;
        };
        i.folder_id = folder.to_string();
        i.pinned = true;
        i.folder_locked = true;

        i.status = "normal".into();
        true
    }

    /// Mark auto rows that were not seen in this scan as dormant. They leave the current view
    /// but keep manual classification/notes so a reinstall restores their place.
    pub fn prune_auto(&mut self, keep_auto: &HashSet<String>) -> usize {
        let mut changed = 0;
        for i in &mut self.items {
            if !i.pinned && i.status == "normal" && !keep_auto.contains(&i.id) {
                i.status = "dormant".into();
                changed += 1;
            }
        }
        changed
    }

    pub fn upsert_auto(&mut self, item: AppItem) {
        if let Some(existing) = self.get_mut(&item.id) {
            existing.name = item.name;
            existing.target = item.target;
            existing.args = item.args;
            existing.version = item.version;
            existing.publisher = item.publisher;
            existing.source = item.source;
            existing.kind = item.kind;
            if existing.status.is_empty() || existing.status == "dormant" {
                existing.status = "normal".into();
            }
            if existing.folder_id.is_empty() {
                existing.folder_id = item.folder_id;
            }
        } else {
            self.items.push(item);
        }
    }

    pub fn to_rows(&self) -> Vec<Vec<String>> {
        let mut rows = vec![HEADER.iter().map(|s| s.to_string()).collect()];
        for i in &self.items {
            rows.push(vec![
                i.id.clone(),
                i.kind.as_str().to_string(),
                i.name.clone(),
                i.folder_id.clone(),
                i.target.clone(),
                i.args.clone(),
                i.notes.clone(),
                if i.hidden { "1".into() } else { "0".into() },
                if i.pinned { "1".into() } else { "0".into() },
                i.status.clone(),
                i.version.clone(),
                i.publisher.clone(),
                i.source.clone(),
                if i.folder_locked {
                    "1".into()
                } else {
                    "0".into()
                },
            ]);
        }
        rows
    }

    pub fn from_rows(rows: &[Vec<String>]) -> Result<Self, String> {
        if rows.is_empty() {
            return Err("catalog.tsv 为空".into());
        }
        let header: Vec<&str> = rows[0].iter().map(|s| s.as_str()).collect();
        let has_folder_locks = if header == HEADER {
            true
        } else if header == PREVIOUS_HEADER {
            false
        } else {
            return Err(format!("catalog.tsv 表头不符：{:?}", header));
        };
        let expected_columns = if has_folder_locks { 14 } else { 13 };
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        for (ln, row) in rows.iter().enumerate().skip(1) {
            if row.len() != expected_columns {
                return Err(format!("catalog.tsv 第 {} 行列数错误", ln + 1));
            }
            let id = row[0].clone();
            if id.is_empty() || !seen.insert(id.clone()) {
                return Err(format!("catalog.tsv 第 {} 行 id 为空或重复", ln + 1));
            }
            let kind = ItemKind::parse(&row[1]);
            if row[1] != kind.as_str()
                && !matches!(
                    row[1].as_str(),
                    "便携版"
                        | "安装版"
                        | "开发工具"
                        | "游戏平台"
                        | "游戏工具"
                        | "系统组件"
                        | "商店应用"
                        | "商店自带"
                        | "AppsFolder 应用"
                        | "Steam 游戏"
                        | "Steam 应用"
                        | "本地脚本"
                        | "shortcut"
                        | "store"
                        | "steam"
                        | "script"
                )
                && kind == ItemKind::Other
                && row[1] != "other"
            {
                return Err(format!("catalog.tsv 第 {} 行未知 kind {}", ln + 1, row[1]));
            }
            items.push(AppItem {
                id,
                kind,
                name: row[2].clone(),
                folder_id: row[3].clone(),
                target: row[4].clone(),
                args: row[5].clone(),
                notes: row[6].clone(),
                hidden: row[7] == "1",
                pinned: row[8] == "1",
                folder_locked: has_folder_locks && row[13] == "1",
                status: row[9].clone(),
                version: row[10].clone(),
                publisher: row[11].clone(),
                source: row[12].clone(),
            });
        }
        Ok(Self { items })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let rows = read_tsv(path)?;
        Self::from_rows(&rows)
    }

    pub fn load_or_default(path: &Path) -> Result<Self, String> {
        if path.exists() {
            Self::load(path)
        } else {
            Ok(Self::new())
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        write_tsv_atomic(path, &self.to_rows(), true)
    }

    /// Import the legacy flat quick-reference TSV. It is read-only: nothing is written by this function.
    pub fn import_legacy_rows(rows: &[Vec<String>], tree: &mut FolderTree) -> Result<Self, String> {
        if rows.is_empty() {
            return Err("旧清单为空".into());
        }
        let header: Vec<&str> = rows[0].iter().map(|s| s.as_str()).collect();
        if header != LEGACY_HEADER {
            return Err(format!("旧清单表头不符：{:?}", header));
        }
        let mut items = Vec::new();
        let mut used = HashSet::new();
        for (idx, row) in rows.iter().enumerate().skip(1) {
            if row.len() != 6 {
                return Err(format!("旧清单第 {} 行列数错误", idx + 1));
            }
            let name = row[0].clone();
            if name.trim().is_empty() {
                continue;
            }
            let folder_id = FolderTree::legacy_folder_for(&row[1])
                .ok_or_else(|| format!("旧清单第 {} 行分类未知：{}", idx + 1, row[1]))?
                .to_string();
            if !tree.contains(&folder_id) {
                return Err(format!("缺少分类文件夹 {folder_id}"));
            }
            let old_kind = row[2].trim();
            let raw_target = row[3].trim();
            let target_is_aumid = raw_target.contains('!')
                && !raw_target.to_ascii_lowercase().contains(".exe")
                && !raw_target.contains("://");
            let mut kind = ItemKind::parse(old_kind);
            if target_is_aumid {
                kind = ItemKind::StoreApp;
            }
            let (target, args) = if target_is_aumid || kind == ItemKind::StoreApp {
                (raw_target.to_string(), String::new())
            } else {
                split_exe_and_args(raw_target)
            };
            let mut id = format!("legacy:{idx:04}");
            if used.contains(&id) {
                let mut k = 0;
                loop {
                    k += 1;
                    let cand = format!("legacy:{idx:04}:{k}");
                    if !used.contains(&cand) {
                        id = cand;
                        break;
                    }
                }
            }
            used.insert(id.clone());
            items.push(AppItem {
                id,
                kind,
                name,
                folder_id,
                target,
                args,
                notes: row[5].clone(),
                hidden: false,
                pinned: true,
                folder_locked: false,
                status: "normal".into(),
                version: String::new(),
                publisher: String::new(),
                source: row[4].clone(),
            });
        }
        Ok(Self { items })
    }

    pub fn counts_by_folder(&self) -> HashMap<String, usize> {
        let mut m = HashMap::new();
        for i in &self.items {
            *m.entry(i.folder_id.clone()).or_insert(0) += 1;
        }
        m
    }
}

/// Split a legacy "target with arguments" string at the first case-insensitive `.exe`.
pub fn split_exe_and_args(raw: &str) -> (String, String) {
    let raw = raw.trim();
    let lower = raw.to_ascii_lowercase();
    if let Some(pos) = lower.find(".exe") {
        let mut end = pos + 4;
        if let Some(stripped) = raw.strip_prefix('"') {
            if let Some(close_rel) = stripped.find('"') {
                let close = close_rel + 1;
                if close >= pos {
                    end = close + 1;
                }
            }
        }
        let target = raw[..end].trim().to_string();
        let args = raw[end..].trim().to_string();
        (target, args)
    } else {
        (raw.to_string(), String::new())
    }
}

/// Default bucket for newly discovered launchable apps.
pub fn default_auto_folder(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Other => F_INSTALLED_ONLY,
        _ => F_INBOX,
    }
}

pub fn system_folder() -> &'static str {
    F_SYSTEM
}

pub fn pending_folder() -> &'static str {
    F_PENDING
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(id: &str) -> AppItem {
        AppItem {
            id: id.into(),
            kind: ItemKind::Exe,
            name: "示例 软件".into(),
            folder_id: "cat01".into(),
            target: r"C:\Program Files\Demo\demo.exe".into(),
            args: "/q".into(),
            notes: "第一行\n第二行\t\"引号\"".into(),
            hidden: false,
            pinned: true,
            folder_locked: false,
            status: "normal".into(),
            version: "1.2.3".into(),
            publisher: "Acme".into(),
            source: "test".into(),
        }
    }

    #[test]
    fn rows_round_trip_preserve_special_characters() {
        let mut c = Catalog::new();
        let it = sample_item("x1");
        c.insert_or_replace(it.clone());
        let rows = c.to_rows();
        let back = Catalog::from_rows(&rows).unwrap();
        assert_eq!(back.items, vec![it]);
    }

    #[test]
    fn previous_thirteen_column_catalog_loads_as_unlocked() {
        let mut c = Catalog::new();
        c.insert_or_replace(sample_item("old"));
        let mut rows = c.to_rows();
        rows[0] = PREVIOUS_HEADER.iter().map(|s| s.to_string()).collect();
        for row in rows.iter_mut().skip(1) {
            row.pop();
        }
        let old = Catalog::from_rows(&rows).unwrap();
        assert_eq!(old.items.len(), 1);
        assert_eq!(old.items[0].id, "old");
        assert!(!old.items[0].folder_locked);
        let rewritten = old.to_rows();
        assert_eq!(
            rewritten[0],
            HEADER.iter().map(|s| s.to_string()).collect::<Vec<_>>()
        );
        assert_eq!(rewritten[1][13], "0");
    }

    #[test]
    fn split_target_handles_quotes_args_and_paths_with_spaces() {
        assert_eq!(
            split_exe_and_args(r"E:\Software\Office2024\root\Office16\WINWORD.EXE /q"),
            (
                r"E:\Software\Office2024\root\Office16\WINWORD.EXE".into(),
                "/q".into()
            )
        );
        assert_eq!(
            split_exe_and_args(r#""C:\Windows\System32\wscript.exe" //B "C:\x y\start.vbs""#),
            (
                r#""C:\Windows\System32\wscript.exe""#.into(),
                r#"//B "C:\x y\start.vbs""#.into()
            )
        );
        assert_eq!(
            split_exe_and_args(r"D:\steam\steam.exe -applaunch 730"),
            ("D:\\steam\\steam.exe".into(), "-applaunch 730".into())
        );
        assert_eq!(
            split_exe_and_args("Microsoft.Todos_8wekyb3d8bbwe!App"),
            ("Microsoft.Todos_8wekyb3d8bbwe!App".into(), "".into())
        );
    }

    #[test]
    fn move_notes_hidden_and_prune_auto() {
        let mut c = Catalog::new();
        let mut a = sample_item("a");
        a.pinned = true;
        let mut b = sample_item("b");
        b.pinned = false;
        c.items = vec![a, b];
        assert!(c.set_notes("a", "新备注"));
        assert_eq!(c.get("a").unwrap().notes, "新备注");
        assert!(c.set_hidden("a", true));
        assert!(c.get("a").unwrap().hidden);
        assert!(c.move_item("a", "cat02"));
        assert_eq!(c.get("a").unwrap().folder_id, "cat02");

        let keep: HashSet<String> = HashSet::new();
        let changed = c.prune_auto(&keep);
        assert_eq!(changed, 1);
        assert_eq!(c.items.len(), 2);
        assert_eq!(c.get("a").unwrap().status, "normal");
        assert_eq!(c.get("b").unwrap().status, "dormant");

        let mut f = FolderTree::default_tree();
        let src = f.create("", "源").unwrap();
        let dst = f.create("", "目标").unwrap();
        c.get_mut("a").unwrap().folder_id = src.clone();
        assert_eq!(c.move_folder_items(&src, &dst), 1);
        assert_eq!(c.get("a").unwrap().folder_id, dst);
    }

    #[test]
    fn claim_deep_makes_item_pinned_and_keeps_folder() {
        let mut c = Catalog::new();
        let mut it = sample_item("d");
        it.pinned = false;
        it.status = "deep_unclaimed".into();
        it.folder_id = F_PENDING.into();
        c.insert_or_replace(it);
        assert!(c.claim_deep("d", "cat02"));
        let got = c.get("d").unwrap();
        assert!(got.pinned);
        assert_eq!(got.status, "normal");
        assert_eq!(got.folder_id, "cat02");
    }

    #[test]
    fn legacy_import_preserves_notes_and_categories() {
        let mut tree = FolderTree::default_tree();
        let rows = vec![
            LEGACY_HEADER.iter().map(|s| s.to_string()).collect(),
            vec![
                "Word 2024".into(),
                "01_办公与学习".into(),
                "安装版".into(),
                r"E:\Software\Office2024\root\Office16\WINWORD.EXE /q".into(),
                "所有用户开始菜单".into(),
                "备注：独立 Office；带\t制表符".into(),
            ],
            vec![
                "Microsoft To Do".into(),
                "01_办公与学习".into(),
                "商店应用".into(),
                "Microsoft.Todos_8wekyb3d8bbwe!App".into(),
                "Get-StartApps / AppsFolder".into(),
                "".into(),
            ],
        ];
        let c = Catalog::import_legacy_rows(&rows, &mut tree).unwrap();
        assert_eq!(c.items.len(), 2);
        assert_eq!(c.items[0].name, "Word 2024");
        assert_eq!(c.items[0].folder_id, "cat01");
        assert_eq!(c.items[0].args, "/q");
        assert_eq!(c.items[0].notes, "备注：独立 Office；带\t制表符");
        assert!(c.items[0].pinned);
        assert_eq!(c.items[1].kind, ItemKind::StoreApp);
        assert_eq!(c.items[1].target, "Microsoft.Todos_8wekyb3d8bbwe!App");
        assert!(c.items[1].notes.is_empty());
    }
}
