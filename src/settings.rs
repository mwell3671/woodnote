use std::path::Path;

use crate::tsv::{read_tsv, write_tsv_atomic};

const HEADER: [&str; 2] = ["key", "value"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Outline,
    Canvas,
}

/// Explicit canvas presentation mode chosen by the user; never inferred from node coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CanvasRender {
    #[default]
    PaperFolio,
    PaperColumns,
    BranchTree,
}

impl CanvasRender {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PaperFolio => "paper_folio",
            Self::PaperColumns => "paper_columns",
            Self::BranchTree => "branch_tree",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "paper" | "paper_folio" => Self::PaperFolio,
            "paper_columns" => Self::PaperColumns,
            "branch" | "branch_tree" => Self::BranchTree,
            _ => Self::PaperFolio,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PaperFolio => "纸叶",
            Self::PaperColumns => "纸列",
            Self::BranchTree => "枝图",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasMode {
    Life,
    Edit,
}

pub fn is_managed_canvas_background(name: &str) -> bool {
    if !name.starts_with("canvas_background_") || name.contains(['/', '\\', ':']) {
        return false;
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some("png" | "jpg" | "jpeg" | "bmp" | "gif" | "tif" | "tiff")
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CanvasDirection {
    Center,
    Left,
    #[default]
    Right,
}

impl CanvasDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "center" => Self::Center,
            "left" => Self::Left,
            _ => Self::Right,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Center => "中心发散",
            Self::Left => "向左发散",
            Self::Right => "向右发散",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CanvasStyle {
    Tidy,
    #[default]
    Repel,
}

impl CanvasStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tidy => "tidy",
            Self::Repel => "repel",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "tidy" => Self::Tidy,
            _ => Self::Repel,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Tidy => "整齐排列",
            Self::Repel => "互斥排列",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CanvasPreset {
    pub direction: CanvasDirection,
    pub style: CanvasStyle,
}

impl CanvasPreset {
    pub const fn new(direction: CanvasDirection, style: CanvasStyle) -> Self {
        Self { direction, style }
    }

    pub fn as_str(self) -> &'static str {
        match (self.direction, self.style) {
            (CanvasDirection::Center, CanvasStyle::Tidy) => "center-tidy",
            (CanvasDirection::Center, CanvasStyle::Repel) => "center-repel",
            (CanvasDirection::Left, CanvasStyle::Tidy) => "left-tidy",
            (CanvasDirection::Left, CanvasStyle::Repel) => "left-repel",
            (CanvasDirection::Right, CanvasStyle::Tidy) => "right-tidy",
            (CanvasDirection::Right, CanvasStyle::Repel) => "right-repel",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "center-tidy" => Self::new(CanvasDirection::Center, CanvasStyle::Tidy),
            "center" | "center-repel" => Self::new(CanvasDirection::Center, CanvasStyle::Repel),
            "left-tidy" => Self::new(CanvasDirection::Left, CanvasStyle::Tidy),
            "left" | "left-repel" => Self::new(CanvasDirection::Left, CanvasStyle::Repel),
            "right-tidy" | "tidy" => Self::new(CanvasDirection::Right, CanvasStyle::Tidy),
            _ => Self::default(),
        }
    }

    pub fn all() -> [Self; 6] {
        [
            Self::new(CanvasDirection::Left, CanvasStyle::Tidy),
            Self::new(CanvasDirection::Left, CanvasStyle::Repel),
            Self::new(CanvasDirection::Center, CanvasStyle::Tidy),
            Self::new(CanvasDirection::Center, CanvasStyle::Repel),
            Self::new(CanvasDirection::Right, CanvasStyle::Tidy),
            Self::new(CanvasDirection::Right, CanvasStyle::Repel),
        ]
    }

    pub fn name(self) -> String {
        format!("{} · {}", self.direction.label(), self.style.label())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupingMode {
    #[default]
    Category,
    Initial,
}

impl GroupingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Category => "category",
            Self::Initial => "initial",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "initial" => Self::Initial,
            _ => Self::Category,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Category => "自分类",
            Self::Initial => "首字母",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub view: ViewMode,
    pub canvas_mode: CanvasMode,
    pub canvas_preset: CanvasPreset,
    /// Paper folios/ledgers by default; the spring branch fan remains available in More.
    pub canvas_render: CanvasRender,
    /// Category uses the real folder tree; Initial is a transient alphabetical view.
    pub grouping: GroupingMode,
    pub animation: bool,
    pub show_system: bool,
    pub show_hidden: bool,
    pub window_x: i32,
    pub window_y: i32,
    pub window_w: i32,
    pub window_h: i32,
    pub maximized: bool,
    pub camera_x: f32,
    pub camera_y: f32,
    pub zoom: f32,
    pub outline_scroll: i32,
    pub theme: String,
    /// File name inside the data directory, never an absolute path or URL.
    pub canvas_background: String,
    /// When true, follow the current Windows desktop wallpaper (live during slideshows).
    pub canvas_wallpaper: bool,
    /// Background self-update checks on launch and periodically while running.
    pub auto_update: bool,
    /// Revision of the automatic canvas layout. Older saved cameras are refitted once when the
    /// geometry changes (for example the radial fan replacing the single-column tree).
    pub canvas_layout_rev: u32,
    /// One-time revision of the offline classifier for old rows left in 待分类.
    pub auto_classify_rev: u32,
}

pub const CANVAS_LAYOUT_REV: u32 = 3;
pub const AUTO_CLASSIFY_REV: u32 = 2;

impl Default for Settings {
    fn default() -> Self {
        Self {
            view: ViewMode::Outline,
            canvas_mode: CanvasMode::Life,
            canvas_preset: CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel),
            canvas_render: CanvasRender::PaperFolio,
            grouping: GroupingMode::Category,
            animation: true,
            show_system: false,
            show_hidden: false,
            window_x: i32::MIN,
            window_y: i32::MIN,
            window_w: 1240,
            window_h: 760,
            maximized: false,
            camera_x: 64.0,
            camera_y: -1.0,
            zoom: 1.0,
            outline_scroll: 0,
            theme: "warm".into(),
            canvas_background: String::new(),
            canvas_wallpaper: false,
            auto_update: true,
            canvas_layout_rev: 0,
            auto_classify_rev: 0,
        }
    }
}

impl Settings {
    pub fn rows(&self) -> Vec<Vec<String>> {
        let pairs = [
            (
                "view",
                if self.view == ViewMode::Outline {
                    "outline"
                } else {
                    "canvas"
                }
                .to_string(),
            ),
            (
                "canvas_mode",
                if self.canvas_mode == CanvasMode::Life {
                    "life"
                } else {
                    "edit"
                }
                .to_string(),
            ),
            (
                "canvas_direction",
                self.canvas_preset.direction.as_str().to_string(),
            ),
            (
                "canvas_style",
                self.canvas_preset.style.as_str().to_string(),
            ),
            ("canvas_render", self.canvas_render.as_str().to_string()),
            ("group_mode", self.grouping.as_str().to_string()),
            ("animation", bool_s(self.animation)),
            ("show_system", bool_s(self.show_system)),
            ("show_hidden", bool_s(self.show_hidden)),
            ("window_x", self.window_x.to_string()),
            ("window_y", self.window_y.to_string()),
            ("window_w", self.window_w.to_string()),
            ("window_h", self.window_h.to_string()),
            ("maximized", bool_s(self.maximized)),
            ("camera_x", format!("{:.2}", self.camera_x)),
            ("camera_y", format!("{:.2}", self.camera_y)),
            ("zoom", format!("{:.3}", self.zoom)),
            ("outline_scroll", self.outline_scroll.to_string()),
            ("theme", self.theme.clone()),
            ("canvas_background", self.canvas_background.clone()),
            ("canvas_wallpaper", bool_s(self.canvas_wallpaper)),
            ("auto_update", bool_s(self.auto_update)),
            ("canvas_layout_rev", self.canvas_layout_rev.to_string()),
            ("auto_classify_rev", self.auto_classify_rev.to_string()),
        ];
        let mut rows = vec![HEADER.iter().map(|s| s.to_string()).collect::<Vec<_>>()];
        for (k, v) in pairs {
            rows.push(vec![k.to_string(), v]);
        }
        rows
    }

    pub fn from_rows(rows: &[Vec<String>]) -> Result<Self, String> {
        let mut s = Self::default();
        if rows.is_empty() {
            return Ok(s);
        }
        let header: Vec<&str> = rows[0].iter().map(|x| x.as_str()).collect();
        if header != HEADER {
            return Err("settings.tsv 表头不符".into());
        }
        for row in rows.iter().skip(1) {
            if row.len() != 2 {
                continue;
            }
            let (k, v) = (row[0].as_str(), row[1].as_str());
            match k {
                "view" => {
                    s.view = if v == "canvas" {
                        ViewMode::Canvas
                    } else {
                        ViewMode::Outline
                    }
                }
                "canvas_mode" => {
                    s.canvas_mode = if v == "edit" {
                        CanvasMode::Edit
                    } else {
                        CanvasMode::Life
                    }
                }
                "canvas_direction" => {
                    s.canvas_preset.direction = CanvasDirection::parse(v);
                }
                "canvas_style" => s.canvas_preset.style = CanvasStyle::parse(v),
                "canvas_render" => s.canvas_render = CanvasRender::parse(v),
                "group_mode" => s.grouping = GroupingMode::parse(v),
                // Legacy flat modes stay readable so an upgrade keeps the closest arrangement.
                "canvas_flow" => s.canvas_preset = CanvasPreset::parse(v),
                "animation" => s.animation = v != "0",
                "show_system" => s.show_system = v == "1",
                "show_hidden" => s.show_hidden = v == "1",
                "window_x" => s.window_x = v.parse().unwrap_or(i32::MIN),
                "window_y" => s.window_y = v.parse().unwrap_or(i32::MIN),
                "window_w" => s.window_w = v.parse().unwrap_or(1240).clamp(800, 8000),
                "window_h" => s.window_h = v.parse().unwrap_or(760).clamp(520, 6000),
                "maximized" => s.maximized = v == "1",
                "camera_x" => s.camera_x = v.parse().unwrap_or(64.0),
                "camera_y" => s.camera_y = v.parse().unwrap_or(-1.0),
                "zoom" => s.zoom = v.parse::<f32>().unwrap_or(1.0).clamp(0.02, 2.0),
                "outline_scroll" => s.outline_scroll = v.parse().unwrap_or(0).max(0),
                "theme" => s.theme = v.to_string(),
                "canvas_background" => {
                    if is_managed_canvas_background(v) {
                        s.canvas_background = v.to_string();
                    }
                }
                "canvas_wallpaper" => s.canvas_wallpaper = v == "1",
                "auto_update" => s.auto_update = v != "0",
                "canvas_layout_rev" => s.canvas_layout_rev = v.parse().unwrap_or(0),
                "auto_classify_rev" => s.auto_classify_rev = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        Ok(s)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let rows = read_tsv(path)?;
        Self::from_rows(&rows)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        write_tsv_atomic(path, &self.rows(), false)
    }
}

fn bool_s(v: bool) -> String {
    if v {
        "1".into()
    } else {
        "0".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_background_setting_only_accepts_managed_image_names() {
        assert!(is_managed_canvas_background("canvas_background_123.png"));
        assert!(is_managed_canvas_background("canvas_background_9.JPEG"));
        assert!(!is_managed_canvas_background("catalog.tsv"));
        assert!(!is_managed_canvas_background("canvas_background_x.exe"));
        assert!(!is_managed_canvas_background("../canvas_background_x.png"));
        assert!(!is_managed_canvas_background(
            "folder/canvas_background_x.png"
        ));
        let rows = vec![
            vec!["key".into(), "value".into()],
            vec!["canvas_background".into(), "catalog.tsv".into()],
        ];
        assert_eq!(
            Settings::from_rows(&rows).unwrap().canvas_background,
            String::new()
        );
    }

    #[test]
    fn canvas_render_defaults_to_paper_folio_migrates_legacy_and_persists_all_three() {
        assert_eq!(Settings::default().canvas_render, CanvasRender::PaperFolio);
        for mode in [
            CanvasRender::PaperFolio,
            CanvasRender::PaperColumns,
            CanvasRender::BranchTree,
        ] {
            let s = Settings {
                canvas_render: mode,
                ..Settings::default()
            };
            let back = Settings::from_rows(&s.rows()).unwrap();
            assert_eq!(back.canvas_render, mode);
        }
        for (legacy_val, expected) in [
            ("paper", CanvasRender::PaperFolio),
            ("branch", CanvasRender::BranchTree),
            ("paper_columns", CanvasRender::PaperColumns),
            ("branch_tree", CanvasRender::BranchTree),
        ] {
            let rows = vec![
                vec!["key".into(), "value".into()],
                vec!["canvas_render".into(), legacy_val.into()],
            ];
            assert_eq!(Settings::from_rows(&rows).unwrap().canvas_render, expected);
        }
        let legacy = Settings::from_rows(&[vec!["key".into(), "value".into()]]).unwrap();
        assert_eq!(legacy.canvas_render, CanvasRender::PaperFolio);
    }

    #[test]
    fn new_installations_default_to_the_centred_layout() {
        assert_eq!(
            Settings::default().canvas_preset,
            CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel)
        );
    }

    #[test]
    fn settings_round_trip() {
        let s = Settings {
            view: ViewMode::Canvas,
            canvas_mode: CanvasMode::Edit,
            canvas_preset: CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Tidy),
            animation: false,
            show_system: true,
            window_x: 100,
            window_y: 50,
            zoom: 1.25,
            ..Settings::default()
        };
        let back = Settings::from_rows(&s.rows()).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn legacy_canvas_flows_migrate_to_expected_direction_and_style() {
        for (old, want) in [
            ("center", (CanvasDirection::Center, CanvasStyle::Repel)),
            ("left", (CanvasDirection::Left, CanvasStyle::Repel)),
            ("right", (CanvasDirection::Right, CanvasStyle::Repel)),
            ("tidy", (CanvasDirection::Right, CanvasStyle::Tidy)),
        ] {
            let rows = vec![
                vec!["key".into(), "value".into()],
                vec!["canvas_flow".into(), old.into()],
            ];
            let got = Settings::from_rows(&rows).unwrap().canvas_preset;
            assert_eq!((got.direction, got.style), want);
        }
        for preset in CanvasPreset::all() {
            assert_eq!(CanvasPreset::parse(preset.as_str()), preset);
        }
    }
}
