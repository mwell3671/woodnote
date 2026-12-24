use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::catalog::{default_auto_folder, Catalog};
use crate::folders::{F_INBOX, F_INSTALLED_ONLY, F_PENDING, F_SYSTEM};
use crate::model::{AppItem, ItemKind};

/// Normalize a Windows path for identity comparisons only (never for launching).
pub fn normalize_path(input: &str) -> String {
    let mut s = input.trim().trim_matches('"').trim().to_string();
    if s.contains('%') {
        s = crate::scan::registry::expand_env(&s);
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }
    s = s.replace('/', "\\");
    while s.contains("\\\\") && !s.starts_with(r"\\") {
        s = s.replace("\\\\", "\\");
    }
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s.to_lowercase()
}

pub fn normalize_name(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Very lossy name key for matching "AMD Privacy View" with the executable stem "AMDPrivacyView".
pub fn compact_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub fn exe_id(exe: &str, args: &str) -> String {
    format!("exe:{}|{}", normalize_path(exe), args.trim())
}

pub fn aumid_id(aumid: &str) -> String {
    format!("aumid:{}", aumid.trim().to_lowercase())
}

pub fn steam_id(appid: &str) -> String {
    format!("steam:{}", appid.trim())
}

pub fn arp_id(key: &str) -> String {
    format!("arp:{}", key.trim().to_lowercase())
}

pub fn steam_appid_from_item(item: &AppItem) -> Option<String> {
    let a = item.args.to_ascii_lowercase();
    if let Some(pos) = a.find("-applaunch") {
        let rest = &item.args[pos + "-applaunch".len()..];
        if let Some(tok) = rest.split_whitespace().next() {
            if tok.chars().all(|c| c.is_ascii_digit()) && !tok.is_empty() {
                return Some(tok.to_string());
            }
        }
    }
    let t = item.target.to_ascii_lowercase();
    for prefix in ["steam://rungameid/", "steam:"] {
        if let Some(rest) = t.strip_prefix(prefix) {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                return Some(digits);
            }
        }
    }
    None
}

/// A record read from the Uninstall registry keys.
#[derive(Clone, Debug, Default)]
pub struct RegistryRecord {
    pub key: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub install_location: String,
    pub display_icon: String,
    pub system_component: bool,
}

impl RegistryRecord {
    pub fn icon_exe(&self) -> Option<String> {
        let raw = self.display_icon.trim();
        if raw.is_empty() {
            return None;
        }
        let mut s = raw.trim_matches('"').to_string();
        if let Some(pos) = s.to_ascii_lowercase().find(".exe") {
            s.truncate(pos + 4);
        } else if let Some(pos) = s.find(',') {
            s.truncate(pos);
        }
        s = s.trim().trim_matches('"').to_string();
        if s.to_ascii_lowercase().ends_with(".exe") {
            Some(s)
        } else {
            None
        }
    }

    pub fn install_dir(&self) -> Option<String> {
        let loc = self.install_location.trim().trim_matches('"');
        if !loc.is_empty() {
            return Some(loc.to_string());
        }
        if let Some(icon) = self.icon_exe() {
            let p = std::path::Path::new(&icon);
            if let Some(parent) = p.parent() {
                let s = parent.to_string_lossy().to_string();
                if !s.is_empty() && s.len() > 3 {
                    return Some(s);
                }
            }
        }
        None
    }
}

fn match_key(item: &AppItem) -> Option<String> {
    match item.kind {
        ItemKind::StoreApp => Some(format!("aumid:{}", item.target.trim().to_lowercase())),
        ItemKind::Steam => steam_appid_from_item(item).map(|id| format!("steam:{id}")),
        ItemKind::Other => None,
        _ => Some(format!(
            "{}|{}",
            normalize_path(&item.target),
            item.args.trim()
        )),
    }
}

fn path_related(a: &str, b: &str) -> bool {
    let (a, b) = (normalize_path(a), normalize_path(b));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    let is_child = |dir: &str, path: &str| {
        path.len() > dir.len()
            && path.starts_with(dir)
            && (dir.ends_with('\\') || path.as_bytes().get(dir.len()) == Some(&b'\\'))
    };
    is_child(&a, &b) || is_child(&b, &a)
}

#[derive(Debug, Default)]
pub struct ScanReport {
    pub added: usize,
    pub updated: usize,
    pub matched_pinned: usize,
    pub arp_only: usize,
    pub skipped_duplicate: usize,
    pub auto_classified: usize,
}

/// True when a launch target still looks usable. Used only to decide whether a pinned
/// row that was carried over from the old snapshot should be rebound to a live executable.
fn target_looks_valid(item: &AppItem) -> bool {
    match item.kind {
        ItemKind::Exe | ItemKind::Shortcut | ItemKind::Script => {
            let t = crate::scan::registry::expand_env(item.target.trim().trim_matches('"'));
            !t.is_empty() && std::path::Path::new(&t).exists()
        }
        ItemKind::StoreApp => item.target.contains('!'),
        ItemKind::Steam => steam_appid_from_item(item).is_some(),
        ItemKind::Other => true,
    }
}

fn rebind_pinned(old: &mut AppItem, live: &AppItem) {
    let base = |p: &str| {
        std::path::Path::new(p.trim_matches('"'))
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let same_exe_name = old.kind == ItemKind::Exe
        && live.kind == ItemKind::Exe
        && base(&old.target) == base(&live.target);
    let old_args = old.args.clone();
    old.kind = live.kind;
    old.target = live.target.clone();
    old.args = if same_exe_name && !old_args.trim().is_empty() {
        old_args
    } else {
        live.args.clone()
    };
    if old.version.is_empty() {
        old.version = live.version.clone();
    }
    if old.publisher.is_empty() {
        old.publisher = live.publisher.clone();
    }
}

/// Base product name for alias matching: drops a trailing four-digit year ("Word 2024" -> "word").
fn name_base_key(name: &str) -> String {
    let c = compact_name(name);
    if c.len() > 4
        && c.as_bytes()[c.len() - 4..]
            .iter()
            .all(|b| b.is_ascii_digit())
    {
        c[..c.len() - 4].to_string()
    } else {
        c
    }
}

/// Only rebind a stale year-suffixed pinned row when the executable identity is unambiguous.
/// We deliberately restrict this to the Microsoft Office family, where display names drop the
/// year between versions but the executable stem (WINWORD.EXE, EXCEL.EXE, …) stays stable.
fn alias_rebind_is_safe(pinned: &AppItem, live: &AppItem) -> bool {
    if pinned.kind != ItemKind::Exe || live.kind != ItemKind::Exe {
        return false;
    }
    if !target_looks_valid(live) {
        return false;
    }
    let base = name_base_key(&live.name);
    if !matches!(
        base.as_str(),
        "word" | "excel" | "powerpoint" | "access" | "outlook" | "onenote"
    ) {
        return false;
    }
    let old_exe = Path::new(&normalize_path(&pinned.target))
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase());
    let new_exe = Path::new(&normalize_path(&live.target))
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase());
    old_exe.is_some() && old_exe == new_exe
}

/// A registry display name such as "RoxyBrowser 3.7.0" is the same product as "Roxy Browser".
fn record_name_is_version_of(record_name: &str, existing_name: &str) -> bool {
    let r = compact_name(record_name);
    let e = compact_name(existing_name);
    if e.chars().count() < 2 {
        return false;
    }
    if r == e {
        return true;
    }
    r.starts_with(&e) && r[e.len()..].chars().all(|c| c.is_ascii_digit())
}

/// Merge freshly scanned launchable items and registry records into the ledger.
pub fn merge_scan(
    catalog: &mut Catalog,
    live: Vec<AppItem>,
    records: Vec<RegistryRecord>,
) -> ScanReport {
    merge_scan_with_completeness(catalog, live, records, true)
}

/// `prune_missing` must be false when any source failed/timed out: a partial scan must never
/// hide every auto item that came from the missing source.
pub fn merge_scan_with_completeness(
    catalog: &mut Catalog,
    live: Vec<AppItem>,
    records: Vec<RegistryRecord>,
    prune_missing: bool,
) -> ScanReport {
    merge_scan_with_classifier(catalog, live, records, prune_missing, |_| None)
}

/// Merge a scan while letting the caller propose a category for newly discovered
/// launchable rows. Existing rows always keep their current category.
pub fn merge_scan_with_classifier<F>(
    catalog: &mut Catalog,
    mut live: Vec<AppItem>,
    records: Vec<RegistryRecord>,
    prune_missing: bool,
    classify: F,
) -> ScanReport
where
    F: Fn(&AppItem) -> Option<&'static str>,
{
    let mut report = ScanReport::default();

    // Deduplicate within the live batch by id, preferring an item that carries a friendly source.
    let mut by_id: HashMap<String, AppItem> = HashMap::new();
    for mut item in live.drain(..) {
        if item.id.is_empty() {
            item.id = match item.kind {
                ItemKind::StoreApp => aumid_id(&item.target),
                ItemKind::Steam => steam_appid_from_item(&item)
                    .map(|x| steam_id(&x))
                    .unwrap_or_else(|| format!("steam:{}", item.target)),
                _ => exe_id(&item.target, &item.args),
            };
        }
        if let Some(old) = by_id.get(&item.id) {
            // Prefer the shorter/cleaner display name from the common Start Menu when duplicates exist.
            if item.name.len() < old.name.len() {
                if let Some(slot) = by_id.get_mut(&item.id) {
                    slot.name = item.name.clone();
                }
            }
            report.skipped_duplicate += 1;
            continue;
        }
        by_id.insert(item.id.clone(), item);
    }
    let mut live: Vec<AppItem> = by_id.into_values().collect();

    // Index pinned rows for matching.
    let mut pinned_by_key: HashMap<String, usize> = HashMap::new();
    let mut pinned_names: HashMap<String, Vec<usize>> = HashMap::new();
    let mut pinned_base: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, it) in catalog.items.iter().enumerate() {
        if !it.pinned {
            continue;
        }
        if let Some(k) = match_key(it) {
            pinned_by_key.insert(k, idx);
        }
        pinned_names
            .entry(normalize_name(&it.name))
            .or_default()
            .push(idx);
        pinned_base
            .entry(name_base_key(&it.name))
            .or_default()
            .push(idx);
    }

    // Pair registry records with live launchables first, by path evidence, then unique exact name.
    let mut record_matched = vec![false; records.len()];
    for (ri, rec) in records.iter().enumerate() {
        // Steam registers one Uninstall entry per installed app named "Steam App <id>". Game
        // names in the registry may be localized or use full-width punctuation, so match by id.
        let leaf = rec
            .key
            .rsplit('\\')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(appid) = leaf
            .strip_prefix("steam app ")
            .filter(|x| x.chars().all(|c| c.is_ascii_digit()))
        {
            if let Some(li) = live.iter().position(|i| {
                i.kind == ItemKind::Steam && steam_appid_from_item(i).as_deref() == Some(appid)
            }) {
                record_matched[ri] = true;
                if live[li].version.is_empty() {
                    live[li].version = rec.version.clone();
                }
                if live[li].publisher.is_empty() {
                    live[li].publisher = rec.publisher.clone();
                }
                continue;
            }
            if let Some(idx) = catalog.items.iter().position(|i| {
                i.kind == ItemKind::Steam && steam_appid_from_item(i).as_deref() == Some(appid)
            }) {
                record_matched[ri] = true;
                if catalog.items[idx].version.is_empty() {
                    catalog.items[idx].version = rec.version.clone();
                }
                if catalog.items[idx].publisher.is_empty() {
                    catalog.items[idx].publisher = rec.publisher.clone();
                }
                report.matched_pinned += 1;
                continue;
            }
        }
        let mut matched_idx: Option<usize> = None;
        for (li, item) in live.iter().enumerate() {
            let target = item.target.as_str();
            let mut path_hit = false;
            if let Some(loc) = rec.install_dir() {
                if path_related(&loc, target) {
                    path_hit = true;
                }
                if let Ok(canon) = std::fs::canonicalize(&loc) {
                    let c = canon.to_string_lossy();
                    if path_related(&c, target) {
                        path_hit = true;
                    }
                }
            }
            if let Some(icon) = rec.icon_exe() {
                if normalize_path(&icon) == normalize_path(target) {
                    path_hit = true;
                }
            }
            if path_hit {
                matched_idx = Some(li);
                break;
            }
        }
        if matched_idx.is_none() {
            let n = normalize_name(&rec.name);
            let candidates: Vec<usize> = live
                .iter()
                .enumerate()
                .filter(|(_, i)| normalize_name(&i.name) == n)
                .map(|(i, _)| i)
                .collect();
            if candidates.len() == 1 {
                matched_idx = candidates.first().copied();
            }
        }
        if let Some(li) = matched_idx {
            record_matched[ri] = true;
            let item = &mut live[li];
            if item.version.is_empty() {
                item.version = rec.version.clone();
            }
            if item.publisher.is_empty() {
                item.publisher = rec.publisher.clone();
            }
        }
    }

    // Enrich with a pinned row's version/publisher when matched by target/name, and skip live duplicates of pinned rows.
    let mut keep_ids: HashSet<String> = HashSet::new();
    let mut pinned_enrich: Vec<(usize, String, String)> = Vec::new();
    for mut item in live {
        if let Some(k) = match_key(&item) {
            if let Some(&idx) = pinned_by_key.get(&k) {
                report.matched_pinned += 1;
                if !target_looks_valid(&catalog.items[idx]) && target_looks_valid(&item) {
                    rebind_pinned(&mut catalog.items[idx], &item);
                }
                if catalog.items[idx].version.is_empty() && !item.version.is_empty() {
                    pinned_enrich.push((idx, item.version.clone(), item.publisher.clone()));
                }
                continue;
            }
        }
        // The imported quick-reference table is a curated snapshot of this machine. Its names are
        // deliberately human-friendly (sometimes translated, renamed or suffixed with a year), so
        // match an exact normalized name first, then a year-less product base, but only when unique.
        let exact = pinned_names.get(&normalize_name(&item.name)).and_then(|v| {
            if v.len() == 1 {
                v.first().copied()
            } else {
                None
            }
        });
        let alias = if exact.is_none() {
            pinned_base.get(&name_base_key(&item.name)).and_then(|v| {
                if v.len() == 1 {
                    let idx = *v.first()?;
                    (idx < catalog.items.len() && alias_rebind_is_safe(&catalog.items[idx], &item))
                        .then_some(idx)
                } else {
                    None
                }
            })
        } else {
            None
        };
        if let Some(idx) = exact.or(alias) {
            if idx < catalog.items.len() {
                // A pinned path that no longer exists is stale. Heal it from the verified live target
                // while keeping its curated name, folder, notes and stable ID.
                if !target_looks_valid(&catalog.items[idx]) && target_looks_valid(&item) {
                    rebind_pinned(&mut catalog.items[idx], &item);
                }
                report.matched_pinned += 1;
                continue;
            }
        }
        let existed = catalog
            .get(&item.id)
            .map(|x| !x.pinned && x.status != "dormant")
            .unwrap_or(false);
        if !existed {
            let had_dormant_row = catalog.get(&item.id).is_some();
            if !had_dormant_row {
                match classify(&item) {
                    Some(folder) => {
                        item.folder_id = folder.to_string();
                        report.auto_classified += 1;
                    }
                    None => item.folder_id = default_auto_folder(item.kind).to_string(),
                }
            }
            item.pinned = false;
            item.status = "normal".into();
            report.added += 1;
        } else {
            item.folder_id = catalog.get(&item.id).unwrap().folder_id.clone();
            item.pinned = false;
            item.status = "normal".into();
            report.updated += 1;
        }
        keep_ids.insert(item.id.clone());
        catalog.upsert_auto(item);
    }
    for (idx, version, publisher) in pinned_enrich {
        if let Some(it) = catalog.items.get_mut(idx) {
            if it.version.is_empty() {
                it.version = version;
            }
            if it.publisher.is_empty() {
                it.publisher = publisher;
            }
        }
    }

    // Registry-only rows for records not paired with any live app.
    for (ri, rec) in records.iter().enumerate() {
        if record_matched[ri] {
            continue;
        }
        // A registry record may describe an already-present app (pinned, curated live row, or a
        // localized/version-suffixed spelling). Enrich it instead of adding an "installed only" twin.
        let target = rec.install_dir().unwrap_or_default();
        let mut matched_existing_idx = None;
        let mut best_len = 0usize;
        for (idx, it) in catalog.items.iter().enumerate() {
            if it.is_deep_unclaimed() || it.kind == ItemKind::Other {
                continue;
            }
            let path_hit = !target.is_empty() && path_related(&target, &it.target);
            let name_hit = record_name_is_version_of(&rec.name, &it.name);
            if path_hit {
                matched_existing_idx = Some(idx);
                break;
            }
            if name_hit {
                let len = compact_name(&it.name).len();
                if len > best_len {
                    best_len = len;
                    matched_existing_idx = Some(idx);
                }
            }
        }
        if let Some(idx) = matched_existing_idx {
            let it = &mut catalog.items[idx];
            if it.version.is_empty() {
                it.version = rec.version.clone();
            }
            if it.publisher.is_empty() {
                it.publisher = rec.publisher.clone();
            }
            report.matched_pinned += 1;
            continue;
        }
        let id = arp_id(&rec.key);
        if catalog.get(&id).map(|x| x.pinned).unwrap_or(false) {
            continue;
        }
        let folder = if rec.system_component {
            F_SYSTEM
        } else {
            F_INSTALLED_ONLY
        };
        let existed = catalog.get(&id).is_some();
        let item = AppItem {
            id: id.clone(),
            kind: ItemKind::Other,
            name: rec.name.clone(),
            folder_id: folder.into(),
            target,
            args: String::new(),
            notes: String::new(),
            hidden: false,
            pinned: false,
            folder_locked: false,
            status: "normal".into(),
            version: rec.version.clone(),
            publisher: rec.publisher.clone(),
            source: if rec.system_component {
                "注册表 / 系统组件".into()
            } else {
                "注册表 / 安装记录".into()
            },
        };
        catalog.upsert_auto(item);
        keep_ids.insert(id);
        report.arp_only += 1;
        if !existed {
            report.added += 1;
        } else {
            report.updated += 1;
        }
    }

    // Deep-scan candidates are handled separately by their own scan.
    if prune_missing {
        catalog.prune_auto(&keep_ids);
    }
    report
}

/// After a manual deep scan, replace previous unclaimed candidates with the new set and append new ones.
pub fn merge_deep_scan(catalog: &mut Catalog, mut found: Vec<AppItem>) -> ScanReport {
    let mut report = ScanReport::default();
    // Replace only ordinary unclaimed candidates from the previous deep pass. A dormant
    // historical row that deep scan merely re-awakened keeps its status and notes.
    catalog
        .items
        .retain(|i| !(i.is_deep_unclaimed() && i.source == "全盘深挖候选"));
    let active_targets: HashSet<String> = catalog
        .items
        .iter()
        .filter(|i| i.status != "dormant")
        .filter(|i| i.kind != ItemKind::Other)
        .map(|i| normalize_path(&i.target))
        .collect();
    let mut seen: HashSet<String> = HashSet::new();
    for mut item in found.drain(..) {
        if !seen.insert(item.id.clone()) {
            continue;
        }
        let norm = normalize_path(&item.target);
        if active_targets.contains(&norm) {
            continue;
        }
        if let Some(existing) = catalog.get_mut(&item.id) {
            if existing.pinned {
                continue;
            }
            if existing.status == "dormant" {
                // Deep discovery can wake an item that a previous opened-source scan lost.
                existing.name = item.name;
                existing.target = item.target;
                existing.args = item.args;
                existing.kind = item.kind;
                existing.folder_id = F_PENDING.into();
                existing.status = "deep_unclaimed".into();
                existing.source = "全盘深挖候选（唤醒）".into();
                report.added += 1;
            }
            continue;
        }
        item.folder_id = F_PENDING.into();
        item.pinned = false;
        item.status = "deep_unclaimed".into();
        item.source = "全盘深挖候选".into();
        catalog.items.push(item);
        report.added += 1;
    }
    report
}

/// When a deep candidate is dragged out of `待确认`, it becomes claimed & pinned.
pub fn claim_if_needed(catalog: &mut Catalog, id: &str, new_folder: &str) -> bool {
    let Some(it) = catalog.get_mut(id) else {
        return false;
    };
    if it.is_deep_unclaimed() {
        if new_folder == F_PENDING || new_folder == F_INBOX {
            // moving to 待分类 counts as a user claim too
        }
        it.status = "normal".into();
        it.pinned = true;
    }
    it.folder_id = new_folder.to_string();
    it.folder_locked = true;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, kind: ItemKind, name: &str, target: &str, args: &str) -> AppItem {
        AppItem {
            id: id.into(),
            kind,
            name: name.into(),
            folder_id: F_INBOX.into(),
            target: target.into(),
            args: args.into(),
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
    fn normalize_paths() {
        assert_eq!(
            normalize_path(r#""C:\Program Files\Demo\DEMO.EXE""#),
            r"c:\program files\demo\demo.exe"
        );
        assert_eq!(
            normalize_path("C:/Program Files//Demo/"),
            r"c:\program files\demo"
        );
        assert_eq!(normalize_path(r"\\?\C:\x\y.exe"), r"c:\x\y.exe");
    }

    #[test]
    fn new_live_items_added_and_duplicates_collapsed() {
        let mut c = Catalog::new();
        let a = item("", ItemKind::Exe, "Demo", r"C:\Demo\demo.exe", "");
        let mut b = a.clone();
        b.name = "Demo App".into();
        let report = merge_scan(&mut c, vec![a, b], vec![]);
        assert_eq!(c.items.len(), 1);
        assert_eq!(c.items[0].id, r"exe:c:\demo\demo.exe|");
        assert_eq!(report.skipped_duplicate, 1);
        assert_eq!(c.items[0].folder_id, F_INBOX);
    }

    #[test]
    fn new_live_items_are_classified_but_unknowns_and_registry_only_are_not() {
        let mut c = Catalog::new();
        let mut photo = item(
            "",
            ItemKind::Exe,
            "Adobe Photoshop 2026",
            r"C:\Program Files\Adobe\Adobe Photoshop 2026\Photoshop.exe",
            "",
        );
        photo.source = "开始菜单".into();
        let unknown = item(
            "",
            ItemKind::Exe,
            "MysteryWidget",
            r"C:\Green\MysteryWidget.exe",
            "",
        );
        let mut rec = RegistryRecord {
            key: r"HKLM\Vendor\Leftover".into(),
            name: "Leftover Runtime".into(),
            ..RegistryRecord::default()
        };
        rec.system_component = false;
        let report = merge_scan_with_classifier(
            &mut c,
            vec![photo, unknown],
            vec![rec],
            true,
            crate::classify::classify,
        );
        let photo = c
            .items
            .iter()
            .find(|i| i.name == "Adobe Photoshop 2026")
            .unwrap();
        let unknown = c.items.iter().find(|i| i.name == "MysteryWidget").unwrap();
        let leftover = c
            .items
            .iter()
            .find(|i| i.name == "Leftover Runtime")
            .unwrap();
        assert_eq!(photo.folder_id, "cat03");
        assert_eq!(unknown.folder_id, F_INBOX);
        assert_eq!(leftover.folder_id, F_INSTALLED_ONLY);
        assert_eq!(report.auto_classified, 1);
    }

    #[test]
    fn classifier_never_overwrites_existing_or_dormant_folders() {
        let mut c = Catalog::new();
        let mut photo = item(
            "exe:c:\\photoshop.exe|",
            ItemKind::Exe,
            "Photoshop",
            r"C:\photoshop.exe",
            "",
        );
        photo.folder_id = "cat01".into();
        photo.notes = "我就要放办公".into();
        c.insert_or_replace(photo);
        let mut sleepy = item(
            "exe:c:\\old-music.exe|",
            ItemKind::Exe,
            "PotPlayer",
            r"C:\old-music.exe",
            "",
        );
        sleepy.folder_id = "cat01".into();
        sleepy.status = "dormant".into();
        sleepy.notes = "旧备注".into();
        c.insert_or_replace(sleepy);
        let live = vec![
            item("", ItemKind::Exe, "Photoshop 2026", r"C:\photoshop.exe", ""),
            item("", ItemKind::Exe, "PotPlayer", r"C:\old-music.exe", ""),
        ];
        let report =
            merge_scan_with_classifier(&mut c, live, vec![], true, crate::classify::classify);
        let photo = c.get("exe:c:\\photoshop.exe|").unwrap();
        let revived = c.get("exe:c:\\old-music.exe|").unwrap();
        assert_eq!(photo.folder_id, "cat01");
        assert_eq!(photo.notes, "我就要放办公");
        assert_eq!(revived.folder_id, "cat01");
        assert_eq!(revived.notes, "旧备注");
        assert_eq!(revived.status, "normal");
        assert_eq!(report.auto_classified, 0);
    }

    #[test]
    fn existing_unclassified_items_are_not_reclassified_on_later_scans() {
        let mut c = Catalog::new();
        let mut old = item(
            "exe:c:\\later.exe|",
            ItemKind::Exe,
            "OldName",
            r"C:\later.exe",
            "",
        );
        old.folder_id = F_INBOX.into();
        c.insert_or_replace(old);
        let scanned = item("", ItemKind::Exe, "Photoshop", r"C:\later.exe", "");
        let report = merge_scan_with_classifier(
            &mut c,
            vec![scanned],
            vec![],
            true,
            crate::classify::classify,
        );
        assert_eq!(c.get("exe:c:\\later.exe|").unwrap().folder_id, F_INBOX);
        assert_eq!(report.auto_classified, 0);
    }

    #[test]
    fn pinned_rows_survive_and_receive_enrichment() {
        let mut c = Catalog::new();
        let mut p = item(
            "legacy:0001",
            ItemKind::Exe,
            "Word",
            r"C:\Office\WINWORD.EXE",
            "/q",
        );
        p.pinned = true;
        p.folder_id = "cat01".into();
        c.insert_or_replace(p);
        let scanned = item("", ItemKind::Exe, "Word", r"C:\Office\WINWORD.EXE", "/q");
        let rec = RegistryRecord {
            key: r"HKLM\Office".into(),
            name: "Office".into(),
            version: "2024".into(),
            publisher: "Microsoft".into(),
            install_location: r"C:\Office".into(),
            display_icon: String::new(),
            system_component: false,
        };
        let report = merge_scan(&mut c, vec![scanned], vec![rec]);
        assert_eq!(report.matched_pinned, 1);
        assert_eq!(c.items.len(), 1);
        assert_eq!(c.items[0].notes, "");
        assert_eq!(c.items[0].version, "2024");
        assert_eq!(c.items[0].publisher, "Microsoft");
        assert_eq!(c.items[0].folder_id, "cat01");
    }

    #[test]
    fn registry_only_rows_go_to_installed_or_system_buckets() {
        let mut c = Catalog::new();
        let recs = vec![
            RegistryRecord {
                key: "HKLM\\A".into(),
                name: "OBS Studio".into(),
                version: "30".into(),
                publisher: "OBS".into(),
                install_location: r"C:\Program Files\obs-studio".into(),
                display_icon: String::new(),
                system_component: false,
            },
            RegistryRecord {
                key: "HKLM\\B".into(),
                name: "Some Runtime".into(),
                version: "1".into(),
                publisher: "X".into(),
                install_location: String::new(),
                display_icon: String::new(),
                system_component: true,
            },
        ];
        let report = merge_scan(&mut c, vec![], recs);
        assert_eq!(report.arp_only, 2);
        let obs = c.items.iter().find(|x| x.name == "OBS Studio").unwrap();
        assert_eq!(obs.folder_id, F_INSTALLED_ONLY);
        assert!(!obs.launchable());
        assert_eq!(obs.target, r"C:\Program Files\obs-studio");
        let sys = c.items.iter().find(|x| x.name == "Some Runtime").unwrap();
        assert_eq!(sys.folder_id, F_SYSTEM);
    }

    #[test]
    fn registry_record_enriches_matching_live_app_and_does_not_duplicate() {
        let mut c = Catalog::new();
        let mut live = item(
            "",
            ItemKind::Exe,
            "OBS Studio",
            r"C:\Program Files\obs-studio\bin\64bit\obs64.exe",
            "",
        );
        live.source = "开始菜单".into();
        let rec = RegistryRecord {
            key: "HKLM\\OBS".into(),
            name: "OBS Studio".into(),
            version: "30.1".into(),
            publisher: "OBS Project".into(),
            install_location: r"C:\Program Files\obs-studio".into(),
            display_icon: r"C:\Program Files\obs-studio\bin\64bit\obs64.exe".into(),
            system_component: false,
        };
        merge_scan(&mut c, vec![live], vec![rec]);
        assert_eq!(c.items.len(), 1);
        assert_eq!(c.items[0].version, "30.1");
        assert_eq!(c.items[0].publisher, "OBS Project");
    }

    #[test]
    fn stale_auto_rows_go_dormant_and_keep_manual_metadata() {
        let mut c = Catalog::new();
        let mut a = item("exe:c:\\a.exe|", ItemKind::Exe, "A", r"C:\a.exe", "");
        a.folder_id = "cat02".into();
        a.notes = "我的备注".into();
        c.insert_or_replace(a);
        merge_scan(&mut c, vec![], vec![]);
        let dormant = c
            .get("exe:c:\\a.exe|")
            .expect("dormant row must be retained");
        assert_eq!(dormant.status, "dormant");
        assert_eq!(dormant.folder_id, "cat02");
        assert_eq!(dormant.notes, "我的备注");
        // Reappearing row revives with its old folder and notes.
        merge_scan(
            &mut c,
            vec![item("", ItemKind::Exe, "A", r"C:\A.exe", "")],
            vec![],
        );
        let back = c.get("exe:c:\\a.exe|").unwrap();
        assert_eq!(back.status, "normal");
        assert_eq!(back.folder_id, "cat02");
        assert_eq!(back.notes, "我的备注");
    }

    #[test]
    fn upsert_preserves_manual_folder_and_notes_for_returning_auto_item() {
        let mut c = Catalog::new();
        let mut a = item("exe:c:\\a.exe|", ItemKind::Exe, "A", r"C:\A.exe", "");
        a.folder_id = "cat02".into();
        a.notes = "我的备注".into();
        c.insert_or_replace(a);
        merge_scan(
            &mut c,
            vec![item("", ItemKind::Exe, "A", r"C:\A.exe", "")],
            vec![],
        );
        let got = c.get("exe:c:\\a.exe|").unwrap();
        assert_eq!(got.folder_id, "cat02");
        assert_eq!(got.notes, "我的备注");
    }

    #[test]
    fn deep_scan_candidates_pending_claim_pins() {
        let mut c = Catalog::new();
        let a = item(
            "exe:c:\\green\\tool.exe|",
            ItemKind::Exe,
            "GreenTool",
            r"C:\green\tool.exe",
            "",
        );
        let b = item(
            "exe:c:\\green\\tool.exe|",
            ItemKind::Exe,
            "Dup",
            r"C:\Green\Tool.exe",
            "",
        );
        let rep = merge_deep_scan(&mut c, vec![a, b]);
        assert_eq!(rep.added, 1);
        let id = "exe:c:\\green\\tool.exe|";
        assert_eq!(c.get(id).unwrap().folder_id, F_PENDING);
        assert!(c.get(id).unwrap().is_deep_unclaimed());
        assert!(c.move_item(id, "cat02")); // plain move in catalog
        assert!(c.claim_deep(id, "cat02"));
        assert!(c.get(id).unwrap().pinned);
        assert!(!c.get(id).unwrap().is_deep_unclaimed());
        // second deep scan without it keeps claimed pinned item
        merge_deep_scan(&mut c, vec![]);
        assert!(c.get(id).is_some());
    }

    #[test]
    fn steam_legacy_pinned_matches_manifest_scan() {
        let mut c = Catalog::new();
        let mut p = item(
            "legacy:0001",
            ItemKind::Steam,
            "Counter-Strike 2",
            r"D:\steam\steam.exe",
            "-applaunch 730",
        );
        p.pinned = true;
        c.insert_or_replace(p);
        let s = item(
            "steam:730",
            ItemKind::Steam,
            "Counter-Strike 2",
            "steam://rungameid/730",
            "",
        );
        let r = merge_scan(&mut c, vec![s], vec![]);
        assert_eq!(r.matched_pinned, 1);
        assert_eq!(c.items.len(), 1);
    }

    #[test]
    fn partial_scan_does_not_put_auto_rows_to_sleep() {
        let mut c = Catalog::new();
        c.insert_or_replace(item("exe:c:\\a.exe|", ItemKind::Exe, "A", r"C:\a.exe", ""));
        let r = merge_scan_with_completeness(&mut c, vec![], vec![], false);
        assert_eq!(r.updated, 0);
        assert_eq!(c.get("exe:c:\\a.exe|").unwrap().status, "normal");
        merge_scan(&mut c, vec![], vec![]);
        assert_eq!(c.get("exe:c:\\a.exe|").unwrap().status, "dormant");
    }

    #[test]
    fn stale_pinned_year_alias_is_rebound_and_args_survive() {
        let dir = std::env::temp_dir().join(format!("woodnote_rebind_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let exe = dir.join("WINWORD.EXE");
        std::fs::write(&exe, b"stub").unwrap();
        let mut c = Catalog::new();
        let mut p = item(
            "legacy:0002",
            ItemKind::Exe,
            "Word 2024",
            r"E:\Missing\WINWORD.EXE",
            "/q",
        );
        p.pinned = true;
        p.folder_id = "cat01".into();
        p.notes = "keep me".into();
        c.insert_or_replace(p);
        let live = item("", ItemKind::Exe, "Word", &exe.to_string_lossy(), "");
        let r = merge_scan(&mut c, vec![live], vec![]);
        assert_eq!(r.matched_pinned, 1);
        assert_eq!(c.items.len(), 1, "no duplicate inbox copy");
        let healed = c.get("legacy:0002").unwrap();
        assert_eq!(healed.target, exe.to_string_lossy());
        assert_eq!(healed.args, "/q");
        assert_eq!(healed.folder_id, "cat01");
        assert_eq!(healed.notes, "keep me");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn risky_non_office_year_alias_is_not_silently_rebound() {
        let dir = std::env::temp_dir().join(format!("woodnote_alias_safe_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let exe = dir.join("WidgetNext.exe");
        std::fs::write(&exe, b"stub").unwrap();
        let mut c = Catalog::new();
        let mut p = item(
            "legacy:777",
            ItemKind::Exe,
            "Widget 2024",
            r"E:\Gone\WidgetOld.exe",
            "",
        );
        p.pinned = true;
        p.folder_id = "cat02".into();
        p.notes = "old generation, keep pinned".into();
        c.insert_or_replace(p);
        let live = item("", ItemKind::Exe, "Widget", &exe.to_string_lossy(), "");
        let r = merge_scan(&mut c, vec![live], vec![]);
        assert_eq!(r.matched_pinned, 0);
        let old = c.get("legacy:777").unwrap();
        assert!(
            old.target.ends_with("WidgetOld.exe"),
            "wrong-generation binary must not be silently adopted"
        );
        assert_eq!(old.name, "Widget 2024");
        assert_eq!(old.notes, "old generation, keep pinned");
        assert!(
            c.items.iter().any(|i| !i.pinned && i.name == "Widget"),
            "live candidate remains visible for user confirmation"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn registry_steam_entries_pair_by_appid_not_localized_name() {
        let mut c = Catalog::new();
        let mut p = item(
            "legacy:0106",
            ItemKind::Steam,
            "Cyberpunk 2077",
            r"D:\steam\steam.exe",
            "-applaunch 1091500",
        );
        p.pinned = true;
        c.insert_or_replace(p);
        let live = item(
            "steam:1091500",
            ItemKind::Steam,
            "Cyberpunk 2077",
            "steam://rungameid/1091500",
            "",
        );
        let rec = RegistryRecord {
            key: r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App 1091500"
                .into(),
            name: "赛博朋克 2077".into(),
            version: "2.3".into(),
            publisher: "CD PROJEKT RED".into(),
            install_location: r"D:\steam\steamapps\common\Cyberpunk 2077".into(),
            display_icon: String::new(),
            system_component: false,
        };
        let r = merge_scan(&mut c, vec![live], vec![rec]);
        assert_eq!(r.matched_pinned, 1);
        assert_eq!(r.arp_only, 0);
        assert_eq!(c.items.len(), 1);
        assert_eq!(c.items[0].version, "2.3");
    }

    #[test]
    fn deep_scan_can_revive_a_dormant_auto_row_and_keeps_notes() {
        let mut c = Catalog::new();
        let mut a = item(
            "exe:c:\\green\\old.exe|",
            ItemKind::Exe,
            "OldTool",
            r"C:\green\old.exe",
            "",
        );
        a.status = "dormant".into();
        a.notes = "label".into();
        a.folder_id = "cat03".into();
        c.insert_or_replace(a);
        let found = item(
            "exe:c:\\green\\old.exe|",
            ItemKind::Exe,
            "OldTool",
            r"C:\green\old.exe",
            "",
        );
        let rep = merge_deep_scan(&mut c, vec![found]);
        assert_eq!(rep.added, 1);
        let got = c.get("exe:c:\\green\\old.exe|").unwrap();
        assert_eq!(got.status, "deep_unclaimed");
        assert_eq!(got.folder_id, F_PENDING);
        assert_eq!(got.notes, "label");
        assert!(!got.pinned);
        // A later deep pass that no longer finds it must not erase this revived historical row.
        merge_deep_scan(&mut c, vec![]);
        let still = c
            .get("exe:c:\\green\\old.exe|")
            .expect("revived history survives an empty deep pass");
        assert_eq!(still.notes, "label");
        assert_eq!(still.status, "deep_unclaimed");
    }
}
