use std::collections::HashMap;
use std::path::Path;

use crate::tsv::{read_tsv, write_tsv_atomic};

const HEADER: [&str; 3] = ["id", "x", "y"];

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

#[cfg(test)]
mod tests {
    use super::*;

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
