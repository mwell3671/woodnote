use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    Exe,
    Shortcut,
    StoreApp,
    Steam,
    Script,
    Other,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exe => "exe",
            Self::Shortcut => "lnk",
            Self::StoreApp => "appid",
            Self::Steam => "steam",
            Self::Script => "script",
            Self::Other => "other",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "exe" | "便携版" | "安装版" | "开发工具" | "游戏平台" | "游戏工具" | "系统组件" => {
                Self::Exe
            }
            "lnk" | "shortcut" => Self::Shortcut,
            "appid" | "store" | "商店应用" | "商店自带" | "appsfolder 应用" => {
                Self::StoreApp
            }
            "系统自带" => Self::Exe,
            "steam" | "steam 游戏" | "steam 应用" => Self::Steam,
            "script" | "本地脚本" => Self::Script,
            _ => Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Exe => "应用",
            Self::Shortcut => "快捷方式",
            Self::StoreApp => "商店应用",
            Self::Steam => "Steam 游戏",
            Self::Script => "脚本",
            Self::Other => "其他",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppItem {
    pub id: String,
    pub kind: ItemKind,
    pub name: String,
    pub folder_id: String,
    pub target: String,
    pub args: String,
    pub notes: String,
    pub hidden: bool,
    pub pinned: bool,
    /// The user placed this item in its current folder. Automatic classification
    /// and the one-time legacy inbox pass must never move it again.
    pub folder_locked: bool,
    /// normal | deep_unclaimed | deep_claimed
    pub status: String,
    pub version: String,
    pub publisher: String,
    pub source: String,
}

impl AppItem {
    pub fn is_deep_unclaimed(&self) -> bool {
        self.status == "deep_unclaimed"
    }

    pub fn launchable(&self) -> bool {
        !self.target.trim().is_empty()
            && self.kind != ItemKind::Other
            && !(self.kind == ItemKind::StoreApp && self.target == "arp-only")
    }
}

impl fmt::Display for AppItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", self.name, self.kind.label())
    }
}
