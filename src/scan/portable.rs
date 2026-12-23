use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::merge::{exe_id, normalize_path};
use crate::model::{AppItem, ItemKind};

use super::{clean_text, is_noise_exe, is_noise_name};

const SKIP_DIRS: [&str; 22] = [
    "node_modules",
    ".git",
    ".svn",
    ".hg",
    "__pycache__",
    "site-packages",
    "pkgs",
    "conda-meta",
    "target",
    "$recycle.bin",
    "system volume information",
    "cache",
    "caches",
    "temp",
    "tmp",
    "logs",
    "crashdumps",
    "winxs",
    "winsxs",
    "windowsapps",
    "installer",
    "package cache",
];

fn is_reparse_or_link(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_type().is_symlink() || (meta.file_attributes() & 0x400) != 0
}

fn walk(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<AppItem>,
    seen: &mut HashSet<String>,
) {
    if depth > max_depth || out.len() >= 2000 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if is_reparse_or_link(&meta) {
            continue;
        }
        if meta.is_dir() {
            let dn = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if SKIP_DIRS.contains(&dn.as_str()) {
                continue;
            }
            walk(&p, depth + 1, max_depth, out, seen);
            continue;
        }
        if !meta.is_file() || meta.len() < 16 * 1024 {
            continue;
        }
        let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !fname.to_ascii_lowercase().ends_with(".exe")
            || is_noise_exe(fname)
            || is_noise_name(fname.trim_end_matches(".exe"))
        {
            continue;
        }
        let target = p.to_string_lossy().to_string();
        let key = normalize_path(&target);
        if !seen.insert(key) {
            continue;
        }
        let name = clean_text(fname.trim_end_matches(".exe").trim_end_matches(".EXE"));
        out.push(AppItem {
            id: exe_id(&target, ""),
            kind: ItemKind::Exe,
            name,
            folder_id: String::new(),
            target,
            args: String::new(),
            notes: String::new(),
            hidden: false,
            pinned: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "便携目录".into(),
        });
    }
}

pub fn scan_portable(roots: &[PathBuf], max_depth: usize) -> Vec<AppItem> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        if root.is_dir() {
            walk(root, 0, max_depth, &mut out, &mut seen);
        }
    }
    out
}

pub fn load_sources(path: &Path) -> Vec<PathBuf> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    text.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "softquick_portable_{}_{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scans_exes_and_skips_noise_and_nested_cache() {
        let root = fixture("scan");
        let sub = root.join("MyGreenApp");
        fs::create_dir_all(sub.join("cache")).unwrap();
        fs::write(sub.join("MyGreenApp.exe"), vec![0u8; 20 * 1024]).unwrap();
        fs::write(sub.join("unins000.exe"), vec![0u8; 20 * 1024]).unwrap();
        fs::write(sub.join("crash_helper.exe"), vec![0u8; 20 * 1024]).unwrap();
        fs::write(
            sub.join("cache").join("hiddenTool.exe"),
            vec![0u8; 20 * 1024],
        )
        .unwrap();
        fs::write(sub.join("tiny.exe"), vec![0u8; 100]).unwrap();
        let items = scan_portable(std::slice::from_ref(&root), 3);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "MyGreenApp");
        assert_eq!(items[0].source, "便携目录");
        assert!(items[0].id.starts_with("exe:"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sources_file_ignores_comments_and_blanks() {
        let root = fixture("sources");
        let f = root.join("sources.txt");
        fs::write(&f, "\u{feff}# comment\r\n\r\nE:\\One\r\n D:\\Two \r\n").unwrap();
        let v = load_sources(&f);
        assert_eq!(v, vec![PathBuf::from("E:\\One"), PathBuf::from("D:\\Two")]);
        let _ = fs::remove_dir_all(&root);
    }
}
