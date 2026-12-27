use crate::catalog::Catalog;
use crate::folders::{FolderTree, F_INBOX};
use crate::model::{AppItem, ItemKind};

const CAT_OFFICE: &str = "cat01";
const CAT_DEV: &str = "cat02";
const CAT_DESIGN: &str = "cat03";
const CAT_NETWORK: &str = "cat04";
const CAT_MEDIA: &str = "cat05";
const CAT_GAMES: &str = "cat06";
const CAT_SYSTEM: &str = "cat07";
const CAT_SECURITY: &str = "cat08";
const CAT_BUILTIN: &str = "cat09";

const CATEGORIES: [&str; 9] = [
    CAT_OFFICE,
    CAT_DEV,
    CAT_DESIGN,
    CAT_NETWORK,
    CAT_MEDIA,
    CAT_GAMES,
    CAT_SYSTEM,
    CAT_SECURITY,
    CAT_BUILTIN,
];

const MIN_SCORE: u16 = 70;
const MIN_MARGIN: u16 = 30;

type Terms = &'static [(&'static str, &'static [&'static str])];

/// Exact normalized display names. Short built-in names belong here so "照片"
/// cannot steal "照片恢复工具", and "Notepad++" cannot collide with Notepad.
const NAME_EXACT: Terms = &[
    (
        CAT_OFFICE,
        &[
            "word",
            "excel",
            "powerpoint",
            "onenote",
            "wps文字",
            "wps表格",
            "wps演示",
            "wps pdf",
            "wps office",
            "kingsoft office",
            "typora",
            "obsidian",
            "notion",
            "logseq",
            "evernote",
            "印象笔记",
            "有道云笔记",
            "zotero",
            "endnote",
            "mendeley",
            "calibre",
            "anki",
            "欧路词典",
            "eudic",
            "有道词典",
            "金山词霸",
            "xmind",
            "mindmaster",
            "百度翻译",
            "deepl",
        ],
    ),
    (
        CAT_DEV,
        &[
            "code",
            "vscode",
            "visual studio code",
            "visual studio",
            "intellij idea",
            "intellij",
            "pycharm",
            "webstorm",
            "clion",
            "goland",
            "rider",
            "rustrover",
            "datagrip",
            "phpstorm",
            "android studio",
            "arduino ide",
            "dev-c++",
            "codeblocks",
            "eclipse",
            "sublime text",
            "notepad++",
            "vim",
            "neovim",
            "emacs",
            "git bash",
            "git gui",
            "github desktop",
            "gitkraken",
            "sourcetree",
            "docker desktop",
            "postman",
            "apifox",
            "insomnia",
            "dbeaver",
            "navicat",
            "rstudio",
            "matlab",
            "anaconda navigator",
            "jupyter notebook",
            "jupyterlab",
        ],
    ),
    (
        CAT_DESIGN,
        &[
            "photoshop",
            "illustrator",
            "indesign",
            "lightroom",
            "lightroom classic",
            "adobe photoshop",
            "adobe illustrator",
            "adobe indesign",
            "blender",
            "autocad",
            "3ds max",
            "autodesk 3ds max",
            "maya",
            "autodesk maya",
            "cinema 4d",
            "zbrush",
            "krita",
            "gimp",
            "inkscape",
            "paint.net",
            "figma",
            "sketch",
            "sketchup",
            "canva",
            "coreldraw",
            "clip studio paint",
            "优动漫",
            "paint tool sai",
            "sai",
            "solidworks",
            "rhino",
            "rhinoceros",
            "unity",
            "unity hub",
            "godot",
            "axure rp",
            "墨刀",
            "即时设计",
            "稿定设计",
            "美图秀秀",
            "可画",
        ],
    ),
    (
        CAT_NETWORK,
        &[
            "chrome",
            "google chrome",
            "microsoft edge",
            "edge",
            "firefox",
            "mozilla firefox",
            "brave",
            "opera",
            "opera gx",
            "vivaldi",
            "arc",
            "tor browser",
            "chromium",
            "qq",
            "tim",
            "微信",
            "wechat",
            "weixin",
            "企业微信",
            "wecom",
            "钉钉",
            "dingtalk",
            "飞书",
            "feishu",
            "lark",
            "telegram",
            "discord",
            "slack",
            "whatsapp",
            "signal",
            "skype",
            "zoom",
            "zoom workplace",
            "腾讯会议",
            "tencent meeting",
            "voov meeting",
            "microsoft teams",
            "teams",
            "thunderbird",
            "foxmail",
            "outlook",
            "clash",
            "clash verge",
            "clash verge rev",
            "clash party",
            "flclash",
            "mihomo party",
            "v2rayn",
            "v2ray",
            "nekoray",
            "nekobox",
            "sing-box",
            "wireguard",
            "openvpn",
            "tailscale",
            "zerotier",
            "proxifier",
            "internet download manager",
            "idm",
            "qbittorrent",
            "utorrent",
            "bitcomet",
            "比特彗星",
            "迅雷",
            "thunder",
            "百度网盘",
            "阿里云盘",
            "夸克网盘",
            "pikpak",
            "115网盘",
            "motrix",
            "向日葵",
            "sunlogin",
            "todesk",
            "teamviewer",
            "anydesk",
            "parsec",
            "rustdesk",
            "microsoft remote desktop",
            "远程桌面连接",
            "putty",
            "mobaxterm",
            "xshell",
            "xftp",
            "finalshell",
            "termius",
            "filezilla",
            "winscp",
            "网易邮箱大师",
            "qq邮箱",
            "阿里旺旺",
            "360安全浏览器",
            "360极速浏览器",
            "qq浏览器",
            "搜狗浏览器",
            "uc浏览器",
            "夸克",
            "夸克浏览器",
            "百度浏览器",
        ],
    ),
    (
        CAT_MEDIA,
        &[
            "vlc",
            "vlc media player",
            "potplayer",
            "potplayer mini",
            "daum potplayer",
            "mpv",
            "mpc-hc",
            "mpc-be",
            "kmplayer",
            "gom player",
            "realplayer",
            "foobar2000",
            "musicbee",
            "aimp",
            "itunes",
            "apple music",
            "spotify",
            "网易云音乐",
            "cloudmusic",
            "qq音乐",
            "qqmusic",
            "酷狗音乐",
            "kugou",
            "酷我音乐",
            "kuwo",
            "汽水音乐",
            "bilibili",
            "哔哩哔哩",
            "哔哩哔哩直播姬",
            "爱奇艺",
            "iqiyi",
            "腾讯视频",
            "qqlive",
            "优酷",
            "youku",
            "芒果tv",
            "youtube",
            "youtube music",
            "soundcloud",
            "audacity",
            "adobe audition",
            "adobe premiere pro",
            "premiere pro",
            "davinci resolve",
            "达芬奇",
            "剪映",
            "剪映专业版",
            "capcut",
            "obs studio",
            "obs",
            "streamlabs desktop",
            "bandicam",
            "fraps",
            "ocam",
            "screenbox",
            "handbrake",
            "格式工厂",
            "format factory",
            "lx music",
            "落雪音乐",
            "listen1",
            "yesplaymusic",
        ],
    ),
    (
        CAT_GAMES,
        &[
            "steam",
            "steam client bootstrapper",
            "epic games launcher",
            "epic games",
            "wegame",
            "battle.net",
            "battle.net launcher",
            "blizzard battle.net",
            "ubisoft connect",
            "uplay",
            "ea",
            "ea app",
            "origin",
            "gog galaxy",
            "xbox",
            "xbox app",
            "rockstar games launcher",
            "rockstar games",
            "social club",
            "米哈游启动器",
            "mihoyo launcher",
            "原神",
            "genshin impact",
            "崩坏3",
            "崩坏：星穹铁道",
            "崩坏星穹铁道",
            "绝区零",
            "zenless zone zero",
            "王者荣耀",
            "league of legends",
            "英雄联盟",
            "valorant",
            "无畏契约",
            "minecraft",
            "minecraft launcher",
            "roblox",
            "roblox player",
            "dota 2",
            "counter-strike 2",
            "cs2",
            "pubg",
            "apex legends",
            "overwatch",
            "守望先锋",
            "fifa",
            "fc online",
            "nba 2k",
            "elden ring",
            "cyberpunk 2077",
            "赛博朋克 2077",
            "black myth wukong",
            "黑神话：悟空",
            "鸣潮",
            "wuthering waves",
            "lol",
            "穿越火线",
            "crossfire",
            "地下城与勇士",
            "dnf",
            "永劫无间",
            "naraka bladepoint",
            "逆水寒",
            "燕云十六声",
            "三角洲行动",
            "完美世界竞技平台",
            "5e对战平台",
            "5eplay",
            "faceit",
        ],
    ),
    (
        CAT_SYSTEM,
        &[
            "7-zip",
            "7zip",
            "winrar",
            "bandizip",
            "nanazip",
            "peazip",
            "everything",
            "listary",
            "microsoft powertoys",
            "power toys",
            "rufus",
            "ventoy",
            "balenaetcher",
            "etcher",
            "diskgenius",
            "crystaldiskinfo",
            "crystaldiskmark",
            "hwinfo",
            "hwinfo64",
            "gpu-z",
            "cpu-z",
            "hwmonitor",
            "aida64",
            "occt",
            "furmark",
            "msi afterburner",
            "core temp",
            "real temp",
            "speccy",
            "cinebench",
            "3dmark",
            "process hacker",
            "process explorer",
            "process monitor",
            "autoruns",
            "tcpview",
            "regshot",
            "ntlite",
            "dism++",
            "startallback",
            "start11",
            "explorerpatcher",
            "translucenttb",
            "quicklook",
            "spacesniffer",
            "wiztree",
            "treesize",
            "windirstat",
            "geek uninstaller",
            "revo uninstaller",
            "bulk crap uninstaller",
            "bcuninstaller",
            "iobit uninstaller",
            "hibit uninstaller",
            "nvidia app",
            "nvidia control panel",
            "geforce experience",
            "amd software",
            "adrenalin edition",
            "intel graphics command center",
            "realtek audio console",
            "logitech g hub",
            "razer synapse",
            "corsair icue",
            "msi center",
            "lenovo vantage",
            "asus armoury crate",
            "myasus",
            "snipaste",
            "pixpin",
            "sharex",
            "flameshot",
            "picpick",
            "greenshot",
            "lightshot",
            "faststone capture",
            "ditto",
            "clipdiary",
            "wox",
            "ueli",
            "flow launcher",
            "twinkle tray",
            "displayfusion",
            "autohotkey",
            "autoit",
            "按键精灵",
            "图吧工具箱",
            "鲁大师",
            "驱动精灵",
            "驱动人生",
            "snappy driver installer",
            "360压缩",
            "微软电脑管家",
            "microsoft pc manager",
        ],
    ),
    (
        CAT_SECURITY,
        &[
            "火绒安全软件",
            "火绒",
            "火绒安全",
            "huorong",
            "360安全卫士",
            "360杀毒",
            "360 total security",
            "腾讯电脑管家",
            "qq电脑管家",
            "2345安全卫士",
            "金山毒霸",
            "金山毒霸免费版",
            "卡巴斯基",
            "kaspersky",
            "kaspersky standard",
            "kaspersky plus",
            "bitdefender",
            "bitdefender total security",
            "malwarebytes",
            "adwcleaner",
            "norton",
            "norton 360",
            "mcafee",
            "mcafee livesafe",
            "eset",
            "eset security",
            "avast",
            "avast free antivirus",
            "avg",
            "avira",
            "trend micro",
            "dr.web",
            "emsisoft",
            "sophos",
            "f-secure",
            "webroot",
            "windows security",
            "windows defender",
            "microsoft defender",
            "windows 安全中心",
            "windows 安全",
            "keepass",
            "keepassxc",
            "bitwarden",
            "1password",
            "dashlane",
            "lastpass",
            "nordpass",
            "proton pass",
            "roboform",
            "veracrypt",
            "cryptomator",
            "boxcryptor",
            "axcrypt",
            "glasswire",
            "simplewall",
            "tinywall",
            "netlimiter",
            "portmaster",
            "sandboxie",
            "sandboxie plus",
            "password safe",
            "microsoft authenticator",
            "authy",
            "recuva",
            "r-studio",
            "testdisk",
            "wise data recovery",
            "winfr",
        ],
    ),
    (
        CAT_BUILTIN,
        &[
            "microsoft store",
            "设置",
            "settings",
            "计算器",
            "calculator",
            "画图",
            "paint",
            "画图 3d",
            "paint 3d",
            "记事本",
            "notepad",
            "写字板",
            "wordpad",
            "照片",
            "photos",
            "截图工具",
            "snipping tool",
            "截图和草图",
            "snip & sketch",
            "相机",
            "camera",
            "时钟",
            "clock",
            "闹钟和时钟",
            "天气",
            "weather",
            "日历",
            "calendar",
            "邮件",
            "mail",
            "地图",
            "maps",
            "人脉",
            "people",
            "手机连接",
            "phone link",
            "录音机",
            "sound recorder",
            "语音录音机",
            "媒体播放器",
            "windows media player",
            "电影和电视",
            "movies & tv",
            "任务管理器",
            "task manager",
            "控制面板",
            "control panel",
            "文件资源管理器",
            "file explorer",
            "命令提示符",
            "command prompt",
            "windows powershell",
            "powershell",
            "windows terminal",
            "终端",
            "注册表编辑器",
            "registry editor",
            "regedit",
            "设备管理器",
            "device manager",
            "磁盘管理",
            "disk management",
            "服务",
            "services",
            "系统配置",
            "system configuration",
            "msconfig",
            "资源监视器",
            "resource monitor",
            "性能监视器",
            "performance monitor",
            "事件查看器",
            "event viewer",
            "组策略",
            "group policy",
            "gpedit",
            "计算机管理",
            "computer management",
            "任务计划程序",
            "task scheduler",
            "字符映射表",
            "character map",
            "放大镜",
            "magnifier",
            "屏幕键盘",
            "on screen keyboard",
            "讲述人",
            "narrator",
            "语音识别",
            "windows speech recognition",
            "优化驱动器",
            "defragment and optimize drives",
            "磁盘清理",
            "disk cleanup",
            "系统还原",
            "system restore",
            "windows 更新",
            "windows update",
            "运行",
            "run",
        ],
    ),
];

/// Normalized product names that may carry versions or editions after them.
const NAME_ALIASES: Terms = &[
    (
        CAT_OFFICE,
        &[
            "microsoft word",
            "microsoft excel",
            "microsoft powerpoint",
            "microsoft onenote",
            "microsoft office",
            "office 365",
            "microsoft 365",
            "wps office",
            "wps文字",
            "wps表格",
            "wps演示",
            "wps pdf",
            "金山文档",
            "libreoffice",
            "openoffice",
            "onlyoffice",
            "adobe acrobat",
            "acrobat reader",
            "foxit reader",
            "福昕阅读器",
            "福昕pdf",
            "sumatrapdf",
            "typora",
            "obsidian",
            "notion",
            "logseq",
            "evernote",
            "印象笔记",
            "有道云笔记",
            "zotero",
            "endnote",
            "mendeley",
            "calibre",
            "anki",
            "欧路词典",
            "有道词典",
            "金山词霸",
            "xmind",
            "mindmaster",
            "亿图脑图",
            "百度翻译",
            "deepl",
            "goldendict",
            "滴答清单",
            "todoist",
        ],
    ),
    (
        CAT_DEV,
        &[
            "visual studio code",
            "visual studio",
            "intellij idea",
            "intellij",
            "pycharm",
            "webstorm",
            "clion",
            "goland",
            "rider",
            "rustrover",
            "datagrip",
            "phpstorm",
            "android studio",
            "arduino ide",
            "platformio",
            "keil uvision",
            "dev-c++",
            "devcpp",
            "codeblocks",
            "eclipse",
            "hbuilderx",
            "sublime text",
            "notepad++",
            "neovim",
            "github desktop",
            "gitkraken",
            "sourcetree",
            "tortoisegit",
            "docker desktop",
            "postman",
            "apifox",
            "insomnia",
            "dbeaver",
            "navicat",
            "mysql workbench",
            "pgadmin",
            "mongodb compass",
            "redis insight",
            "another redis desktop manager",
            "sql server management studio",
            "ssms",
            "anaconda navigator",
            "anaconda prompt",
            "jupyter notebook",
            "jupyterlab",
            "rstudio",
            "matlab",
            "octave",
            "scilab",
            "virtualbox",
            "vmware workstation",
        ],
    ),
    (
        CAT_DESIGN,
        &[
            "photoshop",
            "illustrator",
            "indesign",
            "lightroom",
            "adobe photoshop",
            "adobe illustrator",
            "adobe indesign",
            "adobe lightroom",
            "adobe fresco",
            "adobe animate",
            "adobe dreamweaver",
            "affinity designer",
            "affinity photo",
            "affinity publisher",
            "coreldraw",
            "corel painter",
            "clip studio paint",
            "paint tool sai",
            "paint.net",
            "autocad",
            "autodesk",
            "3ds max",
            "3dsmax",
            "maya",
            "cinema 4d",
            "c4d",
            "zbrush",
            "substance painter",
            "substance designer",
            "houdini",
            "unreal engine",
            "unreal editor",
            "unity hub",
            "unity editor",
            "godot",
            "rpg maker",
            "live2d cubism",
            "axure rp",
            "axure",
            "墨刀",
            "即时设计",
            "稿定设计",
            "美图秀秀",
            "可画",
            "创客贴",
            "优动漫",
            "blender",
            "krita",
            "gimp",
            "inkscape",
            "figma",
            "sketchup",
            "solidworks",
            "rhino",
            "rhinoceros",
            "keyshot",
            "daz studio",
            "poser",
        ],
    ),
    (
        CAT_NETWORK,
        &[
            "google chrome",
            "microsoft edge",
            "mozilla firefox",
            "brave browser",
            "opera gx",
            "vivaldi",
            "tor browser",
            "360安全浏览器",
            "360极速浏览器",
            "qq浏览器",
            "搜狗浏览器",
            "uc浏览器",
            "夸克浏览器",
            "华为浏览器",
            "cent browser",
            "chromium",
            "wechat",
            "weixin",
            "企业微信",
            "钉钉",
            "dingtalk",
            "飞书",
            "lark",
            "telegram",
            "discord",
            "slack",
            "whatsapp",
            "signal",
            "skype",
            "zoom workplace",
            "腾讯会议",
            "tencent meeting",
            "voov meeting",
            "microsoft teams",
            "thunderbird",
            "foxmail",
            "clash verge",
            "clash for windows",
            "clash party",
            "mihomo party",
            "v2rayn",
            "nekoray",
            "nekobox",
            "sing-box",
            "wireguard",
            "openvpn",
            "tailscale",
            "zerotier",
            "proxifier",
            "internet download manager",
            "qbittorrent",
            "utorrent",
            "bitcomet",
            "比特彗星",
            "百度网盘",
            "阿里云盘",
            "夸克网盘",
            "pikpak",
            "115网盘",
            "motrix",
            "sunlogin",
            "todesk",
            "teamviewer",
            "anydesk",
            "parsec",
            "rustdesk",
            "microsoft remote desktop",
            "远程桌面连接",
            "mobaxterm",
            "xshell",
            "xftp",
            "finalshell",
            "termius",
            "filezilla",
            "winscp",
            "网易邮箱大师",
            "阿里旺旺",
        ],
    ),
    (
        CAT_MEDIA,
        &[
            "vlc media player",
            "potplayer",
            "daum potplayer",
            "mpc-hc",
            "mpc-be",
            "kmplayer",
            "gom player",
            "foobar2000",
            "musicbee",
            "apple music",
            "spotify",
            "网易云音乐",
            "qq音乐",
            "酷狗音乐",
            "酷我音乐",
            "汽水音乐",
            "哔哩哔哩",
            "爱奇艺",
            "腾讯视频",
            "优酷",
            "芒果tv",
            "youtube music",
            "soundcloud",
            "adobe audition",
            "adobe premiere pro",
            "premiere pro",
            "davinci resolve",
            "达芬奇",
            "剪映",
            "capcut",
            "obs studio",
            "streamlabs desktop",
            "bandicam",
            "handbrake",
            "格式工厂",
            "format factory",
            "lx music",
            "落雪音乐",
            "listen1",
            "yesplaymusic",
        ],
    ),
    (
        CAT_GAMES,
        &[
            "epic games launcher",
            "wegame",
            "battle.net",
            "ubisoft connect",
            "gog galaxy",
            "rockstar games launcher",
            "rockstar games",
            "mihoyo launcher",
            "米哈游启动器",
            "原神",
            "genshin impact",
            "崩坏3",
            "崩坏星穹铁道",
            "崩坏：星穹铁道",
            "绝区零",
            "zenless zone zero",
            "王者荣耀",
            "league of legends",
            "英雄联盟",
            "valorant",
            "无畏契约",
            "minecraft launcher",
            "roblox player",
            "dota 2",
            "counter-strike 2",
            "pubg",
            "apex legends",
            "overwatch",
            "守望先锋",
            "elden ring",
            "cyberpunk 2077",
            "赛博朋克 2077",
            "black myth wukong",
            "黑神话：悟空",
            "鸣潮",
            "wuthering waves",
            "穿越火线",
            "crossfire",
            "地下城与勇士",
            "永劫无间",
            "naraka bladepoint",
            "逆水寒",
            "燕云十六声",
            "三角洲行动",
            "完美世界竞技平台",
            "5e对战平台",
            "5eplay",
            "faceit",
        ],
    ),
    (
        CAT_SYSTEM,
        &[
            "7-zip",
            "7zip",
            "winrar",
            "bandizip",
            "nanazip",
            "peazip",
            "everything",
            "listary",
            "microsoft powertoys",
            "rufus",
            "ventoy",
            "balenaetcher",
            "diskgenius",
            "crystaldiskinfo",
            "crystaldiskmark",
            "hwinfo",
            "gpu-z",
            "cpu-z",
            "hwmonitor",
            "aida64",
            "msi afterburner",
            "process hacker",
            "process explorer",
            "process monitor",
            "autoruns",
            "dism++",
            "startallback",
            "start11",
            "explorerpatcher",
            "translucenttb",
            "wiztree",
            "treesize",
            "geek uninstaller",
            "revo uninstaller",
            "bulk crap uninstaller",
            "iobit uninstaller",
            "hibit uninstaller",
            "nvidia app",
            "nvidia control panel",
            "geforce experience",
            "amd software",
            "adrenalin edition",
            "intel graphics command center",
            "realtek audio console",
            "logitech g hub",
            "razer synapse",
            "corsair icue",
            "msi center",
            "lenovo vantage",
            "asus armoury crate",
            "snipaste",
            "pixpin",
            "sharex",
            "flameshot",
            "picpick",
            "faststone capture",
            "ditto",
            "twinkle tray",
            "displayfusion",
            "autohotkey",
            "autoit",
            "按键精灵",
            "图吧工具箱",
            "鲁大师",
            "驱动精灵",
            "驱动人生",
            "360压缩",
            "微软电脑管家",
            "microsoft pc manager",
        ],
    ),
    (
        CAT_SECURITY,
        &[
            "火绒安全软件",
            "火绒",
            "360安全卫士",
            "360杀毒",
            "360 total security",
            "腾讯电脑管家",
            "qq电脑管家",
            "pcmgr",
            "2345安全卫士",
            "金山毒霸",
            "卡巴斯基",
            "kaspersky",
            "bitdefender",
            "malwarebytes",
            "adwcleaner",
            "norton 360",
            "mcafee",
            "eset security",
            "avast",
            "avira",
            "trend micro",
            "dr.web",
            "emsisoft",
            "sophos",
            "f-secure",
            "webroot",
            "windows security",
            "windows defender",
            "microsoft defender",
            "windows 安全中心",
            "keepassxc",
            "keepass",
            "bitwarden",
            "1password",
            "dashlane",
            "lastpass",
            "nordpass",
            "proton pass",
            "roboform",
            "veracrypt",
            "cryptomator",
            "boxcryptor",
            "axcrypt",
            "glasswire",
            "simplewall",
            "tinywall",
            "netlimiter",
            "portmaster",
            "sandboxie",
            "microsoft authenticator",
            "authy",
            "recuva",
            "r-studio",
            "testdisk",
            "wise data recovery",
        ],
    ),
];

/// Exact normalized executable stems (without `.exe`).
const EXE_ALIASES: Terms = &[
    (
        CAT_OFFICE,
        &[
            "winword",
            "excel",
            "powerpnt",
            "onenote",
            "wps",
            "wpp",
            "et",
            "wpspdf",
            "typora",
            "obsidian",
            "notion",
            "logseq",
            "evernote",
            "zotero",
            "endnote",
            "calibre",
            "anki",
            "eudic",
            "youdaodict",
            "xmind",
            "mindmaster",
            "acrobat",
            "acrord32",
            "acrobatreader",
            "foxitreader",
            "foxitpdfreader",
            "sumatrapdf",
            "libreoffice",
            "soffice",
        ],
    ),
    (
        CAT_DEV,
        &[
            "code",
            "code-insiders",
            "devenv",
            "idea64",
            "pycharm64",
            "webstorm64",
            "clion64",
            "goland64",
            "rider64",
            "datagrip64",
            "phpstorm64",
            "rustrover64",
            "studio64",
            "androidstudio64",
            "androidstudio",
            "arduinoide",
            "platformio",
            "keil",
            "uvision",
            "uvision5",
            "devcpp",
            "codeblocks",
            "eclipse",
            "hbuilderx",
            "sublime_text",
            "notepad++",
            "nvim",
            "emacs",
            "git-bash",
            "git-gui",
            "githubdesktop",
            "gitkraken",
            "sourcetree",
            "tortoisegit",
            "docker desktop",
            "dockerdesktop",
            "postman",
            "apifox",
            "insomnia",
            "dbeaver",
            "navicat",
            "sqldeveloper",
            "sqlwb",
            "ssms",
            "anaconda-navigator",
            "anaconda navigator",
            "jupyter-notebook",
            "jupyter-lab",
            "rstudio",
            "matlab",
            "octave",
            "scilab",
            "mongodbcompass",
            "mysqlworkbench",
            "pgadmin4",
            "virtualboxvm",
            "vmplayer",
            "vmware",
        ],
    ),
    (
        CAT_DESIGN,
        &[
            "photoshop",
            "illustrator",
            "indesign",
            "lightroom",
            "lightroomclassic",
            "blender",
            "3dsmax",
            "3dsmaxbatch",
            "maya",
            "autocad",
            "acad",
            "revit",
            "inventor",
            "solidworks",
            "rhino",
            "rhinoceros",
            "cinema4d",
            "c4d",
            "zbrush",
            "substance_painter",
            "substance_painter64",
            "substance_designer64",
            "houdini",
            "ue4editor",
            "unity",
            "unityhub",
            "godot",
            "live2dcubism",
            "csp",
            "clippainter",
            "sai",
            "sai2",
            "krita",
            "gimp",
            "inkscape",
            "paintdotnet",
            "figma",
            "canva",
            "sketchup",
            "coreldraw",
            "coreldrw",
        ],
    ),
    (
        CAT_NETWORK,
        &[
            "chrome",
            "msedge",
            "firefox",
            "brave",
            "opera",
            "operagx",
            "vivaldi",
            "arc",
            "tor",
            "chromium",
            "qq",
            "tim",
            "wechat",
            "weixin",
            "wxwork",
            "wecom",
            "dingtalk",
            "feishu",
            "lark",
            "telegram",
            "discord",
            "slack",
            "whatsapp",
            "signal",
            "skype",
            "zoom",
            "wemeetapp",
            "teams",
            "ms-teams",
            "thunderbird",
            "foxmail",
            "outlook",
            "clash",
            "clash-verge",
            "v2rayn",
            "nekoray",
            "nekobox",
            "sing-box",
            "wireguard",
            "openvpn-gui",
            "tailscale",
            "zerotier",
            "proxifier",
            "idman",
            "qbittorrent",
            "utorrent",
            "bitcomet",
            "thunder",
            "xunlei",
            "baidunetdisk",
            "aliyundrive",
            "quark",
            "pikpak",
            "motrix",
            "sunloginclient",
            "sunlogin",
            "todesk",
            "teamviewer",
            "anydesk",
            "parsec",
            "rustdesk",
            "mstsc",
            "putty",
            "mobaxterm",
            "xshell",
            "xftp",
            "finalshell",
            "termius",
            "filezilla",
            "winscp",
            "mailmaster",
            "qqmail",
            "aliwangwang",
        ],
    ),
    (
        CAT_MEDIA,
        &[
            "vlc",
            "potplayer",
            "potplayermini64",
            "potplayermini",
            "mpv",
            "mpc-hc",
            "mpc-hc64",
            "mpc-be",
            "mpc-be64",
            "kmplayer",
            "gom",
            "foobar2000",
            "musicbee",
            "aimp",
            "itunes",
            "spotify",
            "cloudmusic",
            "qqmusic",
            "kugou",
            "kuwo",
            "bilibili",
            "iqiyi",
            "qqlive",
            "youku",
            "soundcloud",
            "audacity",
            "obs",
            "obs64",
            "obs32",
            "streamlabs",
            "bandicam",
            "fraps",
            "ocam",
            "screenbox",
            "handbrake",
            "ffmpeg",
            "formatfactory",
            "capcut",
            "jianying",
            "resolve",
            "davinciresolve",
        ],
    ),
    (
        CAT_GAMES,
        &[
            "steam",
            "epicgameslauncher",
            "wegame",
            "battle.net",
            "battle.net launcher",
            "ubisoftconnect",
            "upc",
            "uplay",
            "eadesktop",
            "origin",
            "galaxyclient",
            "rockstargameslauncher",
            "rockstargames",
            "socialclub",
            "mihoyo launcher",
            "yuanshen",
            "genshinimpact",
            "starrail",
            "zenlesszonezero",
            "leagueclient",
            "valorant",
            "cs2",
            "dota2",
            "minecraft",
            "robloxplayerbeta",
            "robloxplayer",
            "pubg",
            "tslgame",
            "r5apex",
            "overwatch",
            "fifa",
            "fc24",
            "fc25",
            "nba2k",
            "eldenring",
            "cyberpunk2077",
            "blackmythwukong",
            "b1-win64-shipping",
            "wutheringwaves",
            "naraka",
            "narakabladepoint",
            "yysls",
            "deltaforceclient",
            "crossfire",
            "dnf",
            "lol",
        ],
    ),
    (
        CAT_SYSTEM,
        &[
            "7zfm",
            "winrar",
            "bandizip",
            "nanazip",
            "peazip",
            "everything",
            "listary",
            "powertoys",
            "rufus",
            "ventoy",
            "ventoy2disk",
            "balenaetcher",
            "diskgenius",
            "crystaldiskinfo64",
            "crystaldiskmark64",
            "hwinfo64",
            "gpu-z",
            "gpuz",
            "cpuz_x64",
            "cpuz",
            "hwmonitor",
            "aida64",
            "aida64extreme",
            "occt",
            "furmark",
            "afterburner",
            "coretemp",
            "speccy64",
            "cinebench",
            "3dmark",
            "processhacker",
            "procexp64",
            "procexp",
            "procmon64",
            "procmon",
            "autoruns",
            "autoruns64",
            "tcpview",
            "tcpview64",
            "ntlite",
            "dism++",
            "startallbackcfg",
            "start11",
            "explorerpatcher",
            "translucenttb",
            "quicklook",
            "spacesniffer",
            "wiztree64",
            "wiztree",
            "treesize",
            "windirstat",
            "geek",
            "revo",
            "bcuninstaller",
            "iobituninstaller",
            "hibituninstaller",
            "nvidia app",
            "nvidiaapp",
            "amdsoftware",
            "radeonsoftware",
            "adrenalinsoftware",
            "igcc",
            "realtekaudioconsole",
            "lghub",
            "synapse",
            "icue",
            "msi center",
            "lenovovantage",
            "snipaste",
            "pixpin",
            "sharex",
            "flameshot",
            "picpick",
            "greenshot",
            "lightshot",
            "fscapture",
            "faststone capture",
            "ditto",
            "clipdiary",
            "wox",
            "flowlauncher",
            "twinkletray",
            "displayfusion",
            "autohotkey",
            "autohotkeyu64",
            "autoit3",
            "360zip",
            "pcmanager",
        ],
    ),
    (
        CAT_SECURITY,
        &[
            "hipsmain",
            "huorong",
            "360safe",
            "360sd",
            "360totalsecurity",
            "qqpcmgr",
            "qqpcrt",
            "kaspersky",
            "avp",
            "avpui",
            "bitdefender",
            "mbam",
            "adwcleaner",
            "norton",
            "mcafee",
            "avastui",
            "avast",
            "avgui",
            "avg",
            "avira",
            "keepass",
            "keepassxc",
            "bitwarden",
            "1password",
            "dashlane",
            "lastpass",
            "nordpass",
            "proton pass",
            "roboform",
            "veracrypt",
            "cryptomator",
            "boxcryptor",
            "axcrypt",
            "glasswire",
            "simplewall",
            "tinywall",
            "netlimiter",
            "portmaster",
            "sandboxie",
            "sandboxieplus",
            "passwordsafe",
            "authy",
            "recuva",
            "r-studio",
            "testdisk",
            "winfr",
        ],
    ),
    (
        CAT_BUILTIN,
        &[
            "notepad",
            "calc",
            "mspaint",
            "snippingtool",
            "screenclippinghost",
            "camera",
            "clock",
            "weather",
            "calendar",
            "mail",
            "maps",
            "people",
            "phoneexperiencehost",
            "soundrecorder",
            "explorer",
            "taskmgr",
            "control",
            "regedit",
            "devmgmt",
            "mmc",
            "msconfig",
            "perfmon",
            "eventvwr",
            "gpedit",
            "taskschd",
            "charmap",
            "magnify",
            "osk",
            "narrator",
            "dfrgui",
            "cleanmgr",
            "rstrui",
            "systemsettings",
            "windowsterminal",
            "wt",
            "powershell",
            "pwsh",
            "cmd",
            "wordpad",
            "write",
            "msinfo32",
            "resmon",
            "compmgmt",
            "services",
            "diskmgmt",
        ],
    ),
];

/// Vendor or product installation directories. Normalized with spaces, so a
/// backslash in the original path is a space here.
const PATHS: Terms = &[
    (
        CAT_OFFICE,
        &[
            "microsoft office",
            "kingsoft wps office",
            "libreoffice",
            "onlyoffice",
            "adobe acrobat",
            "foxit software",
            "typora",
            "obsidian",
            "zotero",
            "calibre",
            "eudic",
            "youdao",
            "xmind",
            "mindmaster",
            "endnote",
        ],
    ),
    (
        CAT_DEV,
        &[
            "jetbrains",
            "microsoft vs code",
            "visual studio",
            "android studio",
            "docker",
            "postman",
            "anaconda",
            "git cmd",
            "git bin",
            "github desktop",
            "sublime text",
            "notepad++",
            "dbeaver",
            "navicat",
            "mysql",
            "pgadmin",
            "mongodb",
            "redis insight",
            "arduino",
            "platformio",
            "keil",
            "matlab",
            "rstudio",
            "virtualbox",
            "vmware",
            "apifox",
            "insomnia",
            "hbuilderx",
            "sourcetree",
            "gitkraken",
        ],
    ),
    (
        CAT_DESIGN,
        &[
            "autodesk",
            "blender foundation",
            "corel",
            "affinity",
            "krita",
            "gimp",
            "inkscape",
            "solidworks",
            "rhino",
            "maxon",
            "cinema 4d",
            "unity editor",
            "unreal engine",
            "substance",
            "zbrush",
            "sketchup",
            "paint.net",
            "clip studio",
            "live2d",
            "figma",
            "canva",
            "blender",
        ],
    ),
    (
        CAT_NETWORK,
        &[
            "google chrome",
            "microsoft edge",
            "mozilla firefox",
            "tencent wechat",
            "tencent weixin",
            "tencent qq",
            "tencent tim",
            "dingtalk",
            "feishu",
            "lark",
            "telegram desktop",
            "discord",
            "slack",
            "zoom",
            "clash",
            "v2ray",
            "qbittorrent",
            "todesk",
            "teamviewer",
            "anydesk",
            "rustdesk",
            "putty",
            "filezilla",
            "sunlogin",
            "tailscale",
            "zerotier",
            "proxifier",
            "internet download manager",
        ],
    ),
    (
        CAT_MEDIA,
        &[
            "videolan vlc",
            "potplayer",
            "daum",
            "foobar2000",
            "spotify",
            "netease cloudmusic",
            "cloudmusic",
            "tencent qqmusic",
            "kugou",
            "kuwo",
            "obs studio",
            "blackmagic design davinci resolve",
            "davinci",
            "adobe adobe premiere",
            "adobe premiere",
            "audacity",
            "capcut",
            "bytedance jianying",
            "jianying",
        ],
    ),
    (
        CAT_GAMES,
        &[
            "steam steamapps common",
            "epic games launcher",
            "wegame",
            "battle.net",
            "ubisoft game launcher",
            "electronic arts ea desktop",
            "gog galaxy",
            "rockstar games launcher",
            "mihoyo",
            "ho yoverse",
            "minecraft launcher",
            "riot client",
            "riot games",
            "steamapps common",
        ],
    ),
    (
        CAT_SYSTEM,
        &[
            "7-zip",
            "winrar",
            "bandizip",
            "nanazip",
            "peazip",
            "everything",
            "listary",
            "rufus",
            "ventoy",
            "balenaetcher",
            "etcher",
            "diskgenius",
            "crystal dew world",
            "crystaldiskinfo",
            "hwinfo",
            "cpuid",
            "finalwire",
            "aida64",
            "techpowerup",
            "msi afterburner",
            "afterburner",
            "nvidia corporation",
            "nvidia app",
            "amd amd software",
            "amd software",
            "realtek",
            "logitech g hub",
            "lghub",
            "razer synapse",
            "corsair icue",
            "msi center",
            "lenovo vantage",
            "asus",
            "snipaste",
            "pixpin",
            "sharex",
            "flameshot",
            "autohotkey",
            "autoit",
            "dism++",
            "startallback",
            "geek uninstaller",
            "revo uninstaller",
            "iobit",
        ],
    ),
    (
        CAT_SECURITY,
        &[
            "huorong",
            "360safe",
            "360 antivirus",
            "tencent qqpcmgr",
            "kingsoft antivirus",
            "kaspersky lab",
            "bitdefender",
            "malwarebytes",
            "norton",
            "mcafee",
            "eset",
            "avast software",
            "avg",
            "avira",
            "keepass",
            "bitwarden",
            "1password",
            "dashlane",
            "lastpass",
            "nordpass",
            "proton",
            "veracrypt",
            "cryptomator",
            "glasswire",
            "simplewall",
            "tinywall",
            "netlimiter",
            "portmaster",
            "sandboxie",
            "authy",
            "recuva",
            "r-studio",
            "testdisk",
            "wise data recovery",
        ],
    ),
    (
        CAT_BUILTIN,
        &[
            "windows system32",
            "windows syswow64",
            "windows explorer.exe",
            "windows systemapps",
        ],
    ),
];

/// Weak publisher evidence, worth much less than an explicit product name.
const PUBLISHERS: Terms = &[
    (
        CAT_OFFICE,
        &[
            "kingsoft office software",
            "the document foundation",
            "foxit software",
        ],
    ),
    (
        CAT_DEV,
        &[
            "jetbrains",
            "docker inc",
            "postman",
            "github inc",
            "anaconda",
            "mongodb inc",
            "dbeaver corp",
            "premiumsoft",
            "mathworks",
        ],
    ),
    (
        CAT_DESIGN,
        &[
            "adobe inc",
            "adobe systems",
            "autodesk",
            "corel corporation",
            "blender foundation",
            "maxon computer",
            "solidworks corporation",
            "dassault systemes",
            "the inkscape project",
            "krita foundation",
        ],
    ),
    (
        CAT_NETWORK,
        &[
            "telegram fz-llc",
            "discord inc",
            "slack technologies",
            "zoom video communications",
            "dingtalk",
        ],
    ),
    (
        CAT_MEDIA,
        &[
            "videolan",
            "daum communications",
            "spotify ab",
            "obs project",
            "blackmagic design",
            "audacity team",
        ],
    ),
    (
        CAT_GAMES,
        &[
            "valve",
            "valve corporation",
            "epic games",
            "riot games",
            "blizzard entertainment",
            "ubisoft",
            "electronic arts",
            "rockstar games",
            "mihoyo",
            "ho yoverse",
        ],
    ),
    (
        CAT_SYSTEM,
        &[
            "igor pavlov",
            "win.rar gmbh",
            "bandisoft",
            "voidtools",
            "nvidia corporation",
            "amd",
            "realtek semiconductor",
            "cpuid",
            "finalwire",
            "techpowerup",
            "msi",
            "logitech",
            "razer inc",
            "corsair",
        ],
    ),
    (
        CAT_SECURITY,
        &[
            "huorong",
            "qihoo 360",
            "kaspersky",
            "bitdefender",
            "malwarebytes",
            "nortonlifelock",
            "mcafee",
            "eset",
            "avast software",
            "avg technologies",
            "avira",
            "keepass",
            "bitwarden inc",
            "veracrypt",
            "cryptomator gmbh",
            "glasswire",
        ],
    ),
];

/// Clear purpose phrases in a display name.
const STRONG_NAME_TERMS: Terms = &[
    (
        CAT_OFFICE,
        &[
            "办公软件",
            "办公套件",
            "文字处理",
            "电子表格",
            "演示文稿",
            "笔记软件",
            "文档编辑",
            "词典",
            "翻译软件",
            "学习软件",
            "题库",
            "考试系统",
            "阅读器",
            "pdf阅读器",
            "pdf编辑器",
            "文献管理",
        ],
    ),
    (
        CAT_DEV,
        &[
            "代码编辑器",
            "集成开发环境",
            "开发工具",
            "开发环境",
            "数据库管理",
            "数据库工具",
            "版本控制",
            "接口调试",
            "接口测试",
            "编程软件",
            "编程工具",
            "虚拟机",
            "开发套件",
        ],
    ),
    (
        CAT_DESIGN,
        &[
            "图像编辑",
            "图像处理",
            "图形设计",
            "平面设计",
            "设计软件",
            "绘图软件",
            "绘画软件",
            "建模软件",
            "三维建模",
            "渲染软件",
            "修图软件",
            "照片编辑",
            "矢量绘图",
            "制图软件",
            "建筑设计",
            "工业设计",
            "动画制作",
        ],
    ),
    (
        CAT_NETWORK,
        &[
            "浏览器",
            "网络浏览器",
            "网页浏览器",
            "通讯软件",
            "聊天软件",
            "即时通讯",
            "邮件客户端",
            "电子邮件",
            "远程控制",
            "远程桌面",
            "下载工具",
            "下载软件",
            "网络代理",
            "代理工具",
            "会议软件",
            "视频会议",
        ],
    ),
    (
        CAT_MEDIA,
        &[
            "音乐播放器",
            "视频播放器",
            "媒体播放器",
            "影音播放器",
            "视频剪辑",
            "视频编辑",
            "录屏软件",
            "录音软件",
            "直播软件",
            "音乐软件",
            "听歌软件",
        ],
    ),
    (
        CAT_GAMES,
        &[
            "游戏平台",
            "对战平台",
            "电竞平台",
            "游戏启动器",
            "游戏盒子",
            "游戏大厅",
            "网络游戏",
            "单机游戏",
            "手机游戏",
            "游戏加速器",
        ],
    ),
    (
        CAT_SYSTEM,
        &[
            "压缩软件",
            "解压缩软件",
            "解压软件",
            "压缩工具",
            "磁盘工具",
            "分区工具",
            "硬件检测",
            "系统检测",
            "驱动管理",
            "驱动安装",
            "系统优化",
            "垃圾清理",
            "卸载工具",
            "截图工具",
            "截图软件",
            "文件搜索",
            "文件管理器",
        ],
    ),
    (
        CAT_SECURITY,
        &[
            "杀毒软件",
            "防病毒软件",
            "安全软件",
            "安全卫士",
            "电脑管家",
            "防火墙",
            "密码管理器",
            "密码管理工具",
            "文件加密",
            "加密软件",
            "数据恢复",
            "备份软件",
            "系统备份",
            "磁盘加密",
        ],
    ),
];

/// Generic words that only count as supporting evidence. Several weak matches in
/// one category still add once; a single weak word never reaches MIN_SCORE.
const WEAK_NAME_TERMS: Terms = &[
    (
        CAT_OFFICE,
        &[
            "办公",
            "文档",
            "笔记",
            "学习",
            "考试",
            "题库",
            "翻译",
            "词典",
            "阅读",
            "阅读器",
            "pdf",
            "office",
            "reader",
        ],
    ),
    (
        CAT_DEV,
        &[
            "开发",
            "编程",
            "代码",
            "数据库",
            "调试",
            "终端",
            "编译器",
            "ide",
            "developer",
            "coding",
            "code",
            "database",
            "terminal",
            "debug",
        ],
    ),
    (
        CAT_DESIGN,
        &[
            "设计", "绘图", "绘画", "建模", "渲染", "修图", "图像", "图形", "三维", "cad", "3d",
            "design", "drawing", "modeling", "render", "photo", "image",
        ],
    ),
    (
        CAT_NETWORK,
        &[
            "网络", "通讯", "通信", "聊天", "邮箱", "邮件", "远程", "下载", "代理", "会议",
            "browser", "chat", "mail", "network", "download", "remote",
        ],
    ),
    (
        CAT_MEDIA,
        &[
            "音乐",
            "播放器",
            "视频",
            "影音",
            "媒体",
            "剪辑",
            "录屏",
            "录音",
            "直播",
            "music",
            "video",
            "player",
            "audio",
            "media",
        ],
    ),
    (CAT_GAMES, &["游戏", "电竞", "game", "gaming", "esports"]),
    (
        CAT_SYSTEM,
        &[
            "压缩",
            "解压",
            "磁盘",
            "分区",
            "驱动",
            "卸载",
            "清理",
            "优化",
            "截图",
            "硬件",
            "检测",
            "工具",
            "utility",
            "cleaner",
            "zip",
            "uninstaller",
            "screenshot",
            "driver",
            "hardware",
        ],
    ),
    (
        CAT_SECURITY,
        &[
            "安全",
            "杀毒",
            "防病毒",
            "防护",
            "查杀",
            "防火墙",
            "加密",
            "密码",
            "备份",
            "恢复",
            "security",
            "antivirus",
            "backup",
            "encrypt",
            "password",
            "recovery",
        ],
    ),
];

struct Fields {
    name: String,
    exe: String,
    path: String,
    publisher: String,
}

impl Fields {
    fn from_item(item: &AppItem) -> Self {
        let target = item.target.trim().trim_matches('"');
        let file_name = target.rsplit(['\\', '/']).next().unwrap_or(target);
        let lower = file_name.to_lowercase();
        let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
        Self {
            name: normalize(&item.name),
            exe: normalize(stem),
            path: normalize(target),
            publisher: normalize(&item.publisher),
        }
    }
}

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

fn contains_term(haystack: &str, term: &str) -> bool {
    if term.is_empty() {
        return false;
    }
    if term.is_ascii() {
        format!(" {haystack} ").contains(&format!(" {term} "))
    } else {
        haystack.contains(term)
    }
}

fn slot(category: &str) -> usize {
    CATEGORIES
        .iter()
        .position(|c| *c == category)
        .expect("classifier category is one of the built-in folders")
}

fn score_terms(scores: &mut [u16; 9], haystack: &str, terms: Terms, weight: u16) {
    if haystack.is_empty() {
        return;
    }
    for (category, values) in terms {
        if values
            .iter()
            .any(|term| contains_term(haystack, &normalize(term)))
        {
            scores[slot(category)] += weight;
        }
    }
}

fn score_exact_name(scores: &mut [u16; 9], name: &str, terms: Terms, weight: u16) {
    if name.is_empty() {
        return;
    }
    for (category, values) in terms {
        if values.iter().any(|term| name == normalize(term)) {
            scores[slot(category)] += weight;
        }
    }
}

fn score_exact_exe(scores: &mut [u16; 9], exe: &str, terms: Terms, weight: u16) {
    if exe.is_empty() {
        return;
    }
    for (category, values) in terms {
        if values.iter().any(|term| exe == normalize(term)) {
            scores[slot(category)] += weight;
        }
    }
}

fn is_windows_builtin(item: &AppItem) -> bool {
    let raw = item.target.trim().trim_matches('"').to_ascii_lowercase();
    if item.kind == ItemKind::StoreApp {
        let microsoft_aumid = raw.starts_with("microsoft.")
            || raw.contains("!microsoft.")
            || ((raw.starts_with("windows.") || raw.starts_with("microsoftwindows."))
                && raw.contains("_cw5n1h2txyewy!"));
        return microsoft_aumid
            || (raw.contains('!') && item.publisher.to_ascii_lowercase().contains("microsoft"));
    }
    let path = normalize(&item.target);
    let publisher = normalize(&item.publisher);
    let windows_path = [
        "windows system32",
        "windows syswow64",
        "windows systemapps",
        "windows immersivecontrolpanel",
    ]
    .iter()
    .any(|part| path.contains(part))
        || path.contains("windows explorer exe");
    windows_path || (publisher.contains("microsoft corporation") && path.contains("windows "))
}

/// Offline, conservative classification of a newly discovered launchable app.
/// `None` deliberately means "leave this in 待分类 for the user".
pub fn classify(item: &AppItem) -> Option<&'static str> {
    if let Some(category) = crate::app_catalog::lookup(item) {
        return Some(category);
    }
    if item.kind == ItemKind::Script {
        return Some(CAT_DEV);
    }
    if item.kind == ItemKind::Steam {
        return Some(CAT_GAMES);
    }
    let fields = Fields::from_item(item);
    let mut scores = [0u16; 9];
    score_exact_name(&mut scores, &fields.name, NAME_EXACT, 125);
    score_terms(&mut scores, &fields.name, NAME_ALIASES, 110);
    score_exact_exe(&mut scores, &fields.exe, EXE_ALIASES, 95);
    score_terms(&mut scores, &fields.path, PATHS, 55);
    // Vendor directory + publisher alone stays below MIN_SCORE on purpose: vendor
    // suites include tools that are not their flagship category.
    score_terms(&mut scores, &fields.publisher, PUBLISHERS, 10);
    score_terms(&mut scores, &fields.name, STRONG_NAME_TERMS, 70);
    score_terms(&mut scores, &fields.name, WEAK_NAME_TERMS, 40);
    if !is_windows_builtin(item) {
        scores[slot(CAT_BUILTIN)] = 0;
    }

    let mut best = (0usize, 0u16);
    let mut second = 0u16;
    for (idx, &score) in scores.iter().enumerate() {
        if score > best.1 {
            if best.1 > second {
                second = best.1;
            }
            best = (idx, score);
        } else if score > second {
            second = score;
        }
    }
    let uncertain = best.1 < MIN_SCORE || best.1.saturating_sub(second) < MIN_MARGIN;
    if uncertain {
        None
    } else {
        Some(CATEGORIES[best.0])
    }
}

/// One-time upgrade pass for old auto-discovered rows still sitting in 待分类.
/// Fixed, manually locked or noted rows, rows in any user folder, registry leftovers,
/// dormant history, and deep-scan candidates are never candidates for this pass.
pub fn classify_unplaced(catalog: &mut Catalog, folders: &FolderTree) -> usize {
    let mut changed = 0;
    for item in &mut catalog.items {
        if item.pinned
            || item.folder_locked
            || !item.notes.trim().is_empty()
            || item.folder_id != F_INBOX
            || item.kind == ItemKind::Other
            || item.status != "normal"
        {
            continue;
        }
        let Some(folder) = classify(item) else {
            continue;
        };
        if folder == F_INBOX || !folders.contains(folder) {
            continue;
        }
        item.folder_id = folder.to_string();
        changed += 1;
    }
    changed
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
    fn known_apps_land_in_their_categories() {
        let cases = [
            (
                ItemKind::Exe,
                "Microsoft Word",
                r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE",
                "Microsoft Corporation",
                "cat01",
            ),
            (
                ItemKind::Exe,
                "IntelliJ IDEA 2026.1",
                r"C:\Program Files\JetBrains\IntelliJ IDEA 2026.1\bin\idea64.exe",
                "JetBrains s.r.o.",
                "cat02",
            ),
            (
                ItemKind::Exe,
                "Adobe Photoshop 2026",
                r"C:\Program Files\Adobe\Adobe Photoshop 2026\Photoshop.exe",
                "Adobe Inc.",
                "cat03",
            ),
            (
                ItemKind::Exe,
                "Google Chrome",
                r"C:\Program Files\Google\Chrome\Application\chrome.exe",
                "Google LLC",
                "cat04",
            ),
            (
                ItemKind::Exe,
                "PotPlayer",
                r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe",
                "Kakao Corp",
                "cat05",
            ),
            (
                ItemKind::Exe,
                "Everything",
                r"C:\Program Files\Everything\Everything.exe",
                "voidtools",
                "cat07",
            ),
            (
                ItemKind::Exe,
                "Bitwarden",
                r"C:\Users\me\AppData\Local\Programs\Bitwarden\Bitwarden.exe",
                "Bitwarden Inc.",
                "cat08",
            ),
            (
                ItemKind::Exe,
                "Notepad",
                r"C:\Windows\system32\notepad.exe",
                "Microsoft Corporation",
                "cat09",
            ),
            (
                ItemKind::Exe,
                "网易云音乐",
                r"D:\NetEase\CloudMusic\cloudmusic.exe",
                "网易",
                "cat05",
            ),
            (
                ItemKind::Exe,
                "火绒安全软件",
                r"C:\Program Files\Huorong\Sysdiag\bin\HipsMain.exe",
                "北京火绒网络科技有限公司",
                "cat08",
            ),
            (
                ItemKind::Exe,
                "微信",
                r"C:\Program Files\Tencent\Weixin\Weixin.exe",
                "Tencent",
                "cat04",
            ),
            (
                ItemKind::Exe,
                "Adobe Acrobat Reader",
                r"C:\Program Files\Adobe\Acrobat DC\Acrobat\Acrobat.exe",
                "Adobe Inc.",
                "cat01",
            ),
        ];
        for (kind, name, target, publisher, want) in cases {
            assert_eq!(
                classify(&item(kind, name, target, publisher)),
                Some(want),
                "{name}"
            );
        }
    }

    #[test]
    fn steam_kind_is_game_platform_even_when_name_has_other_words() {
        assert_eq!(
            classify(&item(
                ItemKind::Steam,
                "Counter-Strike 2",
                "steam://rungameid/730",
                "",
            )),
            Some("cat06")
        );
        assert_eq!(
            classify(&item(
                ItemKind::Steam,
                "Steam Music",
                "steam://rungameid/1",
                "",
            )),
            Some("cat06")
        );
    }

    #[test]
    fn clear_chinese_purpose_names_classify_but_vague_ones_do_not() {
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "未知音乐播放器",
                r"D:\Apps\player.exe",
                "",
            )),
            Some("cat05")
        );
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "未知播放器",
                r"D:\Apps\player.exe",
                ""
            )),
            None
        );
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "MysteryWidget",
                r"D:\Apps\mystery.exe",
                ""
            )),
            None
        );
    }

    #[test]
    fn ascii_keywords_respect_word_boundaries() {
        for name in ["DecodeMaster", "Mailbox", "GameChanger", "Music", "Reader"] {
            assert_eq!(
                classify(&item(
                    ItemKind::Exe,
                    name,
                    &format!(r"D:\Apps\{name}.exe"),
                    ""
                )),
                None,
                "{name} must not match a generic word inside another word"
            );
        }
    }

    #[test]
    fn conflicting_categories_are_left_for_the_user() {
        // Media and design each claim one equally strong product word.
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "PotPlayer Photoshop",
                r"D:\Apps\MysteryDemo.exe",
                "",
            )),
            None
        );
    }

    #[test]
    fn short_builtin_names_do_not_steal_unrelated_apps() {
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "照片恢复工具",
                r"D:\Apps\recovery.exe",
                "",
            )),
            None
        );
        assert_eq!(
            classify(&item(
                ItemKind::StoreApp,
                "照片",
                "Microsoft.Windows.Photos_8wekyb3d8bbwe!App",
                "Microsoft Corporation",
            )),
            Some(CAT_MEDIA)
        );
        assert_eq!(
            classify(&item(
                ItemKind::StoreApp,
                "未知商店应用",
                "Vendor.Unknown_123!App",
                "Vendor",
            )),
            None
        );
    }

    #[test]
    fn vendor_path_and_publisher_alone_do_not_guess_a_category() {
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "Adobe Connect",
                r"C:\Program Files\Adobe\Adobe Connect\Connect.exe",
                "Adobe Inc.",
            )),
            None
        );
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "NVIDIA Broadcast",
                r"C:\Program Files\NVIDIA Corporation\NVIDIA Broadcast\NVIDIA Broadcast.exe",
                "NVIDIA Corporation",
            )),
            None
        );
    }

    #[test]
    fn builtin_names_require_windows_or_microsoft_store_provenance() {
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "Camera",
                r"D:\Apps\VendorCam\Camera.exe",
                "Vendor",
            )),
            None
        );
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "Camera",
                r"D:\Apps\VendorCam\Settings.exe",
                "Vendor",
            )),
            None
        );
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "Camera",
                r"C:\Windows\System32\Camera.exe",
                "",
            )),
            Some(CAT_BUILTIN)
        );
        assert_eq!(
            classify(&item(
                ItemKind::StoreApp,
                "相机",
                "Microsoft.WindowsCamera_8wekyb3d8bbwe!App",
                "Microsoft Corporation",
            )),
            Some(CAT_MEDIA)
        );
        // Real AppsFolder entry for Settings: publisher is empty and the package
        // family starts with `windows.`, not `microsoft.`.
        assert_eq!(
            classify(&item(
                ItemKind::StoreApp,
                "设置",
                "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
                "",
            )),
            Some(CAT_BUILTIN)
        );
        assert_eq!(
            classify(&item(
                ItemKind::StoreApp,
                "Camera",
                "windows.fakecamera_12345!App",
                "Vendor",
            )),
            None
        );
    }

    #[test]
    fn curated_catalog_beats_wrapper_executables_and_fixes_steam_tools() {
        let cases = [
            (
                ItemKind::Exe,
                "Anaconda Prompt",
                r"C:\Windows\System32\cmd.exe",
                "",
                CAT_DEV,
            ),
            (
                ItemKind::Exe,
                "Developer PowerShell for VS",
                r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
                "",
                CAT_DEV,
            ),
            (
                ItemKind::Exe,
                "Unity Hub",
                r"C:\Program Files\Unity Hub\Unity Hub.exe",
                "",
                CAT_DEV,
            ),
            (
                ItemKind::Steam,
                "OBS Studio",
                "steam://rungameid/1905180",
                "",
                CAT_MEDIA,
            ),
            (
                ItemKind::StoreApp,
                "电影和电视",
                "Microsoft.ZuneVideo_8wekyb3d8bbwe!Microsoft.ZuneVideo",
                "",
                CAT_MEDIA,
            ),
            (
                ItemKind::Exe,
                "Geek Uninstaller",
                r"E:\geek卸载软件\geek.exe",
                "",
                CAT_SECURITY,
            ),
            (
                ItemKind::Exe,
                "远程桌面连接",
                r"C:\Windows\system32\mstsc.exe",
                "",
                CAT_BUILTIN,
            ),
            (
                ItemKind::Exe,
                "Access 2024",
                r"C:\Program Files\Microsoft Office\root\Office16\MSACCESS.EXE",
                "Microsoft Corporation",
                CAT_OFFICE,
            ),
            (
                ItemKind::Script,
                "My Automation",
                r"C:\Windows\System32\wscript.exe",
                "",
                CAT_DEV,
            ),
        ];
        for (kind, name, target, publisher, want) in cases {
            assert_eq!(
                classify(&item(kind, name, target, publisher)),
                Some(want),
                "{name}"
            );
        }
    }

    #[test]
    fn legacy_migration_only_classifies_unfixed_regular_inbox_rows() {
        use crate::catalog::Catalog;
        use crate::folders::{FolderTree, F_INBOX, F_PENDING};

        let mut catalog = Catalog::new();
        let add = |catalog: &mut Catalog,
                   id: &str,
                   kind: ItemKind,
                   name: &str,
                   target: &str,
                   folder: &str| {
            let mut it = item(kind, name, target, "");
            it.id = id.into();
            it.folder_id = folder.into();
            catalog.insert_or_replace(it);
        };
        add(
            &mut catalog,
            "auto-photo",
            ItemKind::Exe,
            "Photoshop 2026",
            r"C:\Program Files\Adobe\Photoshop.exe",
            F_INBOX,
        );
        add(
            &mut catalog,
            "auto-sleepy",
            ItemKind::Exe,
            "PotPlayer",
            r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe",
            F_INBOX,
        );
        catalog.get_mut("auto-sleepy").unwrap().status = "dormant".into();
        add(
            &mut catalog,
            "auto-store",
            ItemKind::StoreApp,
            "照片",
            "Microsoft.Windows.Photos_123!App",
            F_INBOX,
        );
        add(
            &mut catalog,
            "manual-photo",
            ItemKind::Exe,
            "Photoshop",
            r"C:\Adobe\Photoshop.exe",
            "cat01",
        );
        add(
            &mut catalog,
            "fixed-inbox",
            ItemKind::Exe,
            "Photoshop",
            r"C:\Adobe\Photoshop.exe",
            F_INBOX,
        );
        catalog.get_mut("fixed-inbox").unwrap().pinned = true;
        add(
            &mut catalog,
            "locked-photo",
            ItemKind::Exe,
            "Photoshop",
            r"C:\Adobe\Photoshop.exe",
            F_INBOX,
        );
        catalog.get_mut("locked-photo").unwrap().folder_locked = true;
        add(
            &mut catalog,
            "noted-photo",
            ItemKind::Exe,
            "Photoshop",
            r"C:\Adobe\Photoshop.exe",
            F_INBOX,
        );
        catalog.get_mut("noted-photo").unwrap().notes = "自己留着".into();
        add(
            &mut catalog,
            "unknown",
            ItemKind::Exe,
            "MysteryWidget",
            r"C:\Apps\MysteryWidget.exe",
            F_INBOX,
        );
        add(
            &mut catalog,
            "deep",
            ItemKind::Exe,
            "Everything",
            r"C:\Apps\Everything.exe",
            F_PENDING,
        );
        catalog.get_mut("deep").unwrap().status = "deep_unclaimed".into();
        add(
            &mut catalog,
            "registry",
            ItemKind::Other,
            "Microsoft Office",
            r"C:\Program Files\Microsoft Office",
            F_INBOX,
        );
        let folders = FolderTree::default_tree();
        let count = classify_unplaced(&mut catalog, &folders);
        assert_eq!(count, 2);
        assert_eq!(catalog.get("auto-photo").unwrap().folder_id, CAT_DESIGN);
        // A dormant historical row keeps its old inbox placement: v2 never wakes or moves it.
        assert_eq!(catalog.get("auto-sleepy").unwrap().folder_id, F_INBOX);
        assert_eq!(catalog.get("auto-sleepy").unwrap().status, "dormant");
        assert_eq!(catalog.get("auto-store").unwrap().folder_id, CAT_MEDIA);
        assert_eq!(catalog.get("manual-photo").unwrap().folder_id, "cat01");
        assert_eq!(catalog.get("fixed-inbox").unwrap().folder_id, F_INBOX);
        assert_eq!(catalog.get("locked-photo").unwrap().folder_id, F_INBOX);
        assert_eq!(catalog.get("noted-photo").unwrap().folder_id, F_INBOX);
        assert_eq!(catalog.get("unknown").unwrap().folder_id, F_INBOX);
        assert_eq!(catalog.get("deep").unwrap().folder_id, F_PENDING);
        assert_eq!(catalog.get("registry").unwrap().folder_id, F_INBOX);

        // Another pass changes nothing: old items that were intentionally left in inbox stay there.
        assert_eq!(classify_unplaced(&mut catalog, &folders), 0);
    }

    #[test]
    fn legacy_migration_does_not_write_into_a_deleted_category() {
        use crate::catalog::Catalog;
        use crate::folders::{FolderTree, F_INBOX};

        let mut folders = FolderTree::default_tree();
        folders.delete("cat03").unwrap();
        let mut catalog = Catalog::new();
        let mut photo = item(
            ItemKind::Exe,
            "Photoshop",
            r"C:\Adobe\Photoshop.exe",
            "Adobe Inc.",
        );
        photo.id = "photo".into();
        photo.folder_id = F_INBOX.into();
        catalog.insert_or_replace(photo);
        assert_eq!(classify_unplaced(&mut catalog, &folders), 0);
        assert_eq!(catalog.get("photo").unwrap().folder_id, F_INBOX);
    }

    #[test]
    fn curated_steam_tool_wallpaper_engine_goes_to_system_tools_but_games_stay_games() {
        assert_eq!(
            classify(&item(
                ItemKind::Steam,
                "Wallpaper Engine",
                "steam://rungameid/431960",
                "Wallpaper Engine Team",
            )),
            Some(CAT_SYSTEM)
        );
        assert_eq!(
            classify(&item(
                ItemKind::Steam,
                "Steam Music",
                "steam://rungameid/999999",
                "",
            )),
            Some(CAT_GAMES)
        );
    }

    #[test]
    fn bare_steam_name_alias_no_longer_steals_engine_suffix() {
        // The real CLANNAD engine is curated explicitly in app_catalog, not via a bare "steam" word.
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "SiglusEngine_Steam",
                r"E:\BaiduNetdiskDownload\CLANNAD\CLANNAD\SiglusEngine_Steam.exe",
                "",
            )),
            Some(CAT_GAMES)
        );
        assert!(NAME_ALIASES
            .iter()
            .all(|(_, terms)| !terms.contains(&"steam")));
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "MysteryRenderer_Steam",
                r"D:\Apps\renderer\MysteryRenderer_Steam.exe",
                "",
            )),
            None
        );
        assert_eq!(
            classify(&item(
                ItemKind::Exe,
                "Steam",
                r"D:\Steam\Steam.exe",
                "Valve",
            )),
            Some(CAT_GAMES)
        );
    }

    #[test]
    fn builtin_publisher_score_is_removed_and_non_builtin_falls_through() {
        assert!(PUBLISHERS
            .iter()
            .all(|(category, _)| *category != CAT_BUILTIN));
        // "终端" alone would be an exact built-in name (cat09) plus weak dev evidence;
        // JetBrains path/publisher add real dev evidence. Without Windows provenance the
        // built-in bucket must be zeroed before choosing a winner, leaving the dev score.
        let fake_terminal = item(
            ItemKind::Exe,
            "终端",
            r"C:\Program Files\JetBrains\vendorapp.exe",
            "JetBrains s.r.o.",
        );
        assert!(!is_windows_builtin(&fake_terminal));
        assert_eq!(classify(&fake_terminal), Some(CAT_DEV));
        for prefix in [
            "microsoftwindows.client.cbs_cw5n1h2txyewy!webexperiencehost",
            "microsoftwindows.client.coreai_cw5n1h2txyewy!clicktodoapp",
        ] {
            let store = item(ItemKind::StoreApp, "内置入口", prefix, "");
            assert!(is_windows_builtin(&store));
        }
    }
}
