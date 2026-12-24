use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::settings::CanvasPreset;
use crate::tsv::{read_tsv, write_tsv_atomic};

const HEADER: [&str; 3] = ["id", "x", "y"];
const LAYOUTS_HEADER: [&str; 4] = ["layout", "id", "x", "y"];
const SIZES_HEADER: [&str; 3] = ["id", "w", "h"];
pub const MIN_NODE_W: f32 = 120.0;
pub const MAX_NODE_W: f32 = 640.0;
pub const MIN_NODE_H: f32 = 32.0;
pub const MAX_NODE_H: f32 = 240.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ManualLayout {
    /// Absolute world coordinates of every node (folders and apps) when manual layout is active.
    pub coords: HashMap<String, (f32, f32)>,
}

impl ManualLayout {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.coords.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<(f32, f32)> {
        self.coords.get(id).copied()
    }

    pub fn set(&mut self, id: &str, x: f32, y: f32) {
        self.coords
            .insert(id.to_string(), (x.max(-1_000_000.0), y.max(-1_000_000.0)));
    }

    pub fn translate_subtree(&mut self, ids: &[String], dx: f32, dy: f32) {
        for id in ids {
            if let Some((x, y)) = self.coords.get(id).copied() {
                self.set(id, x + dx, y + dy);
            }
        }
    }

    pub fn retain_ids(&mut self, keep: &std::collections::HashSet<String>) {
        self.coords.retain(|k, _| keep.contains(k));
    }

    pub fn rows(&self) -> Vec<Vec<String>> {
        let mut rows = vec![HEADER.iter().map(|s| s.to_string()).collect::<Vec<_>>()];
        let mut keys: Vec<&String> = self.coords.keys().collect();
        keys.sort();
        for id in keys {
            let (x, y) = self.coords[id];
            rows.push(vec![id.clone(), format!("{x:.2}"), format!("{y:.2}")]);
        }
        rows
    }

    pub fn from_rows(rows: &[Vec<String>]) -> Result<Self, String> {
        if rows.is_empty() {
            return Ok(Self::new());
        }
        let header: Vec<&str> = rows[0].iter().map(|s| s.as_str()).collect();
        if header != HEADER {
            return Err("layout.tsv 表头不符".into());
        }
        let mut out = Self::new();
        for (ln, row) in rows.iter().enumerate().skip(1) {
            if row.len() != 3 {
                return Err(format!("layout.tsv 第 {} 行列数错误", ln + 1));
            }
            let x: f32 = row[1]
                .parse()
                .map_err(|_| format!("layout.tsv 第 {} 行 x 非数字", ln + 1))?;
            let y: f32 = row[2]
                .parse()
                .map_err(|_| format!("layout.tsv 第 {} 行 y 非数字", ln + 1))?;
            if !x.is_finite() || !y.is_finite() || x.abs() > 1_000_000.0 || y.abs() > 1_000_000.0 {
                return Err(format!("layout.tsv 第 {} 行坐标越界", ln + 1));
            }
            out.coords.insert(row[0].clone(), (x, y));
        }
        Ok(out)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::new());
        }
        let rows = read_tsv(path)?;
        Self::from_rows(&rows)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if self.coords.is_empty() {
            if path.exists() {
                std::fs::remove_file(path).map_err(|e| format!("移除旧 layout.tsv 失败：{e}"))?;
            }
            return Ok(());
        }
        write_tsv_atomic(path, &self.rows(), true)
    }

    pub fn reset(&mut self, path: &Path) -> Result<(), String> {
        self.coords.clear();
        self.save(path)
    }
}

/// Hand-placed coordinates are scoped to one direction + arrangement pair. Moving to another
/// preset must leave this snapshot untouched so returning to it feels like coming back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ManualLayouts {
    pub snapshots: BTreeMap<CanvasPreset, ManualLayout>,
}

impl ManualLayouts {
    pub fn get(&self, preset: CanvasPreset) -> Option<&ManualLayout> {
        self.snapshots.get(&preset)
    }

    pub fn set(&mut self, preset: CanvasPreset, layout: ManualLayout) {
        if layout.is_empty() {
            self.snapshots.remove(&preset);
        } else {
            self.snapshots.insert(preset, layout);
        }
    }

    pub fn take(&mut self, preset: CanvasPreset) -> ManualLayout {
        self.snapshots.remove(&preset).unwrap_or_default()
    }

    pub fn forget_node(&mut self, id: &str) {
        for layout in self.snapshots.values_mut() {
            layout.coords.remove(id);
        }
        self.snapshots.retain(|_, layout| !layout.is_empty());
    }

    pub fn rows(&self) -> Vec<Vec<String>> {
        let mut rows = vec![LAYOUTS_HEADER
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()];
        for (preset, layout) in &self.snapshots {
            let mut ids: Vec<&String> = layout.coords.keys().collect();
            ids.sort();
            for id in ids {
                let (x, y) = layout.coords[id];
                rows.push(vec![
                    preset.as_str().to_string(),
                    id.clone(),
                    format!("{x:.2}"),
                    format!("{y:.2}"),
                ]);
            }
        }
        rows
    }

    pub fn from_rows(rows: &[Vec<String>]) -> Result<Self, String> {
        if rows.is_empty() {
            return Ok(Self::default());
        }
        let header: Vec<&str> = rows[0].iter().map(|s| s.as_str()).collect();
        if header != LAYOUTS_HEADER {
            return Err("layouts.tsv 表头不符".into());
        }
        let mut out = Self::default();
        for (ln, row) in rows.iter().enumerate().skip(1) {
            if row.len() != 4 {
                return Err(format!("layouts.tsv 第 {} 行列数错误", ln + 1));
            }
            let preset = CanvasPreset::parse(&row[0]);
            if preset.as_str() != row[0] {
                return Err(format!("layouts.tsv 第 {} 行布局或条目无效", ln + 1));
            }
            let x: f32 = row[2]
                .parse()
                .map_err(|_| format!("layouts.tsv 第 {} 行 x 非数字", ln + 1))?;
            let y: f32 = row[3]
                .parse()
                .map_err(|_| format!("layouts.tsv 第 {} 行 y 非数字", ln + 1))?;
            if !x.is_finite() || !y.is_finite() || x.abs() > 1_000_000.0 || y.abs() > 1_000_000.0 {
                return Err(format!("layouts.tsv 第 {} 行坐标越界", ln + 1));
            }
            out.snapshots
                .entry(preset)
                .or_default()
                .coords
                .insert(row[1].clone(), (x, y));
        }
        Ok(out)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let rows = read_tsv(path)?;
        Self::from_rows(&rows)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        // Keep the header-only file when the last snapshot is cleared. Its existence is also
        // the migration marker; deleting it would let the retained legacy layout.tsv resurrect
        // coordinates the user explicitly reset on the next launch.
        write_tsv_atomic(path, &self.rows(), true)
    }
}

pub fn resize_dimensions(
    orig_w: f32,
    orig_h: f32,
    dx: f32,
    dy: f32,
    snap_to_grid: bool,
) -> (f32, f32) {
    let mut w = (orig_w + dx).clamp(MIN_NODE_W, MAX_NODE_W);
    let mut h = (orig_h + dy).clamp(MIN_NODE_H, MAX_NODE_H);
    if snap_to_grid {
        w = ((w / 8.0).round() * 8.0).clamp(MIN_NODE_W, MAX_NODE_W);
        h = ((h / 8.0).round() * 8.0).clamp(MIN_NODE_H, MAX_NODE_H);
    }
    (w, h)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeSizes {
    pub sizes: HashMap<String, (f32, f32)>,
}

impl NodeSizes {
    pub fn get(&self, id: &str) -> Option<(f32, f32)> {
        self.sizes.get(id).copied()
    }

    pub fn set(&mut self, id: &str, w: f32, h: f32) {
        if id == crate::folders::ROOT || !w.is_finite() || !h.is_finite() {
            return;
        }
        self.sizes.insert(
            id.to_string(),
            (
                w.clamp(MIN_NODE_W, MAX_NODE_W),
                h.clamp(MIN_NODE_H, MAX_NODE_H),
            ),
        );
    }

    pub fn remove(&mut self, id: &str) {
        self.sizes.remove(id);
    }

    pub fn rows(&self) -> Vec<Vec<String>> {
        let mut rows = vec![SIZES_HEADER
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()];
        let mut keys: Vec<&String> = self.sizes.keys().collect();
        keys.sort();
        for id in keys {
            let (w, h) = self.sizes[id];
            rows.push(vec![id.clone(), format!("{w:.2}"), format!("{h:.2}")]);
        }
        rows
    }

    pub fn from_rows(rows: &[Vec<String>]) -> Result<Self, String> {
        let Some(header) = rows.first() else {
            return Ok(Self::default());
        };
        let got: Vec<&str> = header.iter().map(|s| s.as_str()).collect();
        if got != SIZES_HEADER {
            return Err("sizes.tsv 表头不符".into());
        }
        let mut out = Self::default();
        for row in rows.iter().skip(1) {
            if row.len() != 3 || row[0].is_empty() || row[0] == crate::folders::ROOT {
                continue;
            }
            let (Ok(w), Ok(h)) = (row[1].parse::<f32>(), row[2].parse::<f32>()) else {
                continue;
            };
            if w.is_finite() && h.is_finite() {
                out.set(&row[0], w, h);
            }
        }
        Ok(out)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let rows = read_tsv(path)?;
        Self::from_rows(&rows)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if self.sizes.is_empty() {
            if path.exists() {
                std::fs::remove_file(path).map_err(|e| format!("移除旧 sizes.tsv 失败：{e}"))?;
            }
            return Ok(());
        }
        write_tsv_atomic(path, &self.rows(), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_dimensions_clamp_and_optionally_snap_to_eight() {
        assert_eq!(
            resize_dimensions(224.0, 36.0, 29.0, 21.0, true),
            (256.0, 56.0)
        );
        assert_eq!(
            resize_dimensions(224.0, 36.0, 29.0, 21.0, false),
            (253.0, 57.0)
        );
        assert_eq!(
            resize_dimensions(224.0, 36.0, -999.0, -999.0, true),
            (MIN_NODE_W, MIN_NODE_H)
        );
        assert_eq!(
            resize_dimensions(224.0, 36.0, 9999.0, 9999.0, true),
            (MAX_NODE_W, MAX_NODE_H)
        );
    }

    #[test]
    fn node_sizes_round_trip_clamps_and_skips_bad_rows() {
        let mut s = NodeSizes::default();
        s.set("app:a", 300.0, 72.0);
        s.set("app:b", 9999.0, 1.0);
        s.set("", 300.0, 50.0);
        assert_eq!(s.get(""), None);
        assert_eq!(s.get("app:b"), Some((MAX_NODE_W, MIN_NODE_H)));
        let back = NodeSizes::from_rows(&s.rows()).unwrap();
        assert_eq!(back, s);
        let bad = vec![
            vec!["id".into(), "w".into(), "h".into()],
            vec!["ok".into(), "200".into(), "50".into()],
            vec!["bad".into(), "NaN".into(), "50".into()],
            vec!["short".into(), "200".into()],
        ];
        let got = NodeSizes::from_rows(&bad).unwrap();
        assert_eq!(got.get("ok"), Some((200.0, 50.0)));
        assert_eq!(got.sizes.len(), 1);
    }

    #[test]
    fn layout_rows_round_trip_and_rejects_bad_numbers() {
        let mut l = ManualLayout::new();
        l.set("cat01", 120.5, -40.25);
        l.set("app:1", 300.0, 22.0);
        let back = ManualLayout::from_rows(&l.rows()).unwrap();
        assert_eq!(back.coords.len(), 2);
        assert!((back.get("cat01").unwrap().0 - 120.5).abs() < 0.01);
        let mut bad = l.rows();
        bad[1][1] = "NaN".into();
        assert!(ManualLayout::from_rows(&bad).is_err());
    }

    #[test]
    fn subtree_translation_moves_only_given_ids() {
        let mut l = ManualLayout::new();
        l.set("a", 10.0, 10.0);
        l.set("b", 20.0, 20.0);
        l.translate_subtree(&["a".into(), "b".into()], 5.0, -3.5);
        assert_eq!(l.get("a"), Some((15.0, 6.5)));
        assert_eq!(l.get("b"), Some((25.0, 16.5)));
    }
}
