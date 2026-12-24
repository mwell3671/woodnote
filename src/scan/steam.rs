use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::merge::steam_id;
use crate::model::{AppItem, ItemKind};

use super::registry::read_hkcu_string;

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    S(String),
    Open,
    Close,
}

fn tokenize_vdf(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '/' {
            let mut look = chars.clone();
            look.next();
            if look.peek() == Some(&'/') {
                for ch in chars.by_ref() {
                    if ch == '\n' {
                        break;
                    }
                }
            } else {
                chars.next();
            }
        } else if c == '{' {
            chars.next();
            out.push(Tok::Open);
        } else if c == '}' {
            chars.next();
            out.push(Tok::Close);
        } else if c == '"' {
            chars.next();
            let mut s = String::new();
            while let Some(ch) = chars.next() {
                match ch {
                    '\\' => {
                        if let Some(&next) = chars.peek() {
                            if next == '\\' || next == '"' {
                                chars.next();
                                s.push(next);
                            } else {
                                s.push(ch);
                            }
                        } else {
                            s.push(ch);
                        }
                    }
                    '"' => break,
                    _ => s.push(ch),
                }
            }
            out.push(Tok::S(s));
        } else {
            let mut s = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() || ch == '{' || ch == '}' || ch == '"' {
                    break;
                }
                s.push(ch);
                chars.next();
            }
            if !s.is_empty() {
                out.push(Tok::S(s));
            }
        }
    }
    out
}

/// Parse `libraryfolders.vdf` (new and old formats) and return all library paths.
pub fn parse_library_paths(text: &str) -> Vec<String> {
    let toks = tokenize_vdf(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < toks.len() {
        if let (Tok::S(k), Tok::S(v)) = (&toks[i], &toks[i + 1]) {
            let kl = k.to_lowercase();
            let looks_path = v.contains(":\\") || v.contains(":/") || v.starts_with('/');
            if (kl == "path" || (kl.chars().all(|c| c.is_ascii_digit()) && looks_path))
                && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(v))
            {
                out.push(v.clone());
            }
        }
        i += 1;
    }
    out
}

fn parse_manifest(text: &str) -> HashMap<String, String> {
    let toks = tokenize_vdf(text);
    let mut map = HashMap::new();
    let mut i = 0;
    while i + 1 < toks.len() {
        if let (Tok::S(k), Tok::S(v)) = (&toks[i], &toks[i + 1]) {
            let key = k.to_ascii_lowercase();
            if matches!(
                key.as_str(),
                "appid" | "name" | "installdir" | "sizeondisk" | "buildid"
            ) {
                map.entry(key).or_insert_with(|| v.clone());
            }
        }
        i += 1;
    }
    map
}

pub fn find_steam_root() -> Option<PathBuf> {
    if let Some(p) = read_hkcu_string("Software\\Valve\\Steam", "SteamPath") {
        let pb = PathBuf::from(p.replace('/', "\\"));
        if pb.exists() {
            return Some(pb);
        }
    }
    let candidates = [
        std::env::var("ProgramFiles(x86)")
            .ok()
            .map(|p| PathBuf::from(p).join("Steam")),
        std::env::var("ProgramFiles")
            .ok()
            .map(|p| PathBuf::from(p).join("Steam")),
    ];
    candidates.into_iter().flatten().find(|p| p.exists())
}

pub fn library_paths(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.to_path_buf()];
    let vdf = root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(bytes) = fs::read(&vdf) {
        let text = String::from_utf8_lossy(&bytes);
        for p in parse_library_paths(&text) {
            let pb = PathBuf::from(p.replace("\\\\", "\\"));
            if !out.iter().any(|x| x == &pb) {
                out.push(pb);
            }
        }
    }
    out
}

pub fn appid_from_launch_target(target: &str) -> Option<&str> {
    let id = target.trim().strip_prefix("steam://rungameid/")?;
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
        Some(id)
    } else {
        None
    }
}

pub fn install_dir_in_libraries(libs: &[PathBuf], appid: &str) -> Option<PathBuf> {
    if appid.is_empty() || !appid.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    for lib in libs {
        let manifest = lib
            .join("steamapps")
            .join(format!("appmanifest_{appid}.acf"));
        let Ok(bytes) = fs::read(manifest) else {
            continue;
        };
        let map = parse_manifest(&String::from_utf8_lossy(&bytes));
        let Some(installdir) = map.get("installdir").filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let dir = lib.join("steamapps").join("common").join(installdir.trim());
        if dir.is_dir() {
            return Some(dir);
        }
    }
    None
}

pub fn current_install_dir(appid: &str) -> Option<PathBuf> {
    let root = find_steam_root()?;
    install_dir_in_libraries(&library_paths(&root), appid)
}

pub fn scan_steam() -> Result<Vec<AppItem>, String> {
    let Some(root) = find_steam_root() else {
        return Ok(Vec::new());
    };
    let libs = library_paths(&root);
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for lib in libs {
        let apps = lib.join("steamapps");
        let Ok(rd) = fs::read_dir(&apps) else {
            continue;
        };
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            let low = name.to_ascii_lowercase();
            if !(low.starts_with("appmanifest_") && low.ends_with(".acf")) {
                continue;
            }
            let Ok(bytes) = fs::read(ent.path()) else {
                continue;
            };
            let map = parse_manifest(&String::from_utf8_lossy(&bytes));
            let Some(appid) = map.get("appid").cloned() else {
                continue;
            };
            if appid.is_empty()
                || !appid.chars().all(|c| c.is_ascii_digit())
                || !seen.insert(appid.clone())
            {
                continue;
            }
            let display = map
                .get("name")
                .cloned()
                .unwrap_or_else(|| format!("Steam App {appid}"));
            let low_display = display.to_lowercase();
            if low_display.contains("steamworks common redistributable")
                || low_display.starts_with("proton ")
                || low_display.contains("steam linux runtime")
            {
                continue;
            }
            items.push(AppItem {
                id: steam_id(&appid),
                kind: ItemKind::Steam,
                name: super::clean_text(&display),
                folder_id: String::new(),
                target: format!("steam://rungameid/{appid}"),
                args: String::new(),
                notes: String::new(),
                hidden: false,
                pinned: false,
                folder_locked: false,
                status: "normal".into(),
                version: map.get("buildid").cloned().unwrap_or_default(),
                publisher: String::new(),
                source: format!("Steam 安装清单 {}", ent.file_name().to_string_lossy()),
            });
        }
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modern_and_old_library_vdf() {
        let modern = r#"
"libraryfolders"
{
    "0"
    {
        "path"        "C:\\Program Files (x86)\\Steam"
        "label"       ""
        "apps" { "228980" "123" }
    }
    "1"
    {
        "path"        "D:\\steam"
        "label"       "games"
    }
    "2"
    {
        "path"        "E:\\SteamLibrary"
    }
}
"#;
        let paths = parse_library_paths(modern);
        assert_eq!(
            paths,
            vec![
                r"C:\Program Files (x86)\Steam",
                r"D:\steam",
                r"E:\SteamLibrary"
            ]
        );

        let old =
            "\"LibraryFolders\"\n{\n \"TimeNextStatsReport\" \"123\"\n \"1\" \"D:\\\\oldlib\"\n}\n";
        assert_eq!(parse_library_paths(old), vec![r"D:\oldlib"]);
    }

    #[test]
    fn manifest_keys_are_extracted() {
        let m = r#"
"AppState"
{
 "appid" "730"
 "name" "Counter-Strike 2"
 "installdir" "Counter-Strike Global Offensive"
 "buildid" "1234"
 "sizeondisk" "999"
}
"#;
        let map = parse_manifest(m);
        assert_eq!(map.get("appid").unwrap(), "730");
        assert_eq!(map.get("name").unwrap(), "Counter-Strike 2");
        assert_eq!(
            map.get("installdir").unwrap(),
            "Counter-Strike Global Offensive"
        );
        assert_eq!(
            appid_from_launch_target("steam://rungameid/730"),
            Some("730")
        );
        assert_eq!(appid_from_launch_target("steam://open/library"), None);
    }

    #[test]
    fn install_dir_is_resolved_from_manifest_and_verified_on_disk() {
        let lib = std::env::temp_dir().join(format!(
            "woodnote_steam_dir_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let apps = lib.join("steamapps");
        let game = apps.join("common").join("Demo Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(
            apps.join("appmanifest_424242.acf"),
            "\"AppState\"\n{\n \"appid\" \"424242\"\n \"installdir\" \"Demo Game\"\n}\n",
        )
        .unwrap();
        assert_eq!(
            install_dir_in_libraries(std::slice::from_ref(&lib), "424242"),
            Some(game.clone())
        );
        assert_eq!(
            install_dir_in_libraries(std::slice::from_ref(&lib), "111111"),
            None
        );
        assert_eq!(
            install_dir_in_libraries(std::slice::from_ref(&lib), "424242x"),
            None
        );
        let _ = std::fs::remove_dir_all(&lib);
    }
}
