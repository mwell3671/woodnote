use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::tsv::{read_tsv, write_tsv_atomic};

pub const ROOT: &str = "";
pub const F_INBOX: &str = "inbox";
pub const F_INSTALLED_ONLY: &str = "installed_only";
pub const F_PENDING: &str = "pending_review";
pub const F_SYSTEM: &str = "system_components";

pub const LEGACY_FOLDERS: [(&str, &str); 9] = [
    ("cat01", "办公与学习"),
    ("cat02", "开发与数据"),
    ("cat03", "设计与创作"),
    ("cat04", "网络与通讯"),
    ("cat05", "影音与媒体"),
    ("cat06", "游戏与平台"),
    ("cat07", "系统工具"),
    ("cat08", "安全与维护"),
    ("cat09", "系统自带"),
];

const HEADER: [&str; 5] = ["id", "parent_id", "name", "position", "expanded"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub id: String,
    pub parent_id: String,
    pub name: String,
    pub position: i32,
    pub expanded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderTree {
    pub folders: Vec<Folder>,
    next_id: u32,
}

impl Default for FolderTree {
    fn default() -> Self {
        Self::default_tree()
    }
}

impl FolderTree {
    /// Ephemeral display-only tree (used by alphabetical grouping). It is never saved.
    pub fn virtual_tree(folders: Vec<Folder>) -> Self {
        Self {
            folders,
            next_id: 1,
        }
    }

    pub fn default_tree() -> Self {
        let mut folders = Vec::new();
        let mut pos = 0;
        for (id, name) in LEGACY_FOLDERS {
            folders.push(Folder {
                id: id.into(),
                parent_id: ROOT.into(),
                name: name.into(),
                position: pos,
                expanded: true,
            });
            pos += 1;
        }
        for (id, name) in [
            (F_INBOX, "待分类"),
            (F_INSTALLED_ONLY, "仅安装记录"),
            (F_PENDING, "待确认"),
            (F_SYSTEM, "系统组件"),
        ] {
            folders.push(Folder {
                id: id.into(),
                parent_id: ROOT.into(),
                name: name.into(),
                position: pos,
                expanded: true,
            });
            pos += 1;
        }
        Self {
            folders,
            next_id: 1,
        }
    }

    pub fn protected(id: &str) -> bool {
        matches!(id, F_INBOX | F_INSTALLED_ONLY | F_PENDING | F_SYSTEM) || id == ROOT
    }

    pub fn contains(&self, id: &str) -> bool {
        self.folders.iter().any(|f| f.id == id)
    }

    pub fn get(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Folder> {
        self.folders.iter_mut().find(|f| f.id == id)
    }

    pub fn name_of(&self, id: &str) -> &str {
        if id == ROOT {
            "全部软件"
        } else {
            self.get(id)
                .map(|f| f.name.as_str())
                .unwrap_or("未知文件夹")
        }
    }

    pub fn ordered_children(&self, parent: &str) -> Vec<String> {
        let mut v: Vec<&Folder> = self
            .folders
            .iter()
            .filter(|f| f.parent_id == parent)
            .collect();
        v.sort_by(|a, b| {
            a.position
                .cmp(&b.position)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        v.into_iter().map(|f| f.id.clone()).collect()
    }

    fn normalize(&mut self, parent: &str) {
        let ids = self.ordered_children(parent);
        for (i, id) in ids.iter().enumerate() {
            if let Some(f) = self.get_mut(id) {
                f.position = i as i32;
            }
        }
    }

    pub fn validate_name(
        &self,
        name: &str,
        parent: &str,
        except_id: Option<&str>,
    ) -> Result<String, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("文件夹名称不能为空".into());
        }
        if trimmed.chars().count() > 80 {
            return Err("文件夹名称不能超过 80 个字符".into());
        }
        if trimmed.chars().any(|c| c.is_control()) {
            return Err("文件夹名称不能包含控制字符".into());
        }
        if parent != ROOT && !self.contains(parent) {
            return Err("上级文件夹不存在".into());
        }
        let low = trimmed.to_lowercase();
        let dup = self.folders.iter().any(|f| {
            f.parent_id == parent
                && Some(f.id.as_str()) != except_id
                && f.name.trim().to_lowercase() == low
        });
        if dup {
            return Err("同一级下已有同名文件夹".into());
        }
        Ok(trimmed.to_string())
    }

    fn fresh_id(&mut self) -> String {
        loop {
            let id = format!("f{:04}", self.next_id);
            self.next_id += 1;
            if !self.contains(&id) && id != ROOT {
                return id;
            }
        }
    }

    pub fn create(&mut self, parent: &str, name: &str) -> Result<String, String> {
        let name = self.validate_name(name, parent, None)?;
        let pos = self
            .folders
            .iter()
            .filter(|f| f.parent_id == parent)
            .map(|f| f.position + 1)
            .max()
            .unwrap_or(0);
        let id = self.fresh_id();
        self.folders.push(Folder {
            id: id.clone(),
            parent_id: parent.to_string(),
            name,
            position: pos,
            expanded: true,
        });
        Ok(id)
    }

    pub fn rename(&mut self, id: &str, new_name: &str) -> Result<(), String> {
        if Self::protected(id) {
            return Err("内置文件夹不可重命名或删除".into());
        }
        let parent = self.get(id).ok_or("文件夹不存在")?.parent_id.clone();
        let name = self.validate_name(new_name, &parent, Some(id))?;
        self.get_mut(id).unwrap().name = name;
        Ok(())
    }

    /// Returns true if `maybe_desc` is `id` itself or lies under `id`.
    pub fn is_in_subtree(&self, id: &str, maybe_desc: &str) -> bool {
        if id == maybe_desc {
            return true;
        }
        let mut cur = maybe_desc;
        let mut guard = 0;
        while cur != ROOT && guard <= self.folders.len() {
            let Some(f) = self.get(cur) else { return false };
            if f.parent_id == id {
                return true;
            }
            cur = &f.parent_id;
            guard += 1;
        }
        false
    }

    pub fn descendants(&self, id: &str) -> HashSet<String> {
        let mut out = HashSet::new();
        let mut stack = vec![id.to_string()];
        while let Some(cur) = stack.pop() {
            for f in self.folders.iter().filter(|f| f.parent_id == cur) {
                if out.insert(f.id.clone()) {
                    stack.push(f.id.clone());
                }
            }
        }
        out
    }

    /// Reparent `id` under `new_parent`, inserting at `index` among its new siblings.
    /// `index == None` appends at the end.
    pub fn reparent(
        &mut self,
        id: &str,
        new_parent: &str,
        index: Option<usize>,
    ) -> Result<(), String> {
        if Self::protected(id) {
            return Err("内置文件夹不可移动".into());
        }
        let old_parent = self.get(id).ok_or("文件夹不存在")?.parent_id.clone();
        if new_parent != ROOT && !self.contains(new_parent) {
            return Err("目标文件夹不存在".into());
        }
        if self.is_in_subtree(id, new_parent) {
            return Err("不能把文件夹移动到它自己或它的子文件夹里".into());
        }
        let mut old_sibs = self.ordered_children(&old_parent);
        old_sibs.retain(|x| x != id);
        self.get_mut(id).unwrap().parent_id = new_parent.to_string();
        let mut new_sibs = if old_parent == new_parent {
            old_sibs.clone()
        } else {
            self.ordered_children(new_parent)
        };
        new_sibs.retain(|x| x != id);
        let at = index.unwrap_or(new_sibs.len()).min(new_sibs.len());
        new_sibs.insert(at, id.to_string());
        if old_parent != new_parent {
            self.set_sibling_positions(&old_sibs);
        }
        self.set_sibling_positions(&new_sibs);
        Ok(())
    }

    fn set_sibling_positions(&mut self, ids: &[String]) {
        for (i, cid) in ids.iter().enumerate() {
            if let Some(f) = self.get_mut(cid) {
                f.position = i as i32;
            }
        }
    }

    pub fn move_sibling(&mut self, id: &str, delta: i32) -> Result<(), String> {
        if Self::protected(id) {
            return Err("内置文件夹不可移动".into());
        }
        let parent = self.get(id).ok_or("文件夹不存在")?.parent_id.clone();
        let ids = self.ordered_children(&parent);
        let Some(pos) = ids.iter().position(|x| x == id) else {
            return Ok(());
        };
        let target = (pos as i32 + delta).clamp(0, ids.len() as i32 - 1) as usize;
        if target == pos {
            return Ok(());
        }
        let mut new_ids = ids.clone();
        let x = new_ids.remove(pos);
        new_ids.insert(target, x);
        self.set_sibling_positions(&new_ids);
        Ok(())
    }

    /// Deletes a user folder. Its direct children move into `待分类`, never deleted.
    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        if Self::protected(id) {
            return Err("内置文件夹不可重命名或删除".into());
        }
        let parent = self.get(id).ok_or("文件夹不存在")?.parent_id.clone();
        let direct: Vec<String> = self.ordered_children(id);
        for child in direct {
            let end = self
                .folders
                .iter()
                .filter(|f| f.parent_id == F_INBOX)
                .map(|f| f.position + 1)
                .max()
                .unwrap_or(0);
            if let Some(f) = self.get_mut(&child) {
                f.parent_id = F_INBOX.to_string();
                f.position = end;
            }
        }
        self.folders.retain(|f| f.id != id);
        self.normalize(&parent);
        self.normalize(F_INBOX);
        Ok(())
    }

    pub fn set_expanded(&mut self, id: &str, expanded: bool) {
        if let Some(f) = self.get_mut(id) {
            f.expanded = expanded;
        }
    }

    pub fn to_rows(&self) -> Vec<Vec<String>> {
        let mut rows = vec![HEADER.iter().map(|s| s.to_string()).collect()];
        for f in &self.folders {
            rows.push(vec![
                f.id.clone(),
                f.parent_id.clone(),
                f.name.clone(),
                f.position.to_string(),
                if f.expanded { "1".into() } else { "0".into() },
            ]);
        }
        rows
    }

    pub fn from_rows(rows: &[Vec<String>]) -> Result<Self, String> {
        if rows.is_empty() {
            return Err("folders.tsv 为空".into());
        }
        let header: Vec<&str> = rows[0].iter().map(|s| s.as_str()).collect();
        if header != HEADER {
            return Err(format!("folders.tsv 表头不符：{:?}", header));
        }
        let mut folders = Vec::new();
        let mut seen = HashSet::new();
        for (ln, row) in rows.iter().enumerate().skip(1) {
            if row.len() != 5 {
                return Err(format!("folders.tsv 第 {} 行列数错误", ln + 1));
            }
            let id = row[0].clone();
            if id.is_empty() || !seen.insert(id.clone()) {
                return Err(format!("folders.tsv 第 {} 行 id 为空或重复", ln + 1));
            }
            let position: i32 = row[3]
                .parse()
                .map_err(|_| format!("folders.tsv 第 {} 行 position 非法", ln + 1))?;
            folders.push(Folder {
                id,
                parent_id: row[1].clone(),
                name: row[2].trim().to_string(),
                position,
                expanded: row[4] != "0",
            });
        }
        let tree = Self {
            folders,
            next_id: 1,
        };
        for f in &tree.folders {
            if f.name.is_empty() || f.name.chars().count() > 80 {
                return Err(format!("文件夹 {} 名称非法", f.id));
            }
            if f.parent_id != ROOT && !seen.contains(&f.parent_id) {
                return Err(format!("文件夹 {} 的父级 {} 不存在", f.id, f.parent_id));
            }
            if tree.is_in_subtree(&f.id, &f.parent_id) || f.parent_id == f.id {
                return Err(format!("文件夹 {} 存在循环层级", f.id));
            }
        }
        let mut next_id = 1;
        for f in &tree.folders {
            if let Some(num) = f.id.strip_prefix('f').and_then(|s| s.parse::<u32>().ok()) {
                next_id = next_id.max(num + 1);
            }
        }
        Ok(Self {
            folders: tree.folders,
            next_id,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let rows = read_tsv(path)?;
        Self::from_rows(&rows)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        write_tsv_atomic(path, &self.to_rows(), true)
    }

    /// Map a legacy category name (possibly with a numeric prefix or trailing spaces) to a folder id.
    pub fn legacy_folder_for(category: &str) -> Option<&'static str> {
        let cleaned = category.trim();
        let stripped = cleaned
            .strip_prefix(|c: char| c.is_ascii_digit())
            .map(|s| s.trim_start_matches(|c: char| c.is_ascii_digit() || c == '_'))
            .unwrap_or(cleaned);
        LEGACY_FOLDERS
            .iter()
            .find(|(_, name)| *name == stripped || *name == cleaned || cleaned.ends_with(name))
            .map(|(id, _)| *id)
    }

    pub fn counts_by_folder(&self) -> HashMap<String, usize> {
        HashMap::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_has_nine_editable_and_four_protected_folders() {
        let mut t = FolderTree::default_tree();
        assert_eq!(t.folders.len(), 13);
        for (id, _) in LEGACY_FOLDERS {
            assert!(!FolderTree::protected(id));
        }
        for id in [F_INBOX, F_INSTALLED_ONLY, F_PENDING, F_SYSTEM] {
            assert!(FolderTree::protected(id));
            assert!(t.rename(id, "x").is_err());
            assert!(t.delete(id).is_err());
        }
    }

    #[test]
    fn create_rename_and_sibling_name_validation() {
        let mut t = FolderTree::default_tree();
        let id = t.create(ROOT, "  我的工具  ").unwrap();
        assert_eq!(t.get(&id).unwrap().name, "我的工具");
        assert!(t.create(ROOT, "我的工具").is_err());
        assert!(t.create(ROOT, "   ").is_err());
        assert!(t.create(ROOT, &"长".repeat(81)).is_err());
        assert!(t.rename(&id, "办公与学习").is_err());
        t.rename(&id, "新名字").unwrap();
        assert_eq!(t.get(&id).unwrap().name, "新名字");
    }

    #[test]
    fn reparent_rejects_cycles_and_moves_ordering() {
        let mut t = FolderTree::default_tree();
        let a = t.create(ROOT, "A").unwrap();
        let b = t.create(ROOT, "B").unwrap();
        let c = t.create(&a, "C").unwrap();
        assert!(t.reparent(&a, &c, None).is_err());
        assert!(t.reparent(&a, &a, None).is_err());
        t.reparent(&c, &b, Some(0)).unwrap();
        assert_eq!(t.get(&c).unwrap().parent_id, b);
        assert_eq!(t.ordered_children(&b)[0], c);
        t.reparent(&c, ROOT, Some(0)).unwrap();
        assert_eq!(t.ordered_children(ROOT)[0], c);
        let ids = t.ordered_children(ROOT);
        let before = ids.iter().position(|x| x == &b).unwrap();
        t.move_sibling(&b, -1).unwrap();
        let after = t.ordered_children(ROOT);
        assert_eq!(after[before - 1], b);
    }

    #[test]
    fn delete_moves_direct_children_to_inbox_and_keeps_descendants() {
        let mut t = FolderTree::default_tree();
        let a = t.create(ROOT, "A").unwrap();
        let b = t.create(&a, "B").unwrap();
        let c = t.create(&b, "C").unwrap();
        t.delete(&a).unwrap();
        assert!(!t.contains(&a));
        let inbox = t.ordered_children(F_INBOX);
        assert!(inbox.contains(&b));
        assert_eq!(t.get(&c).unwrap().parent_id, b);
    }

    #[test]
    fn rows_round_trip_and_cycle_detection() {
        let mut t = FolderTree::default_tree();
        let _ = t.create(ROOT, "新分类").unwrap();
        let rows = t.to_rows();
        let back = FolderTree::from_rows(&rows).unwrap();
        assert_eq!(t.folders, back.folders);
        let mut bad = rows.clone();
        let i = bad.iter().position(|r| r[0] == "cat01").unwrap();
        bad[i][1] = "cat01".into();
        assert!(FolderTree::from_rows(&bad).is_err());
    }

    #[test]
    fn legacy_categories_map() {
        assert_eq!(
            FolderTree::legacy_folder_for("01_办公与学习"),
            Some("cat01")
        );
        assert_eq!(FolderTree::legacy_folder_for("07_系统工具 "), Some("cat07"));
        assert_eq!(FolderTree::legacy_folder_for("随便"), None);
    }
}
