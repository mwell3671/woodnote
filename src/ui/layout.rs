use std::collections::{HashMap, HashSet};

use crate::catalog::Catalog;
use crate::folders::FolderTree;
use crate::view::ViewData;

pub const ROOT_W: f32 = 184.0;
pub const ROOT_H: f32 = 72.0;
pub const FOLDER_W: f32 = 228.0;
pub const FOLDER_H: f32 = 52.0;
pub const FOLDER_W_NESTED: f32 = 204.0;
pub const APP_W: f32 = 224.0;
pub const APP_H: f32 = 36.0;
pub const GAP_X: f32 = 76.0;
pub const GAP_APP: f32 = 8.0;
pub const GAP_FOLDER: f32 = 10.0;
pub const GAP_GROUP: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutKind {
    Root,
    Folder,
    App,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutNode {
    pub key: String,
    pub kind: LayoutKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub depth: usize,
    pub color_idx: usize,
    pub parent: Option<String>,
    /// Only for app leaves.
    pub item_index: Option<usize>,
    /// Folder key that owns this node; for apps it is the parent folder.
    pub folder_id: String,
    pub expanded: bool,
}

impl LayoutNode {
    pub fn rect(&self) -> (f32, f32, f32, f32) {
        (self.x, self.y, self.w, self.h)
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    pub fn right_center(&self) -> (f32, f32) {
        (self.x + self.w, self.y + self.h * 0.5)
    }

    pub fn left_center(&self) -> (f32, f32) {
        (self.x, self.y + self.h * 0.5)
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutEdge {
    pub from: String,
    pub to: String,
    pub color_idx: usize,
    pub depth: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub nodes: Vec<LayoutNode>,
    pub index: HashMap<String, usize>,
    pub edges: Vec<LayoutEdge>,
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
}

impl Layout {
    pub fn node(&self, key: &str) -> Option<&LayoutNode> {
        self.index.get(key).and_then(|&i| self.nodes.get(i))
    }

    pub fn node_mut(&mut self, key: &str) -> Option<&mut LayoutNode> {
        self.index
            .get(key)
            .copied()
            .and_then(move |i| self.nodes.get_mut(i))
    }

    /// Topmost node under world point (children are painted after parents, so hit-test in reverse).
    pub fn hit_test(&self, x: f32, y: f32) -> Option<&LayoutNode> {
        self.nodes.iter().rev().find(|n| n.contains(x, y))
    }

    fn include(&mut self, n: LayoutNode) {
        self.min_x = self.min_x.min(n.x);
        self.max_x = self.max_x.max(n.x + n.w);
        self.min_y = self.min_y.min(n.y);
        self.max_y = self.max_y.max(n.y + n.h);
        self.index.insert(n.key.clone(), self.nodes.len());
        self.nodes.push(n);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MagneticSnap {
    pub dx: f32,
    pub dy: f32,
    /// World x of the vertical guide that was matched (edges or centres of another node).
    pub guide_x: Option<f32>,
    /// World y of the horizontal guide that was matched.
    pub guide_y: Option<f32>,
}

/// Magnetic alignment for hand placement in edit mode. The dragged box is compared against
/// every other visible node's left/centre/right and top/middle/bottom anchors. The nearest
/// match within `threshold` world units snaps that axis and returns the guide coordinate;
/// unmatched axes stay free (the caller may quantise them to a grid).
pub fn magnetic_snap(
    layout: &Layout,
    dragged: (f32, f32, f32, f32),
    raw_dx: f32,
    raw_dy: f32,
    excluded: &HashSet<String>,
    threshold: f32,
) -> MagneticSnap {
    let (ox, oy, w, h) = dragged;
    let moved_x = [ox + raw_dx, ox + raw_dx + w * 0.5, ox + raw_dx + w];
    let moved_y = [oy + raw_dy, oy + raw_dy + h * 0.5, oy + raw_dy + h];
    let mut best_x: Option<(f32, f32)> = None; // (abs diff, signed adjustment)
    let mut best_y: Option<(f32, f32)> = None;
    let mut guide_x = None;
    let mut guide_y = None;
    for n in &layout.nodes {
        if excluded.contains(&n.key) {
            continue;
        }
        let others_x = [n.x, n.x + n.w * 0.5, n.x + n.w];
        let others_y = [n.y, n.y + n.h * 0.5, n.y + n.h];
        for (i, &ma) in moved_x.iter().enumerate() {
            for &oa in &others_x {
                let diff = oa - ma;
                let ad = diff.abs();
                if ad <= threshold && best_x.map(|(b, _)| ad < b).unwrap_or(true) {
                    best_x = Some((ad, diff));
                    let _ = i;
                    guide_x = Some(oa);
                }
            }
        }
        for &ma in &moved_y {
            for &oa in &others_y {
                let diff = oa - ma;
                let ad = diff.abs();
                if ad <= threshold && best_y.map(|(b, _)| ad < b).unwrap_or(true) {
                    best_y = Some((ad, diff));
                    guide_y = Some(oa);
                }
            }
        }
    }
    MagneticSnap {
        dx: raw_dx + best_x.map(|(_, d)| d).unwrap_or(0.0),
        dy: raw_dy + best_y.map(|(_, d)| d).unwrap_or(0.0),
        guide_x: best_x.and(guide_x),
        guide_y: best_y.and(guide_y),
    }
}

/// Compute the automatic left-to-right tree layout. Root sits at world (0,0); branches may
/// extend into negative y so that the root is vertically centred on its children.
fn collapsed_from_tree(tree: &FolderTree) -> HashSet<String> {
    tree.folders
        .iter()
        .filter(|f| !f.expanded)
        .map(|f| f.id.clone())
        .collect()
}

pub fn compute_layout(catalog: &Catalog, tree: &FolderTree, view: &ViewData) -> Layout {
    compute_layout_with_collapsed(catalog, tree, view, &collapsed_from_tree(tree))
}

/// Canvas variant: top-level branches listed in `collapsed` stay as tidy category cards even
/// when their outline counterpart is expanded. Searching (`query_active`) ignores this and
/// temporarily expands every branch that has a hit.
pub fn compute_layout_with_collapsed(
    catalog: &Catalog,
    tree: &FolderTree,
    view: &ViewData,
    collapsed: &HashSet<String>,
) -> Layout {
    super::fan::compute_fan_layout(catalog, tree, view, collapsed)
}

/// Compute a manual layout from persisted absolute coordinates; missing nodes are skipped.
pub fn manual_layout_nodes(
    catalog: &Catalog,
    tree: &FolderTree,
    view: &ViewData,
    coords: &HashMap<String, (f32, f32)>,
) -> Layout {
    manual_layout_nodes_with_collapsed(catalog, tree, view, coords, &collapsed_from_tree(tree))
}

pub fn manual_layout_nodes_with_collapsed(
    catalog: &Catalog,
    tree: &FolderTree,
    view: &ViewData,
    coords: &HashMap<String, (f32, f32)>,
    collapsed: &HashSet<String>,
) -> Layout {
    let auto = compute_layout_with_collapsed(catalog, tree, view, collapsed);
    let mut out = Layout::default();
    for n in &auto.nodes {
        let (x, y) = coords.get(&n.key).copied().unwrap_or((n.x, n.y));
        let mut m = n.clone();
        m.x = x;
        m.y = y;
        out.include(m);
    }
    out.edges = auto.edges;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AppItem, ItemKind};
    use crate::view::{build_view, ViewOptions};

    fn item(id: &str, name: &str, folder: &str) -> AppItem {
        AppItem {
            id: id.into(),
            kind: ItemKind::Exe,
            name: name.into(),
            folder_id: folder.into(),
            target: r"C:\x.exe".into(),
            args: String::new(),
            notes: String::new(),
            hidden: false,
            pinned: true,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "t".into(),
        }
    }

    fn overlaps(a: &LayoutNode, b: &LayoutNode) -> bool {
        a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
    }

    #[test]
    fn layout_has_no_overlap_root_left_edges_match_parents() {
        let mut tree = FolderTree::default_tree();
        let sub = tree.create("cat02", "CLI").unwrap();
        let mut c = Catalog::new();
        c.insert_or_replace(item("a1", "Alpha", "cat02"));
        c.insert_or_replace(item("a2", "Beta", &sub));
        c.insert_or_replace(item("b1", "Gamma", "cat01"));
        c.insert_or_replace(item("b2", "Delta", "cat01"));
        let v = build_view(&c, &tree, &ViewOptions::default());
        let l = compute_layout(&c, &tree, &v);
        assert_eq!(l.nodes.len(), 1 + 9 + 1 + 1 + 4); // root + 9 legacy + inbox + child CLI + four apps (installed/pending/system hidden)
        let root = l.node("").unwrap();
        assert_eq!((root.x, root.y), (0.0, 0.0));
        for i in 0..l.nodes.len() {
            for j in i + 1..l.nodes.len() {
                assert!(
                    !overlaps(&l.nodes[i], &l.nodes[j]),
                    "overlap {:?} {:?}",
                    l.nodes[i],
                    l.nodes[j]
                );
            }
        }
        for e in &l.edges {
            let p = l.node(&e.from).unwrap();
            let ch = l.node(&e.to).unwrap();
            assert!(
                ch.x + ch.w * 0.5 > p.x + p.w * 0.5,
                "fan children grow rightward from parent"
            );
            assert!(ch.parent.as_deref() == Some(e.from.as_str()));
        }
        assert_eq!(l.edges.len(), l.nodes.len() - 1);
        // The fan spreads above and below the root's horizontal ray, with different x/radius
        // per branch instead of one vertical column.
        let root_center = (root.x + root.w * 0.5, root.y + root.h * 0.5);
        let tops: Vec<&LayoutNode> = l
            .nodes
            .iter()
            .filter(|n| n.parent.as_deref() == Some(""))
            .collect();
        assert!(tops.len() >= 9);
        let min_x = tops.iter().map(|n| n.x).fold(f32::INFINITY, f32::min);
        let max_x = tops.iter().map(|n| n.x).fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_x - min_x > 80.0,
            "top-level branches must not share one x column"
        );
        assert!(tops.iter().any(|n| n.y + n.h * 0.5 < root_center.1 - 80.0));
        assert!(tops.iter().any(|n| n.y + n.h * 0.5 > root_center.1 + 80.0));
        let radius = |n: &LayoutNode| {
            let dx = n.x + n.w * 0.5 - root_center.0;
            let dy = n.y + n.h * 0.5 - root_center.1;
            (dx * dx + dy * dy).sqrt()
        };
        let r_min = tops.iter().map(|n| radius(n)).fold(f32::INFINITY, f32::min);
        let r_max = tops
            .iter()
            .map(|n| radius(n))
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            r_max - r_min > 10.0,
            "branch lengths should vary, got {r_min}..{r_max}"
        );
        for e in &l.edges {
            let p = l.node(&e.from).unwrap();
            let c = l.node(&e.to).unwrap();
            assert!(
                radius(c) > radius(p) + 1.0,
                "{} should grow outward from {}",
                c.key,
                p.key
            );
        }
    }

    #[test]
    fn collapsed_folder_hides_descendants_and_search_force_expands() {
        let mut tree = FolderTree::default_tree();
        let sub = tree.create("cat02", "CLI").unwrap();
        let mut c = Catalog::new();
        c.insert_or_replace(item("app", "Alpha", &sub));
        tree.set_expanded("cat02", false);
        let v = build_view(&c, &tree, &ViewOptions::default());
        let l = compute_layout(&c, &tree, &v);
        assert!(l.node("cat02").is_some());
        assert!(l.node(&sub).is_none());
        assert!(l.node("app").is_none());
        let vq = build_view(
            &c,
            &tree,
            &ViewOptions {
                query: "alpha".into(),
                ..Default::default()
            },
        );
        let lq = compute_layout(&c, &tree, &vq);
        assert!(lq.node(&sub).is_some());
        assert!(lq.node("app").is_some());
    }

    #[test]
    fn determinism_and_hit_testing() {
        let tree = FolderTree::default_tree();
        let mut c = Catalog::new();
        c.insert_or_replace(item("app", "Alpha", "cat01"));
        let v = build_view(&c, &tree, &ViewOptions::default());
        let a = compute_layout(&c, &tree, &v);
        let b = compute_layout(&c, &tree, &v);
        assert_eq!(a.nodes, b.nodes);
        let n = a.node("app").unwrap();
        let hit = a.hit_test(n.x + 5.0, n.y + 5.0).unwrap();
        assert_eq!(hit.key, "app");
        assert!(a.hit_test(-9999.0, -9999.0).is_none());
    }

    #[test]
    fn manual_layout_uses_saved_coordinates() {
        let tree = FolderTree::default_tree();
        let mut c = Catalog::new();
        c.insert_or_replace(item("app", "Alpha", "cat01"));
        let v = build_view(&c, &tree, &ViewOptions::default());
        let mut coords = HashMap::new();
        coords.insert("app".to_string(), (-20.0, 77.0));
        let l = manual_layout_nodes(&c, &tree, &v, &coords);
        let n = l.node("app").unwrap();
        assert_eq!((n.x, n.y), (-20.0, 77.0));
        assert!(l.node("").is_some());
    }

    #[test]
    fn magnetic_snap_uses_other_nodes_edges_and_centres_then_grid_fallback() {
        let tree = FolderTree::default_tree();
        let mut c = Catalog::new();
        c.insert_or_replace(item("app", "Alpha", "cat01"));
        let v = build_view(&c, &tree, &ViewOptions::default());
        let l = compute_layout(&c, &tree, &v);
        let drag = l.node("app").unwrap();
        let cat = l.node("cat01").unwrap();
        let mut excluded = HashSet::new();
        excluded.insert("app".to_string());
        // Pull Alpha close to left-column folders horizontally and to cat01's centre vertically.
        let raw_dx = (cat.x - drag.x) + 4.0;
        let raw_dy = (cat.y + cat.h * 0.5 - (drag.y + drag.h * 0.5)) - 3.0;
        let snap = magnetic_snap(
            &l,
            (drag.x, drag.y, drag.w, drag.h),
            raw_dx,
            raw_dy,
            &excluded,
            8.0,
        );
        let gx = snap.guide_x.expect("a vertical anchor should magnetise");
        let gy = snap.guide_y.expect("a horizontal anchor should magnetise");
        assert!(l.nodes.iter().filter(|n| n.key != "app").any(|n| [
            n.x,
            n.x + n.w * 0.5,
            n.x + n.w
        ]
        .iter()
        .any(|a| (a - gx).abs() < 0.01)));
        assert!(l.nodes.iter().filter(|n| n.key != "app").any(|n| [
            n.y,
            n.y + n.h * 0.5,
            n.y + n.h
        ]
        .iter()
        .any(|a| (a - gy).abs() < 0.01)));
        let moved_x = [
            drag.x + snap.dx,
            drag.x + snap.dx + drag.w * 0.5,
            drag.x + snap.dx + drag.w,
        ];
        let moved_y = [
            drag.y + snap.dy,
            drag.y + snap.dy + drag.h * 0.5,
            drag.y + snap.dy + drag.h,
        ];
        assert!(moved_x.iter().any(|a| (a - gx).abs() < 0.01));
        assert!(moved_y.iter().any(|a| (a - gy).abs() < 0.01));
        // Far away: no guides at all, caller falls back to grid.
        let none = magnetic_snap(
            &l,
            (drag.x, drag.y, drag.w, drag.h),
            20000.0,
            30000.0,
            &excluded,
            8.0,
        );
        assert_eq!(none.guide_x, None);
        assert_eq!(none.guide_y, None);
        assert_eq!((none.dx, none.dy), (20000.0, 30000.0));
    }

    #[test]
    fn fan_spreads_dense_branches_and_nested_children_without_any_overlap() {
        let mut tree = FolderTree::default_tree();
        let nested = tree.create("cat02", "子目录").unwrap();
        let mut c = Catalog::new();
        for i in 0..32 {
            let folder = if i % 4 == 0 { nested.as_str() } else { "cat02" };
            c.insert_or_replace(item(
                &format!("dev{i:02}"),
                &format!("Dev Tool {i:02}"),
                folder,
            ));
        }
        for i in 0..49 {
            c.insert_or_replace(item(
                &format!("sys{i:02}"),
                &format!("System Utility {i:02}"),
                "cat09",
            ));
        }
        let v = build_view(&c, &tree, &ViewOptions::default());
        let l = compute_layout(&c, &tree, &v);
        assert_eq!(l.nodes.len(), 1 + 9 + 1 + 1 + 32 + 49);
        for i in 0..l.nodes.len() {
            for j in (i + 1)..l.nodes.len() {
                assert!(
                    !overlaps(&l.nodes[i], &l.nodes[j]),
                    "fan overlap {:?} ({:?}) and {:?} ({:?})",
                    l.nodes[i].key,
                    l.nodes[i].rect(),
                    l.nodes[j].key,
                    l.nodes[j].rect()
                );
            }
        }
        assert!(
            l.min_x.is_finite()
                && l.max_x.is_finite()
                && l.min_y.is_finite()
                && l.max_y.is_finite()
        );
        // Expansion fans children far outside a single column.
        let devs: Vec<&LayoutNode> = (0..32)
            .filter_map(|i| l.node(&format!("dev{i:02}")))
            .collect();
        assert_eq!(devs.len(), 32);
        let xs_min = devs.iter().map(|n| n.x).fold(f32::INFINITY, f32::min);
        let xs_max = devs.iter().map(|n| n.x).fold(f32::NEG_INFINITY, f32::max);
        assert!(
            xs_max - xs_min > 300.0,
            "dense fan children collapsed into one column: {xs_min}..{xs_max}"
        );
        // Same input produces identical coordinates.
        let again = compute_layout(&c, &tree, &v);
        assert_eq!(l.nodes, again.nodes);
    }

    #[test]
    fn fan_keeps_a_400_card_fully_expanded_ledger_finite_and_overlap_free() {
        let tree = FolderTree::default_tree();
        let mut c = Catalog::new();
        // 400 visible software cards spread across real categories + inbox. This is the
        // pathological "everything expanded / filtered" case and runs in debug CI too.
        let loads = [
            ("cat01", 52),
            ("cat02", 50),
            ("cat03", 44),
            ("cat04", 32),
            ("cat05", 36),
            ("cat06", 44),
            ("cat07", 32),
            ("cat08", 16),
            ("cat09", 60),
            ("inbox", 34),
        ];
        let mut serial = 0usize;
        for (folder, count) in loads {
            for i in 0..count {
                c.insert_or_replace(item(
                    &format!("bulk{serial:03}"),
                    &format!("Bulk App {serial:03}"),
                    folder,
                ));
                serial += 1;
                let _ = i;
            }
        }
        let v = build_view(&c, &tree, &ViewOptions::default());
        let started = std::time::Instant::now();
        let l = compute_layout(&c, &tree, &v);
        let elapsed = started.elapsed();
        assert_eq!(
            l.nodes.len(),
            1 + 10 + 400,
            "root + visible folders + 400 apps"
        );
        for i in 0..l.nodes.len() {
            for j in (i + 1)..l.nodes.len() {
                assert!(
                    !overlaps(&l.nodes[i], &l.nodes[j]),
                    "400-card fan overlap {:?} {:?}",
                    l.nodes[i].key,
                    l.nodes[j].key
                );
            }
        }
        assert!(
            l.min_x.is_finite()
                && l.max_x.is_finite()
                && l.min_y.is_finite()
                && l.max_y.is_finite()
        );
        assert!(
            elapsed.as_secs_f32() < 3.0,
            "layout took too long: {elapsed:?}"
        );
    }
}
