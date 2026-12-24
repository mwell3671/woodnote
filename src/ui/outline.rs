use crate::catalog::Catalog;
use crate::folders::{FolderTree, ROOT};
use crate::view::ViewData;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Root,
    Folder,
    App,
}

#[derive(Clone, Debug)]
pub struct OutlineRow {
    pub kind: RowKind,
    pub key: String,
    pub depth: usize,
    pub label: String,
    pub notes: String,
    pub count: usize,
    pub color_idx: usize,
    pub expanded: bool,
    pub selectable_folder: bool,
    pub item_index: Option<usize>,
    pub hidden_item: bool,
}

fn push_folder(
    rows: &mut Vec<OutlineRow>,
    tree: &FolderTree,
    view: &ViewData,
    catalog: &Catalog,
    id: &str,
    depth: usize,
    force_expand: bool,
) {
    let Some(f) = tree.get(id) else { return };
    let expanded = force_expand || f.expanded;
    rows.push(OutlineRow {
        kind: RowKind::Folder,
        key: f.id.clone(),
        depth,
        label: f.name.clone(),
        notes: String::new(),
        count: view.count_of(&f.id),
        color_idx: view.color_of(&f.id),
        expanded,
        selectable_folder: true,
        item_index: None,
        hidden_item: false,
    });
    if !expanded {
        return;
    }
    if let Some(children) = view.children.get(&f.id) {
        for cid in children {
            push_folder(rows, tree, view, catalog, cid, depth + 1, force_expand);
        }
    }
    for &idx in view.items_in(&f.id) {
        let item = &catalog.items[idx];
        rows.push(OutlineRow {
            kind: RowKind::App,
            key: item.id.clone(),
            depth: depth + 1,
            label: item.name.clone(),
            notes: item.notes.clone(),
            count: 0,
            color_idx: view.color_of(&f.id),
            expanded: false,
            selectable_folder: false,
            item_index: Some(idx),
            hidden_item: item.hidden,
        });
    }
}

/// Flatten visible folders and apps into display rows (depth-first, in tree order).
pub fn build_outline(catalog: &Catalog, tree: &FolderTree, view: &ViewData) -> Vec<OutlineRow> {
    let force = view.query_active;
    let mut rows = vec![OutlineRow {
        kind: RowKind::Root,
        key: ROOT.to_string(),
        depth: 0,
        label: "全部软件".into(),
        notes: String::new(),
        count: view.total,
        color_idx: 0,
        expanded: true,
        selectable_folder: false,
        item_index: None,
        hidden_item: false,
    }];
    if let Some(children) = view.children.get(ROOT) {
        for fid in children {
            push_folder(&mut rows, tree, view, catalog, fid, 1, force);
        }
    }
    rows
}

/// Find the row index for a folder or app key, if currently visible.
pub fn row_index_of(rows: &[OutlineRow], key: &str) -> Option<usize> {
    rows.iter().position(|r| r.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AppItem, ItemKind};
    use crate::view::{build_view, ViewOptions};

    fn item(id: &str, name: &str, folder: &str) -> AppItem {
        AppItem {
            id: id.into(),
            kind: ItemKind::Exe,
            name: name.into(),
            folder_id: folder.into(),
            target: r"C:\x.exe".into(),
            args: String::new(),
            notes: String::new(),
            hidden: false,
            pinned: true,
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "t".into(),
        }
    }

    #[test]
    fn flatten_respects_collapse_and_root_order() {
        let mut tree = FolderTree::default_tree();
        let sub = tree.create("cat02", "子目录").unwrap();
        let mut c = Catalog::new();
        c.insert_or_replace(item("z", "Zed", "cat02"));
        c.insert_or_replace(item("a", "Alpha", &sub));
        let v = build_view(&c, &tree, &ViewOptions::default());
        let rows = build_outline(&c, &tree, &v);
        assert_eq!(rows[0].kind, RowKind::Root);
        assert_eq!(rows[0].count, 2);
        let names: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        let pos_cat = names.iter().position(|x| *x == "开发与数据").unwrap();
        let pos_sub = names.iter().position(|x| *x == "子目录").unwrap();
        let pos_item = names.iter().position(|x| *x == "Alpha").unwrap();
        assert!(pos_cat < pos_sub && pos_sub < pos_item);
        tree.set_expanded("cat02", false);
        let v = build_view(&c, &tree, &ViewOptions::default());
        let rows = build_outline(&c, &tree, &v);
        assert!(!rows.iter().any(|r| r.label == "Alpha"));
        assert!(rows.iter().any(|r| r.label == "开发与数据"));
        // During search ancestors expand without mutating stored state.
        let v = build_view(
            &c,
            &tree,
            &ViewOptions {
                query: "alpha".into(),
                ..Default::default()
            },
        );
        let rows = build_outline(&c, &tree, &v);
        assert!(rows.iter().any(|r| r.label == "Alpha"));
        assert!(
            rows.iter()
                .find(|r| r.label == "开发与数据")
                .unwrap()
                .expanded
        );
    }
}
