use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::merge::{exe_id, normalize_path};
use crate::model::{AppItem, ItemKind};

use super::{clean_text, is_noise_exe, registry, steam};

#[derive(Clone, Debug, Default)]
pub struct DeepProgress {
    pub current_dir: String,
    pub exes_seen: usize,
    pub candidates: usize,
    pub skipped_dirs: usize,
}

#[derive(Clone, Debug, Default)]
pub struct DeepOptions {
    pub exclude_dirs: Vec<PathBuf>,
    pub known_exes: HashSet<String>,
    pub max_depth: usize,
}

const SKIP_DIR_NAMES: &[&str] = &[
    "windows",
    "winsxs",
    "winxs",
    "$recycle.bin",
    "system volume information",
    "$windows.~bt",
    "$windows.~ws",
    "perflogs",
    "recovery",
    "msocache",
    "config.msi",
    "node_modules",
    ".git",
    ".svn",
    ".hg",
    "__pycache__",
    "site-packages",
    "pkgs",
    "conda-meta",
    "target",
    "cache",
    "caches",
    "temp",
    "tmp",
    "logs",
    "crashdumps",
    "webcache",
    "inetcache",
    "package cache",
    "installer",
    "installers",
    "downloaded installations",
    "steamapps",
    "steamlibrary",
    "epic games",
    "wegameapps",
    "xboxgames",
    "windowsapps",
    // Generic internals of packaged desktop apps and driver repositories: their executables are
    // helpers/components, not the applications a person launches.
    "resources",
    "locales",
    "locales32",
    "cef",
    "swiftshader",
    "plugins",
    "plugin",
    "extensions",
    "addons",
    "drivers",
    "driver",
    "driverstore",
    "esupport",
    "edriver",
    "offline",
    "nightly",
    "downloaded",
    "models",
    "crashpad",
    "crashreport",
    "bugreporter",
    "errorreporter",
    "filterdriver",
    "gamevisual",
    "windows kits",
    "windows performance toolkit",
    "debuggers",
    "ghidra",
    "jdks",
    "dotnet",
    "rustlib",
    "registry",
    ".cargo",
    ".rustup",
    "anaconda",
    "miniconda",
    "anaconda3",
    "miniconda3",
    "windows defender",
    "microsoft office",
    "common files",
    "references",
    "redist",
    "sdk",
    "sdks",
    "obj",
    "build",
    "out",
    "dist",
    "examples",
    "tests",
    "__tests__",
    "vendor",
    "packages",
    "temporary",
];

/// Path fragments that are almost never a user-facing green app. Deep scan is deliberately
/// conservative; users can always add a specific folder to sources.txt for guaranteed coverage.
const SKIP_PATH_FRAGMENTS: &[&str] = &[
    // OS-managed install roots are already covered by the Start Menu / AppsFolder / registry
    // scanners. Mining their thousands of vendor helpers is noise; deep scan targets green apps
    // living in arbitrary custom folders instead.
    "\\program files\\",
    "\\program files (x86)\\",
    "\\programdata\\",
    "\\appdata\\",
    "\\documents\\",
    "\\downloads\\",
    "\\esupport\\",
    "\\edriver\\",
    "\\$windows.~bt\\",
    "\\windows kits\\",
    "\\windows defender\\",
    "\\microsoft office\\",
    "\\node_modules\\",
    "\\site-packages\\",
    "\\steamapps\\",
    "\\ghidra",
    "\\jdks\\",
    "\\dotnet\\",
    "\\anaconda\\",
    "\\miniconda",
    "\\rustlib\\",
    "\\.cargo\\",
    "\\.rustup\\",
    "\\bugreporter\\",
    "\\errorreporter\\",
    "\\crashpad\\",
    "\\cef\\",
    "\\locales\\",
    "\\resources\\",
];

fn norm_for_cmp(p: &Path) -> String {
    normalize_path(&p.to_string_lossy())
}

fn path_skipped(path_norm: &str) -> bool {
    SKIP_PATH_FRAGMENTS.iter().any(|frag| {
        let key = frag.trim_end_matches('\\');
        path_norm == key.trim_start_matches('\\') || path_norm.contains(key)
    })
}

fn under_any(path_norm: &str, excludes: &[String]) -> bool {
    excludes.iter().any(|dir| {
        if dir.len() < 4 {
            return false;
        }
        path_norm == dir
            || (path_norm.starts_with(dir.as_str())
                && (dir.ends_with('\\') || path_norm.as_bytes().get(dir.len()) == Some(&b'\\')))
    })
}

fn pe_subsystem(path: &Path) -> Option<u16> {
    let mut f = File::open(path).ok()?;
    let mut dos = [0u8; 64];
    f.read_exact(&mut dos).ok()?;
    if &dos[0..2] != b"MZ" {
        return None;
    }
    let pe_off = u32::from_le_bytes([dos[0x3c], dos[0x3d], dos[0x3e], dos[0x3f]]) as u64;
    if pe_off > 1024 * 1024 {
        return None;
    }
    f.seek(SeekFrom::Start(pe_off)).ok()?;
    let mut head = [0u8; 24 + 70];
    f.read_exact(&mut head).ok()?;
    if &head[0..4] != b"PE\0\0" {
        return None;
    }
    let magic = u16::from_le_bytes([head[24], head[25]]);
    if magic != 0x10b && magic != 0x20b {
        return None;
    }
    Some(u16::from_le_bytes([head[24 + 68], head[24 + 69]]))
}

fn is_gui_exe(path: &Path) -> bool {
    pe_subsystem(path) == Some(2)
}

pub fn fixed_drives() -> Vec<PathBuf> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    let mut out = Vec::new();
    for letter in b'C'..=b'Z' {
        let s = format!("{}:\\", letter as char);
        let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        let ty = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
        if ty == 3 {
            // DRIVE_FIXED
            out.push(PathBuf::from(s));
        }
    }
    out
}

fn walk(
    dir: &Path,
    depth: usize,
    opts: &DeepOptions,
    excludes: &[String],
    cancel: &AtomicBool,
    nodes_seen_dirs: &mut HashSet<String>,
    out: &mut Vec<AppItem>,
    progress: &mut dyn FnMut(&DeepProgress),
) {
    if cancel.load(Ordering::Relaxed) || out.len() >= 12000 || depth > opts.max_depth {
        return;
    }
    let dir_norm = norm_for_cmp(dir);
    if under_any(&dir_norm, excludes) {
        return;
    }
    if path_skipped(&dir_norm) {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        let mut p = progress_snapshot(progress, dir, out);
        p.skipped_dirs += 1;
        progress(&p);
        return;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if let Ok(meta) = fs::symlink_metadata(dir) {
            if (meta.file_attributes() & 0x400) != 0 && meta.file_type().is_symlink() {
                return;
            }
            // Junctions/reparse points are skipped above; canonical path is a second cycle guard.
            if let Ok(c) = fs::canonicalize(dir) {
                if !nodes_seen_dirs.insert(norm_for_cmp(&c)) {
                    return;
                }
            }
        }
    }
    // Stream directory entries instead of buffering the entire folder first: a Stop/deep
    // cancellation on a huge or slow directory is observed between entries immediately.
    for entry in rd {
        if cancel.load(Ordering::Relaxed) || out.len() >= 12000 {
            break;
        }
        let Ok(entry) = entry else {
            continue;
        };
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                continue;
            }
        }
        if meta.is_dir() {
            let dn = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if SKIP_DIR_NAMES.contains(&dn.as_str()) || dn.starts_with('.') && dn != ".config" {
                continue;
            }
            // Toolchain / runtime caches: skip only when the marker is unambiguous.
            if p.join("conda-meta").is_dir() || p.join("winsxs").is_dir() {
                continue;
            }
            walk(
                &p,
                depth + 1,
                opts,
                excludes,
                cancel,
                nodes_seen_dirs,
                out,
                progress,
            );
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let fname_os = p.file_name().unwrap_or_default();
        let fname = fname_os.to_string_lossy();
        let lower = fname.to_ascii_lowercase();
        if matches!(lower.as_str(), "woodnote.exe" | "softquick.exe")
            || fname == "木笺.exe"
            || fname == "软件速查.exe"
        {
            // Skip this app under both its current and pre-rename executable names.
            continue;
        }
        if !lower.ends_with(".exe") || meta.len() < 20 * 1024 {
            continue;
        }
        let pnorm = norm_for_cmp(&p);
        if opts.known_exes.contains(&pnorm) || under_any(&pnorm, excludes) || path_skipped(&pnorm) {
            continue;
        }
        if is_noise_exe(&fname) {
            continue;
        }
        // Anything living inside or beneath the folder of a known launch target is an internal
        // helper/component of that product rather than a new application.
        let inside_known_dir = opts.known_exes.iter().any(|k| {
            Path::new(k)
                .parent()
                .map(norm_for_cmp)
                .map(|dir| dir.len() > 4 && pnorm.starts_with(&format!("{dir}\\")))
                .unwrap_or(false)
        });
        if inside_known_dir {
            continue;
        }
        if !is_gui_exe(&p) {
            continue;
        }
        let stem = fname[..fname.len() - 4].to_string();
        let name = clean_text(&stem);
        if name.is_empty() {
            continue;
        }
        let target = p.to_string_lossy().to_string();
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
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "全盘深挖".into(),
        });
        let mut pr = DeepProgress {
            current_dir: dir_norm.clone(),
            exes_seen: 0,
            candidates: out.len(),
            skipped_dirs: 0,
        };
        pr.exes_seen = 0;
        progress(&pr);
    }
    if depth.is_multiple_of(4) {
        let mut pr = DeepProgress {
            current_dir: dir_norm,
            exes_seen: 0,
            candidates: out.len(),
            skipped_dirs: 0,
        };
        pr.exes_seen = 0;
        progress(&pr);
    }
}

fn progress_snapshot(
    _p: &mut dyn FnMut(&DeepProgress),
    dir: &Path,
    out: &[AppItem],
) -> DeepProgress {
    DeepProgress {
        current_dir: norm_for_cmp(dir),
        exes_seen: 0,
        candidates: out.len(),
        skipped_dirs: 0,
    }
}

/// Build conservative exclusions from registry install locations and game libraries.
pub fn system_exclusions(portable_roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    for rec in registry::scan_registry() {
        if let Some(dir) = rec.install_dir() {
            let norm = normalize_path(&dir);
            if norm.len() > 4
                && !norm.ends_with(":\\program files")
                && !norm.ends_with(":\\program files (x86)")
            {
                v.push(PathBuf::from(dir));
            }
        }
    }
    if let Some(root) = steam::find_steam_root() {
        for lib in steam::library_paths(&root) {
            v.push(lib.join("steamapps").join("common"));
            v.push(lib.join("steamapps").join("workshop"));
        }
    }
    for r in portable_roots {
        v.push(r.clone());
    }
    v
}

pub fn scan_dirs(
    roots: &[PathBuf],
    opts: &DeepOptions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&DeepProgress),
) -> Vec<AppItem> {
    let excludes: Vec<String> = opts.exclude_dirs.iter().map(|p| norm_for_cmp(p)).collect();
    let mut out = Vec::new();
    let mut dirs_seen = HashSet::new();
    for r in roots {
        walk(
            r,
            0,
            opts,
            &excludes,
            cancel,
            &mut dirs_seen,
            &mut out,
            progress,
        );
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        // Keep fixtures under the repository's ignored target/ rather than the OS temp dir:
        // GitHub's Windows runners put %TEMP% inside AppData, which deep scan deliberately skips.
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("woodnote-test-tmp")
            .join(format!("deep_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fake_gui_exe() -> Vec<u8> {
        let mut b = vec![0u8; 1024];
        b[0..2].copy_from_slice(b"MZ");
        let pe = 128u32;
        b[0x3c..0x40].copy_from_slice(&pe.to_le_bytes());
        b[pe as usize..pe as usize + 4].copy_from_slice(b"PE\0\0");
        let opt = pe as usize + 24;
        b[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        b[opt + 68..opt + 70].copy_from_slice(&2u16.to_le_bytes());
        b.resize(24 * 1024, 0);
        b
    }

    #[test]
    fn pe_subsystem_detects_gui_and_ignores_console_or_text() {
        let root = fixture("pe");
        let gui = root.join("gui.exe");
        fs::write(&gui, fake_gui_exe()).unwrap();
        assert_eq!(pe_subsystem(&gui), Some(2));
        let mut con = fake_gui_exe();
        con[128 + 24 + 68] = 3;
        let c = root.join("con.exe");
        fs::write(&c, con).unwrap();
        assert!(!is_gui_exe(&c));
        let t = root.join("text.exe");
        fs::write(&t, b"hello").unwrap();
        assert!(!is_gui_exe(&t));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn deep_scan_finds_gui_candidates_filters_noise_and_honours_cancel() {
        let root = fixture("walk");
        let sub = root.join("GreenSuite");
        fs::create_dir_all(sub.join("cache")).unwrap();
        fs::write(sub.join("GreenTool.exe"), fake_gui_exe()).unwrap();
        fs::write(sub.join("uninstall.exe"), fake_gui_exe()).unwrap();
        fs::write(sub.join("cache").join("HelperGUI.exe"), fake_gui_exe()).unwrap();
        let mut con = fake_gui_exe();
        con[128 + 24 + 68] = 3;
        fs::write(sub.join("console.exe"), con).unwrap();
        let cancel = AtomicBool::new(false);
        let opts = DeepOptions {
            max_depth: 8,
            ..Default::default()
        };
        let mut seen = 0usize;
        let items = scan_dirs(std::slice::from_ref(&root), &opts, &cancel, &mut |_p| {
            seen += 1
        });
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "GreenTool");
        assert!(seen > 0);
        cancel.store(true, Ordering::Relaxed);
        let none = scan_dirs(std::slice::from_ref(&root), &opts, &cancel, &mut |_| {});
        assert!(none.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn exclusions_use_path_boundary() {
        let ex = vec![normalize_path(r"C:\Program Files\Demo")];
        assert!(under_any(
            &normalize_path(r"C:\Program Files\Demo\a.exe"),
            &ex
        ));
        assert!(!under_any(
            &normalize_path(r"C:\Program Files\Demo2\a.exe"),
            &ex
        ));
        assert!(!under_any(&normalize_path(r"C:\Program Files\Dem"), &ex));
    }
}
