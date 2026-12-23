use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_DWORD, REG_EXPAND_SZ,
    REG_MULTI_SZ, REG_SZ, REG_VALUE_TYPE,
};

use crate::merge::RegistryRecord;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_key(root: HKEY, subkey: &str, wow: u32) -> Option<HKEY> {
    let w = to_wide(subkey);
    let mut out = HKEY::default();
    let flags = KEY_READ | windows::Win32::System::Registry::REG_SAM_FLAGS(wow);
    let err = unsafe { RegOpenKeyExW(root, PCWSTR(w.as_ptr()), Some(0), flags, &mut out) };
    if err.0 == 0 {
        Some(out)
    } else {
        None
    }
}

fn query_raw(h: HKEY, name: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
    let w = to_wide(name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut cb: u32 = 0;
    let err = unsafe {
        RegQueryValueExW(
            h,
            PCWSTR(w.as_ptr()),
            None,
            Some(&mut ty),
            None,
            Some(&mut cb),
        )
    };
    if err.0 != 0 || cb == 0 {
        return None;
    }
    let mut buf = vec![0u8; cb as usize + 2];
    let mut cb2 = buf.len() as u32;
    let err = unsafe {
        RegQueryValueExW(
            h,
            PCWSTR(w.as_ptr()),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr()),
            Some(&mut cb2),
        )
    };
    if err.0 != 0 {
        return None;
    }
    buf.truncate(cb2 as usize);
    Some((ty, buf))
}

fn utf16_bytes(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2 + 1);
    for ch in bytes.as_chunks::<2>().0 {
        units.push(u16::from_le_bytes(*ch));
    }
    while units.last() == Some(&0) {
        units.pop();
    }
    String::from_utf16_lossy(&units)
}

fn query_string(h: HKEY, name: &str) -> Option<String> {
    let (ty, buf) = query_raw(h, name)?;
    if ty == REG_SZ || ty == REG_EXPAND_SZ {
        let s = utf16_bytes(&buf);
        if ty == REG_EXPAND_SZ {
            Some(expand_env(&s))
        } else {
            Some(s)
        }
    } else if ty == REG_MULTI_SZ {
        Some(utf16_bytes(&buf).replace('\0', " "))
    } else {
        None
    }
}

fn query_dword_like(h: HKEY, name: &str) -> Option<u32> {
    let (ty, buf) = query_raw(h, name)?;
    if ty == REG_DWORD && buf.len() >= 4 {
        Some(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]))
    } else if ty == REG_SZ || ty == REG_EXPAND_SZ {
        utf16_bytes(&buf).trim().parse().ok()
    } else {
        None
    }
}

pub fn expand_env(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let name: String = chars[i + 1..i + 1 + end].iter().collect();
                if !name.is_empty() {
                    if let Ok(val) = std::env::var(&name) {
                        out.push_str(&val);
                        i = i + end + 2;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn read_hkcu_string(subkey: &str, value: &str) -> Option<String> {
    let h = open_key(HKEY_CURRENT_USER, subkey, KEY_WOW64_64KEY.0)?;
    let r = query_string(h, value);
    unsafe {
        let _ = RegCloseKey(h);
    }
    r
}

fn enum_subkeys(h: HKEY) -> Vec<String> {
    let mut out = Vec::new();
    let mut idx = 0u32;
    let mut buf = vec![0u16; 512];
    loop {
        let mut len = buf.len() as u32;
        let err = unsafe {
            RegEnumKeyExW(
                h,
                idx,
                Some(windows::core::PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if err.0 == 259 {
            break; // ERROR_NO_MORE_ITEMS
        }
        if err.0 != 0 {
            if err.0 == 234 {
                buf.resize(buf.len() * 2, 0);
                continue;
            }
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
        idx += 1;
    }
    out
}

fn clean_value(s: String) -> String {
    let filtered: String = s
        .chars()
        .filter(|c| *c != '\0' && (!c.is_control() || matches!(c, '\t' | '\n' | '\r')))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    // A few broken installers store uninitialised bytes after the real UTF-16 name. Truncate at
    // the first clearly corrupt marker instead of showing mojibake in the ledger.
    let mut out = String::new();
    let mut has_cjk = false;
    for c in filtered.chars() {
        let cjk = ('\u{3400}'..='\u{9FFF}').contains(&c);
        let pua = ('\u{E000}'..='\u{F8FF}').contains(&c) || c == '\u{FFFD}';
        let hangul = ('\u{AC00}'..='\u{D7AF}').contains(&c)
            || ('\u{1100}'..='\u{11FF}').contains(&c)
            || ('\u{3130}'..='\u{318F}').contains(&c);
        let noncharacter = ('\u{FDD0}'..='\u{FDEF}').contains(&c)
            || c == '\u{FEFF}'
            || ('\u{FFF0}'..='\u{FFFF}').contains(&c);
        if pua || noncharacter || (has_cjk && hangul) {
            break;
        }
        if cjk {
            has_cjk = true;
        }
        out.push(c);
    }
    let trimmed = out
        .trim_end_matches(|c: char| {
            c.is_whitespace() || matches!(c, ':' | '：' | '-' | '—' | '·' | ',' | '，' | ';' | '；')
        })
        .to_string();
    let low = trimmed.to_lowercase();
    for suffix in [" (remove only)", " (64-bit)", " (x64)"] {
        if low.ends_with(suffix) {
            return trimmed[..trimmed.len() - suffix.len()].trim().to_string();
        }
    }
    trimmed
}

fn looks_like_component(name: &str) -> bool {
    let n = name.to_lowercase();
    const KEYS: &[&str] = &[
        "redistributable",
        "runtime",
        "语言包",
        "language pack",
        "driver",
        "驱动",
        "physx",
        " sdk",
        "sdk ",
        "system clr types",
        "application compatibility",
        "update health",
        "anti-cheat",
        "anticheat",
        "service",
        "hotplug controller",
        "lighting effect add-on",
        "vcable",
        "virtual audio cable",
        "frameview",
        " steamworks common",
        "shared framework",
        "webview support",
        "openal",
        "winfsp",
        "visual basic for application",
        "qqmail plugin",
        "officeaddinsetup",
        "mountpluginsetup",
        "editorfonts",
        "audio software",
        "smart display control",
    ];
    KEYS.iter().any(|k| n.contains(k))
}

/// Extract the folder containing an uninstall executable from a registry command line.
pub fn dir_from_command(command: &str) -> Option<String> {
    let s = command.trim();
    if s.is_empty() {
        return None;
    }
    let exe = if let Some(rest) = s.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        s.split_whitespace().next().unwrap_or("")
    };
    if exe.is_empty() || exe.to_ascii_lowercase().contains("msiexec") {
        return None;
    }
    let p = std::path::Path::new(exe);
    let lower = exe.to_ascii_lowercase();
    if !lower.ends_with(".exe") {
        return None;
    }
    p.parent()
        .map(|d| d.to_string_lossy().to_string())
        .filter(|d| d.len() > 3)
}

fn should_skip(name: &str, release_type: &str, parent: &str, _has_parent_display: bool) -> bool {
    if !parent.trim().is_empty() {
        return true;
    }
    let rt = release_type.to_lowercase();
    if !rt.is_empty() {
        return true;
    }
    let n = name.trim().to_lowercase();
    for p in [
        "update for ",
        "security update",
        "hotfix for ",
        "hotfix (",
        "kb",
    ] {
        if n.starts_with(p) {
            if p == "kb" {
                if n.chars()
                    .nth(2)
                    .map(|c| c.is_ascii_digit())
                    .unwrap_or(false)
                {
                    return true;
                }
            } else {
                return true;
            }
        }
    }
    n.contains("security update for") || n.contains("hotfix for ")
}

pub fn scan_registry() -> Vec<RegistryRecord> {
    let machine_roots = [
        ("HKLM", HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY.0),
        ("HKLM32", HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY.0),
        ("HKCU", HKEY_CURRENT_USER, KEY_WOW64_64KEY.0),
    ];
    let sub = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut out = Vec::new();
    let mut seen_keys = std::collections::HashSet::new();
    for (label, root, wow) in machine_roots {
        let Some(hu) = open_key(root, sub, wow) else {
            continue;
        };
        for child in enum_subkeys(hu) {
            let Some(hk) = open_key(hu, &child, wow) else {
                continue;
            };
            let name = query_string(hk, "DisplayName").unwrap_or_default();
            let version = query_string(hk, "DisplayVersion").unwrap_or_default();
            let publisher = query_string(hk, "Publisher").unwrap_or_default();
            let mut install_location = query_string(hk, "InstallLocation").unwrap_or_default();
            if install_location.trim().is_empty() {
                // MSI installers often leave InstallLocation empty. The uninstall command still
                // points into the product folder and gives us a useful folder to open / exclude.
                if let Some(uninstall) = query_string(hk, "UninstallString") {
                    if let Some(dir) = dir_from_command(&uninstall) {
                        install_location = dir;
                    }
                }
            }
            let display_icon = query_string(hk, "DisplayIcon").unwrap_or_default();
            let parent = query_string(hk, "ParentKeyName").unwrap_or_default();
            let has_parent_display = query_dword_like(hk, "ParentDisplayName").is_some()
                || query_string(hk, "ParentDisplayName").is_some();
            let release_type = query_string(hk, "ReleaseType").unwrap_or_default();
            let sys_flag = query_dword_like(hk, "SystemComponent").unwrap_or(0) != 0;
            unsafe {
                let _ = RegCloseKey(hk);
            }
            let name = clean_value(name);
            if name.is_empty() || name.chars().count() > 160 {
                continue;
            }
            let corrupt = name
                .chars()
                .filter(|c| *c == '\u{FFFD}' || ('\u{E000}'..='\u{F8FF}').contains(c))
                .count();
            if corrupt * 4 > name.chars().count() {
                continue;
            }
            if should_skip(&name, &release_type, &parent, has_parent_display) {
                continue;
            }
            let sys = sys_flag || looks_like_component(&name);
            let key = format!("{label}\\{sub}\\{child}");
            if !seen_keys.insert(key.to_lowercase()) {
                continue;
            }
            out.push(RegistryRecord {
                key,
                name,
                version: clean_value(version).chars().take(64).collect(),
                publisher: clean_value(publisher).chars().take(120).collect(),
                install_location: expand_env(install_location.trim()),
                display_icon: expand_env(display_icon.trim()),
                system_component: sys,
            });
        }
        unsafe {
            let _ = RegCloseKey(hu);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_expansion_is_bounded() {
        assert_eq!(
            expand_env(r"%SystemRoot%\System32"),
            format!(
                r"{}\System32",
                std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())
            )
        );
        assert_eq!(expand_env("100% done"), "100% done");
    }

    #[test]
    fn filters_updates_and_parent_entries() {
        assert!(should_skip("Security Update for Windows", "", "", false));
        assert!(should_skip("Update for Microsoft Office", "", "", false));
        assert!(should_skip("KB5031234", "", "", false));
        assert!(should_skip("Normal App", "Update", "", false));
        assert!(should_skip("Normal App", "", "ParentKey", false));
        assert!(!should_skip("OBS Studio", "", "", false));
        assert!(!should_skip("KBSomeApp", "", "", false));
    }
}
