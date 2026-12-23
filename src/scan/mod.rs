pub mod deep;
pub mod portable;
pub mod registry;
pub mod start_menu;
pub mod steam;
pub mod store_apps;

use crate::model::AppItem;

#[derive(Clone, Debug, Default)]
pub struct SourceStatus {
    pub name: String,
    pub count: usize,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ScanBatch {
    pub live: Vec<AppItem>,
    /// Registry records are fed to merge_scan separately for pairing with launchables.
    pub records: Vec<crate::merge::RegistryRecord>,
    pub statuses: Vec<SourceStatus>,
}

pub fn clean_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch == '\t' || ch == '\n' || ch == '\r' {
            out.push(' ');
        } else if ch.is_control() {
            continue;
        } else {
            out.push(ch);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn looks_corrupt(input: &str) -> bool {
    let total = input.chars().count();
    if total == 0 {
        return true;
    }
    let bad = input
        .chars()
        .filter(|c| {
            *c == '\u{FFFD}'
                || ('\u{E000}'..='\u{F8FF}').contains(c)
                || ('\u{0000}'..='\u{001F}').contains(c)
        })
        .count();
    bad * 4 > total
}

pub fn is_noise_name(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    if n.is_empty() {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "uninstall",
        "unins",
        "uninst",
        "update",
        "updater",
        "update for",
        "hotfix",
        "security update",
        "setup",
        "installer",
        "install ",
        "repair",
        "modify",
        "remove ",
        "readme",
        "read me",
        "help",
        "documentation",
        "release notes",
        "license",
        "website",
        "homepage",
        "crash",
        "reinstall",
        "how to",
        "getting started",
        "activate ",
        "register ",
        "check for updates",
        "check for update",
        "about ",
        "user guide",
        "report a problem",
        "reset ",
        "repair ",
        "uninstalling",
        "modifying",
    ];
    if PREFIXES.iter().any(|p| n.starts_with(p)) {
        return true;
    }
    if n.ends_with("help")
        || n.ends_with("帮助")
        || n.ends_with("说明")
        || n.ends_with("手册")
        || n.ends_with("教程")
    {
        return true;
    }
    const CONTAINS: &[&str] = &[
        "uninstall",
        "卸载",
        "修复工具",
        "readme",
        "release notes",
        "crashreport",
        "crash handler",
        "crashhandler",
        "bug report",
        "help file",
        " help",
        "documentation",
        "support tool",
        "support center",
        "web site",
        "website",
        "homepage",
        "getting started",
        "user guide",
        "user manual",
        "how to ",
        "license key",
        "release notes",
        "online help",
        " updater",
        "安装向导",
        "安装程序",
        "setup wizard",
        " uninstaller",
        "恢复工具",
        "问题报告",
    ];
    if CONTAINS.iter().any(|p| n.contains(p)) {
        return true;
    }
    n.ends_with(" updater")
        || n.ends_with(" installer")
        || n.ends_with(" uninstaller")
        || n.ends_with(" recovery")
}

pub fn is_noise_exe(file_name: &str) -> bool {
    let n = file_name.to_lowercase();
    let stem = n.strip_suffix(".exe").unwrap_or(&n);
    if is_noise_name(stem) {
        return true;
    }
    const CONTAINS: &[&str] = &[
        "unins",
        "uninst",
        "updater",
        "update.exe",
        "setup",
        "installer",
        "installhelper",
        "repair",
        "crash",
        "report",
        "werfault",
        "helper",
        "service",
        "daemon",
        "broker",
        "launcher_update",
        "elevat",
        "elevate",
        "notification",
        "notifier",
        "telemetry",
        "diagnostic",
        "watchdog",
        "restart",
        "cleanup",
        "cleanmgr",
        "ngentask",
        "zeal",
        "vshost",
        "contextmenuhost",
        "browsersubprocess",
        "enableloopback",
        "qtwebengineprocess",
        "flclashcore",
        "ospprearm",
        "pdf2image",
        "vcredist",
        "dotnetfx",
        "dxsetup",
        "webview2setup",
        "pwahelper",
        "crashpad",
        "ccvideoplayer",
        "mliveccplayer",
        "qqminiapp",
        "qqlive",
        "txplatform",
        "tencentdl",
        "qqexternal",
        "timwp",
        "timsh",
        "auclt",
        "malauncher",
        "maupdat",
        "txupd",
        "jaccess",
        "jconsole",
        "jp2launcher",
        "javaws",
        "ssvagent",
        "javacpl",
    ];
    if CONTAINS.iter().any(|p| stem.contains(p)) {
        return true;
    }
    // Generic single-word helper names that are only ever useful inside their parent app.
    matches!(
        stem,
        "fr" | "convert" | "optimization" | "render" | "hydra" | "javaw" | "pythonw" | "python"
    )
}
