//! Deterministic geometry for `PaperFolio` and `PaperColumns`. Callers choose the mode via
//! `CanvasRender` and call `apply`; geometry never depends on manual snapshots, preset direction
//! or search state, and renderers/input never guess a mode from coordinates.
use crate::settings::CanvasRender;
use crate::ui::layout::{Layout, LayoutKind, LayoutNode};

pub const STAGE_W: f32 = 1240.0;
pub const STAGE_H: f32 = 760.0;
pub const ROOT_RECT: (f32, f32, f32, f32) = (518.0, 300.0, 204.0, 182.0);
pub const LEFT_X: f32 = 56.0;
pub const RIGHT_X: f32 = 848.0;
pub const CARD_W: f32 = 336.0;
pub const CARD_H: f32 = 82.0;
pub const LEFT_TOPS: [f32; 5] = [152.0, 251.0, 350.0, 449.0, 548.0];
pub const RIGHT_TOPS: [f32; 5] = [164.0, 263.0, 362.0, 461.0, 560.0];

pub const DENSE_ROOT_RECT: (f32, f32, f32, f32) = (540.0, 70.0, 160.0, 110.0);
pub const DENSE_COL_TOP: f32 = 194.0;
pub const DENSE_COL_W: f32 = 96.0;
pub const DENSE_HEAD_H: f32 = 27.0;
pub const DENSE_SLIP_H: f32 = 10.3;
pub const DENSE_SLIP_GAP: f32 = 0.6;
pub const DENSE_SLIP_W: f32 = 85.4;
pub const DENSE_SLIP_DX: f32 = 5.3;
pub const DENSE_FIRST_SLIP_Y: f32 = 224.0;
pub const DENSE_COLUMN_X: [f32; 10] = [
    32.0, 143.0, 254.0, 365.0, 476.0, 668.0, 779.0, 890.0, 1001.0, 1112.0,
];

pub const FOLIO_RECT: (f32, f32, f32, f32) = (776.0, 128.0, 416.0, 514.0);
pub const RAIL_X: f32 = 48.0;
pub const RAIL_FIRST_Y: f32 = 128.0;
pub const RAIL_STEP: f32 = 60.0;
pub const RAIL_W: f32 = 350.0;
pub const RAIL_H: f32 = 52.0;
pub const FOLIO_ROW_X: f32 = 807.8;
pub const FOLIO_ROW_Y: f32 = 208.5;
pub const FOLIO_ROW_W: f32 = 360.4;
pub const FOLIO_ROW_H: f32 = 52.0;

pub fn dense_column_width(count: usize) -> f32 {
    if count == 10 {
        DENSE_COL_W
    } else if count <= 13 {
        ((STAGE_W - 64.0 - (count.saturating_sub(1)) as f32 * 12.0) / count.max(1) as f32)
            .clamp(72.0, 108.0)
    } else {
        DENSE_COL_W
    }
}

fn dense_column_x(count: usize, index: usize) -> f32 {
    let w = dense_column_width(count);
    if count == 10 {
        DENSE_COLUMN_X[index]
    } else if count <= 1 {
        (STAGE_W - w) * 0.5
    } else if count <= 13 {
        let step = (STAGE_W - 64.0 - w) / (count - 1) as f32;
        32.0 + index as f32 * step
    } else {
        STAGE_W * 0.5 + (index as f32 - (count - 1) as f32 * 0.5) * (w + 12.0) - w * 0.5
    }
}

pub fn rail_slot_rect(rail_count: usize, slot: usize) -> (f32, f32, f32, f32) {
    if rail_count <= 10 {
        return (
            RAIL_X,
            RAIL_FIRST_Y + slot as f32 * RAIL_STEP,
            RAIL_W,
            RAIL_H,
        );
    }
    let h = (560.0 / rail_count as f32).clamp(30.0, 52.0);
    let step = h + 10.0;
    (RAIL_X, RAIL_FIRST_Y + slot as f32 * step, RAIL_W, h)
}

pub fn top_column_owners(layout: &Layout, columns: &[usize]) -> Vec<Option<usize>> {
    let col_by_key: std::collections::HashMap<&str, usize> = columns
        .iter()
        .enumerate()
        .map(|(cpos, &idx)| (layout.nodes[idx].key.as_str(), cpos))
        .collect();
    let node_by_key: std::collections::HashMap<&str, usize> = layout
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.key.as_str(), i))
        .collect();
    let mut owners = vec![None; layout.nodes.len()];
    for (i, n) in layout.nodes.iter().enumerate() {
        if n.kind != LayoutKind::App && !(n.kind == LayoutKind::Folder && n.depth > 1) {
            continue;
        }
        let mut parent = n.parent.clone().unwrap_or_default();
        for _ in 0..layout.nodes.len() {
            if let Some(&cpos) = col_by_key.get(parent.as_str()) {
                owners[i] = Some(cpos);
                break;
            }
            let Some(&pi) = node_by_key.get(parent.as_str()) else {
                break;
            };
            if layout.nodes[pi].depth == 1 {
                break;
            }
            parent = layout.nodes[pi].parent.clone().unwrap_or_default();
        }
    }
    owners
}

fn top_level_indices(layout: &Layout) -> Vec<usize> {
    layout
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.kind == LayoutKind::Folder && n.depth == 1)
        .map(|(i, _)| i)
        .collect()
}

fn rebuild_bounds(layout: &mut Layout) {
    layout.min_x = f32::INFINITY;
    layout.max_x = f32::NEG_INFINITY;
    layout.min_y = f32::INFINITY;
    layout.max_y = f32::NEG_INFINITY;
    for n in &layout.nodes {
        layout.min_x = layout.min_x.min(n.x);
        layout.max_x = layout.max_x.max(n.x + n.w);
        layout.min_y = layout.min_y.min(n.y);
        layout.max_y = layout.max_y.max(n.y + n.h);
    }
}

fn clear_routes_and_bounds(layout: &mut Layout) {
    for edge in &mut layout.edges {
        edge.route.clear();
    }
    rebuild_bounds(layout);
}

fn apply_overview(layout: &mut Layout) {
    layout.nodes[0].x = ROOT_RECT.0;
    layout.nodes[0].y = ROOT_RECT.1;
    layout.nodes[0].w = ROOT_RECT.2;
    layout.nodes[0].h = ROOT_RECT.3;
    let top_indices = top_level_indices(layout);
    let top_set: std::collections::HashSet<usize> = top_indices.iter().copied().collect();
    for (i, n) in layout.nodes.iter_mut().enumerate() {
        if i != 0 && !top_set.contains(&i) {
            n.x = 0.0;
            n.y = 0.0;
            n.w = 0.0;
            n.h = 0.0;
        }
    }
    if top_indices.len() == 10 {
        for (i, &idx) in top_indices.iter().enumerate() {
            let (x, y) = if i < 5 {
                (LEFT_X, LEFT_TOPS[i])
            } else {
                (RIGHT_X, RIGHT_TOPS[i - 5])
            };
            layout.nodes[idx].x = x;
            layout.nodes[idx].y = y;
            layout.nodes[idx].w = CARD_W;
            layout.nodes[idx].h = CARD_H;
        }
    } else {
        let place_wing = |indices: &[usize], x_pos: f32, nodes: &mut Vec<LayoutNode>| {
            let k = indices.len();
            if k == 0 {
                return;
            }
            let span = 588.0f32;
            let ch = (span / k as f32 - 10.0).clamp(30.0, CARD_H);
            let step = if k > 1 {
                (span - ch) / (k - 1) as f32
            } else {
                0.0
            };
            let stack = (k - 1) as f32 * step + ch;
            let first_y = 116.0 + (span - stack).max(0.0) * 0.5;
            for (row, &ni) in indices.iter().enumerate() {
                nodes[ni].x = x_pos;
                nodes[ni].y = first_y + row as f32 * step;
                nodes[ni].w = CARD_W;
                nodes[ni].h = ch;
            }
        };
        let n = top_indices.len();
        let left_n = n.div_ceil(2);
        place_wing(&top_indices[..left_n], LEFT_X, &mut layout.nodes);
        place_wing(
            &top_indices[left_n..],
            STAGE_W - LEFT_X - CARD_W,
            &mut layout.nodes,
        );
    }
    clear_routes_and_bounds(layout);
}

fn apply_folio(layout: &mut Layout) {
    let top_cols = top_level_indices(layout);
    let Some(folio_idx) = top_cols
        .iter()
        .copied()
        .find(|&i| layout.nodes[i].expanded)
        .or_else(|| top_cols.first().copied())
    else {
        apply_overview(layout);
        return;
    };
    // Exactly one depth-1 folder is marked expanded so renderer, input and hit-testing agree.
    for &i in &top_cols {
        layout.nodes[i].expanded = i == folio_idx;
    }
    layout.nodes[0].x = ROOT_RECT.0;
    layout.nodes[0].y = ROOT_RECT.1;
    layout.nodes[0].w = ROOT_RECT.2;
    layout.nodes[0].h = ROOT_RECT.3;
    layout.nodes[folio_idx].x = FOLIO_RECT.0;
    layout.nodes[folio_idx].y = FOLIO_RECT.1;
    layout.nodes[folio_idx].w = FOLIO_RECT.2;
    layout.nodes[folio_idx].h = FOLIO_RECT.3;

    let rail_indices: Vec<usize> = top_cols
        .iter()
        .copied()
        .filter(|&i| i != folio_idx)
        .collect();
    let rail_count = rail_indices.len();
    let mut rail_slot_of = vec![0usize; layout.nodes.len()];
    for (slot, &idx) in rail_indices.iter().enumerate() {
        rail_slot_of[idx] = slot;
        let (x, y, w, h) = rail_slot_rect(rail_count, slot);
        layout.nodes[idx].x = x;
        layout.nodes[idx].y = y;
        layout.nodes[idx].w = w;
        layout.nodes[idx].h = h;
    }

    let folio_cpos = top_cols.iter().position(|&i| i == folio_idx);
    let owners = top_column_owners(layout, &top_cols);
    let mut row = 0usize;
    for (i, node) in layout.nodes.iter_mut().enumerate() {
        match node.kind {
            LayoutKind::Folder if node.depth > 1 => {
                node.x = FOLIO_RECT.0 + 36.0;
                node.y = FOLIO_RECT.1 + 40.0;
                node.w = 0.0;
                node.h = 0.0;
            }
            LayoutKind::App if owners[i] == folio_cpos && folio_cpos.is_some() => {
                node.x = FOLIO_ROW_X;
                node.y = FOLIO_ROW_Y + row as f32 * FOLIO_ROW_H;
                node.w = FOLIO_ROW_W;
                node.h = FOLIO_ROW_H;
                row += 1;
            }
            LayoutKind::App => {
                node.x = FOLIO_RECT.0 + 36.0;
                node.y = FOLIO_RECT.1 + 40.0;
                node.w = 0.0;
                node.h = 0.0;
            }
            _ => {}
        }
    }
    clear_routes_and_bounds(layout);
}

fn apply_columns(layout: &mut Layout) {
    let top_cols = top_level_indices(layout);
    let count = top_cols.len();
    let owners = top_column_owners(layout, &top_cols);
    let open: Vec<bool> = top_cols
        .iter()
        .map(|&ci| layout.nodes[ci].expanded)
        .collect();
    let col_w = dense_column_width(count);
    let dx = if count == 10 {
        DENSE_SLIP_DX
    } else {
        (col_w * 0.055).max(4.0)
    };
    let slip_w = if count == 10 {
        DENSE_SLIP_W
    } else {
        (col_w - dx * 2.0).max(8.0)
    };
    let col_xs: Vec<f32> = (0..count)
        .map(|order| dense_column_x(count, order))
        .collect();

    layout.nodes[0].x = DENSE_ROOT_RECT.0;
    layout.nodes[0].y = DENSE_ROOT_RECT.1;
    layout.nodes[0].w = DENSE_ROOT_RECT.2;
    layout.nodes[0].h = DENSE_ROOT_RECT.3;
    for (order, &idx) in top_cols.iter().enumerate() {
        layout.nodes[idx].x = col_xs[order];
        layout.nodes[idx].y = DENSE_COL_TOP;
        layout.nodes[idx].w = col_w;
        layout.nodes[idx].h = DENSE_HEAD_H;
    }
    let mut row = vec![0usize; count];
    for (i, node) in layout.nodes.iter_mut().enumerate() {
        if node.kind == LayoutKind::Folder && node.depth > 1 {
            if let Some(col) = owners[i] {
                node.x = col_xs[col] + col_w * 0.5;
                node.y = DENSE_COL_TOP + DENSE_HEAD_H * 0.5;
            }
            node.w = 0.0;
            node.h = 0.0;
        }
    }
    for (i, n) in layout.nodes.iter_mut().enumerate() {
        if n.kind != LayoutKind::App {
            continue;
        }
        match owners[i].filter(|&col| open[col]) {
            Some(col) => {
                let slot = row[col];
                row[col] += 1;
                n.x = col_xs[col] + dx;
                n.y = DENSE_FIRST_SLIP_Y + slot as f32 * (DENSE_SLIP_H + DENSE_SLIP_GAP);
                n.w = slip_w;
                n.h = DENSE_SLIP_H;
            }
            None => {
                n.x = col_xs.first().copied().unwrap_or(32.0);
                n.y = DENSE_COL_TOP;
                n.w = 0.0;
                n.h = 0.0;
            }
        }
    }
    clear_routes_and_bounds(layout);
}

/// Apply the chosen Paper mode's resting geometry to `layout.nodes` (runtime coordinates only).
/// Returns true when `render` is a Paper mode; `BranchTree` is left untouched and returns false.
pub fn apply(layout: &mut Layout, render: CanvasRender) -> bool {
    match render {
        CanvasRender::PaperFolio => {
            if layout.nodes.is_empty() {
                return false;
            }
            if top_level_indices(layout)
                .iter()
                .any(|&i| layout.nodes[i].expanded)
            {
                apply_folio(layout);
            } else {
                apply_overview(layout);
            }
            true
        }
        CanvasRender::PaperColumns => {
            if layout.nodes.is_empty() {
                return false;
            }
            apply_columns(layout);
            true
        }
        CanvasRender::BranchTree => false,
    }
}

/// At the base 1240×760 size the design coordinates map 1:1. Larger windows keep the
/// composition centred; smaller windows centre the stage so it can be panned.
pub fn camera(w: f32, h: f32) -> (f32, f32, f32) {
    ((w - STAGE_W) * 0.5, (h - STAGE_H) * 0.5, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::folders::{FolderTree, ROOT};
    use crate::layout::NodeSizes;
    use crate::model::{AppItem, ItemKind};
    use crate::settings::{CanvasDirection, CanvasPreset, CanvasStyle};
    use crate::ui::layout::{compute_layout_with_options, LayoutEdge};
    use crate::view::{build_view, ViewOptions};
    use std::collections::HashSet;

    fn app_item(id: &str, name: &str, folder: &str) -> AppItem {
        AppItem {
            id: id.into(),
            kind: ItemKind::Exe,
            name: name.into(),
            folder_id: folder.into(),
            target: r"C:\Demo\ledger.exe".into(),
            args: String::new(),
            notes: String::new(),
            hidden: false,
            pinned: true,
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "test".into(),
        }
    }

    fn dense_217() -> Layout {
        let mut tree = FolderTree::default_tree();
        let nested = tree.create("cat02", "嵌套目录").unwrap();
        let mut catalog = Catalog::new();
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
                let fid = if folder == "cat02" && i < 8 {
                    nested.as_str()
                } else {
                    folder
                };
                catalog.items.push(app_item(
                    &format!("dense217-{serial:03}"),
                    &format!("Ledger App {serial:03}"),
                    fid,
                ));
                serial += 1;
            }
        }
        compute_layout_with_options(
            &catalog,
            &tree,
            &build_view(&catalog, &tree, &ViewOptions::default()),
            &HashSet::new(),
            CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel),
            &NodeSizes::default(),
        )
    }

    #[test]
    fn dense_10_columns_keep_approved_geometry_and_branch_clearance() {
        let mut layout = dense_217();
        assert!(apply(&mut layout, CanvasRender::PaperColumns));
        assert_eq!(layout.nodes.len(), 229);
        let columns: Vec<_> = layout
            .nodes
            .iter()
            .filter(|n| n.kind == LayoutKind::Folder && n.depth == 1)
            .collect();
        assert_eq!(columns.len(), 10);
        let expected = [28usize, 14, 11, 9, 26, 15, 12, 22, 37, 43];
        for (i, col) in columns.iter().enumerate() {
            assert_eq!(col.x, DENSE_COLUMN_X[i]);
            assert_eq!(
                (col.y, col.w, col.h),
                (DENSE_COL_TOP, DENSE_COL_W, DENSE_HEAD_H)
            );
            let apps = layout
                .nodes
                .iter()
                .filter(|n| {
                    n.kind == LayoutKind::App
                        && n.w > 0.0
                        && n.x >= col.x
                        && n.x < col.x + DENSE_COL_W
                })
                .count();
            assert_eq!(apps, expected[i], "column {i}");
            assert!(col.x + DENSE_COL_W <= 1208.0);
        }
        for app in layout.nodes.iter().filter(|n| n.kind == LayoutKind::App) {
            assert_eq!((app.w, app.h), (DENSE_SLIP_W, DENSE_SLIP_H));
            assert!(app.x >= 32.0 && app.x + app.w <= 1208.0);
            assert!(app.y >= DENSE_FIRST_SLIP_Y && app.y + app.h < 728.0);
        }

        // Root-to-column cubic curves stay above column tops and never enter another card.
        let root = &layout.nodes[0];
        let visible: Vec<_> = layout
            .nodes
            .iter()
            .filter(|n| n.w > 0.0 && n.h > 0.0)
            .collect();
        for col in &columns {
            let target = (col.x + col.w * 0.5, col.y);
            let start = if target.0 < STAGE_W * 0.5 {
                (548.0, 170.0)
            } else if target.0 > STAGE_W * 0.5 {
                (692.0, 170.0)
            } else {
                (620.0, 180.0)
            };
            let c1 = (
                start.0 + (target.0 - start.0) * 0.30,
                if start.1 == 170.0 { 150.0 } else { start.1 },
            );
            let c2 = (start.0 + (target.0 - start.0) * 0.72, c1.1);
            for step in 0..=100 {
                let t = step as f32 / 100.0;
                let u = 1.0 - t;
                let x = u * u * u * start.0
                    + 3.0 * u * u * t * c1.0
                    + 3.0 * u * t * t * c2.0
                    + t * t * t * target.0;
                let y = u * u * u * start.1
                    + 3.0 * u * u * t * c1.1
                    + 3.0 * u * t * t * c2.1
                    + t * t * t * target.1;
                for node in &visible {
                    if std::ptr::eq(*node, root) || std::ptr::eq(*node, *col) {
                        continue;
                    }
                    assert!(
                        !(x > node.x && x < node.x + node.w && y > node.y && y < node.y + node.h),
                        "branch enters {}",
                        node.key
                    );
                }
            }
        }
    }

    fn pair_overlap(a: &LayoutNode, b: &LayoutNode) -> bool {
        a.w > 0.0
            && b.w > 0.0
            && a.h > 0.0
            && b.h > 0.0
            && a.x < b.x + b.w
            && a.x + a.w > b.x
            && a.y < b.y + b.h
            && a.y + a.h > b.y
    }

    fn assert_visible_disjoint_except_folio(layout: &Layout) {
        let vis: Vec<_> = layout.nodes.iter().collect();
        for (i, a) in vis.iter().enumerate() {
            for b in vis.iter().skip(i + 1) {
                if (a.kind == LayoutKind::Folder && a.expanded)
                    || (b.kind == LayoutKind::Folder && b.expanded)
                {
                    continue;
                }
                assert!(!pair_overlap(a, b), "overlap {} / {}", a.key, b.key);
            }
        }
    }

    fn synthetic_count(count: usize, open: &[usize]) -> Layout {
        let mut nodes = vec![LayoutNode {
            key: ROOT.to_string(),
            kind: LayoutKind::Root,
            x: 518.0,
            y: 330.0,
            w: 184.0,
            h: 72.0,
            depth: 0,
            color_idx: 0,
            parent: None,
            item_index: None,
            folder_id: ROOT.to_string(),
            expanded: true,
        }];
        let mut edges = Vec::new();
        let mut serial = 0usize;
        for i in 0..count {
            let fid = format!("f{i:02}");
            let is_open = open.contains(&i);
            nodes.push(LayoutNode {
                key: fid.clone(),
                kind: LayoutKind::Folder,
                x: 80.0 + (i % 7) as f32 * 150.0,
                y: 130.0 + (i / 7) as f32 * 90.0,
                w: 228.0,
                h: 52.0,
                depth: 1,
                color_idx: i % 10,
                parent: Some(ROOT.to_string()),
                item_index: None,
                folder_id: fid.clone(),
                expanded: is_open,
            });
            edges.push(LayoutEdge {
                from: ROOT.to_string(),
                to: fid.clone(),
                color_idx: i % 10,
                depth: 1,
                route: Vec::new(),
            });
            let nested_id = format!("{fid}-sub");
            let has_nested = count >= 2 && i % 2 == 1;
            if has_nested {
                nodes.push(LayoutNode {
                    key: nested_id.clone(),
                    kind: LayoutKind::Folder,
                    x: 160.0 + i as f32 * 25.0,
                    y: 220.0 + i as f32 * 20.0,
                    w: 204.0,
                    h: 44.0,
                    depth: 2,
                    color_idx: i % 10,
                    parent: Some(fid.clone()),
                    item_index: None,
                    folder_id: nested_id.clone(),
                    expanded: is_open,
                });
                edges.push(LayoutEdge {
                    from: fid.clone(),
                    to: nested_id.clone(),
                    color_idx: i % 10,
                    depth: 2,
                    route: Vec::new(),
                });
            }
            for k in 0..4usize {
                let (key, parent, depth) = if has_nested && k >= 2 {
                    (format!("{nested_id}-a{k}"), nested_id.clone(), 3)
                } else {
                    (format!("{fid}-a{k}"), fid.clone(), 2)
                };
                nodes.push(LayoutNode {
                    key: key.clone(),
                    kind: LayoutKind::App,
                    x: 100.0 + (k as f32) * 35.0 + i as f32 * 15.0,
                    y: 190.0 + i as f32 * 55.0 + k as f32 * 20.0,
                    w: 160.0,
                    h: 32.0,
                    depth,
                    color_idx: i % 10,
                    parent: Some(parent),
                    item_index: Some(serial),
                    folder_id: fid.clone(),
                    expanded: false,
                });
                edges.push(LayoutEdge {
                    from: fid.clone(),
                    to: key,
                    color_idx: i % 10,
                    depth: 2,
                    route: Vec::new(),
                });
                serial += 1;
            }
        }
        let index = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.key.clone(), i))
            .collect();
        Layout {
            nodes,
            index,
            edges,
            min_x: 0.0,
            max_x: 0.0,
            min_y: 0.0,
            max_y: 0.0,
        }
    }

    #[test]
    fn branch_render_leaves_manual_or_fan_coordinates_untouched() {
        let mut l = synthetic_count(11, &[2]);
        let before: Vec<_> = l.nodes.iter().map(|n| n.rect()).collect();
        assert!(!apply(&mut l, CanvasRender::BranchTree));
        assert_eq!(l.nodes.iter().map(|n| n.rect()).collect::<Vec<_>>(), before);
    }

    #[test]
    fn paper_modes_adapt_across_counts_nested_and_open_states_without_overlap() {
        for count in [1usize, 2, 10, 11, 27] {
            // Overview: zero expanded -> pure overview geometry, nothing leaks from fan.
            let mut over = synthetic_count(count, &[]);
            assert!(apply(&mut over, CanvasRender::PaperFolio));
            assert_visible_disjoint_except_folio(&over);
            for n in over.nodes.iter().filter(|n| n.w > 0.0) {
                assert!(
                    n.y >= 100.0 && n.y + n.h <= 720.0,
                    "overview card outside stage: {n:?}"
                );
            }
            // Two runs of same mode from different incoming coordinates must be identical.
            let mut over2 = synthetic_count(count, &[]);
            for (k, n) in over2.nodes.iter_mut().enumerate() {
                n.x += (k % 5) as f32 * 77.0;
                n.y += (k % 3) as f32 * 43.0;
            }
            assert!(apply(&mut over2, CanvasRender::PaperFolio));
            assert_eq!(
                over.nodes.iter().map(|n| n.rect()).collect::<Vec<_>>(),
                over2.nodes.iter().map(|n| n.rect()).collect::<Vec<_>>(),
                "PaperFolio geometry depends on incoming fan coordinates"
            );

            // Folio with 1 expanded: exactly one expanded folder in layout, rows on sheet.
            let mut folio = synthetic_count(count, &[count / 2]);
            assert!(apply(&mut folio, CanvasRender::PaperFolio));
            assert_eq!(
                folio
                    .nodes
                    .iter()
                    .filter(|n| n.depth == 1 && n.expanded)
                    .count(),
                1
            );
            assert_visible_disjoint_except_folio(&folio);
            let sheet = folio
                .nodes
                .iter()
                .find(|n| n.depth == 1 && n.expanded)
                .unwrap();
            assert_eq!((sheet.x, sheet.y, sheet.w, sheet.h), FOLIO_RECT);
            // Switching to another folder in folio mode must keep PaperFolio folio geometry.
            let mut folio2 = synthetic_count(count, &[(count / 2 + 1) % count]);
            assert!(apply(&mut folio2, CanvasRender::PaperFolio));
            assert!(folio2
                .nodes
                .iter()
                .any(|n| (n.x, n.y, n.w, n.h) == FOLIO_RECT));

            // Columns with several open and closed: geometry depends only on open flags.
            for open_set in [
                vec![0usize],
                (0..count).step_by(2).collect::<Vec<_>>(),
                (0..count).collect(),
            ] {
                let mut col_l = synthetic_count(count, &open_set);
                assert!(apply(&mut col_l, CanvasRender::PaperColumns));
                let mut cols: Vec<_> = col_l
                    .nodes
                    .iter()
                    .filter(|n| n.kind == LayoutKind::Folder && n.depth == 1)
                    .collect();
                assert_eq!(cols.len(), count);
                cols.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
                for pair in cols.windows(2) {
                    assert!(
                        pair[1].x - (pair[0].x + pair[0].w) >= 10.0,
                        "column gap too small for {count}"
                    );
                }
                assert!(cols
                    .iter()
                    .all(|c| c.w >= 72.0 && (c.y, c.h) == (DENSE_COL_TOP, DENSE_HEAD_H)));
                assert_visible_disjoint_except_folio(&col_l);
                for app in col_l.nodes.iter().filter(|n| n.kind == LayoutKind::App) {
                    if app.w > 0.0 {
                        let owner = cols
                            .iter()
                            .find(|c| app.x >= c.x && app.x + app.w <= c.x + c.w + 0.01)
                            .expect("app inside one column width");
                        assert!(app.y >= owner.y + DENSE_HEAD_H);
                    }
                }
            }
        }
    }

    #[test]
    fn folio_collapses_multiple_expanded_to_one_deterministically() {
        let mut l = synthetic_count(5, &[1, 3]);
        assert!(apply(&mut l, CanvasRender::PaperFolio));
        assert_eq!(
            l.nodes
                .iter()
                .filter(|n| n.depth == 1 && n.expanded)
                .count(),
            1
        );
        assert!(l.node("f01").unwrap().expanded);
        assert_eq!(
            l.nodes
                .iter()
                .filter(|n| (n.x, n.y, n.w, n.h) == FOLIO_RECT)
                .count(),
            1
        );
    }

    #[test]
    fn stage_and_camera_constants_match_design() {
        let r = ROOT_RECT;
        assert_eq!((r.0 + r.2, r.1 + r.3), (722.0, 482.0));
        assert_eq!(LEFT_TOPS[4] + CARD_H, 630.0);
        assert_eq!(RIGHT_TOPS[4] + CARD_H, 642.0);
        assert_eq!(camera(1240.0, 760.0), (0.0, 0.0, 1.0));
        assert_eq!(camera(1400.0, 800.0), (80.0, 20.0, 1.0));
    }
    #[test]
    fn columns_preserve_canonical_hash_last_order() {
        let mut l = synthetic_count(3, &[]);
        l.nodes[1].key = "initial:A".into();
        l.nodes[2].key = "initial:B".into();
        // Find third top folder node index dynamically to avoid assuming child offsets.
        let third_top = l
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.depth == 1)
            .map(|(i, _)| i)
            .collect::<Vec<_>>()[2];
        l.nodes[third_top].key = "initial:#".into();
        assert!(apply(&mut l, CanvasRender::PaperColumns));
        let keys: Vec<&str> = l
            .nodes
            .iter()
            .filter(|n| n.depth == 1)
            .map(|n| n.key.as_str())
            .collect();
        assert_eq!(keys[0], "initial:A");
        assert_eq!(keys[keys.len() - 1], "initial:#");
        let ordered: Vec<(&str, f32)> = keys
            .iter()
            .map(|k| (*k, l.nodes.iter().find(|n| &n.key == k).unwrap().x))
            .collect();
        assert!(ordered[0].1 < ordered[1].1 && ordered[1].1 < ordered[2].1);
    }
}
