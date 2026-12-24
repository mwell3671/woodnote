use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH};

use crate::merge::exe_id;
use crate::model::{AppItem, ItemKind};

use super::{clean_text, is_noise_name};

fn read_utf16_until_nul(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn resolve_lnk(path: &Path) -> Option<(String, String)> {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        let mut target_buf = vec![0u16; 32768];
        let mut args_buf = vec![0u16; 8192];
        let ok_target = link
            .GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .is_ok();
        let ok_args = link.GetArguments(&mut args_buf).is_ok();
        let target = if ok_target {
            read_utf16_until_nul(&target_buf)
        } else {
            String::new()
        };
        let args = if ok_args {
            read_utf16_until_nul(&args_buf)
        } else {
            String::new()
        };
        Some((target, args))
    }
}

use std::os::windows::ffi::OsStrExt;

fn collect_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> bool {
    if depth > 12 {
        return false;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return false;
    };
    let mut complete = true;
    let mut entries: Vec<PathBuf> = Vec::new();
    for entry in rd {
        match entry {
            Ok(e) => entries.push(e.path()),
            Err(_) => complete = false,
        }
    }
    entries.sort();
    for p in entries {
        let Ok(meta) = fs::symlink_metadata(&p) else {
            complete = false;
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            complete &= collect_files(&p, depth + 1, out);
        } else if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
            if ext.eq_ignore_ascii_case("lnk") {
                out.push(p);
            }
        }
    }
    complete
}

fn default_start_menu_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(pd) = std::env::var("ProgramData") {
        roots.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    roots
}

/// Scan shortcuts from the given roots. Kept public for fixture-based tests.
pub fn scan_roots(roots: &[PathBuf]) -> Vec<AppItem> {
    scan_roots_checked(roots).0
}

/// Returns the shortcuts plus whether every directory and COM call completed. A partial
/// result must not be allowed to put last-known applications to sleep.
pub fn scan_roots_checked(roots: &[PathBuf]) -> (Vec<AppItem>, bool) {
    let mut files = Vec::new();
    let mut complete = true;
    for root in roots {
        complete &= collect_files(root, 0, &mut files);
    }
    let com_ok = unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        hr.is_ok()
    };
    complete &= com_ok;
    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();
    for path in files {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let name = clean_text(&stem);
        if name.is_empty() || is_noise_name(&name) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext != "lnk" {
            continue;
        }
        let (t, a) = resolve_lnk(&path).unwrap_or_default();
        let target = crate::scan::registry::expand_env(t.trim().trim_matches('"'))
            .trim()
            .to_string();
        if target.is_empty() || !Path::new(&target).exists() {
            // Advertised/URL/virtual shortcuts and stale entries pointing at removed installs
            // are not launchable software; they must not keep an auto row alive forever.
            continue;
        }
        let args = crate::scan::registry::expand_env(a.trim())
            .trim()
            .to_string();
        let lower_target = target.to_ascii_lowercase();
        let target_ext = Path::new(&lower_target)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        // Only real executables and command scripts. Help files (.chm), docs, icons and MMC snap-ins
        // live in the Start Menu too but are not applications the user means to curate.
        if !matches!(target_ext, "exe" | "com" | "bat" | "cmd") {
            continue;
        }
        if lower_target.contains("\\uninstall")
            || lower_target.contains("\\unins")
            || lower_target.contains("\\update\\")
            || lower_target.contains("\\installer\\")
        {
            if !matches!(target_ext, "exe") {
                continue;
            }
            if lower_target.ends_with("\\uninstall.exe")
                || lower_target.ends_with("\\unins000.exe")
                || lower_target.ends_with("\\unins001.exe")
                || lower_target.ends_with("\\unins002.exe")
            {
                continue;
            }
        }
        let args_low = args.to_ascii_lowercase();
        if args_low.contains("uninstall")
            || args_low.contains(" -remove")
            || args_low.contains("/uninstall")
            || args_low.contains("\\unins")
        {
            continue;
        }
        if lower_target.ends_with("\\javacpl.exe")
            || lower_target.ends_with("\\officeplus-agent-bootstrapper.exe")
            || lower_target.ends_with("\\errorreporter.exe")
            || lower_target.ends_with("\\setlang.exe")
        {
            continue;
        }
        // Shells, interpreters and Explorer/Control shortcuts are command entry points, not
        // standalone applications. Their curated launchers already live in the pinned legacy table.
        let base = Path::new(&lower_target)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if matches!(
            base,
            "cmd.exe"
                | "powershell.exe"
                | "powershell_ise.exe"
                | "python.exe"
                | "pythonw.exe"
                | "wscript.exe"
                | "explorer.exe"
                | "control.exe"
        ) {
            continue;
        }
        if lower_target.contains("\\bugreporter\\")
            || (base == "ealauncher.exe" && args_low.contains("-recovery"))
            || base == "eaupdater.exe"
        {
            continue;
        }
        let kind = ItemKind::Exe;
        let id = exe_id(&target, &args);
        if !seen_ids.insert(id.clone()) {
            continue;
        }
        out.push(AppItem {
            id,
            kind,
            name,
            folder_id: String::new(),
            target,
            args,
            notes: String::new(),
            hidden: false,
            pinned: false,
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: if path.to_string_lossy().contains("ProgramData") {
                "所有用户开始菜单".into()
            } else {
                "当前用户开始菜单".into()
            },
        });
    }
    if com_ok {
        unsafe { CoUninitialize() };
    }
    (out, complete)
}

pub fn scan_start_menu_checked() -> Result<(Vec<AppItem>, bool), String> {
    let roots = default_start_menu_roots();
    if roots.is_empty() {
        return Err("找不到开始菜单目录".into());
    }
    Ok(scan_roots_checked(&roots))
}

pub fn scan_start_menu() -> Result<Vec<AppItem>, String> {
    scan_start_menu_checked().map(|(items, _)| items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_root_is_reported_as_partial_not_as_a_complete_empty_directory() {
        let missing = std::env::temp_dir().join("woodnote-does-not-exist-start-menu-root");
        let (items, complete) = scan_roots_checked(&[missing]);
        assert!(items.is_empty());
        assert!(!complete);
    }
}
