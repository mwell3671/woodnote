use std::path::{Path, PathBuf};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{GlobalFree, HANDLE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, IApplicationActivationManager, ShellExecuteW, AO_NONE,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::model::{AppItem, ItemKind};
use crate::scan::registry::expand_env;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn shell_execute(file: &str, params: Option<&str>, dir: Option<&str>) -> Result<(), String> {
    let wf = wide(file);
    let wp = params.map(wide);
    let wd = dir.map(wide);
    let verb = wide("open");
    let ret = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(wf.as_ptr()),
            wp.as_ref()
                .map(|v| PCWSTR(v.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            wd.as_ref()
                .map(|v| PCWSTR(v.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            SW_SHOWNORMAL,
        )
    };
    let code = ret.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!("Windows 无法启动它（ShellExecute 错误码 {code}）"))
    }
}

fn activate_store_app(aumid: &str) -> Result<(), String> {
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| -> Result<(), String> {
            let mgr: IApplicationActivationManager =
                CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
                    .map_err(|e| format!("无法连接应用激活服务：{e}"))?;
            let w = wide(aumid);
            mgr.ActivateApplication(PCWSTR(w.as_ptr()), PCWSTR::null(), AO_NONE)
                .map_err(|e| format!("应用激活失败：{e}"))?;
            Ok(())
        })();
        if initialized {
            CoUninitialize();
        }
        match result {
            Ok(()) => Ok(()),
            Err(_) => shell_execute(&format!("shell:AppsFolder\\{aumid}"), None, None),
        }
    }
}

pub fn launch(item: &AppItem) -> Result<(), String> {
    if item.kind == ItemKind::Other {
        return open_location(item);
    }
    let target = expand_env(item.target.trim().trim_matches('"'));
    if target.trim().is_empty() {
        return Err("这个条目没有可用的启动目标".into());
    }
    match item.kind {
        ItemKind::StoreApp => activate_store_app(&target),
        ItemKind::Steam => shell_execute(&target, None, None),
        ItemKind::Shortcut
            if target.contains("://") || target.to_ascii_lowercase().starts_with("mailto:") =>
        {
            shell_execute(&target, None, None)
        }
        _ => {
            let args = expand_env(item.args.trim());
            let dir = Path::new(&target)
                .parent()
                .filter(|p| p.exists())
                .map(|p| p.to_string_lossy().to_string());
            shell_execute(
                &target,
                if args.is_empty() {
                    None
                } else {
                    Some(args.as_str())
                },
                dir.as_deref(),
            )
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocationKind {
    File,
    Directory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileLocation {
    pub path: PathBuf,
    pub kind: LocationKind,
}

impl FileLocation {
    pub fn path_text(&self) -> String {
        self.path.to_string_lossy().to_string()
    }
}

/// Resolve only a location that actually exists as a file or directory. Store AUMIDs, Steam
/// launch URIs, URL shortcuts and guesses are never turned into fake filesystem paths.
pub fn file_location(item: &AppItem) -> Option<FileLocation> {
    if item.kind == ItemKind::StoreApp {
        return None;
    }
    if item.kind == ItemKind::Steam {
        let appid = crate::scan::steam::appid_from_launch_target(&item.target)?;
        let dir = crate::scan::steam::current_install_dir(appid)?;
        return dir.is_dir().then_some(FileLocation {
            path: dir,
            kind: LocationKind::Directory,
        });
    }
    let t = expand_env(item.target.trim().trim_matches('"'));
    let low = t.to_ascii_lowercase();
    if t.is_empty() || t.contains("://") || low.starts_with("mailto:") || low.starts_with("shell:")
    {
        return None;
    }
    let path = PathBuf::from(&t);
    if path.is_file() {
        Some(FileLocation {
            path,
            kind: LocationKind::File,
        })
    } else if path.is_dir() {
        Some(FileLocation {
            path,
            kind: LocationKind::Directory,
        })
    } else {
        None
    }
}

pub fn open_in_explorer(item: &AppItem) -> Result<(), String> {
    let Some(loc) = file_location(item) else {
        return Err("这个条目没有可打开的本地文件或文件夹".into());
    };
    match loc.kind {
        LocationKind::File => shell_execute(
            "explorer.exe",
            Some(&format!("/select,\"{}\"", loc.path_text())),
            None,
        ),
        LocationKind::Directory => shell_execute(&loc.path_text(), None, None),
    }
}

pub fn copy_location_text(item: &AppItem) -> Result<(LocationKind, String), String> {
    let Some(loc) = file_location(item) else {
        return Err("这个条目没有可复制的本地文件或文件夹".into());
    };
    let text = loc.path_text();
    copy_unicode_text(&text)?;
    Ok((loc.kind, text))
}

pub fn copy_unicode_text(text: &str) -> Result<(), String> {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = units.len() * std::mem::size_of::<u16>();
    unsafe {
        let mut opened = false;
        for attempt in 0..5 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            if attempt < 4 {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        if !opened {
            return Err("无法打开剪贴板（正被其他程序占用），请稍后再试".into());
        }
        let outcome = (|| -> Result<(), String> {
            EmptyClipboard().map_err(|e| format!("无法清空剪贴板：{e}"))?;
            let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes)
                .map_err(|e| format!("无法分配剪贴板内存：{e}"))?;
            let ptr = GlobalLock(hmem);
            if ptr.is_null() {
                let _ = GlobalFree(Some(hmem));
                return Err("无法锁定剪贴板内存".into());
            }
            std::ptr::copy_nonoverlapping(units.as_ptr() as *const u8, ptr as *mut u8, bytes);
            let _ = GlobalUnlock(hmem);
            if let Err(e) = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(hmem.0))) {
                let _ = GlobalFree(Some(hmem));
                return Err(format!("无法写入剪贴板：{e}"));
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        outcome
    }
}

pub fn open_location(item: &AppItem) -> Result<(), String> {
    if let Some(loc) = file_location(item) {
        return match loc.kind {
            LocationKind::File => shell_execute(
                "explorer.exe",
                Some(&format!("/select,\"{}\"", loc.path_text())),
                None,
            ),
            LocationKind::Directory => shell_execute(&loc.path_text(), None, None),
        };
    }
    if item.kind == ItemKind::Other {
        return open_system_apps_settings();
    }
    Err("这个条目没有可直接打开的文件位置".into())
}

pub fn open_system_apps_settings() -> Result<(), String> {
    shell_execute("ms-settings:installed-apps", None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_strings_are_nul_terminated() {
        let w = wide("你好abc");
        assert_eq!(*w.last().unwrap(), 0);
        assert_eq!(w.len(), 6);
    }

    fn item(kind: ItemKind, target: &str) -> AppItem {
        AppItem {
            id: "x".into(),
            kind,
            name: "X".into(),
            folder_id: "cat01".into(),
            target: target.into(),
            args: String::new(),
            notes: String::new(),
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
    fn file_location_only_accepts_real_files_and_directories() {
        let base = std::env::temp_dir().join(format!(
            "woodnote_launch_loc_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = base.join("folder with space");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Demo App.exe");
        std::fs::write(&file, b"MZ").unwrap();
        let file_target = format!("\"{}\"", file.display());
        let f = file_location(&item(ItemKind::Exe, &file_target)).unwrap();
        assert_eq!(f.kind, LocationKind::File);
        assert_eq!(f.path, file);
        let d = file_location(&item(ItemKind::Other, &dir.to_string_lossy())).unwrap();
        assert_eq!(d.kind, LocationKind::Directory);
        assert!(file_location(&item(ItemKind::StoreApp, "Microsoft.Demo_123!App")).is_none());
        assert!(file_location(&item(
            ItemKind::Steam,
            "steam://rungameid/999999999999999999"
        ))
        .is_none());
        assert!(file_location(&item(ItemKind::Shortcut, "https://example.invalid/x")).is_none());
        assert!(file_location(&item(
            ItemKind::Exe,
            &base.join("missing.exe").to_string_lossy()
        ))
        .is_none());
        let _ = std::fs::remove_dir_all(&base);
    }
}
