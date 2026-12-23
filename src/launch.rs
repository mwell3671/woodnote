use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
};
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

pub fn open_location(item: &AppItem) -> Result<(), String> {
    if item.kind == ItemKind::Other || item.target.trim().is_empty() {
        let t = expand_env(item.target.trim().trim_matches('"'));
        if !t.is_empty() {
            let p = Path::new(&t);
            if p.is_dir() {
                return shell_execute(&t, None, None);
            }
            if p.exists() {
                return shell_execute("explorer.exe", Some(&format!("/select,\"{}\"", t)), None);
            }
        }
        return shell_execute("ms-settings:installed-apps", None, None);
    }
    if matches!(item.kind, ItemKind::StoreApp | ItemKind::Steam) {
        return item_kind_no_location(item);
    }
    let t = expand_env(item.target.trim().trim_matches('"'));
    let p = Path::new(&t);
    if p.exists() {
        shell_execute("explorer.exe", Some(&format!("/select,\"{}\"", t)), None)
    } else if let Some(parent) = p.parent() {
        if parent.exists() {
            shell_execute(&parent.to_string_lossy(), None, None)
        } else {
            Err("目标位置已不存在".into())
        }
    } else {
        Err("这个条目没有文件位置".into())
    }
}

fn item_kind_no_location(_item: &AppItem) -> Result<(), String> {
    Err("商店应用和 Steam 游戏没有可直接打开的文件位置".into())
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
}
