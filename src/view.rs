use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::catalog::Catalog;
use crate::folders::{FolderTree, F_INBOX, F_INSTALLED_ONLY, F_PENDING, F_SYSTEM, ROOT};
use crate::model::{AppItem, ItemKind};
use crate::pinyin::PinyinQuality;

#[derive(Clone, Debug, Default)]
pub struct ViewOptions {
    pub show_hidden: bool,
    pub show_system: bool,
    pub query: String,
    /// Item id -> canonical folder names joined for the transient alphabetical view, where the
    /// visible tree only carries A-Z/# buckets and the real category name would otherwise vanish.
    pub category_hints: HashMap<String, String>,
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
    /// Global relevance order for the active query (empty when no query is active).
    pub ranked_items: Vec<usize>,
    /// Item id -> byte ranges of the display name hit by the query (raw or pinyin).
    pub highlight_ranges: HashMap<String, Vec<(usize, usize)>>,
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

const SCORE_NAME_EXACT: u32 = 1000;
const SCORE_NAME_PREFIX: u32 = 900;
const SCORE_NAME_SUBSTRING: u32 = 800;
const SCORE_NOTES: u32 = 650;
const SCORE_PUBLISHER: u32 = 600;
const SCORE_PINYIN_FULL_EXACT: u32 = 560;
const SCORE_PINYIN_FULL_PREFIX: u32 = 550;
const SCORE_PINYIN_FULL_SUBSTRING: u32 = 500;
const SCORE_PINYIN_INITIALS_EXACT: u32 = 470;
const SCORE_PINYIN_INITIALS_PREFIX: u32 = 450;
const SCORE_PINYIN_INITIALS_SUBSTRING: u32 = 430;
const SCORE_TARGET_EXACT: u32 = 420;
const SCORE_TARGET_PREFIX: u32 = 410;
const SCORE_TARGET_SUBSTRING: u32 = 400;
const SCORE_VERSION: u32 = 300;
const SCORE_CATEGORY: u32 = 200;
const SCORE_EXPLICIT_PATH: u32 = 380;

fn bump(best: &mut u32, candidate: u32) {
    if candidate > *best {
        *best = candidate;
    }
}

fn pinyin_quality_score(quality: PinyinQuality, exact: u32, prefix: u32, substring: u32) -> u32 {
    match quality {
        PinyinQuality::Exact => exact,
        PinyinQuality::Prefix => prefix,
        PinyinQuality::Substring => substring,
    }
}

fn explicit_path_or_exe(token: &str) -> bool {
    token.contains('\\') || token.contains('/') || token.ends_with(".exe")
}

fn explicit_aumid(token: &str) -> bool {
    token.contains('!')
        || (token.len() >= 6 && token.chars().all(|ch| ch.is_ascii_alphanumeric()))
}

fn target_stem(item: &AppItem) -> Option<String> {
    if matches!(item.kind, ItemKind::StoreApp | ItemKind::Steam) {
        return None;
    }
    let target = item.target.trim().trim_matches('"').to_lowercase();
    let trimmed = target.trim_end_matches(['\\', '/']);
    let file = trimmed.rsplit(['\\', '/']).next().unwrap_or("");
    if file.is_empty() {
        None
    } else {
        Some(file.strip_suffix(".exe").unwrap_or(file).to_string())
    }
}

/// Returns the relevance score when every token matches at least one indexed field.
pub fn item_match_score(item: &AppItem, tokens: &[String], category_matched: bool) -> Option<u32> {
    if tokens.is_empty() {
        return Some(0);
    }
    let name_lower = item.name.to_lowercase();
    let notes_lower = item.notes.to_lowercase();
    let publisher_lower = item.publisher.to_lowercase();
    let version_lower = item.version.to_lowercase();
    let target_lower = item.target.trim().trim_matches('"').to_lowercase();
    let stem = target_stem(item);
    let mut total = 0u32;
    for token in tokens {
        let mut best = 0u32;
        if name_lower == *token {
            bump(&mut best, SCORE_NAME_EXACT);
        } else if name_lower.starts_with(token) {
            bump(&mut best, SCORE_NAME_PREFIX);
        } else if name_lower.contains(token) {
            bump(&mut best, SCORE_NAME_SUBSTRING);
        }
        if !notes_lower.is_empty() && notes_lower.contains(token) {
            bump(&mut best, SCORE_NOTES);
        }
        if !publisher_lower.is_empty() && publisher_lower.contains(token) {
            bump(&mut best, SCORE_PUBLISHER);
        }
        if let Some(span) = crate::pinyin::full_pinyin_match(&item.name, token) {
            bump(
                &mut best,
                pinyin_quality_score(
                    span.quality,
                    SCORE_PINYIN_FULL_EXACT,
                    SCORE_PINYIN_FULL_PREFIX,
                    SCORE_PINYIN_FULL_SUBSTRING,
                ),
            );
        }
        if let Some(span) = crate::pinyin::initials_match(&item.name, token) {
            bump(
                &mut best,
                pinyin_quality_score(
                    span.quality,
                    SCORE_PINYIN_INITIALS_EXACT,
                    SCORE_PINYIN_INITIALS_PREFIX,
                    SCORE_PINYIN_INITIALS_SUBSTRING,
                ),
            );
        }
        if let Some(stem) = stem.as_deref() {
            if stem == token {
                bump(&mut best, SCORE_TARGET_EXACT);
            } else if stem.starts_with(token) {
                bump(&mut best, SCORE_TARGET_PREFIX);
            } else if stem.contains(token) {
                bump(&mut best, SCORE_TARGET_SUBSTRING);
            }
        }
        if item.kind == ItemKind::StoreApp {
            if explicit_aumid(token) && target_lower.contains(token) {
                bump(&mut best, SCORE_TARGET_SUBSTRING);
            }
        } else if explicit_path_or_exe(token) && target_lower.contains(token) {
            bump(&mut best, SCORE_EXPLICIT_PATH);
        }
        if !version_lower.is_empty() && version_lower.contains(token) {
            bump(&mut best, SCORE_VERSION);
        }
        if category_matched {
            bump(&mut best, SCORE_CATEGORY);
        }
        if best == 0 {
            return None;
        }
        total += best;
    }
    Some(total)
}

pub fn item_matches_tokens(item: &AppItem, tokens: &[String]) -> bool {
    item_match_score(item, tokens, false).is_some()
}

fn lower_with_offsets(name: &str) -> (String, Vec<(usize, usize)>) {
    let mut lower = String::new();
    let mut offsets = Vec::with_capacity(name.len());
    for (start, ch) in name.char_indices() {
        let end = start + ch.len_utf8();
        let before = lower.len();
        lower.extend(ch.to_lowercase());
        for _ in before..lower.len() {
            offsets.push((start, end));
        }
    }
    (lower, offsets)
}

/// Byte ranges in `name` to emphasise for the given lowercase query tokens.
pub fn highlight_ranges(name: &str, tokens: &[String]) -> Vec<(usize, usize)> {
    let (lower, offsets) = lower_with_offsets(name);
    let mut raw: Vec<(usize, usize)> = Vec::new();
    for token in tokens {
        let token = token.to_lowercase();
        if token.is_empty() {
            continue;
        }
        for (start, _) in lower.match_indices(token.as_str()) {
            let end = start + token.len();
            if let (Some(&(name_start, _)), Some(&(_, name_end))) =
                (offsets.get(start), offsets.get(end - 1))
            {
                raw.push((name_start, name_end));
            }
        }
        for span in crate::pinyin::name_pinyin_spans(name, &token) {
            raw.push((span.start, span.end));
        }
    }
    raw.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in raw {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }
    merged
}

pub fn search_status_text(query: &str, total: usize) -> String {
    format!(
        "搜索「{}」：匹配 {} 项 · ↑↓ 选择 · Enter 启动 · Esc 清空",
        query.trim(),
        total
    )
}

fn compare_names(catalog: &Catalog, a: usize, b: usize) -> Ordering {
    let ia = &catalog.items[a];
    let ib = &catalog.items[b];
    ia.name
        .to_lowercase()
        .cmp(&ib.name.to_lowercase())
        .then_with(|| ia.name.cmp(&ib.name))
        .then_with(|| ia.id.cmp(&ib.id))
}

pub fn build_view(catalog: &Catalog, tree: &FolderTree, opts: &ViewOptions) -> ViewData {
    let query = opts.query.trim().to_lowercase();
    let tokens: Vec<String> = query.split_whitespace().map(|s| s.to_string()).collect();
    let active = !tokens.is_empty();

    // Folder-name matches: if a folder itself matches, its whole subtree is included.
    // Virtual A-Z buckets are navigation only and must not turn a single letter into initials.
    let mut self_match: HashMap<String, bool> = HashMap::new();
    if active {
        for f in &tree.folders {
            let name = f.name.to_lowercase();
            let matches = !crate::grouping::is_virtual(&f.id)
                && tokens.iter().all(|t| name.contains(t));
            self_match.insert(f.id.clone(), matches);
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
    let mut scores: HashMap<usize, u32> = HashMap::new();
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
        if active {
            let hint = opts.category_hints.get(&item.id).map(String::as_str);
            let hint_match = hint.is_some_and(|names| tokens.iter().all(|t| names.contains(t)));
            let category_matched = ancestors_match(fid) || hint_match;
            if let Some(score) = item_match_score(item, &tokens, category_matched) {
                data.items.entry(fid.to_string()).or_default().push(idx);
                data.matching_items.insert(idx);
                scores.insert(idx, score);
                let ranges = highlight_ranges(&item.name, &tokens);
                if !ranges.is_empty() {
                    data.highlight_ranges.insert(item.id.clone(), ranges);
                }
            }
        } else {
            data.items.entry(fid.to_string()).or_default().push(idx);
        }
    }
    if active {
        let rank = |a: &usize, b: &usize| {
            scores
                .get(b)
                .copied()
                .unwrap_or(0)
                .cmp(&scores.get(a).copied().unwrap_or(0))
                .then_with(|| compare_names(catalog, *a, *b))
        };
        for list in data.items.values_mut() {
            list.sort_by(rank);
        }
        data.ranked_items = data.matching_items.iter().copied().collect();
        data.ranked_items.sort_by(rank);
    } else {
        for list in data.items.values_mut() {
            list.sort_by(|&a, &b| compare_names(catalog, a, b));
        }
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
                ..Default::default()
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

    fn searchable(id: &str, name: &str, folder: &str, target: &str) -> AppItem {
        let mut it = item(id, name, folder, "");
        it.target = target.into();
        it.pinned = false;
        it
    }

    fn names_in(c: &Catalog, view: &ViewData) -> Vec<String> {
        view.items_in("cat01")
            .iter()
            .map(|&i| c.items[i].name.clone())
            .collect()
    }

    #[test]
    fn pinyin_full_spellings_and_initials_find_chinese_apps() {
        let tree = FolderTree::default_tree();
        let mut c = Catalog::new();
        for (id, name, folder) in [
            ("wx", "微信", "cat04"),
            ("txhy", "腾讯会议", "cat04"),
            ("tb", "图吧工具箱202601", "installed_only"),
            ("qqyy", "QQ音乐", "cat05"),
            ("dd", "钉钉", "cat04"),
            ("wyyy", "网易云音乐", "cat05"),
            ("cq", "重庆公交", "cat01"),
            ("cs", "长沙地铁", "cat01"),
            ("zy", "知云文献翻译", "cat01"),
            ("ww", "无畏契约助手", "cat06"),
        ] {
            c.insert_or_replace(searchable(id, name, folder, r"D:\Apps\App.exe"));
        }
        let search = |q: &str| {
            build_view(
                &c,
                &tree,
                &ViewOptions {
                    query: q.into(),
                    ..Default::default()
                },
            )
        };
        let matched_names = |q: &str| -> Vec<String> {
            let v = search(q);
            v.matching_items
                .iter()
                .map(|&i| c.items[i].name.clone())
                .collect()
        };
        assert_eq!(matched_names("wx"), vec!["微信"]);
        assert_eq!(matched_names("weixin"), vec!["微信"]);
        assert_eq!(matched_names("tengxun"), vec!["腾讯会议"]);
        assert_eq!(matched_names("tengxunhuiyi"), vec!["腾讯会议"]);
        assert_eq!(matched_names("txhy"), vec!["腾讯会议"]);
        assert_eq!(matched_names("tuba"), vec!["图吧工具箱202601"]);
        assert_eq!(matched_names("tbgjx"), vec!["图吧工具箱202601"]);
        assert_eq!(matched_names("qqyy"), vec!["QQ音乐"]);
        assert_eq!(matched_names("qqyinyue"), vec!["QQ音乐"]);
        assert_eq!(matched_names("dd"), vec!["钉钉"]);
        assert_eq!(matched_names("wyyy"), vec!["网易云音乐"]);
        assert_eq!(matched_names("wangyiyunyinyue"), vec!["网易云音乐"]);
        // Polyphones accept candidate readings instead of only the dictionary's first reading.
        assert_eq!(matched_names("cq"), vec!["重庆公交"]);
        assert_eq!(matched_names("chongqing"), vec!["重庆公交"]);
        assert_eq!(matched_names("changsha"), vec!["长沙地铁"]);
        assert_eq!(matched_names("cs"), vec!["长沙地铁"]);
        // A single plain letter is never treated as a pinyin initial.
        assert_eq!(search("w").total, 0);
    }

    #[test]
    fn search_ranking_prefers_name_prefix_then_substring_notes_publisher() {
        let tree = FolderTree::default_tree();
        let mut c = Catalog::new();
        c.insert_or_replace(searchable(
            "pub",
            "Beta",
            "cat01",
            r"D:\Apps\App.exe",
        ));
        c.items[0].publisher = "Alpha Corp".into();
        c.insert_or_replace(searchable("notes", "Aardvark", "cat01", r"D:\Apps\App.exe"));
        c.items[1].notes = "alpha reference".into();
        c.insert_or_replace(searchable(
            "sub",
            "Zulu Alpha Suite",
            "cat01",
            r"D:\Apps\App.exe",
        ));
        c.insert_or_replace(searchable(
            "direct",
            "Alpha Direct",
            "cat01",
            r"D:\Apps\App.exe",
        ));
        let v = build_view(
            &c,
            &tree,
            &ViewOptions {
                query: "ALPHA".into(),
                ..Default::default()
            },
        );
        assert_eq!(v.total, 4);
        assert_eq!(
            names_in(&c, &v),
            vec!["Alpha Direct", "Zulu Alpha Suite", "Aardvark", "Beta"]
        );
        let ranked: Vec<String> = v
            .ranked_items
            .iter()
            .map(|&i| c.items[i].name.clone())
            .collect();
        assert_eq!(
            ranked,
            vec!["Alpha Direct", "Zulu Alpha Suite", "Aardvark", "Beta"]
        );
    }

    #[test]
    fn search_ignores_store_hash_download_folder_and_generic_kind_words() {
        let tree = FolderTree::default_tree();
        let mut c = Catalog::new();
        let mut guide = searchable(
            "guide",
            "入门",
            "inbox",
            "MicrosoftWindows.Client.CBS_cw5n1h2txyewy!WebExperienceHost",
        );
        guide.kind = ItemKind::StoreApp;
        c.insert_or_replace(guide);
        let mut settings = searchable(
            "settings",
            "设置",
            "cat09",
            "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
        );
        settings.kind = ItemKind::StoreApp;
        c.insert_or_replace(settings);
        let mut teams = searchable(
            "teams",
            "Microsoft Teams",
            "cat04",
            "MSTeams_8wekyb3d8bbwe!MSTeams",
        );
        teams.kind = ItemKind::StoreApp;
        c.insert_or_replace(teams);
        c.insert_or_replace(searchable(
            "baidu",
            "百度网盘",
            "cat04",
            r"E:\BaiduNetdisk\BaiduNetdisk.exe",
        ));
        c.insert_or_replace(searchable(
            "siglus",
            "SiglusEngine_Steam",
            "cat06",
            r"E:\BaiduNetdiskDownload\CLANNAD\SiglusEngine_Steam.exe",
        ));
        let mut wx = searchable(
            "wx",
            "微信",
            "cat04",
            r"C:\Program Files\Tencent\Weixin\Weixin.exe",
        );
        wx.publisher = "腾讯科技(深圳)有限公司".into();
        c.insert_or_replace(wx);

        let search = |q: &str| {
            build_view(
                &c,
                &tree,
                &ViewOptions {
                    query: q.into(),
                    ..Default::default()
                },
            )
        };
        let matched_names = |q: &str| -> Vec<String> {
            let v = search(q);
            let mut names: Vec<String> = v
                .matching_items
                .iter()
                .map(|&i| c.items[i].name.clone())
                .collect();
            names.sort();
            names
        };
        assert_eq!(matched_names("tx"), Vec::<String>::new());
        assert_eq!(matched_names("steam"), vec!["SiglusEngine_Steam"]);
        assert_eq!(matched_names("baidu"), vec!["百度网盘"]);
        assert_eq!(matched_names("应用"), Vec::<String>::new());
        assert_eq!(matched_names("腾讯 深圳"), vec!["微信"]);
        assert_eq!(matched_names("weixin adobe"), Vec::<String>::new());
        // Explicit executable/path queries still reach the target fields.
        assert_eq!(matched_names("baidunetdisk"), vec!["百度网盘"]);
        assert_eq!(
            matched_names(r"BaiduNetdiskDownload\"),
            vec!["SiglusEngine_Steam"]
        );
    }

    #[test]
    fn initial_grouping_category_search_uses_real_category_names() {
        let mut c = Catalog::new();
        c.insert_or_replace(searchable(
            "music",
            "网易云音乐",
            "cat05",
            r"D:\Apps\App.exe",
        ));
        c.insert_or_replace(searchable("wx", "微信", "cat04", r"D:\Apps\App.exe"));
        let alpha = crate::grouping::build_catalog(&c);
        let tree = crate::grouping::build_tree(&HashSet::new());
        let hints = HashMap::from([
            ("music".to_string(), "影音与媒体".to_string()),
            ("wx".to_string(), "网络与通讯".to_string()),
        ]);
        let v = build_view(
            &alpha,
            &tree,
            &ViewOptions {
                query: "影音".into(),
                category_hints: hints.clone(),
                ..Default::default()
            },
        );
        assert_eq!(v.total, 1);
        let matched: Vec<&str> = v
            .matching_items
            .iter()
            .map(|&i| alpha.items[i].name.as_str())
            .collect();
        assert_eq!(matched, vec!["网易云音乐"]);
        let w = build_view(
            &alpha,
            &tree,
            &ViewOptions {
                query: "w".into(),
                category_hints: hints,
                ..Default::default()
            },
        );
        assert_eq!(w.total, 0);
    }

    #[test]
    fn highlight_ranges_cover_direct_and_pinyin_name_matches() {
        let toks = |items: &[&str]| -> Vec<String> { items.iter().map(|s| s.to_string()).collect() };
        assert_eq!(highlight_ranges("微信", &toks(&["weixin"])), vec![(0, 6)]);
        assert_eq!(highlight_ranges("微信", &toks(&["wx"])), vec![(0, 6)]);
        assert_eq!(
            highlight_ranges("Alpha Direct", &toks(&["alpha"])),
            vec![(0, 5)]
        );
        assert_eq!(
            highlight_ranges("Alpha Direct", &toks(&["ALPHA"])),
            vec![(0, 5)]
        );
        assert_eq!(highlight_ranges("QQ音乐", &toks(&["qqyy"])), vec![(0, 8)]);
        assert_eq!(
            highlight_ranges("Zulu Alpha Suite", &toks(&["alpha"])),
            vec![(5, 10)]
        );
        assert!(highlight_ranges("微信", &toks(&["3.9.12.55"])).is_empty());
        assert!(highlight_ranges("微信", &toks(&["腾讯", "深圳"])).is_empty());
        let mut c = Catalog::new();
        c.insert_or_replace(searchable("wx", "微信", "cat04", r"C:\Apps\App.exe"));
        let v = build_view(
            &c,
            &FolderTree::default_tree(),
            &ViewOptions {
                query: "wx".into(),
                ..Default::default()
            },
        );
        assert_eq!(v.highlight_ranges.get("wx"), Some(&vec![(0, 6)]));
    }

    #[test]
    fn search_status_text_reports_query_count_and_shortcuts() {
        let text = search_status_text("  wx ", 1);
        assert!(text.contains("wx"));
        assert!(text.contains("匹配 1 项"));
        assert!(text.contains("Enter"));
        assert!(text.contains("Esc"));
    }
}
