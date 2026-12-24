use std::collections::{HashMap, HashSet};

use crate::catalog::Catalog;
use crate::folders::{FolderTree, F_INBOX, F_INSTALLED_ONLY, F_PENDING, F_SYSTEM, ROOT};
use crate::model::AppItem;

#[derive(Clone, Debug, Default)]
pub struct ViewOptions {
    pub show_hidden: bool,
    pub show_system: bool,
    pub query: String,
}

#[derive(Clone, Debug, Default)]
pub struct ViewData {
    /// Visible folder children including the pseudo-root "".
    pub children: HashMap<String, Vec<String>>,
    /// Visible item indices (into Catalog.items) per folder, sorted by display name.
    pub items: HashMap<String, Vec<usize>>,
    /// Subtree visible item counts (filtered when a query is active).
    pub counts: HashMap<String, usize>,
    pub color_idx: HashMap<String, usize>,
    pub total: usize,
    pub query_active: bool,
    pub matching_items: HashSet<usize>,
}

impl ViewData {
    pub fn count_of(&self, id: &str) -> usize {
        *self.counts.get(id).unwrap_or(&0)
    }

    pub fn items_in(&self, folder: &str) -> &[usize] {
        self.items.get(folder).map(|v| v.as_slice()).unwrap_or(&[])
    }

    pub fn color_of(&self, folder: &str) -> usize {
        *self.color_idx.get(folder).unwrap_or(&0)
    }
}

pub fn item_matches_tokens(item: &AppItem, tokens: &[String]) -> bool {
    if tokens.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {} {} {} {}",
        item.name,
        item.notes,
        item.publisher,
        item.kind.label(),
        item.version,
        item.target
    )
    .to_lowercase();
    tokens.iter().all(|t| hay.contains(t))
}

pub fn build_view(catalog: &Catalog, tree: &FolderTree, opts: &ViewOptions) -> ViewData {
    let query = opts.query.trim().to_lowercase();
    let tokens: Vec<String> = query.split_whitespace().map(|s| s.to_string()).collect();
    let active = !tokens.is_empty();

    // Folder-name matches: if a folder itself matches, its whole subtree is included.
    let mut self_match: HashMap<String, bool> = HashMap::new();
    if active {
        for f in &tree.folders {
            let name = f.name.to_lowercase();
            self_match.insert(f.id.clone(), tokens.iter().all(|t| name.contains(t)));
        }
    }

    let ancestors_match = |folder_id: &str| -> bool {
        let mut cur = folder_id;
        let mut guard = 0;
        loop {
            if self_match.get(cur).copied().unwrap_or(false) {
                return true;
            }
            if cur == ROOT || guard > tree.folders.len() + 1 {
                return false;
            }
            let Some(f) = tree.get(cur) else { return false };
            cur = &f.parent_id;
            guard += 1;
        }
    };

    let mut data = ViewData {
        query_active: active,
        ..Default::default()
    };
    for (idx, item) in catalog.items.iter().enumerate() {
        if !opts.show_hidden && item.hidden {
            continue;
        }
        // Dormant auto rows are only history until the software returns.
        if item.status == "dormant" {
            continue;
        }
        let fid = if tree.contains(&item.folder_id) {
            item.folder_id.as_str()
        } else {
            F_INBOX
        };
        // Hide the protected system bucket and everything inside it unless asked.
        let mut cur = fid;
        let mut in_system = false;
        let mut guard = 0;
        while cur != ROOT && guard <= tree.folders.len() + 1 {
            if cur == F_SYSTEM {
                in_system = true;
                break;
            }
            let Some(f) = tree.get(cur) else { break };
            cur = &f.parent_id;
            guard += 1;
        }
        if in_system && !opts.show_system {
            continue;
        }
        let matches = !active || ancestors_match(fid) || item_matches_tokens(item, &tokens);
        if matches {
            data.items.entry(fid.to_string()).or_default().push(idx);
            if active {
                data.matching_items.insert(idx);
            }
        }
    }
    for list in data.items.values_mut() {
        list.sort_by(|&a, &b| {
            let ia = &catalog.items[a];
            let ib = &catalog.items[b];
            ia.name
                .to_lowercase()
                .cmp(&ib.name.to_lowercase())
                .then_with(|| ia.name.cmp(&ib.name))
                .then_with(|| ia.id.cmp(&ib.id))
        });
    }
    // Subtree visible counts.
    fn count_rec(
        tree: &FolderTree,
        id: &str,
        data: &ViewData,
        memo: &mut HashMap<String, usize>,
    ) -> usize {
        if let Some(v) = memo.get(id) {
            return *v;
        }
        let mut n = data.items.get(id).map(|v| v.len()).unwrap_or(0);
        for c in tree.ordered_children(id) {
            n += count_rec(tree, &c, data, memo);
        }
        memo.insert(id.to_string(), n);
        n
    }
    let all_ids: Vec<String> = tree.folders.iter().map(|f| f.id.clone()).collect();
    let mut memo: HashMap<String, usize> = HashMap::new();
    let total = count_rec(tree, ROOT, &data, &mut memo);
    data.counts = memo;
    data.total = total;

    // Top-level branch colour inheritance.
    for f in &tree.folders {
        let top = if f.parent_id == ROOT {
            f.id.clone()
        } else {
            let mut cur = f.parent_id.clone();
            let mut guard = 0;
            while guard <= tree.folders.len() {
                let Some(p) = tree.get(&cur) else { break };
                if p.parent_id == ROOT {
                    break;
                }
                cur = p.parent_id.clone();
                guard += 1;
            }
            cur
        };
        let idx = tree
            .get(&top)
            .map(|x| x.position.max(0) as usize)
            .unwrap_or(0);
        data.color_idx.insert(f.id.clone(), idx);
    }

    // Decide which folders are visible.
    let mut visible: HashSet<String> = HashSet::new();
    for f in &tree.folders {
        if f.id == F_SYSTEM && !opts.show_system {
            continue;
        }
        if opts.show_system && tree.is_in_subtree(F_SYSTEM, &f.id) {
            // handled below like any other folder if it has content
        }
        if active {
            let own = self_match.get(&f.id).copied().unwrap_or(false);
            if own || data.count_of(&f.id) > 0 || ancestors_match(&f.parent_id) {
                visible.insert(f.id.clone());
            }
        } else {
            match f.id.as_str() {
                F_PENDING => {
                    if data.count_of(&f.id) > 0
                        || !data.items.get(&f.id).map(|v| v.is_empty()).unwrap_or(true)
                    {
                        visible.insert(f.id.clone());
                    }
                }
                F_INSTALLED_ONLY => {
                    if data.count_of(&f.id) > 0 {
                        visible.insert(f.id.clone());
                    }
                }
                F_SYSTEM => {
                    if opts.show_system && data.count_of(&f.id) > 0 {
                        visible.insert(f.id.clone());
                    }
                }
                _ => {
                    if !crate::grouping::is_virtual(&f.id) || data.count_of(&f.id) > 0 {
                        visible.insert(f.id.clone());
                    }
                }
            }
        }
    }
    // When a folder name matches, keep its whole subtree visible for orientation.
    if active {
        for id in all_ids.iter() {
            if self_match.get(id).copied().unwrap_or(false) {
                for child in tree.descendants(id) {
                    if child != F_SYSTEM || opts.show_system {
                        visible.insert(child);
                    }
                }
            }
        }
    }

    for id in visible {
        if let Some(f) = tree.get(&id) {
            data.children
                .entry(f.parent_id.clone())
                .or_default()
                .push(id);
        }
    }
    for list in data.children.values_mut() {
        list.sort_by_key(|id| tree.get(id).map(|f| f.position).unwrap_or(0));
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ItemKind;

    fn item(id: &str, name: &str, folder: &str, notes: &str) -> AppItem {
        AppItem {
            id: id.into(),
            kind: ItemKind::Exe,
            name: name.into(),
            folder_id: folder.into(),
            target: r"C:\x.exe".into(),
            args: String::new(),
            notes: notes.into(),
            hidden: false,
            pinned: true,
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "test".into(),
        }
    }

    #[test]
    fn counts_include_nested_and_hidden_rules_work() {
        let mut tree = FolderTree::default_tree();
        let sub = tree.create("cat02", "CLI 工具").unwrap();
        let mut c = Catalog::new();
        c.insert_or_replace(item("a", "Zed", "cat02", ""));
        c.insert_or_replace(item("b", "Alpha", &sub, "备注里有秘密"));
        let mut dormant = item("d", "OldApp", "cat02", "");
        dormant.pinned = false;
        dormant.status = "dormant".into();
        c.insert_or_replace(dormant);
        let mut sys = item("s", "Runtime", F_SYSTEM, "");
        sys.pinned = false;
        c.insert_or_replace(sys);
        let v = build_view(&c, &tree, &ViewOptions::default());
        assert_eq!(v.total, 2);
        assert_eq!(v.count_of("cat02"), 2);
        assert_eq!(v.count_of(&sub), 1);
        assert_eq!(v.items_in("cat02"), &[c.index_of("a").unwrap()]);
        assert!(!v
            .children
            .get(ROOT)
            .unwrap()
            .contains(&F_SYSTEM.to_string()));
        assert!(v.children.get("cat02").unwrap().contains(&sub));
        let v2 = build_view(
            &c,
            &tree,
            &ViewOptions {
                show_system: true,
                show_hidden: false,
                query: String::new(),
            },
        );
        assert_eq!(v2.total, 3);
        assert!(v2
            .children
            .get(ROOT)
            .unwrap()
            .contains(&F_SYSTEM.to_string()));
    }

    #[test]
    fn query_filters_items_and_keeps_ancestor_folders() {
        let mut tree = FolderTree::default_tree();
        let sub = tree.create("cat02", "CLI 工具").unwrap();
        let mut c = Catalog::new();
        c.insert_or_replace(item("a", "Zed", "cat02", ""));
        c.insert_or_replace(item("b", "Alpha", &sub, "备注里有秘密"));
        let v = build_view(
            &c,
            &tree,
            &ViewOptions {
                query: "秘密".into(),
                ..Default::default()
            },
        );
        assert_eq!(v.total, 1);
        assert_eq!(v.items_in(&sub).len(), 1);
        assert!(v.children.get(ROOT).unwrap().contains(&"cat02".to_string()));
        assert!(v.children.get("cat02").unwrap().contains(&sub));
        assert!(!v.children.get(ROOT).unwrap().contains(&"cat01".to_string()));
        let vname = build_view(
            &c,
            &tree,
            &ViewOptions {
                query: "cli".into(),
                ..Default::default()
            },
        );
        assert_eq!(vname.total, 1);
        assert!(vname.children.get("cat02").unwrap().contains(&sub));
        let vnone = build_view(
            &c,
            &tree,
            &ViewOptions {
                query: "不存在的关键词".into(),
                ..Default::default()
            },
        );
        assert_eq!(vnone.total, 0);
        assert!(vnone.children.get(ROOT).is_none_or(|v| v.is_empty()));
    }

    #[test]
    fn pending_folder_only_visible_with_candidates() {
        let tree = FolderTree::default_tree();
        let c = Catalog::new();
        let v = build_view(&c, &tree, &ViewOptions::default());
        assert!(!v
            .children
            .get(ROOT)
            .unwrap()
            .contains(&F_PENDING.to_string()));
        // inbox is always available even while empty
        assert!(v.children.get(ROOT).unwrap().contains(&F_INBOX.to_string()));
    }

    #[test]
    fn view_has_no_items_within_hidden_system_unless_enabled() {
        let tree = FolderTree::default_tree();
        let mut c = Catalog::new();
        let mut sys = item("s", "Hidden runtime", F_SYSTEM, "");
        sys.pinned = false;
        sys.status = "normal".into();
        c.insert_or_replace(sys);
        let v = build_view(&c, &tree, &ViewOptions::default());
        assert_eq!(v.total, 0);
        let v2 = build_view(
            &c,
            &tree,
            &ViewOptions {
                show_system: true,
                ..Default::default()
            },
        );
        assert_eq!(v2.total, 1);
    }
}
