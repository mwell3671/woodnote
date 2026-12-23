use std::path::Path;

use crate::tsv::{read_tsv, write_tsv_atomic};

const HEADER: [&str; 2] = ["key", "value"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Outline,
    Canvas,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasMode {
    Life,
    Edit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub view: ViewMode,
    pub canvas_mode: CanvasMode,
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
    pub manual_layout: bool,
    /// Revision of the automatic canvas layout. Older saved cameras are refitted once when the
    /// geometry changes (for example the radial fan replacing the single-column tree).
    pub canvas_layout_rev: u32,
}

pub const CANVAS_LAYOUT_REV: u32 = 2;

impl Default for Settings {
    fn default() -> Self {
        Self {
            view: ViewMode::Outline,
            canvas_mode: CanvasMode::Life,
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
            manual_layout: false,
            canvas_layout_rev: 0,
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
            ("manual_layout", bool_s(self.manual_layout)),
            ("canvas_layout_rev", self.canvas_layout_rev.to_string()),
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
                "zoom" => s.zoom = v.parse::<f32>().unwrap_or(1.0).clamp(0.2, 2.0),
                "outline_scroll" => s.outline_scroll = v.parse().unwrap_or(0).max(0),
                "theme" => s.theme = v.to_string(),
                "manual_layout" => s.manual_layout = v == "1",
                "canvas_layout_rev" => s.canvas_layout_rev = v.parse().unwrap_or(0),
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
    fn settings_round_trip() {
        let s = Settings {
            view: ViewMode::Canvas,
            canvas_mode: CanvasMode::Edit,
            animation: false,
            show_system: true,
            window_x: 100,
            window_y: 50,
            zoom: 1.25,
            manual_layout: true,
            ..Settings::default()
        };
        let back = Settings::from_rows(&s.rows()).unwrap();
        assert_eq!(back, s);
    }
}
