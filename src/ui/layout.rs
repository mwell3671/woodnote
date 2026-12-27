use std::collections::{HashMap, HashSet};

use crate::catalog::Catalog;
use crate::folders::FolderTree;
use crate::layout::NodeSizes;
use crate::settings::CanvasPreset;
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
    /// Optional explicit routed polyline between the card boundary anchors. Empty means direct.
    pub route: Vec<crate::ui::physics::Vec2>,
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
    compute_layout_with_options(
        catalog,
        tree,
        view,
        collapsed,
        CanvasPreset::default(),
        &NodeSizes::default(),
    )
}

pub fn compute_layout_with_options(
    catalog: &Catalog,
    tree: &FolderTree,
    view: &ViewData,
    collapsed: &HashSet<String>,
    preset: CanvasPreset,
    sizes: &NodeSizes,
) -> Layout {
    super::fan::compute_fan_layout(catalog, tree, view, collapsed, preset, sizes)
}

/// Compute a manual layout from persisted absolute coordinates; missing nodes are skipped.
pub fn manual_layout_nodes(
    catalog: &Catalog,
    tree: &FolderTree,
    view: &ViewData,
    coords: &HashMap<String, (f32, f32)>,
) -> Layout {
    manual_layout_nodes_with_options(
        catalog,
        tree,
        view,
        coords,
        &collapsed_from_tree(tree),
        CanvasPreset::default(),
        &NodeSizes::default(),
    )
}

pub fn manual_layout_nodes_with_options(
    catalog: &Catalog,
    tree: &FolderTree,
    view: &ViewData,
    coords: &HashMap<String, (f32, f32)>,
    collapsed: &HashSet<String>,
    preset: CanvasPreset,
    sizes: &NodeSizes,
) -> Layout {
    let auto = compute_layout_with_options(catalog, tree, view, collapsed, preset, sizes);
    manual_layout_from_auto(auto, coords, false)
}

/// Resolve a manual snapshot over an already chosen automatic layout. Missing children keep
/// their automatic offset from the parent but start beside its actual hand-placed position.
pub fn manual_layout_from_auto(
    auto: Layout,
    coords: &HashMap<String, (f32, f32)>,
    follow_anchor: bool,
) -> Layout {
    let auto_positions: HashMap<&str, (f32, f32)> = auto
        .nodes
        .iter()
        .map(|n| (n.key.as_str(), (n.x, n.y)))
        .collect();
    let mut out = Layout {
        min_x: f32::INFINITY,
        min_y: f32::INFINITY,
        max_x: f32::NEG_INFINITY,
        max_y: f32::NEG_INFINITY,
        ..Layout::default()
    };
    // Hand-placed coordinates are immutable anchors. Newly visible nodes that have no entry
    // in `coords` are placed later beside their parent, never on top of anchored cards.
    let mut placed_rects: Vec<(f32, f32, f32, f32)> = Vec::new();
    let mut placed_pos: HashMap<String, (f32, f32)> = HashMap::new();
    for n in &auto.nodes {
        if let Some(&(x, y)) = coords.get(&n.key) {
            let mut m = n.clone();
            m.x = x;
            m.y = y;
            placed_rects.push((m.x, m.y, m.w, m.h));
            placed_pos.insert(m.key.clone(), (x, y));
            out.include(m);
        }
    }

    let mut lattice: Vec<(i32, i32)> = (-12..=12)
        .flat_map(|gy| (-12..=12).map(move |gx| (gx, gy)))
        .collect();
    lattice.sort_by_key(|&(gx, gy)| (gx.abs().max(gy.abs()), gx * gx + gy * gy, gy, gx));

    fn overlaps_any(
        rects: &[(f32, f32, f32, f32)],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        margin: f32,
    ) -> bool {
        rects.iter().any(|(rx, ry, rw, rh)| {
            x < rx + rw + margin
                && x + w + margin > *rx
                && y < ry + rh + margin
                && y + h + margin > *ry
        })
    }

    let mut unanchored: Vec<usize> = (0..auto.nodes.len())
        .filter(|&i| !coords.contains_key(&auto.nodes[i].key))
        .collect();
    unanchored.sort_by_key(|&i| (auto.nodes[i].depth, i));
    for i in unanchored {
        let n = &auto.nodes[i];
        let margin = 10.0f32;
        let mut chosen = (n.x, n.y);
        if follow_anchor {
            if let Some((ax, ay)) = n.parent.as_deref().and_then(|pk| placed_pos.get(pk)) {
                if let Some(&(px, py)) = n.parent.as_deref().and_then(|pk| auto_positions.get(pk)) {
                    chosen = (n.x - px + ax, n.y - py + ay);
                }
            }
        }
        if overlaps_any(&placed_rects, chosen.0, chosen.1, n.w, n.h, margin) {
            let origin = n
                .parent
                .as_ref()
                .and_then(|pk| placed_pos.get(pk).copied())
                .unwrap_or((n.x, n.y));
            let px_pitch = n.w + 16.0;
            let py_pitch = n.h + 10.0;
            let mut found = None;
            'search: for &(gx, gy) in &lattice {
                if gx == 0 && gy == 0 {
                    continue;
                }
                let cx = origin.0 + gx as f32 * px_pitch;
                let cy = origin.1 + gy as f32 * py_pitch;
                if !overlaps_any(&placed_rects, cx, cy, n.w, n.h, margin) {
                    found = Some((cx, cy));
                    break 'search;
                }
            }
            let mut fallback_y = origin.1 + n.h + 24.0;
            chosen = found.unwrap_or_else(|| loop {
                if !overlaps_any(&placed_rects, origin.0, fallback_y, n.w, n.h, margin) {
                    break (origin.0, fallback_y);
                }
                fallback_y += n.h + 10.0;
            });
        }
        let mut m = n.clone();
        m.x = chosen.0;
        m.y = chosen.1;
        placed_rects.push((m.x, m.y, m.w, m.h));
        placed_pos.insert(m.key.clone(), (m.x, m.y));
        out.include(m);
    }
    out.edges = auto.edges;
    for edge in &mut out.edges {
        edge.route.clear();
    }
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
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "t".into(),
        }
    }

    fn overlaps(a: &LayoutNode, b: &LayoutNode) -> bool {
        a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
    }

    fn orient(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
        (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
    }

    fn segments_cross(a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)) -> bool {
        let eps = 0.001;
        let o1 = orient(a, b, c);
        let o2 = orient(a, b, d);
        let o3 = orient(c, d, a);
        let o4 = orient(c, d, b);
        o1 * o2 < -eps && o3 * o4 < -eps
    }

    fn edge_samples(layout: &Layout, edge: &LayoutEdge) -> Vec<(f32, f32)> {
        use crate::ui::physics::{edge_controls, rect_edge_anchors};
        if !edge.route.is_empty() {
            let mut out = Vec::new();
            for pair in edge.route.windows(2) {
                for t in 0..8 {
                    let f = t as f32 / 8.0;
                    out.push((
                        pair[0].x + (pair[1].x - pair[0].x) * f,
                        pair[0].y + (pair[1].y - pair[0].y) * f,
                    ));
                }
            }
            if let Some(last) = edge.route.last() {
                out.push((last.x, last.y));
            }
            return out;
        }
        let a = layout.node(&edge.from).unwrap();
        let b = layout.node(&edge.to).unwrap();
        let (p0, p3) = rect_edge_anchors((a.x, a.y, a.w, a.h), (b.x, b.y, b.w, b.h));
        let (c1, c2) = edge_controls(p0, p3);
        let cubic = |t: f32| {
            let u = 1.0 - t;
            let x = u * u * u * p0.x
                + 3.0 * u * u * t * c1.x
                + 3.0 * u * t * t * c2.x
                + t * t * t * p3.x;
            let y = u * u * u * p0.y
                + 3.0 * u * u * t * c1.y
                + 3.0 * u * t * t * c2.y
                + t * t * t * p3.y;
            (x, y)
        };
        (0..=24).map(|i| cubic(i as f32 / 24.0)).collect()
    }

    fn assert_repel_planar(layout: &Layout, label: &str) {
        let samples: Vec<_> = layout
            .edges
            .iter()
            .map(|e| (e, edge_samples(layout, e)))
            .collect();
        for i in 0..samples.len() {
            let (ea, pa) = &samples[i];
            for (eb, pb) in samples.iter().skip(i + 1) {
                if ea.from == eb.from || ea.from == eb.to || ea.to == eb.from || ea.to == eb.to {
                    continue;
                }
                for a in pa.windows(2) {
                    for b in pb.windows(2) {
                        assert!(
                            !segments_cross(a[0], a[1], b[0], b[1]),
                            "{label}: edges {}→{} and {}→{} cross",
                            ea.from,
                            ea.to,
                            eb.from,
                            eb.to
                        );
                    }
                }
            }
        }
        for (edge, pts) in &samples {
            for node in &layout.nodes {
                if node.key == edge.from || node.key == edge.to {
                    continue;
                }
                let inner = (node.x + 1.0, node.y + 1.0, node.w - 2.0, node.h - 2.0);
                for &(x, y) in pts.iter().skip(2).take(pts.len() - 4) {
                    assert!(
                        !(x > inner.0
                            && x < inner.0 + inner.2
                            && y > inner.1
                            && y < inner.1 + inner.3),
                        "{label}: edge {}→{} passes through unrelated node {}",
                        edge.from,
                        edge.to,
                        node.key
                    );
                }
            }
        }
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
        // Routed blocks tile every top-level branch below/right of the root in a compact grid.
        let root_center = (root.x + root.w * 0.5, root.y + root.h * 0.5);
        let tops: Vec<&LayoutNode> = l
            .nodes
            .iter()
            .filter(|n| n.parent.as_deref() == Some(""))
            .collect();
        assert!(tops.len() >= 9);
        assert!(tops.iter().all(|n| n.x > root_center.0));
        let min_y = tops
            .iter()
            .map(|n| n.center().1)
            .fold(f32::INFINITY, f32::min);
        let max_y = tops
            .iter()
            .map(|n| n.center().1)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_y - min_y > 80.0,
            "top-level branches should tile in rows"
        );
        for e in &l.edges {
            let p = l.node(&e.from).unwrap();
            let c = l.node(&e.to).unwrap();
            assert!(
                c.x > p.x + 1.0,
                "{} should grow rightward from {}",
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
    fn manual_new_nodes_near_parent_never_overlap_anchored_cards() {
        let mut tree = FolderTree::default_tree();
        let nested = tree.create("installed_only", "子层目录").unwrap();
        let mut c = Catalog::new();
        for i in 0..45 {
            let fid = if i < 10 {
                "installed_only"
            } else if i < 30 {
                nested.as_str()
            } else {
                "cat01"
            };
            c.insert_or_replace(item(&format!("m{i}"), &format!("M{i}"), fid));
        }
        let v = build_view(&c, &tree, &ViewOptions::default());
        let mut collapsed = HashSet::new();
        for f in &tree.folders {
            if f.id != "installed_only" && f.id != nested && f.id != "cat01" {
                collapsed.insert(f.id.clone());
            }
        }
        collapsed.insert(nested.clone());
        let mut coords = HashMap::new();
        // Cluster anchored cards tightly right where the auto fan would put new items.
        coords.insert("installed_only".into(), (60.0, 520.0));
        for i in 0..10 {
            coords.insert(
                format!("m{i}"),
                (
                    420.0 + (i % 2) as f32 * 240.0,
                    180.0 + (i / 2) as f32 * 50.0,
                ),
            );
        }
        for i in 30..40 {
            coords.insert(format!("m{i}"), (120.0 + (i - 30) as f32 * 235.0, 80.0));
        }
        let preset = CanvasPreset::default();
        let first = manual_layout_nodes_with_options(
            &c,
            &tree,
            &v,
            &coords,
            &collapsed,
            preset,
            &NodeSizes::default(),
        );
        let second = manual_layout_nodes_with_options(
            &c,
            &tree,
            &v,
            &coords,
            &collapsed,
            preset,
            &NodeSizes::default(),
        );
        assert_eq!(
            first
                .nodes
                .iter()
                .map(|n| (&n.key, n.rect()))
                .collect::<Vec<_>>(),
            second
                .nodes
                .iter()
                .map(|n| (&n.key, n.rect()))
                .collect::<Vec<_>>(),
            "placement of unanchored nodes must be deterministic"
        );
        for (k, &(x, y)) in &coords {
            let n = first.node(k).unwrap();
            assert_eq!((n.x, n.y), (x, y), "anchored {k} moved");
        }
        for i in 0..first.nodes.len() {
            for j in (i + 1)..first.nodes.len() {
                let a = &first.nodes[i];
                let b = &first.nodes[j];
                if a.w > 0.0 && b.w > 0.0 {
                    assert!(!overlaps(a, b), "overlap {} / {}", a.key, b.key);
                }
            }
        }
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

    fn dense_flow_fixture() -> (Catalog, FolderTree, ViewData) {
        let mut tree = FolderTree::default_tree();
        let nested = tree.create("cat02", "子目录").unwrap();
        // A visible empty folder must still occupy a card, but it is not software and must not
        // enlarge its parent branch's centre-tidy sector.
        tree.create("cat02", "空子目录").unwrap();
        let mut c = Catalog::new();
        for i in 0..24 {
            let folder = if i % 4 == 0 { nested.as_str() } else { "cat02" };
            c.insert_or_replace(item(
                &format!("dev{i:02}"),
                &format!("Dev Tool {i:02}"),
                folder,
            ));
        }
        for i in 0..24 {
            c.insert_or_replace(item(
                &format!("sys{i:02}"),
                &format!("System Utility {i:02}"),
                "cat09",
            ));
        }
        for i in 0..4 {
            c.insert_or_replace(item(&format!("img{i}"), &format!("Image {i}"), "cat03"));
        }
        let v = build_view(&c, &tree, &ViewOptions::default());
        (c, tree, v)
    }

    fn dense_217_fixture() -> (Catalog, FolderTree, ViewData) {
        let mut tree = FolderTree::default_tree();
        let nested = tree.create("cat02", "嵌套目录").unwrap();
        let mut c = Catalog::new();
        let mut serial = 0usize;
        for (folder, count) in [
            ("cat01", 28usize),
            ("cat02", 14),
            ("cat03", 11),
            ("cat04", 9),
            ("cat05", 26),
            ("cat06", 15),
            ("cat07", 12),
            ("cat08", 22),
            ("cat09", 37),
            ("inbox", 43),
        ] {
            for i in 0..count {
                let target = if folder == "cat02" && i < 8 {
                    nested.as_str()
                } else {
                    folder
                };
                c.insert_or_replace(item(
                    &format!("dense217-{serial:03}"),
                    &format!("Ledger App {serial:03}"),
                    target,
                ));
                serial += 1;
            }
        }
        assert_eq!(serial, 217);
        let v = build_view(&c, &tree, &ViewOptions::default());
        (c, tree, v)
    }

    #[test]
    fn repel_217_card_ledger_stays_compact() {
        use crate::settings::{CanvasDirection as D, CanvasPreset, CanvasStyle as S};
        let (c, tree, v) = dense_217_fixture();
        let layout = compute_layout_with_options(
            &c,
            &tree,
            &v,
            &HashSet::new(),
            CanvasPreset::new(D::Right, S::Repel),
            &NodeSizes::default(),
        );
        assert_eq!(layout.nodes.len(), 1 + 10 + 1 + 217);
        let width = layout.max_x - layout.min_x;
        let height = layout.max_y - layout.min_y;
        let fit = (1240.0 / width).min(760.0 / height);
        let occupied: f32 = layout.nodes.iter().map(|n| n.w * n.h).sum();
        let mut gaps = Vec::new();
        for (i, a) in layout.nodes.iter().enumerate().skip(1) {
            let mut nearest = f32::INFINITY;
            for (j, b) in layout.nodes.iter().enumerate().skip(1) {
                if i == j {
                    continue;
                }
                let dx = (a.x - (b.x + b.w)).max(b.x - (a.x + a.w)).max(0.0);
                let dy = (a.y - (b.y + b.h)).max(b.y - (a.y + a.h)).max(0.0);
                nearest = nearest.min((dx * dx + dy * dy).sqrt());
            }
            gaps.push(nearest);
        }
        gaps.sort_by(|a, b| a.total_cmp(b));
        let p95 = gaps[((gaps.len() as f32 * 0.95).ceil() as usize).saturating_sub(1)];
        if std::env::var_os("WOODNOTE_LAYOUT_METRICS").is_some() {
            eprintln!(
                "REPEL217 bounds={width:.2}x{height:.2} fit={fit:.5} occupancy={:.4} p95gap={p95:.2}",
                occupied / (width * height)
            );
        }
        let mut through = 0usize;
        for edge in &layout.edges {
            let pts = edge_samples(&layout, edge);
            for node in &layout.nodes {
                if node.key == edge.from || node.key == edge.to {
                    continue;
                }
                let inner = (node.x + 1.0, node.y + 1.0, node.w - 2.0, node.h - 2.0);
                if pts.iter().skip(2).take(pts.len() - 4).any(|&(x, y)| {
                    x > inner.0 && x < inner.0 + inner.2 && y > inner.1 && y < inner.1 + inner.3
                }) {
                    through += 1;
                }
            }
        }
        assert!(fit >= 0.33, "217-card fit below dense gate: {fit}");
        assert!(
            occupied / (width * height) >= 0.20,
            "217-card occupancy below dense gate"
        );
        assert!(p95 <= 64.0, "217-card spacing p95 too large: {p95}");
        assert_eq!(through, 0, "edges must not pass through non-endpoint cards");
        assert_repel_planar(&layout, "217 right routed");
        for direction in [D::Left, D::Center] {
            let preset = CanvasPreset::new(direction, S::Repel);
            let other = compute_layout_with_options(
                &c,
                &tree,
                &v,
                &HashSet::new(),
                preset,
                &NodeSizes::default(),
            );
            let ow = other.max_x - other.min_x;
            let oh = other.max_y - other.min_y;
            let ofit = (1240.0 / ow).min(760.0 / oh);
            let oocc: f32 = other.nodes.iter().map(|n| n.w * n.h).sum();
            let mut ogaps = Vec::new();
            for (i, a) in other.nodes.iter().enumerate().skip(1) {
                let mut nearest = f32::INFINITY;
                for (j, b) in other.nodes.iter().enumerate().skip(1) {
                    if i == j {
                        continue;
                    }
                    let dx = (a.x - (b.x + b.w)).max(b.x - (a.x + a.w)).max(0.0);
                    let dy = (a.y - (b.y + b.h)).max(b.y - (a.y + a.h)).max(0.0);
                    nearest = nearest.min((dx * dx + dy * dy).sqrt());
                }
                ogaps.push(nearest);
            }
            ogaps.sort_by(|a, b| a.total_cmp(b));
            let op95 = ogaps[((ogaps.len() as f32 * 0.95).ceil() as usize).saturating_sub(1)];
            if std::env::var_os("WOODNOTE_LAYOUT_METRICS").is_some() {
                eprintln!("REPEL217 {} bounds={ow:.2}x{oh:.2} fit={ofit:.5} occupancy={:.4} p95gap={op95:.2}", preset.name(), oocc / (ow * oh));
            }
            assert!(
                ofit >= 0.33,
                "{} fit below dense gate: {ofit}",
                preset.name()
            );
            assert!(
                oocc / (ow * oh) >= 0.20,
                "{} occupancy below gate",
                preset.name()
            );
            assert!(
                op95 <= 64.0,
                "{} spacing p95 too large: {op95}",
                preset.name()
            );
            assert_repel_planar(&other, &format!("217 {} routed", preset.name()));
        }
    }

    #[test]
    fn repel_branches_never_cross_or_run_through_unrelated_cards() {
        use crate::settings::{CanvasDirection as D, CanvasStyle as S};
        let (c, tree, v) = dense_flow_fixture();
        for direction in [D::Right, D::Left, D::Center] {
            let preset = CanvasPreset::new(direction, S::Repel);
            let layout = compute_layout_with_options(
                &c,
                &tree,
                &v,
                &HashSet::new(),
                preset,
                &NodeSizes::default(),
            );
            assert_repel_planar(&layout, &preset.name());
            for i in 0..layout.nodes.len() {
                for j in (i + 1)..layout.nodes.len() {
                    assert!(
                        !overlaps(&layout.nodes[i], &layout.nodes[j]),
                        "{} overlap {} {}",
                        preset.name(),
                        layout.nodes[i].key,
                        layout.nodes[j].key
                    );
                }
            }
        }
    }

    #[test]
    fn six_canvas_presets_are_deterministic_overlap_free_and_point_the_right_way() {
        use crate::settings::{CanvasDirection as D, CanvasStyle as S};
        let (c, tree, v) = dense_flow_fixture();
        let mut layouts = Vec::new();
        for preset in CanvasPreset::all() {
            let l = compute_layout_with_options(
                &c,
                &tree,
                &v,
                &HashSet::new(),
                preset,
                &NodeSizes::default(),
            );
            let again = compute_layout_with_options(
                &c,
                &tree,
                &v,
                &HashSet::new(),
                preset,
                &NodeSizes::default(),
            );
            assert_eq!(l.nodes, again.nodes);
            assert_eq!(l.edges, again.edges);
            for i in 0..l.nodes.len() {
                for j in (i + 1)..l.nodes.len() {
                    assert!(
                        !overlaps(&l.nodes[i], &l.nodes[j]),
                        "{preset:?} overlap {:?} {:?} and {:?} {:?}",
                        l.nodes[i].key,
                        l.nodes[i].rect(),
                        l.nodes[j].key,
                        l.nodes[j].rect()
                    );
                }
            }
            let root = l.node("").unwrap();
            let rc = root.center();
            for e in &l.edges {
                let p = l.node(&e.from).unwrap();
                let ch = l.node(&e.to).unwrap();
                let pc = p.center();
                let cc = ch.center();
                assert_eq!(p.depth + 1, ch.depth);
                if preset.style == S::Repel && preset.direction == D::Right {
                    assert!(cc.0 > pc.0, "right edge {} -> {}", e.from, e.to);
                }
                if preset.direction == D::Left && preset.style == S::Repel {
                    assert!(cc.0 < pc.0, "left edge {} -> {}", e.from, e.to);
                }
            }
            if preset.direction == D::Center {
                let tops: Vec<&LayoutNode> = l
                    .nodes
                    .iter()
                    .filter(|n| n.parent.as_deref() == Some(""))
                    .collect();
                assert!(tops.iter().any(|n| n.center().0 < rc.0 - 100.0));
                assert!(tops.iter().any(|n| n.center().0 > rc.0 + 100.0));
                assert!(tops.iter().any(|n| n.center().1 < rc.1 - 100.0));
                assert!(tops.iter().any(|n| n.center().1 > rc.1 + 100.0));
            }
            if preset.style == S::Tidy && preset.direction != D::Center {
                let mut xs: HashMap<usize, f32> = HashMap::new();
                for n in &l.nodes {
                    let aligned_edge = if preset.direction == D::Right {
                        n.x
                    } else {
                        n.x + n.w
                    };
                    if let Some(&x) = xs.get(&n.depth) {
                        assert!(
                            (aligned_edge - x).abs() < 0.001,
                            "depth {} not column aligned",
                            n.depth
                        );
                    } else {
                        xs.insert(n.depth, aligned_edge);
                    }
                }
                for n in l.nodes.iter().skip(1) {
                    if preset.direction == D::Right {
                        assert!(n.center().0 > rc.0, "right tidy must stay right");
                    } else {
                        assert!(n.center().0 < rc.0, "left tidy must stay left");
                    }
                }
            }
            if preset.style == S::Tidy && preset.direction == D::Center {
                let mut radii: HashMap<usize, f32> = HashMap::new();
                for n in l.nodes.iter().skip(1) {
                    let r = (n.center().0 - rc.0).hypot(n.center().1 - rc.1);
                    if let Some(&old) = radii.get(&n.depth) {
                        assert!((old - r).abs() < 0.01, "depth {} ring mismatch", n.depth);
                    } else {
                        radii.insert(n.depth, r);
                    }
                }
            }
            layouts.push((preset, l));
        }
        for style in [S::Tidy, S::Repel] {
            let right = &layouts
                .iter()
                .find(|(p, _)| *p == CanvasPreset::new(D::Right, style))
                .unwrap()
                .1;
            let left = &layouts
                .iter()
                .find(|(p, _)| *p == CanvasPreset::new(D::Left, style))
                .unwrap()
                .1;
            for (a, b) in right.nodes.iter().zip(left.nodes.iter()) {
                let rc = ROOT_W * 0.5;
                let ca = a.x + a.w * 0.5 - rc;
                let cb = b.x + b.w * 0.5 - rc;
                assert!((ca + cb).abs() < 0.01, "{style:?} left layout is a mirror");
                assert_eq!(a.y, b.y);
            }
        }
    }

    #[test]
    fn center_tidy_ring_sectors_are_proportional_to_visible_branch_size() {
        use crate::settings::{CanvasDirection, CanvasPreset, CanvasStyle};
        let (c, tree, v) = dense_flow_fixture();
        let l = compute_layout_with_options(
            &c,
            &tree,
            &v,
            &HashSet::new(),
            CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Tidy),
            &NodeSizes::default(),
        );
        fn apps(l: &Layout, key: &str) -> usize {
            l.nodes
                .iter()
                .filter(|n| n.parent.as_deref() == Some(key))
                .map(|n| {
                    if n.kind == LayoutKind::App {
                        1
                    } else {
                        apps(l, &n.key)
                    }
                })
                .sum()
        }
        fn weight(l: &Layout, key: &str) -> usize {
            // A branch with no software still needs a small slice so its folder stays visible;
            // empty child folders do not add weight to an otherwise populated branch.
            apps(l, key).max(1)
        }
        let root = l.node("").unwrap();
        let rc = root.center();
        let mut tops: Vec<(f32, usize)> = l
            .nodes
            .iter()
            .filter(|n| n.parent.as_deref() == Some(""))
            .map(|n| {
                let (cx, cy) = n.center();
                (
                    (cy - rc.1)
                        .atan2(cx - rc.0)
                        .rem_euclid(std::f32::consts::TAU),
                    weight(&l, &n.key),
                )
            })
            .collect();
        tops.sort_by(|a, b| a.0.total_cmp(&b.0));
        let total: usize = tops.iter().map(|(_, w)| *w).sum();
        assert!(tops.iter().map(|(_, w)| *w).collect::<HashSet<_>>().len() > 1);
        for i in 0..tops.len() {
            let next = (i + 1) % tops.len();
            let mut gap = tops[next].0 - tops[i].0;
            if gap <= 0.0 {
                gap += std::f32::consts::TAU;
            }
            let expected_gap =
                std::f32::consts::PI * (tops[i].1 + tops[next].1) as f32 / total as f32;
            assert!(
                (gap - expected_gap).abs() < 0.02,
                "branch sector mismatch: got {gap}, expected {expected_gap}"
            );
        }
    }

    #[test]
    fn center_tidy_is_even_until_every_branch_is_open_then_uses_software_weights() {
        use crate::settings::{CanvasDirection, CanvasPreset, CanvasStyle};
        let tree = FolderTree::default_tree();
        let mut c = Catalog::new();
        for (folder, count) in [("cat01", 1usize), ("cat02", 8), ("cat03", 3), ("cat04", 5)] {
            for i in 0..count {
                c.insert_or_replace(item(
                    &format!("{folder}-{i}"),
                    &format!("{folder} App {i}"),
                    folder,
                ));
            }
        }
        let v = build_view(&c, &tree, &ViewOptions::default());
        let preset = CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Tidy);
        let all_collapsed: HashSet<String> = tree
            .folders
            .iter()
            .filter(|f| f.id != crate::folders::ROOT)
            .map(|f| f.id.clone())
            .collect();
        let top_gaps = |collapsed: &HashSet<String>| -> Vec<f32> {
            let l = compute_layout_with_options(
                &c,
                &tree,
                &v,
                collapsed,
                preset,
                &NodeSizes::default(),
            );
            let root = l.node("").unwrap();
            let rc = root.center();
            let mut angles: Vec<f32> = l
                .nodes
                .iter()
                .filter(|n| n.parent.as_deref() == Some(""))
                .map(|n| {
                    let (cx, cy) = n.center();
                    (cy - rc.1)
                        .atan2(cx - rc.0)
                        .rem_euclid(std::f32::consts::TAU)
                })
                .collect();
            angles.sort_by(f32::total_cmp);
            let mut gaps = Vec::new();
            for i in 0..angles.len() {
                let next = (i + 1) % angles.len();
                let mut gap = angles[next] - angles[i];
                if gap <= 0.0 {
                    gap += std::f32::consts::TAU;
                }
                gaps.push(gap);
            }
            gaps
        };
        let closed = top_gaps(&all_collapsed);
        let even = std::f32::consts::TAU / closed.len() as f32;
        assert!(closed.iter().all(|g| (g - even).abs() < 0.001));
        let mut partially_open = all_collapsed.clone();
        partially_open.remove("cat02");
        let partial = top_gaps(&partially_open);
        assert!(
            partial.iter().all(|g| (g - even).abs() < 0.001),
            "opening just one branch must not distort the root polygon"
        );
        let opened = top_gaps(&HashSet::new());
        let min = opened.iter().copied().fold(f32::INFINITY, f32::min);
        let max = opened.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max - min > 0.05,
            "after opening everything, wider software groups must receive wider sectors"
        );
    }

    #[test]
    fn side_repel_uses_compact_symmetric_stair_tiers() {
        use crate::settings::{CanvasDirection as D, CanvasPreset, CanvasStyle as S};
        let (c, tree, v) = dense_flow_fixture();
        let collapsed: HashSet<String> = tree
            .folders
            .iter()
            .filter(|f| f.id != crate::folders::ROOT)
            .map(|f| f.id.clone())
            .collect();
        let right = compute_layout_with_options(
            &c,
            &tree,
            &v,
            &collapsed,
            CanvasPreset::new(D::Right, S::Repel),
            &NodeSizes::default(),
        );
        let root = right.node("").unwrap();
        let rc = root.center();
        let mut tops: Vec<_> = right
            .nodes
            .iter()
            .filter(|n| n.parent.as_deref() == Some(""))
            .collect();
        tops.sort_by(|a, b| b.center().1.total_cmp(&a.center().1));
        assert!(tops.len() >= 5);
        assert!(tops.iter().all(|n| n.center().0 > rc.0));
        for i in 0..right.nodes.len() {
            for j in i + 1..right.nodes.len() {
                assert!(!overlaps(&right.nodes[i], &right.nodes[j]));
            }
        }
        let left = compute_layout_with_options(
            &c,
            &tree,
            &v,
            &collapsed,
            CanvasPreset::new(D::Left, S::Repel),
            &NodeSizes::default(),
        );
        for n in &tops {
            let m = left.node(&n.key).unwrap();
            let (rcx, rcy) = n.center();
            let (lcx, lcy) = m.center();
            assert!(((rcx - rc.0) + (lcx - rc.0)).abs() < 0.01);
            assert!((rcy - lcy).abs() < 0.01);
        }
    }

    #[test]
    fn custom_sizes_apply_in_auto_and_manual_layouts_without_changing_coordinates_file() {
        let (c, tree, v) = dense_flow_fixture();
        let mut sizes = NodeSizes::default();
        sizes.set("sys00", 420.0, 96.0);
        sizes.set("cat09", 360.0, 110.0);
        let collapsed = HashSet::new();
        for flow in CanvasPreset::all() {
            let l = compute_layout_with_options(&c, &tree, &v, &collapsed, flow, &sizes);
            assert_eq!(l.node("sys00").unwrap().rect().2, 420.0);
            assert_eq!(l.node("sys00").unwrap().rect().3, 96.0);
            assert_eq!(l.node("cat09").unwrap().rect().2, 360.0);
            for i in 0..l.nodes.len() {
                for j in (i + 1)..l.nodes.len() {
                    assert!(
                        !overlaps(&l.nodes[i], &l.nodes[j]),
                        "{flow:?} sized overlap"
                    );
                }
            }
        }
        let mut coords = HashMap::new();
        coords.insert("sys00".to_string(), (12.0, 34.0));
        let m = manual_layout_nodes_with_options(
            &c,
            &tree,
            &v,
            &coords,
            &collapsed,
            CanvasPreset::default(),
            &sizes,
        );
        assert_eq!(
            (m.node("sys00").unwrap().x, m.node("sys00").unwrap().y),
            (12.0, 34.0)
        );
        assert_eq!(
            (m.node("sys00").unwrap().w, m.node("sys00").unwrap().h),
            (420.0, 96.0)
        );
    }
}
