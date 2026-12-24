use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH};

use crate::catalog::Catalog;
use crate::folders::{FolderTree, ROOT};
use crate::merge::{exe_id, normalize_path, steam_appid_from_item};
use crate::model::{AppItem, ItemKind};
use crate::scan::clean_text;
use crate::scan::registry::expand_env;
use crate::scan::steam;

pub const LOCAL_GROUPS_DIR: &str = "本地分类";
const MANIFEST_NAME: &str = ".woodnote-local-manifest.txt";
const BASELINE_NAME: &str = ".woodnote-local-groups-baseline.tsv";
const MAX_COMPONENT_UNITS: usize = 180;

pub fn local_groups_root(data_dir: &Path) -> PathBuf {
    data_dir.join(LOCAL_GROUPS_DIR)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedItem {
    pub item_id: String,
    pub name: String,
    pub reason: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFailure {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportReport {
    pub created: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub removed: usize,
    pub skipped: Vec<SkippedItem>,
    pub failures: Vec<FileFailure>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedShortcut {
    pub path: PathBuf,
    pub folder_id: String,
    pub name: String,
    pub target: String,
    pub args: String,
    pub matched_item_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveChange {
    pub item_id: String,
    pub from_folder_id: String,
    pub to_folder_id: String,
    pub shortcut_path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingAddition {
    pub id: String,
    pub folder_id: String,
    pub name: String,
    pub target: String,
    pub args: String,
    pub kind: ItemKind,
    pub shortcut_path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingShortcut {
    pub item_id: String,
    pub name: String,
    pub folder_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutConflict {
    pub item_id: Option<String>,
    pub name: String,
    pub folders: Vec<String>,
    pub paths: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidShortcut {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanIssue {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadReport {
    pub complete: bool,
    pub scanned: Vec<ScannedShortcut>,
    pub moves: Vec<MoveChange>,
    pub additions: Vec<PendingAddition>,
    pub missing: Vec<MissingShortcut>,
    pub conflicts: Vec<ShortcutConflict>,
    pub duplicates: Vec<ShortcutConflict>,
    pub invalid: Vec<InvalidShortcut>,
    pub unknown_folders: Vec<PathBuf>,
    pub issues: Vec<ScanIssue>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplySkip {
    pub id: String,
    pub reason: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApplyReport {
    pub moved: usize,
    pub added: usize,
    pub skipped: Vec<ApplySkip>,
}

struct ComGuard;

impl ComGuard {
    fn new() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Ok(Self)
        } else {
            Err(format!("无法初始化 Windows COM（0x{:08X}）", hr.0))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_wide(buffer: &[u16]) -> String {
    let len = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

fn create_link(path: &Path, target: &str, args: &str) -> Result<(), String> {
    let path_w = wide(&path.to_string_lossy());
    let target_w = wide(target);
    let args_w = wide(args);
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("无法创建 Shell Link COM 对象：{error}"))?;
        link.SetPath(PCWSTR(target_w.as_ptr()))
            .map_err(|error| format!("无法写入快捷方式目标：{error}"))?;
        link.SetArguments(PCWSTR(args_w.as_ptr()))
            .map_err(|error| format!("无法写入快捷方式参数：{error}"))?;
        let file: IPersistFile = link
            .cast()
            .map_err(|error| format!("无法取得 IPersistFile：{error}"))?;
        file.Save(PCWSTR(path_w.as_ptr()), true)
            .map_err(|error| format!("无法保存快捷方式：{error}"))
    }
}

fn resolve_link(path: &Path) -> Result<(String, String), String> {
    let path_w = wide(&path.to_string_lossy());
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("无法创建 Shell Link COM 对象：{error}"))?;
        let file: IPersistFile = link
            .cast()
            .map_err(|error| format!("无法取得 IPersistFile：{error}"))?;
        file.Load(PCWSTR(path_w.as_ptr()), STGM_READ)
            .map_err(|error| format!("无法打开快捷方式：{error}"))?;
        let mut target_buffer = vec![0u16; 32768];
        let mut args_buffer = vec![0u16; 32768];
        link.GetPath(
            &mut target_buffer,
            std::ptr::null_mut(),
            SLGP_RAWPATH.0 as u32,
        )
        .map_err(|error| format!("无法解析快捷方式目标：{error}"))?;
        link.GetArguments(&mut args_buffer)
            .map_err(|error| format!("无法解析快捷方式参数：{error}"))?;
        Ok((read_wide(&target_buffer), read_wide(&args_buffer)))
    }
}

fn truncate_units(value: &str, max_units: usize) -> String {
    let mut used = 0;
    let mut out = String::new();
    for ch in value.chars() {
        let units = ch.len_utf16();
        if used + units > max_units {
            break;
        }
        out.push(ch);
        used += units;
    }
    out
}

fn is_reserved_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit()
            && upper.as_bytes()[3] != b'0')
}

fn safe_component(raw: &str, fallback: &str, max_units: usize) -> String {
    let cleaned = clean_text(raw);
    let mut out = String::new();
    for ch in cleaned.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim_end_matches([' ', '.']);
    let mut safe = truncate_units(trimmed, max_units);
    if safe.is_empty() {
        safe = fallback.to_string();
    }
    if safe == "." || safe == ".." || is_reserved_device(&safe) {
        safe.insert(0, '_');
    }
    safe
}

fn short_hash(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    hex::encode(&digest[..8])
}

fn rel_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn sanitized_siblings<T, F, I>(items: Vec<T>, name: F, id: I) -> Vec<(T, String)>
where
    F: Fn(&T) -> String,
    I: Fn(&T) -> String,
{
    let bases: Vec<String> = items
        .iter()
        .map(|item| safe_component(&name(item), "未命名", MAX_COMPONENT_UNITS - 24))
        .collect();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for base in &bases {
        *counts.entry(base.to_lowercase()).or_insert(0) += 1;
    }
    items
        .into_iter()
        .zip(bases)
        .map(|(item, base)| {
            let collides = counts
                .get(&base.to_lowercase())
                .is_some_and(|count| *count > 1);
            if collides {
                let suffix = format!("{base}~{}", short_hash(&id(&item)));
                (item, suffix)
            } else {
                (item, base)
            }
        })
        .collect()
}

fn folder_rel_paths(folders: &FolderTree) -> BTreeMap<String, PathBuf> {
    fn walk(
        folders: &FolderTree,
        parent: &str,
        prefix: &Path,
        visited: &mut HashSet<String>,
        out: &mut BTreeMap<String, PathBuf>,
    ) {
        let children: Vec<_> = folders
            .ordered_children(parent)
            .into_iter()
            .filter(|id| {
                !FolderTree::protected(id)
                    && !visited.contains(id)
                    && folders
                        .get(id)
                        .is_some_and(|folder| !folder.name.trim().is_empty())
            })
            .collect();
        let names: HashMap<String, String> = children
            .iter()
            .map(|id| (id.clone(), folders.name_of(id).to_string()))
            .collect();
        let ordered = folders.ordered_children(parent);
        let siblings: Vec<String> = ordered
            .into_iter()
            .filter(|id| names.contains_key(id))
            .collect();
        let sanitized = sanitized_siblings(
            siblings,
            |id| names.get(id).cloned().unwrap_or_default(),
            |id| id.clone(),
        );
        for (id, segment) in sanitized {
            if !visited.insert(id.clone()) {
                continue;
            }
            let path = prefix.join(segment);
            out.insert(id.clone(), path.clone());
            walk(folders, &id, &path, visited, out);
        }
    }

    let mut out = BTreeMap::new();
    walk(folders, ROOT, Path::new(""), &mut HashSet::new(), &mut out);
    out
}

fn mirrored_folder_ids(folders: &FolderTree) -> HashSet<String> {
    folder_rel_paths(folders).into_keys().collect()
}

fn mutable_kind(kind: ItemKind) -> bool {
    matches!(kind, ItemKind::Exe | ItemKind::Shortcut | ItemKind::Steam)
}

fn expanded_target(raw: &str) -> String {
    expand_env(raw.trim().trim_matches('"')).trim().to_string()
}

fn expanded_args(raw: &str) -> String {
    expand_env(raw.trim()).trim().to_string()
}

fn local_file_target(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    if target.is_empty()
        || target.contains("://")
        || lower.starts_with("shell:")
        || lower.starts_with("::{")
        || target.contains('\0')
    {
        return false;
    }
    let path = Path::new(target);
    path.is_absolute() && path.is_file()
}

fn identity_path(raw: &str) -> String {
    let expanded = expanded_target(raw);
    if expanded.is_empty() {
        return String::new();
    }
    let path = PathBuf::from(&expanded);
    let resolved = fs::canonicalize(&path).unwrap_or(path);
    normalize_path(&resolved.to_string_lossy())
}

fn identity_args(raw: &str) -> String {
    expanded_args(raw)
}

fn steam_appid_from_client(target: &str, args: &str) -> Option<String> {
    let base = Path::new(target)
        .file_name()?
        .to_string_lossy()
        .to_ascii_lowercase();
    if base != "steam.exe" {
        return None;
    }
    let lower = args.to_ascii_lowercase();
    let pos = lower.find("-applaunch")?;
    let rest = args.get(pos + "-applaunch".len()..)?;
    let token = rest.split_whitespace().next()?;
    if !token.is_empty() && token.chars().all(|ch| ch.is_ascii_digit()) {
        Some(token.to_string())
    } else {
        None
    }
}

fn new_shortcut_kind(target: &str) -> ItemKind {
    let ext = Path::new(target)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(ext.as_str(), "exe" | "com" | "bat" | "cmd") {
        ItemKind::Exe
    } else {
        ItemKind::Shortcut
    }
}

fn catalog_item_has_export_target(item: &AppItem) -> bool {
    match item.kind {
        ItemKind::Exe | ItemKind::Shortcut => local_file_target(&expanded_target(&item.target)),
        ItemKind::Steam => steam_export_target(item).is_some(),
        _ => false,
    }
}

fn steam_export_target(item: &AppItem) -> Option<(String, String)> {
    let appid = steam_appid_from_item(item)?;
    let root = steam::find_steam_root()?;
    let launcher = root.join("steam.exe");
    if !launcher.is_file() || steam::current_install_dir(&appid).is_none() {
        return None;
    }
    Some((
        launcher.to_string_lossy().to_string(),
        format!("-applaunch {appid}"),
    ))
}

#[derive(Clone)]
struct DesiredLink {
    rel: PathBuf,
    target: String,
    args: String,
}

struct PlanItem {
    item_id: String,
    folder_id: String,
    display_name: String,
    target: String,
    args: String,
}

struct ExportPlan {
    folders: BTreeMap<String, PathBuf>,
    links: Vec<DesiredLink>,
    skipped: Vec<SkippedItem>,
}

fn build_export_plan(catalog: &Catalog, folders: &FolderTree) -> ExportPlan {
    let folder_paths = folder_rel_paths(folders);
    let mut skipped = Vec::new();
    let mut planned = Vec::new();
    for item in &catalog.items {
        let skip = |reason| SkippedItem {
            item_id: item.id.clone(),
            name: item.name.clone(),
            reason,
        };
        if item.status != "normal" {
            skipped.push(skip("状态不是普通条目"));
            continue;
        }
        if item.hidden {
            skipped.push(skip("隐藏条目"));
            continue;
        }
        if !mutable_kind(item.kind) {
            skipped.push(skip("此类型不导出为快捷方式"));
            continue;
        }
        if !item.launchable() {
            skipped.push(skip("条目不可启动"));
            continue;
        }
        let Some(folder_rel) = folder_paths.get(&item.folder_id) else {
            skipped.push(skip("不在可镜像的自定义文件夹"));
            continue;
        };
        let (target, args) = if item.kind == ItemKind::Steam {
            match steam_export_target(item) {
                Some((target, args)) => (target, args),
                None => {
                    skipped.push(skip("Steam 条目当前不可用"));
                    continue;
                }
            }
        } else {
            (expanded_target(&item.target), expanded_args(&item.args))
        };
        if !local_file_target(&target) {
            skipped.push(skip("没有真实存在的本地文件目标"));
            continue;
        }
        let mut display_name = clean_text(&item.name);
        if display_name.is_empty() {
            display_name = Path::new(&target)
                .file_stem()
                .map(|value| clean_text(&value.to_string_lossy()))
                .unwrap_or_default();
        }
        if display_name.is_empty() {
            display_name = item.id.clone();
        }
        planned.push((
            PlanItem {
                item_id: item.id.clone(),
                folder_id: item.folder_id.clone(),
                display_name,
                target,
                args,
            },
            folder_rel.clone(),
        ));
    }

    let mut by_folder: BTreeMap<String, Vec<PlanItem>> = BTreeMap::new();
    for (plan, _) in planned {
        by_folder
            .entry(plan.folder_id.clone())
            .or_default()
            .push(plan);
    }
    let mut links = Vec::new();
    for (folder_id, items) in by_folder {
        let Some(folder_rel) = folder_paths.get(&folder_id) else {
            continue;
        };
        let sanitized = sanitized_siblings(
            items,
            |item| item.display_name.clone(),
            |item| item.item_id.clone(),
        );
        for (item, file_stem) in sanitized {
            links.push(DesiredLink {
                rel: folder_rel.join(format!("{file_stem}.lnk")),
                target: item.target,
                args: item.args,
            });
        }
    }
    links.sort_by_key(|link| rel_key(&link.rel));
    ExportPlan {
        folders: folder_paths,
        links,
        skipped,
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "清单路径没有父目录".to_string())?;
    let file_name = path
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "local-manifest".to_string());
    let temp = parent.join(format!(".{file_name}.tmp-{}", std::process::id()));
    fs::write(&temp, bytes).map_err(|error| format!("写入 {} 失败：{error}", temp.display()))?;
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(format!("替换 {} 失败：{error}", path.display()));
    }
    Ok(())
}

fn safe_manifest_rel(rel: &Path) -> bool {
    if rel.is_absolute() || rel.components().count() < 2 {
        return false;
    }
    if rel
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return false;
    }
    rel.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
}

fn load_manifest(path: &Path) -> Result<BTreeSet<PathBuf>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(format!("读取 {} 失败：{error}", path.display())),
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut out = BTreeSet::new();
    for line in text.lines() {
        let rel = PathBuf::from(line.trim_end_matches('\r'));
        if safe_manifest_rel(&rel) {
            out.insert(rel);
        }
    }
    Ok(out)
}

fn manifest_bytes(paths: &BTreeSet<PathBuf>) -> Vec<u8> {
    let mut text = String::new();
    for path in paths {
        text.push_str(&path.to_string_lossy());
        text.push_str("\r\n");
    }
    text.into_bytes()
}

struct CleanupDir(PathBuf);

impl Drop for CleanupDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn unique_stage(root: &Path) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let mut nonce = 0u32;
    loop {
        let candidate = root.join(format!(
            ".woodnote-stage-{}-{nanos}-{nonce}",
            std::process::id()
        ));
        if !candidate.exists() {
            return candidate;
        }
        nonce += 1;
    }
}

pub fn export(
    data_dir: &Path,
    catalog: &Catalog,
    folders: &FolderTree,
) -> Result<ExportReport, String> {
    let root = local_groups_root(data_dir);
    fs::create_dir_all(&root)
        .map_err(|error| format!("无法创建本地分类目录 {}：{error}", root.display()))?;
    let _com = ComGuard::new()?;
    let plan = build_export_plan(catalog, folders);
    let manifest_path = root.join(MANIFEST_NAME);
    let previous = load_manifest(&manifest_path)?;
    let desired: BTreeSet<PathBuf> = plan.links.iter().map(|link| link.rel.clone()).collect();
    let mut report = ExportReport {
        skipped: plan.skipped,
        ..ExportReport::default()
    };

    let mut failed_folders = HashSet::new();
    for rel in plan.folders.values() {
        let dir = root.join(rel);
        if let Err(error) = fs::create_dir_all(&dir) {
            report.failures.push(FileFailure {
                path: dir,
                reason: format!("无法创建分类文件夹：{error}"),
            });
            failed_folders.insert(rel.clone());
        }
    }

    let stage = unique_stage(&root);
    fs::create_dir(&stage)
        .map_err(|error| format!("无法创建临时目录 {}：{error}", stage.display()))?;
    let _cleanup = CleanupDir(stage.clone());
    let mut managed = BTreeSet::new();

    for (index, link) in plan.links.iter().enumerate() {
        let destination = root.join(&link.rel);
        if link
            .rel
            .parent()
            .is_some_and(|parent| failed_folders.contains(parent))
        {
            continue;
        }
        let existed = fs::symlink_metadata(&destination).is_ok();
        let identical = existed
            && fs::symlink_metadata(&destination)
                .map(|meta| meta.file_type().is_file() && !meta.file_type().is_symlink())
                .unwrap_or(false)
            && resolve_link(&destination).is_ok_and(|(target, args)| {
                identity_path(&target) == identity_path(&link.target)
                    && identity_args(&args) == identity_args(&link.args)
            });
        if identical {
            report.unchanged += 1;
            managed.insert(link.rel.clone());
            continue;
        }
        let staged = stage.join(format!("{index:06}.lnk"));
        let result = create_link(&staged, &link.target, &link.args).and_then(|()| {
            fs::rename(&staged, &destination)
                .map_err(|error| format!("无法写入 {}：{error}", destination.display()))
        });
        match result {
            Ok(()) => {
                if existed {
                    report.updated += 1;
                } else {
                    report.created += 1;
                }
                managed.insert(link.rel.clone());
            }
            Err(reason) => {
                let _ = fs::remove_file(&staged);
                report.failures.push(FileFailure {
                    path: destination,
                    reason,
                });
                if existed {
                    managed.insert(link.rel.clone());
                }
            }
        }
    }

    for rel in previous.iter().filter(|rel| !desired.contains(*rel)) {
        let path = root.join(rel);
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                report.failures.push(FileFailure {
                    path,
                    reason: format!("无法检查旧快捷方式：{error}"),
                });
                managed.insert(rel.clone());
                continue;
            }
        };
        if !meta.file_type().is_file() || meta.file_type().is_symlink() {
            managed.insert(rel.clone());
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => report.removed += 1,
            Err(error) => {
                report.failures.push(FileFailure {
                    path,
                    reason: format!("无法移除旧快捷方式：{error}"),
                });
                managed.insert(rel.clone());
            }
        }
    }

    if let Err(reason) = atomic_write(&manifest_path, &manifest_bytes(&managed)) {
        report.failures.push(FileFailure {
            path: manifest_path,
            reason,
        });
    }
    Ok(report)
}

#[derive(Clone)]
struct ParsedPhysical {
    path: PathBuf,
    folder_id: String,
    name: String,
    target: String,
    args: String,
    matched: Vec<usize>,
    group_key: String,
}

struct CatalogIndex {
    exact: HashMap<(String, String), Vec<usize>>,
    steam: HashMap<String, Vec<usize>>,
}

impl CatalogIndex {
    fn new(catalog: &Catalog) -> Self {
        let mut exact: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut steam_map: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, item) in catalog.items.iter().enumerate() {
            if matches!(item.kind, ItemKind::StoreApp | ItemKind::Other) {
                continue;
            }
            exact
                .entry((identity_path(&item.target), identity_args(&item.args)))
                .or_default()
                .push(index);
            if item.kind == ItemKind::Steam {
                if let Some(appid) = steam_appid_from_item(item) {
                    steam_map.entry(appid).or_default().push(index);
                }
            }
        }
        Self {
            exact,
            steam: steam_map,
        }
    }
}

fn collect_lnks(
    dir: &Path,
    rel: &Path,
    known: &HashMap<String, String>,
    output: &mut Vec<(PathBuf, String)>,
    root_invalid: &mut Vec<InvalidShortcut>,
    unknown: &mut BTreeSet<PathBuf>,
    issues: &mut Vec<ScanIssue>,
    complete: &mut bool,
) {
    let read_dir = match fs::read_dir(dir) {
        Ok(value) => value,
        Err(error) => {
            *complete = false;
            issues.push(ScanIssue {
                path: dir.to_path_buf(),
                reason: format!("无法读取目录：{error}"),
            });
            return;
        }
    };
    let mut entries = Vec::new();
    for entry in read_dir {
        match entry {
            Ok(entry) => entries.push(entry.path()),
            Err(error) => {
                *complete = false;
                issues.push(ScanIssue {
                    path: dir.to_path_buf(),
                    reason: format!("无法读取目录项：{error}"),
                });
            }
        }
    }
    entries.sort_by_key(|path| rel_key(path));
    for path in entries {
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(error) => {
                *complete = false;
                issues.push(ScanIssue {
                    path,
                    reason: format!("无法检查目录项：{error}"),
                });
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        let child_rel = rel.join(name);
        if meta.is_dir() {
            let key = rel_key(&child_rel);
            if known.contains_key(&key) {
                collect_lnks(
                    &path,
                    &child_rel,
                    known,
                    output,
                    root_invalid,
                    unknown,
                    issues,
                    complete,
                );
            } else {
                unknown.insert(child_rel);
            }
            continue;
        }
        if !meta.is_file()
            || !path
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        {
            continue;
        }
        if rel.as_os_str().is_empty() {
            root_invalid.push(InvalidShortcut {
                path,
                reason: "快捷方式不在分类文件夹中".into(),
            });
        } else if let Some(folder_id) = known.get(&rel_key(rel)) {
            output.push((path, folder_id.clone()));
        }
    }
}

pub fn read(
    data_dir: &Path,
    catalog: &Catalog,
    folders: &FolderTree,
) -> Result<ReadReport, String> {
    let root = local_groups_root(data_dir);
    if !root.is_dir() {
        return Err(format!("本地分类目录不存在：{}", root.display()));
    }
    let _com = ComGuard::new()?;
    let folder_paths = folder_rel_paths(folders);
    let known: HashMap<String, String> = folder_paths
        .iter()
        .map(|(id, rel)| (rel_key(rel), id.clone()))
        .collect();
    let mut physical = Vec::new();
    let mut root_invalid = Vec::new();
    let mut unknown = BTreeSet::new();
    let mut issues = Vec::new();
    let mut complete = true;
    collect_lnks(
        &root,
        Path::new(""),
        &known,
        &mut physical,
        &mut root_invalid,
        &mut unknown,
        &mut issues,
        &mut complete,
    );

    let index = CatalogIndex::new(catalog);
    let mut parsed = Vec::new();
    let mut invalid = root_invalid;
    for (path, folder_id) in physical {
        let (raw_target, raw_args) = match resolve_link(&path) {
            Ok(value) => value,
            Err(reason) => {
                invalid.push(InvalidShortcut { path, reason });
                continue;
            }
        };
        let target = expanded_target(&raw_target);
        let args = expanded_args(&raw_args);
        if target.is_empty() {
            invalid.push(InvalidShortcut {
                path,
                reason: "快捷方式没有本地目标".into(),
            });
            continue;
        }
        if !local_file_target(&target) {
            invalid.push(InvalidShortcut {
                path,
                reason: "快捷方式目标不存在或不是本地文件".into(),
            });
            continue;
        }
        let name = path
            .file_stem()
            .map(|value| clean_text(&value.to_string_lossy()))
            .unwrap_or_default();
        if name.is_empty() {
            invalid.push(InvalidShortcut {
                path,
                reason: "快捷方式名称为空".into(),
            });
            continue;
        }
        let local_identity = (identity_path(&target), identity_args(&args));
        let exact = index
            .exact
            .get(&local_identity)
            .cloned()
            .unwrap_or_default();
        let appid = steam_appid_from_client(&target, &args);
        let (matched, group_key) = if !exact.is_empty() {
            let key = if exact.len() == 1 {
                format!("catalog:{}", exact[0])
            } else {
                format!("local:{}|{}", local_identity.0, local_identity.1)
            };
            (exact, key)
        } else if let Some(appid_value) = appid.as_deref() {
            let steam_matches = index.steam.get(appid_value).cloned().unwrap_or_default();
            let key = if steam_matches.len() == 1 {
                format!("catalog:{}", steam_matches[0])
            } else {
                format!("steam:{appid_value}")
            };
            (steam_matches, key)
        } else {
            (
                Vec::new(),
                format!("local:{}|{}", local_identity.0, local_identity.1),
            )
        };
        parsed.push(ParsedPhysical {
            path,
            folder_id,
            name,
            target,
            args,
            matched,
            group_key,
        });
    }

    let mut report = ReadReport {
        complete,
        invalid,
        unknown_folders: unknown.into_iter().collect(),
        issues,
        ..ReadReport::default()
    };
    for entry in &parsed {
        report.scanned.push(ScannedShortcut {
            path: entry.path.clone(),
            folder_id: entry.folder_id.clone(),
            name: entry.name.clone(),
            target: entry.target.clone(),
            args: entry.args.clone(),
            matched_item_id: (entry.matched.len() == 1)
                .then(|| catalog.items[entry.matched[0]].id.clone()),
        });
    }

    let mut groups: BTreeMap<String, Vec<&ParsedPhysical>> = BTreeMap::new();
    for entry in &parsed {
        groups
            .entry(entry.group_key.clone())
            .or_default()
            .push(entry);
    }
    let mut seen_catalog = HashSet::new();
    for (_, entries) in groups {
        let matched = &entries[0].matched;
        for index in matched {
            seen_catalog.insert(*index);
        }
        let folder_set: BTreeSet<String> = entries
            .iter()
            .map(|entry| entry.folder_id.clone())
            .collect();
        let item_id = if matched.len() == 1 {
            Some(catalog.items[matched[0]].id.clone())
        } else {
            None
        };
        let conflict = ShortcutConflict {
            item_id: item_id.clone(),
            name: entries[0].name.clone(),
            folders: folder_set.iter().cloned().collect(),
            paths: entries.iter().map(|entry| entry.path.clone()).collect(),
        };
        if folder_set.len() > 1 {
            report.conflicts.push(conflict);
            continue;
        }
        if entries.len() > 1 || matched.len() > 1 {
            report.duplicates.push(conflict);
            continue;
        }
        let entry = entries[0];
        if matched.len() == 1 {
            let existing = &catalog.items[matched[0]];
            if existing.status == "normal"
                && mutable_kind(existing.kind)
                && existing.folder_id != entry.folder_id
            {
                report.moves.push(MoveChange {
                    item_id: existing.id.clone(),
                    from_folder_id: existing.folder_id.clone(),
                    to_folder_id: entry.folder_id.clone(),
                    shortcut_path: entry.path.clone(),
                });
            }
            continue;
        }
        let (id, kind) = if let Some(appid) = steam_appid_from_client(&entry.target, &entry.args) {
            (
                crate::merge::steam_id(&appid),
                new_shortcut_kind(&entry.target),
            )
        } else {
            (
                exe_id(&entry.target, &entry.args),
                new_shortcut_kind(&entry.target),
            )
        };
        report.additions.push(PendingAddition {
            id,
            folder_id: entry.folder_id.clone(),
            name: entry.name.clone(),
            target: entry.target.clone(),
            args: entry.args.clone(),
            kind,
            shortcut_path: entry.path.clone(),
        });
    }

    if report.complete {
        for (index, item) in catalog.items.iter().enumerate() {
            if seen_catalog.contains(&index)
                || item.status != "normal"
                || item.hidden
                || !mutable_kind(item.kind)
                || !item.launchable()
                || !folder_paths.contains_key(&item.folder_id)
                || !catalog_item_has_export_target(item)
            {
                continue;
            }
            report.missing.push(MissingShortcut {
                item_id: item.id.clone(),
                name: item.name.clone(),
                folder_id: item.folder_id.clone(),
            });
        }
    }
    report.moves.sort_by(|a, b| a.item_id.cmp(&b.item_id));
    report.additions.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(report)
}

pub fn apply(catalog: &mut Catalog, folders: &FolderTree, report: &ReadReport) -> ApplyReport {
    let mirrored = mirrored_folder_ids(folders);
    let mut result = ApplyReport::default();
    for movement in &report.moves {
        let Some(index) = catalog.index_of(&movement.item_id) else {
            result.skipped.push(ApplySkip {
                id: movement.item_id.clone(),
                reason: "条目已不存在",
            });
            continue;
        };
        let current = &catalog.items[index];
        if current.status != "normal" || !mutable_kind(current.kind) {
            result.skipped.push(ApplySkip {
                id: movement.item_id.clone(),
                reason: "只修改普通软件条目",
            });
            continue;
        }
        if current.folder_id != movement.from_folder_id {
            result.skipped.push(ApplySkip {
                id: movement.item_id.clone(),
                reason: "条目分类在读取后已变化",
            });
            continue;
        }
        if !mirrored.contains(&movement.to_folder_id) {
            result.skipped.push(ApplySkip {
                id: movement.item_id.clone(),
                reason: "目标不是现存的可见自定义文件夹",
            });
            continue;
        }
        catalog.items[index].folder_id = movement.to_folder_id.clone();
        result.moved += 1;
    }
    for addition in &report.additions {
        if !mirrored.contains(&addition.folder_id) {
            result.skipped.push(ApplySkip {
                id: addition.id.clone(),
                reason: "目标不是现存的可见自定义文件夹",
            });
            continue;
        }
        if catalog.get(&addition.id).is_some() {
            result.skipped.push(ApplySkip {
                id: addition.id.clone(),
                reason: "相同标识的条目已存在",
            });
            continue;
        }
        catalog.items.push(AppItem {
            id: addition.id.clone(),
            kind: addition.kind,
            name: addition.name.clone(),
            folder_id: addition.folder_id.clone(),
            target: addition.target.clone(),
            args: addition.args.clone(),
            notes: String::new(),
            hidden: false,
            pinned: false,
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "本地分类快捷方式".into(),
        });
        result.added += 1;
    }
    result
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalChanges {
    pub added: usize,
    pub modified: usize,
    pub removed: usize,
}

impl ExternalChanges {
    pub fn total(&self) -> usize {
        self.added + self.modified + self.removed
    }
}

type Snapshot = BTreeMap<String, String>;

fn baseline_path(data_dir: &Path) -> PathBuf {
    data_dir.join(BASELINE_NAME)
}

fn shortcut_snapshot(root: &Path) -> Result<Snapshot, String> {
    fn walk(dir: &Path, rel: &Path, out: &mut Snapshot) -> Result<(), String> {
        let entries = fs::read_dir(dir)
            .map_err(|e| format!("无法读取本地分类目录 {}：{e}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("无法读取 {} 的目录项：{e}", dir.display()))?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)
                .map_err(|e| format!("无法检查 {}：{e}", path.display()))?;
            if meta.file_type().is_symlink() {
                continue;
            }
            let name = entry.file_name();
            let child_rel = rel.join(&name);
            if meta.is_dir() {
                walk(&path, &child_rel, out)?;
            } else if meta.is_file()
                && path
                    .extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(|v| v.eq_ignore_ascii_case("lnk"))
            {
                let bytes = fs::read(&path)
                    .map_err(|e| format!("无法读取快捷方式 {}：{e}", path.display()))?;
                out.insert(
                    child_rel.to_string_lossy().replace('/', "\\"),
                    hex::encode(Sha256::digest(&bytes)),
                );
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    if root.is_dir() {
        walk(root, Path::new(""), &mut out)?;
    }
    Ok(out)
}

fn load_baseline(data_dir: &Path) -> Result<Option<Snapshot>, String> {
    let path = baseline_path(data_dir);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("读取同步基线 {} 失败：{e}", path.display())),
    };
    let text = String::from_utf8(bytes).map_err(|_| "同步基线不是有效 UTF-8".to_string())?;
    let mut out = Snapshot::new();
    for row in crate::tsv::parse_tsv(&text)? {
        if row.len() != 3 || row[0] != "v1" {
            return Err("同步基线格式不正确".into());
        }
        out.insert(row[1].clone(), row[2].clone());
    }
    Ok(Some(out))
}

pub fn save_baseline(data_dir: &Path) -> Result<(), String> {
    let snapshot = shortcut_snapshot(&local_groups_root(data_dir))?;
    let mut text = String::new();
    for (rel, hash) in snapshot {
        text.push_str(&crate::tsv::encode_row(&["v1".into(), rel, hash]));
    }
    atomic_write(&baseline_path(data_dir), text.as_bytes())
}

/// Changes on disk since the last explicit export or accepted read. A missing baseline with
/// existing shortcuts means their history is unknown and they must not be overwritten silently.
pub fn external_changes(data_dir: &Path) -> Result<ExternalChanges, String> {
    let actual = shortcut_snapshot(&local_groups_root(data_dir))?;
    if actual.is_empty() {
        return Ok(ExternalChanges::default());
    }
    let Some(baseline) = load_baseline(data_dir)? else {
        return Ok(ExternalChanges {
            added: actual.len(),
            ..Default::default()
        });
    };
    let mut changes = ExternalChanges::default();
    for (rel, hash) in &actual {
        match baseline.get(rel) {
            None => changes.added += 1,
            Some(old) if old != hash => changes.modified += 1,
            _ => {}
        }
    }
    changes.removed = baseline.keys().filter(|k| !actual.contains_key(*k)).count();
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::{F_INBOX, F_INSTALLED_ONLY, F_PENDING, F_SYSTEM};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

    struct TempFixture {
        path: PathBuf,
    }

    impl TempFixture {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "woodnote-local-groups-{label}-{}-{nanos}-{}",
                std::process::id(),
                NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn make_item(
        id: &str,
        name: &str,
        folder: &str,
        kind: ItemKind,
        target: &str,
        args: &str,
    ) -> AppItem {
        AppItem {
            id: id.into(),
            kind,
            name: name.into(),
            folder_id: folder.into(),
            target: target.into(),
            args: args.into(),
            notes: format!("{name} 的备注\n保留"),
            hidden: false,
            pinned: true,
            folder_locked: true,
            status: "normal".into(),
            version: "1.0".into(),
            publisher: "Woodnote Test".into(),
            source: "fixture".into(),
        }
    }

    fn write_exe(dir: &Path, name: &str) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, b"MZ\x90\x00").unwrap();
        path
    }

    fn make_link(path: &Path, target: &Path, args: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let guard = ComGuard::new().unwrap();
        create_link(path, &target.to_string_lossy(), args).unwrap();
        drop(guard);
    }

    fn collect_files(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                collect_files(&path, ext, out);
            } else if path
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.eq_ignore_ascii_case(ext))
            {
                out.push(path);
            }
        }
    }

    fn all_links(root: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        collect_files(root, "lnk", &mut out);
        out.sort();
        out
    }

    #[test]
    fn export_move_add_missing_conflict_and_invalid_round_trip() {
        let fixture = TempFixture::new("roundtrip");
        let data = fixture.path.join("data");
        let apps = fixture.path.join("apps");
        let alpha_exe = write_exe(&apps, "Alpha App.exe");
        let beta_exe = write_exe(&apps, "Beta.exe");
        let gamma_exe = write_exe(&apps, "Gamma.exe");
        let hidden_exe = write_exe(&apps, "Hidden.exe");
        let dormant_exe = write_exe(&apps, "Dormant.exe");
        let pending_exe = write_exe(&apps, "Pending.exe");
        let store_exe = write_exe(&apps, "StoreLookalike.exe");
        let other_exe = write_exe(&apps, "Other.exe");
        let system_exe = write_exe(&apps, "System.exe");
        let missing_target = apps.join("not-there.exe");

        let mut tree = FolderTree::default_tree();
        let tools = tree.create(ROOT, "工具 / 常用?").unwrap();
        let child = tree.create(&tools, "子类").unwrap();
        let other_folder = tree.create(ROOT, "其他").unwrap();
        let alpha = make_item(
            "alpha",
            "同名软件",
            &tools,
            ItemKind::Exe,
            &alpha_exe.to_string_lossy(),
            "--profile \"A B\"",
        );
        let beta = make_item(
            "beta",
            "Beta",
            &child,
            ItemKind::Shortcut,
            &beta_exe.to_string_lossy(),
            "",
        );
        let mut hidden = make_item(
            "hidden",
            "Hidden",
            &tools,
            ItemKind::Exe,
            &hidden_exe.to_string_lossy(),
            "",
        );
        hidden.hidden = true;
        let mut dormant = make_item(
            "dormant",
            "Dormant",
            &tools,
            ItemKind::Exe,
            &dormant_exe.to_string_lossy(),
            "",
        );
        dormant.status = "dormant".into();
        let mut pending = make_item(
            "pending",
            "Pending",
            &tools,
            ItemKind::Exe,
            &pending_exe.to_string_lossy(),
            "",
        );
        pending.status = "deep_unclaimed".into();
        let store = make_item(
            "store",
            "Store Lookalike",
            &tools,
            ItemKind::StoreApp,
            &store_exe.to_string_lossy(),
            "",
        );
        let other = make_item(
            "other",
            "Other",
            &tools,
            ItemKind::Other,
            &other_exe.to_string_lossy(),
            "",
        );
        let system = make_item(
            "system",
            "System",
            F_SYSTEM,
            ItemKind::Exe,
            &system_exe.to_string_lossy(),
            "",
        );
        let installed = make_item(
            "installed",
            "Installed",
            F_INSTALLED_ONLY,
            ItemKind::Exe,
            &system_exe.to_string_lossy(),
            "",
        );
        let inbox = make_item(
            "inbox",
            "Inbox",
            F_INBOX,
            ItemKind::Exe,
            &system_exe.to_string_lossy(),
            "",
        );
        let pending_bucket = make_item(
            "pending_bucket",
            "Pending Bucket",
            F_PENDING,
            ItemKind::Exe,
            &system_exe.to_string_lossy(),
            "",
        );
        let stale = make_item(
            "stale",
            "Missing Target",
            &tools,
            ItemKind::Exe,
            &missing_target.to_string_lossy(),
            "",
        );
        let mut catalog = Catalog::new();
        catalog.items = vec![
            alpha.clone(),
            beta.clone(),
            hidden,
            dormant,
            pending,
            store,
            other,
            system,
            installed,
            inbox,
            pending_bucket,
            stale,
        ];

        let first = export(&data, &catalog, &tree).unwrap();
        assert!(first.failures.is_empty(), "{:?}", first.failures);
        assert_eq!(first.created, 2);
        assert_eq!(first.updated, 0);
        assert_eq!(first.unchanged, 0);
        let links = all_links(&local_groups_root(&data));
        assert_eq!(links.len(), 2);

        let second = export(&data, &catalog, &tree).unwrap();
        assert!(second.failures.is_empty());
        assert_eq!(second.created, 0);
        assert_eq!(second.updated, 0);
        assert_eq!(second.unchanged, 2);

        let initial = read(&data, &catalog, &tree).unwrap();
        assert!(initial.complete);
        assert_eq!(initial.scanned.len(), 2);
        assert!(initial.moves.is_empty());
        assert!(initial.additions.is_empty());
        assert!(initial.missing.is_empty());
        assert!(initial.conflicts.is_empty());
        assert!(initial.invalid.is_empty());
        let alpha_link = initial
            .scanned
            .iter()
            .find(|entry| entry.matched_item_id.as_deref() == Some("alpha"))
            .unwrap();
        assert_eq!(alpha_link.folder_id, tools);
        let _com = ComGuard::new().unwrap();
        let (resolved_target, resolved_args) = resolve_link(&alpha_link.path).unwrap();
        assert_eq!(
            fs::canonicalize(resolved_target).unwrap(),
            fs::canonicalize(&alpha_exe).unwrap()
        );
        assert_eq!(resolved_args, "--profile \"A B\"");
        let beta_link = initial
            .scanned
            .iter()
            .find(|entry| entry.matched_item_id.as_deref() == Some("beta"))
            .unwrap();
        assert_eq!(beta_link.folder_id, child);

        let other_dir = local_groups_root(&data).join("其他");
        fs::create_dir_all(&other_dir).unwrap();
        let moved_link = other_dir.join(alpha_link.path.file_name().unwrap());
        fs::rename(&alpha_link.path, &moved_link).unwrap();
        let moved = read(&data, &catalog, &tree).unwrap();
        assert_eq!(moved.moves.len(), 1);
        assert_eq!(moved.moves[0].item_id, "alpha");
        assert_eq!(moved.moves[0].from_folder_id, tools);
        assert_eq!(moved.moves[0].to_folder_id, other_folder);
        assert_eq!(moved.conflicts.len(), 0);
        let applied = apply(&mut catalog, &tree, &moved);
        assert_eq!(applied.moved, 1);
        assert_eq!(applied.added, 0);
        let mut expected_alpha = alpha.clone();
        expected_alpha.folder_id = other_folder.clone();
        assert_eq!(catalog.get("alpha"), Some(&expected_alpha));
        let again = apply(&mut catalog, &tree, &moved);
        assert_eq!(again.moved, 0);
        assert_eq!(again.added, 0);

        let new_link = local_groups_root(&data)
            .join(folder_rel_paths(&tree).get(&child).unwrap())
            .join("Gamma 新软件.lnk");
        make_link(&new_link, &gamma_exe, "-run \"x y\"");
        fs::write(other_dir.join("readme.txt"), "unrelated").unwrap();
        fs::write(other_dir.join("broken.lnk"), b"not a shell link").unwrap();
        make_link(&other_dir.join("dangling.lnk"), &missing_target, "");
        let added = read(&data, &catalog, &tree).unwrap();
        assert!(added.complete);
        assert_eq!(added.additions.len(), 1);
        assert_eq!(added.additions[0].folder_id, child);
        assert_eq!(added.additions[0].name, "Gamma 新软件");
        assert_eq!(added.additions[0].args, "-run \"x y\"");
        assert_eq!(added.additions[0].kind, ItemKind::Exe);
        assert_eq!(added.invalid.len(), 2, "{:?}", added.invalid);
        let applied = apply(&mut catalog, &tree, &added);
        assert_eq!(applied.moved, 0);
        assert_eq!(applied.added, 1);
        let gamma = catalog.get(&added.additions[0].id).unwrap();
        assert_eq!(gamma.folder_id, child);
        assert_eq!(gamma.status, "normal");
        assert!(!gamma.hidden && !gamma.pinned && !gamma.folder_locked);
        let _ = fs::remove_file(other_dir.join("readme.txt"));
        let _ = fs::remove_file(other_dir.join("broken.lnk"));
        let _ = fs::remove_file(other_dir.join("dangling.lnk"));
        let added_again = read(&data, &catalog, &tree).unwrap();
        assert!(added_again.additions.is_empty());
        let applied = apply(&mut catalog, &tree, &added_again);
        assert_eq!(applied.added, 0);
        assert_eq!(applied.moved, 0);

        fs::remove_file(&beta_link.path).unwrap();
        let missing = read(&data, &catalog, &tree).unwrap();
        assert_eq!(missing.missing.len(), 1);
        assert_eq!(missing.missing[0].item_id, "beta");
        let before = catalog.clone();
        let applied = apply(&mut catalog, &tree, &missing);
        assert_eq!(applied.moved, 0);
        assert_eq!(applied.added, 0);
        assert_eq!(catalog.items, before.items);
        assert_eq!(catalog.items.len(), before.items.len());

        let conflict_copy = local_groups_root(&data)
            .join(folder_rel_paths(&tree).get(&child).unwrap())
            .join("Alpha conflict.lnk");
        fs::copy(&moved_link, &conflict_copy).unwrap();
        let conflicted = read(&data, &catalog, &tree).unwrap();
        let conflict = conflicted
            .conflicts
            .iter()
            .find(|entry| entry.item_id.as_deref() == Some("alpha"))
            .expect("alpha should conflict across folders");
        assert_eq!(conflict.folders.len(), 2);
        assert!(!conflicted
            .moves
            .iter()
            .any(|movement| movement.item_id == "alpha"));
        let before = catalog.clone();
        apply(&mut catalog, &tree, &conflicted);
        assert_eq!(catalog.items, before.items);
    }

    #[test]
    fn same_display_name_gets_distinct_files_and_round_trips() {
        let fixture = TempFixture::new("names");
        let data = fixture.path.join("data");
        let apps = fixture.path.join("apps");
        let one_exe = write_exe(&apps, "One.exe");
        let two_exe = write_exe(&apps, "Two.exe");
        let mut tree = FolderTree::default_tree();
        let group = tree.create(ROOT, "工具").unwrap();
        let one = make_item(
            "one",
            "完全相同",
            &group,
            ItemKind::Exe,
            &one_exe.to_string_lossy(),
            "",
        );
        let two = make_item(
            "two",
            "完全相同",
            &group,
            ItemKind::Exe,
            &two_exe.to_string_lossy(),
            "",
        );
        let mut catalog = Catalog::new();
        catalog.items = vec![one, two];
        let report = export(&data, &catalog, &tree).unwrap();
        assert_eq!(report.created, 2);
        let links = all_links(&local_groups_root(&data));
        assert_eq!(links.len(), 2);
        assert_ne!(
            links[0].file_name().unwrap().to_string_lossy(),
            links[1].file_name().unwrap().to_string_lossy()
        );
        let scanned = read(&data, &catalog, &tree).unwrap();
        assert_eq!(scanned.scanned.len(), 2);
        assert_eq!(scanned.conflicts.len(), 0);
        assert_eq!(scanned.duplicates.len(), 0);
        assert!(scanned.additions.is_empty());
        let ids: BTreeSet<_> = scanned
            .scanned
            .iter()
            .filter_map(|entry| entry.matched_item_id.clone())
            .collect();
        assert_eq!(ids.len(), 2);
    }

    #[test]
    fn colliding_sanitized_folder_names_stay_distinct_and_mapped() {
        let fixture = TempFixture::new("folders");
        let data = fixture.path.join("data");
        let apps = fixture.path.join("apps");
        let exe = write_exe(&apps, "Tool.exe");
        let other_exe = write_exe(&apps, "OtherTool.exe");
        let mut tree = FolderTree::default_tree();
        let question = tree.create(ROOT, "A?").unwrap();
        let underscore = tree.create(ROOT, "A_").unwrap();
        let mut catalog = Catalog::new();
        catalog.items = vec![
            make_item(
                "q",
                "Q Tool",
                &question,
                ItemKind::Exe,
                &exe.to_string_lossy(),
                "",
            ),
            make_item(
                "u",
                "U Tool",
                &underscore,
                ItemKind::Exe,
                &other_exe.to_string_lossy(),
                "",
            ),
        ];
        let exported = export(&data, &catalog, &tree).unwrap();
        assert!(exported.failures.is_empty());
        let dirs: Vec<_> = fs::read_dir(local_groups_root(&data))
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with("A_"))
            .collect();
        assert_eq!(dirs.len(), 2);
        assert_ne!(dirs[0], dirs[1]);
        let report = read(&data, &catalog, &tree).unwrap();
        assert_eq!(report.scanned.len(), 2);
        assert_eq!(report.moves.len(), 0);
        assert_eq!(report.conflicts.len(), 0);
        let folders: BTreeSet<_> = report
            .scanned
            .iter()
            .map(|entry| entry.folder_id.clone())
            .collect();
        assert_eq!(folders, BTreeSet::from([question, underscore]));
    }

    #[test]
    fn stale_generated_link_is_cleaned_without_touching_user_files() {
        let fixture = TempFixture::new("cleanup");
        let data = fixture.path.join("data");
        let apps = fixture.path.join("apps");
        let exe = write_exe(&apps, "One.exe");
        let mut tree = FolderTree::default_tree();
        let group = tree.create(ROOT, "工具").unwrap();
        let mut item = make_item(
            "one",
            "One",
            &group,
            ItemKind::Exe,
            &exe.to_string_lossy(),
            "",
        );
        let mut catalog = Catalog::new();
        catalog.items = vec![item.clone()];
        export(&data, &catalog, &tree).unwrap();
        let original_links = all_links(&local_groups_root(&data));
        assert_eq!(original_links.len(), 1);
        let folder = original_links[0].parent().unwrap();
        let user_file = folder.join("user-note.txt");
        fs::write(&user_file, "keep").unwrap();
        item.args = "--changed".into();
        catalog.items = vec![item.clone()];
        let changed = export(&data, &catalog, &tree).unwrap();
        assert!(changed.failures.is_empty(), "{:?}", changed.failures);
        assert_eq!(changed.updated, 1);
        assert_eq!(changed.created, 0);
        assert_eq!(changed.removed, 0);
        let _com = ComGuard::new().unwrap();
        assert_eq!(
            resolve_link(&original_links[0]).unwrap().1,
            "--changed",
            "an existing generated link should be replaced in place"
        );
        drop(_com);
        item.name = "Renamed".into();
        catalog.items = vec![item];
        let second = export(&data, &catalog, &tree).unwrap();
        assert!(second.failures.is_empty());
        assert_eq!(second.created, 1);
        assert_eq!(second.removed, 1);
        assert!(!original_links[0].exists());
        assert!(user_file.exists());
        let renamed = all_links(&local_groups_root(&data));
        assert_eq!(renamed.len(), 1);
        assert_ne!(renamed[0], original_links[0]);
    }

    #[test]
    fn missing_root_returns_error_and_apply_never_deletes_or_mutates_dormant_rows() {
        let fixture = TempFixture::new("edge");
        let data = fixture.path.join("data");
        let apps = fixture.path.join("apps");
        let exe = write_exe(&apps, "One.exe");
        let mut tree = FolderTree::default_tree();
        let group = tree.create(ROOT, "工具").unwrap();
        let other = tree.create(ROOT, "其他").unwrap();
        let mut dormant = make_item(
            "dormant",
            "Dormant",
            &group,
            ItemKind::Exe,
            &exe.to_string_lossy(),
            "",
        );
        dormant.status = "dormant".into();
        let mut catalog = Catalog::new();
        catalog.items = vec![dormant.clone()];
        assert!(read(&data, &catalog, &tree).is_err());
        let fake = ReadReport {
            moves: vec![MoveChange {
                item_id: "dormant".into(),
                from_folder_id: group.clone(),
                to_folder_id: other.clone(),
                shortcut_path: PathBuf::from("x.lnk"),
            }],
            additions: vec![PendingAddition {
                id: "dormant".into(),
                folder_id: group.clone(),
                name: "Duplicate".into(),
                target: exe.to_string_lossy().to_string(),
                args: String::new(),
                kind: ItemKind::Exe,
                shortcut_path: PathBuf::from("y.lnk"),
            }],
            ..ReadReport::default()
        };
        let report = apply(&mut catalog, &tree, &fake);
        assert_eq!(report.moved, 0);
        assert_eq!(report.added, 0);
        assert_eq!(report.skipped.len(), 2);
        assert_eq!(catalog.items, vec![dormant]);
    }
}
