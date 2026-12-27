use crate::merge::steam_appid_from_item;
use crate::model::AppItem;

/// Curated, offline identities for common Windows and Chinese desktop software.
/// Matching is deliberately explicit: names, executable stems, store families,
/// or Steam AppIDs. Unknown software never gets a category from this module.
const BY_NAME: &[(&str, &[&str])] = &[
    (
        "cat01",
        &[
            "access",
            "access 2024",
            "chatgpt",
            "microsoft to do",
            "outlook new",
            "pdf x",
            "pdfpatcher",
            "power automate",
            "tuanjie cowork",
            "workbuddy",
            "便笺",
            "幕布",
            "千问办公",
            "知云文献翻译",
            "spreadsheet compare",
        ],
    ),
    (
        "cat02",
        &[
            "application verifier",
            "antigravity",
            "dsh-blackout",
            "deepseek harness",
            "gpuview",
            "holovoice",
            "idle python",
            "spyder",
            "tuanjie",
            "vrchat creator companion",
            "windows app cert kit",
            "windows performance analyzer",
            "windows performance recorder",
            "windows powershell ise",
            "anaconda prompt",
            "anaconda powershell prompt",
            "developer command prompt for vs",
            "developer powershell for vs",
            "x64 native tools command prompt for vs",
            "unity",
        ],
    ),
    (
        "cat03",
        &["bambu studio", "layout", "openscad", "迅捷图片转换器"],
    ),
    (
        "cat04",
        &[
            "atrust",
            "easyconnect",
            "internet explorer",
            "kook",
            "onedrive",
            "roxy browser",
            "uu加速器",
            "watt toolkit",
        ],
    ),
    (
        "cat05",
        &[
            "flash中心",
            "microsoft clipchamp",
            "clipchamp",
            "microsoft 资讯",
            "windows media player",
            "windows media player legacy",
            "媒体播放器",
            "电影和电视",
            "录音机",
            "相机",
            "照片",
            "obs studio",
        ],
    ),
    (
        "cat06",
        &[
            "game bar",
            "losslessscaling",
            "meta horizon link",
            "meta horizon",
            "murbongcrosshair",
            "paradox launcher",
            "solitaire",
            "solitaire & casual games",
            "siglusengine steam",
            "骑马与砍杀",
            "网易发烧游戏",
            "发烧游戏",
            "我的世界启动器",
            "我的世界",
            "植物大战僵尸",
            "phoenixrc",
        ],
    ),
    (
        "cat07",
        &[
            "7.1 surround sound",
            "argus",
            "armoury crate",
            "aura creator",
            "batteryhub",
            "breezip",
            "dolby access",
            "rapture3d",
            "spacedesk driver console",
            "spacedesk",
            "windowtop",
            "解压 decompress",
            "onboard memory manager",
            "罗技 oom",
            "logitech g hub",
            "图吧工具箱",
        ],
    ),
    (
        "cat08",
        &[
            "advanced zip password recovery",
            "本地安全策略",
            "geek uninstaller",
        ],
    ),
    (
        "cat09",
        &[
            "iscsi 发起程序",
            "入门",
            "单击以执行",
            "microsoft family 家庭安全",
            "microsoft family",
            "odbc 数据源 32 位",
            "odbc 数据源 64 位",
            "windows 备份",
            "windows 内存诊断",
            "步骤记录器",
            "反馈中心",
            "恢复驱动器",
            "获取帮助",
            "截图工具",
            "控制面板",
            "快速助手",
            "实时字幕",
            "文件资源管理器",
            "语音访问",
            "运行",
            "注册表编辑器",
            "组件服务",
            "远程桌面连接",
            "remote desktop connection",
        ],
    ),
];

const BY_EXE: &[(&str, &[&str])] = &[
    (
        "cat01",
        &["msaccess", "winword", "powerpnt", "pdfpatcher", "pdfx"],
    ),
    (
        "cat02",
        &[
            "appverif",
            "antigravity",
            "deepseek harness",
            "gpuview",
            "idle",
            "spyder",
            "tuanjie",
            "creatorcompanion",
            "appcertui",
            "wpa",
            "wprui",
            "powershell_ise",
            "unity",
            "unityhub",
        ],
    ),
    ("cat03", &["bambu-studio", "layout", "openscad"]),
    (
        "cat04",
        &[
            "atrust",
            "atrusttray",
            "easyconnect",
            "sangforcsclient",
            "iexplore",
            "kook",
            "onedrive",
        ],
    ),
    (
        "cat05",
        &["flashcenter", "wmplayer", "obs64", "obs32", "obs"],
    ),
    (
        "cat06",
        &[
            "losslessscaling",
            "gamebar",
            "xboxgamingoverlay",
            "paradox launcher",
            "fevergameslauncher",
            "pvzhe-launcher",
        ],
    ),
    (
        "cat07",
        &[
            "rzappengine",
            "armoury crate",
            "batteryhub",
            "spacedeskconsole",
            "oom",
            "lghub_system_tray",
            "图吧工具箱2026",
        ],
    ),
    ("cat08", &["azpr", "geek"]),
    (
        "cat09",
        &[
            "iscsicpl",
            "odbcad32",
            "mdsched",
            "psr",
            "recoverydrive",
            "livecaptions",
            "voiceaccess",
            "regedit",
            "comexp",
            "mstsc",
        ],
    ),
];

/// Package-family prefixes are lower-case. `windows.immersivecontrolpanel` and
/// other Microsoft built-ins already have aliases in the general classifier.
const BY_AUMID: &[(&str, &[&str])] = &[
    ("cat04", &["com.roxybrowser.app"]),
    (
        "cat05",
        &[
            "microsoft.bingnews_",
            "clipchamp.clipchamp_",
            "microsoft.zunemusic_",
            "microsoft.zunevideo_",
            "microsoft.windowssoundrecorder_",
            "microsoft.windowscamera_",
            "microsoft.onedrive.photos_",
        ],
    ),
    (
        "cat06",
        &[
            "microsoft.xboxgamingoverlay_",
            "microsoft.microsoftsolitairecollection_",
        ],
    ),
    (
        "cat07",
        &[
            "b9eced6f.armourycrate_",
            "b9eced6f.auracreator_",
            "3138awezip.awezip_",
            "dolbylaboratories.dolbyaccess_",
            "25571bigilsoft.windowtop_",
            "63575stdlib.decompress_",
        ],
    ),
    (
        "cat09",
        &[
            "microsoftcorporationii.microsoftfamily_",
            "microsoft.windowsfeedbackhub_",
            "microsoft.gethelp_",
            "microsoft.screensketch_",
            "microsoft.windows.controlpanel",
            "microsoftcorporationii.quickassist_",
            "microsoft.windows.explorer",
            "microsoft.windows.shell.rundialog",
            "microsoftwindows.client.cbs_cw5n1h2txyewy!webexperiencehost",
            "microsoftwindows.client.coreai_cw5n1h2txyewy!clicktodoapp",
        ],
    ),
];

/// Steam also distributes applications that are not games.
const BY_STEAM_APPID: &[(&str, &[&str])] = &[
    ("cat05", &["1905180"]),
    ("cat07", &["431960"]),
];

fn normalize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut gap = false;
    for ch in input.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() || ch == '+' || ch == '#' {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(ch);
        } else if !out.is_empty() {
            gap = true;
        }
    }
    out
}

fn name_matches(name: &str, alias: &str) -> bool {
    let alias = normalize(alias);
    if alias.is_empty() {
        return false;
    }
    if name == alias {
        return true;
    }
    if alias.is_ascii() || alias.chars().count() < 4 {
        return name
            .strip_prefix(&alias)
            .is_some_and(|rest| rest.starts_with(' '));
    }
    name.starts_with(&alias)
}

fn exe_matches(item: &AppItem, alias: &str) -> bool {
    let target = item.target.trim().trim_matches('"');
    let file = target.rsplit(['\\', '/']).next().unwrap_or(target);
    let lower = file.to_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    normalize(stem) == normalize(alias)
}

pub(crate) fn lookup(item: &AppItem) -> Option<&'static str> {
    if let Some(appid) = steam_appid_from_item(item) {
        for (category, ids) in BY_STEAM_APPID {
            if ids.contains(&appid.as_str()) {
                return Some(category);
            }
        }
    }
    let raw_target = item.target.trim().trim_matches('"').to_ascii_lowercase();
    for (category, prefixes) in BY_AUMID {
        if prefixes.iter().any(|p| raw_target.starts_with(p)) {
            return Some(category);
        }
    }
    for (category, stems) in BY_EXE {
        if stems.iter().any(|stem| exe_matches(item, stem)) {
            return Some(category);
        }
    }
    let name = normalize(&item.name);
    for (category, aliases) in BY_NAME {
        if aliases.iter().any(|alias| name_matches(&name, alias)) {
            return Some(category);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ItemKind;

    fn item(kind: ItemKind, name: &str, target: &str, publisher: &str) -> AppItem {
        AppItem {
            id: format!("test:{name}"),
            kind,
            name: name.into(),
            folder_id: String::new(),
            target: target.into(),
            args: String::new(),
            notes: String::new(),
            hidden: false,
            pinned: false,
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: publisher.into(),
            source: "test".into(),
        }
    }

    #[test]
    fn aumid_prefixes_are_lowercase_and_photo_family_matches() {
        for (category, prefixes) in BY_AUMID {
            for prefix in *prefixes {
                assert_eq!(
                    *prefix,
                    prefix.to_ascii_lowercase(),
                    "{category} AUMID prefix must be lowercase"
                );
            }
        }
        let photo = item(
            ItemKind::StoreApp,
            "照片 1.0",
            "Microsoft.OneDrive.Photos_8wekyb3d8bbwe!OneDrive.App",
            "",
        );
        assert_eq!(lookup(&photo), Some("cat05"));
    }

    #[test]
    fn short_chinese_aliases_accept_space_version_but_not_glued_words() {
        let mubu = item(
            ItemKind::Exe,
            "幕布 5.0.2",
            r"D:\幕布\Mubu\Mubu.exe",
            "mubu.com",
        );
        assert_eq!(lookup(&mubu), Some("cat01"));
        let recovery = item(
            ItemKind::Exe,
            "照片恢复工具",
            r"D:\Apps\recover.exe",
            "",
        );
        assert_eq!(lookup(&recovery), None);
        let runtime = item(ItemKind::Exe, "运行库修复", r"D:\Apps\fix.exe", "");
        assert_eq!(lookup(&runtime), None);
    }

    #[test]
    fn curated_entries_cover_new_apps_and_windows_components() {
        let antigravity = item(
            ItemKind::Exe,
            "Antigravity",
            r"C:\Users\me\AppData\Local\Programs\antigravity\Antigravity.exe",
            "Google",
        );
        assert_eq!(lookup(&antigravity), Some("cat02"));
        let click = item(
            ItemKind::StoreApp,
            "单击以执行",
            "MicrosoftWindows.Client.CoreAI_cw5n1h2txyewy!ClickToDoApp",
            "",
        );
        assert_eq!(lookup(&click), Some("cat09"));
        let welcome = item(
            ItemKind::StoreApp,
            "入门",
            "MicrosoftWindows.Client.CBS_cw5n1h2txyewy!WebExperienceHost",
            "",
        );
        assert_eq!(lookup(&welcome), Some("cat09"));
        let wallpaper = item(
            ItemKind::Steam,
            "Wallpaper Engine",
            "steam://rungameid/431960",
            "Wallpaper Engine Team",
        );
        assert_eq!(lookup(&wallpaper), Some("cat07"));
        let unknown_bootstrap = item(
            ItemKind::Exe,
            "Bootstrapper",
            r"D:\Apps\bootstrapper-v2.exe",
            "",
        );
        assert_eq!(lookup(&unknown_bootstrap), None);
        let paradox = item(
            ItemKind::Exe,
            "Paradox Launcher v2",
            r"C:\Users\me\AppData\Local\Programs\Paradox Interactive\launcher\bootstrapper-v2.exe",
            "Paradox Interactive",
        );
        assert_eq!(lookup(&paradox), Some("cat06"));
    }
}
