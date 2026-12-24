use std::collections::HashSet;

use crate::catalog::Catalog;
use crate::folders::{Folder, FolderTree, F_INSTALLED_ONLY, F_PENDING, F_SYSTEM, ROOT};
use crate::model::{AppItem, ItemKind};
use crate::pinyin_data::PINYIN_INITIALS;

pub const LETTER_PREFIX: &str = "initial:";
const OVERRIDES: &[(&str, char)] = &[
    ("重庆", 'C'),
    ("长安", 'C'),
    ("长城", 'C'),
    ("长春", 'C'),
    ("长虹", 'C'),
    ("长江", 'C'),
    ("厦门", 'X'),
];

pub fn is_virtual(id: &str) -> bool {
    id.starts_with(LETTER_PREFIX)
}

pub fn group_id(letter: char) -> String {
    format!("{LETTER_PREFIX}{letter}")
}

fn han_initial(ch: char) -> Option<char> {
    PINYIN_INITIALS
        .binary_search_by_key(&ch, |&(c, _)| c)
        .ok()
        .map(|i| PINYIN_INITIALS[i].1)
}

/// First readable character of the display name: Latin -> A-Z, Chinese -> pinyin
/// initial, digits/unmapped symbols -> '#'.
pub fn initial_letter(name: &str) -> char {
    let trimmed = name.trim_start();
    for &(prefix, letter) in OVERRIDES {
        if trimmed.starts_with(prefix) {
            return letter;
        }
    }
    let Some(raw) = trimmed.chars().find(|c| c.is_alphanumeric()) else {
        return '#';
    };
    let ch = match raw {
        'Ａ'..='Ｚ' => char::from_u32(raw as u32 - 'Ａ' as u32 + 'A' as u32).unwrap_or(raw),
        'ａ'..='ｚ' => char::from_u32(raw as u32 - 'ａ' as u32 + 'A' as u32).unwrap_or(raw),
        _ => raw,
    };
    if ch.is_ascii_alphabetic() {
        return ch.to_ascii_uppercase();
    }
    if ch.is_ascii_digit() {
        return '#';
    }
    han_initial(ch).unwrap_or('#')
}

pub fn item_group_id(item: &AppItem) -> String {
    group_id(initial_letter(&item.name))
}

fn keeps_special_bucket(item: &AppItem) -> bool {
    item.kind == ItemKind::Other
        || item.status == "deep_unclaimed"
        || matches!(
            item.folder_id.as_str(),
            F_PENDING | F_INSTALLED_ONLY | F_SYSTEM
        )
}

/// Clone only the view model, replacing semantic folder ids with temporary letter
/// ids. The real catalog is never modified and keeps all user classifications.
pub fn build_catalog(catalog: &Catalog) -> Catalog {
    let mut display = catalog.clone();
    for item in &mut display.items {
        if keeps_special_bucket(item) {
            if item.kind == ItemKind::Other && item.folder_id == crate::folders::F_INBOX {
                item.folder_id = F_INSTALLED_ONLY.to_string();
            }
            continue;
        }
        item.folder_id = item_group_id(item);
    }
    display
}

pub fn build_tree(outline_collapsed: &HashSet<String>) -> FolderTree {
    let mut folders = Vec::new();
    let mut position = 0;
    for ch in ('A'..='Z').chain(std::iter::once('#')) {
        let id = group_id(ch);
        folders.push(Folder {
            expanded: !outline_collapsed.contains(&id),
            id,
            parent_id: ROOT.to_string(),
            name: ch.to_string(),
            position,
        });
        position += 1;
    }
    for (id, name) in [
        (F_PENDING, "待确认"),
        (F_INSTALLED_ONLY, "仅安装记录"),
        (F_SYSTEM, "系统组件"),
    ] {
        folders.push(Folder {
            expanded: !outline_collapsed.contains(id),
            id: id.to_string(),
            parent_id: ROOT.to_string(),
            name: name.to_string(),
            position,
        });
        position += 1;
    }
    FolderTree::virtual_tree(folders)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::F_INBOX;
    use crate::model::AppItem;

    fn item(id: &str, name: &str, folder: &str) -> AppItem {
        AppItem {
            id: id.into(),
            kind: ItemKind::Exe,
            name: name.into(),
            folder_id: folder.into(),
            target: "C:\\demo.exe".into(),
            args: String::new(),
            notes: String::new(),
            hidden: false,
            pinned: false,
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "test".into(),
        }
    }

    #[test]
    fn initials_cover_latin_cjk_digits_and_polyphones() {
        let cases = [
            ("微信", 'W'),
            ("钉钉", 'D'),
            ("火绒安全软件", 'H'),
            ("图吧工具箱2026", 'T'),
            ("网易云音乐", 'W'),
            ("Excel", 'E'),
            ("Unity Hub", 'U'),
            ("7-Zip", '#'),
            ("★图吧工具箱", 'T'),
            ("重庆公交", 'C'),
            ("厦门地铁", 'X'),
            ("ＢｒＡＶＥ", 'B'),
            ("…", '#'),
        ];
        for (name, want) in cases {
            assert_eq!(initial_letter(name), want, "{name}");
        }
    }

    #[test]
    fn alphabetical_catalog_is_a_clone_and_preserves_specials() {
        let mut catalog = Catalog::new();
        catalog.insert_or_replace(item("wx", "微信", "cat04"));
        catalog.insert_or_replace(item("word", "Word 2024", F_INBOX));
        let mut pending = item("new", "新游戏", F_PENDING);
        pending.status = "deep_unclaimed".into();
        catalog.insert_or_replace(pending);
        let mut other = item("arp", "Some Runtime", F_INSTALLED_ONLY);
        other.kind = ItemKind::Other;
        catalog.insert_or_replace(other);
        let original: Vec<String> = catalog.items.iter().map(|i| i.folder_id.clone()).collect();
        let alpha = build_catalog(&catalog);
        assert_eq!(alpha.items[0].folder_id, group_id('W'));
        assert_eq!(alpha.items[1].folder_id, group_id('W'));
        assert_eq!(alpha.items[2].folder_id, F_PENDING);
        assert_eq!(alpha.items[3].folder_id, F_INSTALLED_ONLY);
        assert_eq!(
            catalog
                .items
                .iter()
                .map(|i| i.folder_id.clone())
                .collect::<Vec<_>>(),
            original
        );
        let tree = build_tree(&HashSet::new());
        assert!(tree.contains(&group_id('A')));
        assert!(tree.contains(&group_id('#')));
        assert!(tree.contains(F_SYSTEM));
        assert!(!tree.contains("cat01"));
        assert!(!tree.contains(F_INBOX));
    }
}
