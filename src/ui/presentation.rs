//! Presentation pass for the approved two-wing overview. Physics and rendering both work from
//! these real node rectangles; only the resting coordinates of a fully gathered overview are set.
use crate::folders::ROOT;
use crate::settings::{
    CanvasDirection, CanvasMode, CanvasPreset, CanvasRender, CanvasStyle, ViewMode,
};
use crate::ui::layout::{Layout, LayoutKind};

pub const STAGE_W: f32 = 1240.0;
pub const STAGE_H: f32 = 760.0;
pub const ROOT_RECT: (f32, f32, f32, f32) = (518.0, 300.0, 204.0, 182.0);
pub const LEFT_X: f32 = 56.0;
pub const RIGHT_X: f32 = 848.0;
pub const CARD_W: f32 = 336.0;
pub const CARD_H: f32 = 82.0;
pub const LEFT_TOPS: [f32; 5] = [152.0, 251.0, 350.0, 449.0, 548.0];
pub const RIGHT_TOPS: [f32; 5] = [164.0, 263.0, 362.0, 461.0, 560.0];

// Dense semantic zoom: a compact ink seal over ten (or eleven, with a real scan's extra
// protected bucket) paper columns. These are real node rectangles used by hit-testing and
// by the existing Jelly springs, not a paint-only mock layered over the live map.
pub const DENSE_ROOT_RECT: (f32, f32, f32, f32) = (540.0, 70.0, 160.0, 110.0);
pub const DENSE_COL_TOP: f32 = 194.0;
pub const DENSE_COL_W: f32 = 96.0;
pub const DENSE_HEAD_H: f32 = 27.0;
pub const DENSE_SLIP_H: f32 = 10.3;
pub const DENSE_SLIP_GAP: f32 = 0.6;
pub const DENSE_SLIP_W: f32 = 85.4;
pub const DENSE_SLIP_DX: f32 = 5.3;
pub const DENSE_FIRST_SLIP_Y: f32 = 224.0;
pub const DENSE_MIN_NODES: usize = 150;
pub const DENSE_COLUMN_X: [f32; 10] = [
    32.0, 143.0, 254.0, 365.0, 476.0, 668.0, 779.0, 890.0, 1001.0, 1112.0,
];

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
        // Keep every column readable and centre the strip on the root; wide maps pan sideways.
        STAGE_W * 0.5 + (index as f32 - (count - 1) as f32 * 0.5) * (w + 12.0) - w * 0.5
    }
}

fn qualifies(layout: &Layout, view: ViewMode, mode: CanvasMode, preset: CanvasPreset) -> bool {
    view == ViewMode::Canvas
        && mode == CanvasMode::Life
        && preset == CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel)
        && layout
            .nodes
            .first()
            .is_some_and(|r| r.key == ROOT && r.kind == LayoutKind::Root)
        && layout.nodes.len() > 1
        && layout.nodes.iter().skip(1).all(|n| {
            n.depth == 1
                && n.kind == LayoutKind::Folder
                && !n.expanded
                && n.parent.as_deref() == Some(ROOT)
        })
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

fn expanded_top_levels(layout: &Layout) -> impl Iterator<Item = &crate::ui::layout::LayoutNode> {
    layout
        .nodes
        .iter()
        .filter(|n| n.kind == LayoutKind::Folder && n.depth == 1 && n.expanded)
}

fn dense_qualifies(
    layout: &Layout,
    view: ViewMode,
    mode: CanvasMode,
    preset: CanvasPreset,
) -> bool {
    if view != ViewMode::Canvas
        || mode != CanvasMode::Life
        || preset != CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel)
        || !layout
            .nodes
            .first()
            .is_some_and(|r| r.kind == LayoutKind::Root)
    {
        return false;
    }
    expanded_top_levels(layout).count() >= 2
        && layout.nodes.iter().any(|n| n.kind == LayoutKind::App)
}

fn folio_qualifies(
    layout: &Layout,
    view: ViewMode,
    mode: CanvasMode,
    preset: CanvasPreset,
) -> bool {
    if view != ViewMode::Canvas
        || mode != CanvasMode::Life
        || preset != CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel)
        || !layout
            .nodes
            .first()
            .is_some_and(|r| r.kind == LayoutKind::Root)
    {
        return false;
    }
    expanded_top_levels(layout).count() == 1
}

/// For each node, the index (in `columns`) of the top-level folder that owns it.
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

pub fn rail_slot_rect(rail_count: usize, slot: usize) -> (f32, f32, f32, f32) {
    if rail_count <= 10 {
        return (
            RAIL_X,
            RAIL_FIRST_Y + slot as f32 * RAIL_STEP,
            RAIL_W,
            RAIL_H,
        );
    }
    // A single column keeps every branch line in the clear corridor between the rails
    // (right edge 398) and the root (left edge 518). Long stacks start at A and pan down.
    let h = (560.0 / rail_count as f32).clamp(30.0, 52.0);
    let step = h + 10.0;
    (RAIL_X, RAIL_FIRST_Y + slot as f32 * step, RAIL_W, h)
}

fn apply_folio(layout: &mut Layout) {
    let (rx, ry, rw, rh) = ROOT_RECT;
    layout.nodes[0].x = rx;
    layout.nodes[0].y = ry;
    layout.nodes[0].w = rw;
    layout.nodes[0].h = rh;
    let columns: Vec<(usize, bool)> = layout
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.kind == LayoutKind::Folder && n.depth == 1)
        .map(|(i, n)| (i, n.expanded))
        .collect();
    let rail_indices: Vec<usize> = columns
        .iter()
        .filter(|(_, expanded)| !*expanded)
        .map(|(i, _)| *i)
        .collect();
    let rail_count = rail_indices.len();
    let mut rail_slot_of = vec![0usize; layout.nodes.len()];
    for (slot, idx) in rail_indices.into_iter().enumerate() {
        rail_slot_of[idx] = slot;
    }
    for (idx, expanded) in columns {
        if expanded {
            let (x, y, w, h) = FOLIO_RECT;
            layout.nodes[idx].x = x;
            layout.nodes[idx].y = y;
            layout.nodes[idx].w = w;
            layout.nodes[idx].h = h;
        } else {
            let (x, y, w, h) = rail_slot_rect(rail_count, rail_slot_of[idx]);
            layout.nodes[idx].x = x;
            layout.nodes[idx].y = y;
            layout.nodes[idx].w = w;
            layout.nodes[idx].h = h;
        }
    }
    let folio_key = layout
        .nodes
        .iter()
        .find(|n| n.kind == LayoutKind::Folder && n.depth == 1 && n.expanded)
        .map(|n| n.key.clone())
        .unwrap_or_default();
    // Only apps whose parent chain reaches the open folio without passing through a closed
    // subfolder belong on the sheet. Anything else is given zero area so it paints nothing.
    let belongs: Vec<bool> = layout
        .nodes
        .iter()
        .map(|n| {
            if n.kind != LayoutKind::App {
                return false;
            }
            let mut parent = n.parent.clone().unwrap_or_default();
            for _ in 0..layout.nodes.len() {
                if parent == folio_key {
                    return true;
                }
                let Some(p) = layout.nodes.iter().find(|x| x.key == parent) else {
                    return false;
                };
                if !p.expanded {
                    return false;
                }
                parent = p.parent.clone().unwrap_or_default();
            }
            false
        })
        .collect();
    let mut row = 0usize;
    for (i, node) in layout.nodes.iter_mut().enumerate() {
        match node.kind {
            LayoutKind::Folder if node.depth > 1 => {
                node.x = FOLIO_RECT.0 + 36.0;
                node.y = FOLIO_RECT.1 + 40.0;
                node.w = 0.0;
                node.h = 0.0;
            }
            LayoutKind::App if belongs[i] => {
                node.x = FOLIO_ROW_X;
                node.y = FOLIO_ROW_Y + row as f32 * FOLIO_ROW_H;
                node.w = FOLIO_ROW_W;
                node.h = FOLIO_ROW_H;
                row += 1;
            }
            LayoutKind::App => {
                node.w = 0.0;
                node.h = 0.0;
            }
            _ => {}
        }
    }
    for edge in &mut layout.edges {
        edge.route.clear();
    }
    rebuild_bounds(layout);
}

fn apply_dense(layout: &mut Layout) {
    let count = layout
        .nodes
        .iter()
        .filter(|n| n.kind == LayoutKind::Folder && n.depth == 1)
        .count();
    let columns: Vec<(usize, String)> = layout
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.kind == LayoutKind::Folder && n.depth == 1)
        .map(|(i, n)| (i, n.key.clone()))
        .collect();
    let col_indices: Vec<usize> = columns.iter().map(|(i, _)| *i).collect();
    let owners = top_column_owners(layout, &col_indices);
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

    let (rx, ry, rw, rh) = DENSE_ROOT_RECT;
    layout.nodes[0].x = rx;
    layout.nodes[0].y = ry;
    layout.nodes[0].w = rw;
    layout.nodes[0].h = rh;
    for (order, (idx, _)) in columns.iter().enumerate() {
        layout.nodes[*idx].x = col_xs[order];
        layout.nodes[*idx].y = DENSE_COL_TOP;
        layout.nodes[*idx].w = col_w;
        layout.nodes[*idx].h = DENSE_HEAD_H;
    }
    // Flatten nested folders into their top-level column. The structural folder node keeps a
    // zero-area anchor so Jelly can still carry its children, but it paints no card of its own.
    let mut row = vec![0usize; count];
    for i in 0..layout.nodes.len() {
        if layout.nodes[i].kind == LayoutKind::Folder && layout.nodes[i].depth > 1 {
            if let Some(col) = owners[i] {
                layout.nodes[i].x = col_xs[col] + col_w * 0.5;
                layout.nodes[i].y = DENSE_COL_TOP + DENSE_HEAD_H * 0.5;
            }
            layout.nodes[i].w = 0.0;
            layout.nodes[i].h = 0.0;
        }
    }
    for i in 0..layout.nodes.len() {
        if layout.nodes[i].kind != LayoutKind::App {
            continue;
        }
        let Some(col) = owners[i] else {
            layout.nodes[i].w = 0.0;
            layout.nodes[i].h = 0.0;
            continue;
        };
        let slot = row[col];
        row[col] += 1;
        layout.nodes[i].x = col_xs[col] + dx;
        layout.nodes[i].y = DENSE_FIRST_SLIP_Y + slot as f32 * (DENSE_SLIP_H + DENSE_SLIP_GAP);
        layout.nodes[i].w = slip_w;
        layout.nodes[i].h = DENSE_SLIP_H;
    }
    for edge in &mut layout.edges {
        edge.route.clear();
    }
    rebuild_bounds(layout);
}

/// Presentation coordinates are chosen only for the approved resting compositions. Any search,
/// manual arrangement, side preset or in-between tree falls through to the existing fan layout.
pub fn apply(
    layout: &mut Layout,
    view: ViewMode,
    mode: CanvasMode,
    preset: CanvasPreset,
    render: CanvasRender,
    manual: bool,
    searching: bool,
) -> bool {
    if manual || searching || render != CanvasRender::Paper {
        return false;
    }
    if dense_qualifies(layout, view, mode, preset) {
        apply_dense(layout);
        return true;
    }
    if folio_qualifies(layout, view, mode, preset) {
        apply_folio(layout);
        return true;
    }
    if !qualifies(layout, view, mode, preset) {
        return false;
    }
    let (x, y, w, h) = ROOT_RECT;
    layout.nodes[0].x = x;
    layout.nodes[0].y = y;
    layout.nodes[0].w = w;
    layout.nodes[0].h = h;
    let top_indices: Vec<usize> = layout
        .nodes
        .iter()
        .enumerate()
        .skip(1)
        .map(|(i, _)| i)
        .collect();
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
        // Tree order (A→# for initials, folder order for categories) stays consistent across
        // overview, folio rails and dense columns so switching views never reshuffles groups.
        let place_wing = |indices: &[usize],
                          x_pos: f32,
                          card_w: f32,
                          max_h: f32,
                          nodes: &mut Vec<crate::ui::layout::LayoutNode>| {
            let k = indices.len();
            if k == 0 {
                return;
            }
            let span = 588.0f32;
            let ch = (span / k as f32 - 10.0).clamp(30.0, max_h);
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
                nodes[ni].w = card_w;
                nodes[ni].h = ch;
            }
        };
        let n = top_indices.len();
        if n <= 20 {
            let left_n = n.div_ceil(2);
            place_wing(
                &top_indices[..left_n],
                LEFT_X,
                CARD_W,
                CARD_H,
                &mut layout.nodes,
            );
            place_wing(
                &top_indices[left_n..],
                STAGE_W - LEFT_X - CARD_W,
                CARD_W,
                CARD_H,
                &mut layout.nodes,
            );
        } else {
            let xs = [32.0, 273.0, 740.0, 981.0];
            for (g, &x_pos) in xs.iter().enumerate() {
                let start = g * n / 4;
                let end = (g + 1) * n / 4;
                place_wing(
                    &top_indices[start..end],
                    x_pos,
                    227.0,
                    60.0,
                    &mut layout.nodes,
                );
            }
        }
    }
    for edge in &mut layout.edges {
        edge.route.clear();
    }
    rebuild_bounds(layout);
    true
}

pub fn active(layout: &Layout) -> bool {
    layout.nodes.len() == 11
        && layout.nodes[0].kind == LayoutKind::Root
        && (
            layout.nodes[0].x,
            layout.nodes[0].y,
            layout.nodes[0].w,
            layout.nodes[0].h,
        ) == ROOT_RECT
        && layout.nodes.iter().skip(1).enumerate().all(|(i, n)| {
            let (x, y) = if i < 5 {
                (LEFT_X, LEFT_TOPS[i])
            } else {
                (RIGHT_X, RIGHT_TOPS[i - 5])
            };
            n.x == x && n.y == y && n.w == CARD_W && n.h == CARD_H
        })
}

pub fn folio_active(layout: &Layout) -> bool {
    layout.nodes[0].kind == LayoutKind::Root
        && layout
            .nodes
            .iter()
            .any(|n| n.kind == LayoutKind::Folder && (n.x, n.y, n.w, n.h) == FOLIO_RECT)
}

pub fn dense_active(layout: &Layout) -> bool {
    layout.nodes[0].kind == LayoutKind::Root
        && (
            layout.nodes[0].x,
            layout.nodes[0].y,
            layout.nodes[0].w,
            layout.nodes[0].h,
        ) == DENSE_ROOT_RECT
        && layout
            .nodes
            .iter()
            .any(|n| n.kind == LayoutKind::App && n.y == DENSE_FIRST_SLIP_Y && n.h == DENSE_SLIP_H)
}

/// At the base 1240×760 size the design coordinates map 1:1. Larger windows keep the
/// composition at its authored size and centre it in the client area.
pub fn camera(w: f32, h: f32) -> (f32, f32, f32) {
    ((w - STAGE_W) * 0.5, (h - STAGE_H) * 0.5, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::folders::FolderTree;
    use crate::layout::NodeSizes;
    use crate::model::{AppItem, ItemKind};
    use crate::ui::layout::compute_layout_with_options;
    use crate::view::{build_view, ViewOptions};
    use std::collections::HashSet;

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
                catalog.items.push(AppItem {
                    id: format!("dense217-{serial:03}"),
                    kind: ItemKind::Exe,
                    name: format!("Ledger App {serial:03}"),
                    folder_id: fid.to_string(),
                    target: r"C:\Demo\ledger.exe".into(),
                    args: String::new(),
                    notes: String::new(),
                    hidden: false,
                    pinned: true,
                    folder_locked: false,
                    status: "normal".into(),
                    version: String::new(),
                    publisher: String::new(),
                    source: "dense fixture".into(),
                });
                serial += 1;
            }
        }
        assert_eq!(serial, 217);
        let view = build_view(&catalog, &tree, &ViewOptions::default());
        compute_layout_with_options(
            &catalog,
            &tree,
            &view,
            &HashSet::new(),
            CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel),
            &NodeSizes::default(),
        )
    }

    fn present_dense(layout: &mut Layout) -> bool {
        apply(
            layout,
            ViewMode::Canvas,
            CanvasMode::Life,
            CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel),
            CanvasRender::Paper,
            false,
            false,
        )
    }

    #[test]
    fn dense_217_flattens_into_ten_columns_without_moving_any_app_outside_the_stage() {
        let mut layout = dense_217();
        let total = layout.nodes.len();
        assert!(present_dense(&mut layout));
        assert_eq!(layout.nodes.len(), total, "no physical node is dropped");
        assert!(dense_active(&layout));
        let columns: Vec<_> = layout
            .nodes
            .iter()
            .filter(|n| n.kind == LayoutKind::Folder && n.depth == 1)
            .collect();
        assert_eq!(columns.len(), 10);
        let expected = [
            (28usize, 37),
            (14, 28),
            (11, 23),
            (9, 20),
            (26, 33),
            (15, 37),
            (12, 21),
            (22, 37),
            (37, 35),
            (43, 19),
        ];
        for (i, column) in columns.iter().enumerate() {
            assert_eq!(column.x, DENSE_COLUMN_X[i]);
            assert_eq!(
                (column.y, column.w, column.h),
                (DENSE_COL_TOP, DENSE_COL_W, DENSE_HEAD_H)
            );
            let apps = layout
                .nodes
                .iter()
                .filter(|n| {
                    n.kind == LayoutKind::App && n.x >= column.x && n.x < column.x + DENSE_COL_W
                })
                .count();
            assert_eq!(apps, expected[i].0, "column {i}");
            assert!(column.x + DENSE_COL_W <= 1208.0);
        }
        let apps: Vec<_> = layout
            .nodes
            .iter()
            .filter(|n| n.kind == LayoutKind::App)
            .collect();
        assert_eq!(apps.len(), 217);
        for app in &apps {
            assert!((app.w, app.h) == (DENSE_SLIP_W, DENSE_SLIP_H));
            assert!(
                app.x >= 32.0 && app.x + app.w <= 1208.0,
                "app leaves stage: {app:?}"
            );
            assert!(
                app.y >= DENSE_FIRST_SLIP_Y && app.y + app.h < 728.0,
                "app leaves body: {app:?}"
            );
            assert!(app.x >= DENSE_SLIP_DX);
        }
        assert_eq!(layout.min_x, 32.0);
        assert!(layout.max_x <= 1208.0);
        assert!(layout.max_y < 728.0);
    }

    #[test]
    fn dense_217_nodes_are_pairwise_disjoint_and_branches_do_not_enter_other_cards() {
        let mut layout = dense_217();
        assert!(present_dense(&mut layout));
        let visible: Vec<_> = layout
            .nodes
            .iter()
            .filter(|n| n.w > 0.0 && n.h > 0.0)
            .collect();
        for (i, a) in visible.iter().enumerate() {
            for b in visible.iter().skip(i + 1) {
                let overlap =
                    a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y;
                assert!(!overlap, "overlap: {a:?} / {b:?}");
            }
        }
        let root = &layout.nodes[0];
        let columns: Vec<_> = layout
            .nodes
            .iter()
            .filter(|n| n.kind == LayoutKind::Folder && n.depth == 1)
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
                    let inside =
                        x > node.x && x < node.x + node.w && y > node.y && y < node.y + node.h;
                    assert!(
                        !inside,
                        "branch to {} enters {:?} at ({x:.1},{y:.1})",
                        col.key, node.key
                    );
                }
            }
        }
    }

    #[test]
    fn a_small_or_partially_open_map_keeps_the_existing_fan_untouched() {
        let mut layout = dense_217();
        for node in &mut layout.nodes {
            node.expanded = false;
        }
        let before: Vec<_> = layout.nodes.iter().map(|n| (n.x, n.y, n.w, n.h)).collect();
        assert!(!present_dense(&mut layout));
        let after: Vec<_> = layout.nodes.iter().map(|n| (n.x, n.y, n.w, n.h)).collect();
        assert_eq!(before, after);
    }

    #[test]
    fn single_expanded_branch_builds_folio_with_disjoint_rails_and_branch_style_opts_out() {
        let mut layout = dense_217();
        for n in &mut layout.nodes {
            n.expanded = n.depth == 1 && n.key == "cat02";
        }
        let fan_coords: Vec<_> = layout.nodes.iter().map(|n| (n.x, n.y, n.w, n.h)).collect();
        assert!(!apply(
            &mut layout,
            ViewMode::Canvas,
            CanvasMode::Life,
            CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel),
            CanvasRender::Branch,
            false,
            false,
        ));
        assert!(fan_coords
            .iter()
            .zip(&layout.nodes)
            .all(|(a, n)| *a == (n.x, n.y, n.w, n.h)));

        assert!(apply(
            &mut layout,
            ViewMode::Canvas,
            CanvasMode::Life,
            CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel),
            CanvasRender::Paper,
            false,
            false,
        ));
        assert!(folio_active(&layout));
        assert!(!dense_active(&layout));
        let visible: Vec<_> = layout
            .nodes
            .iter()
            .filter(|n| n.w > 0.0 && n.h > 0.0)
            .collect();
        for (i, a) in visible.iter().enumerate() {
            for b in visible.iter().skip(i + 1) {
                // The expanded folio folder IS the paper sheet its child rows sit on; every
                // other pair (rows vs rows, rails vs folio/root/rows) must not overlap.
                if a.kind == LayoutKind::Folder && a.expanded {
                    continue;
                }
                if b.kind == LayoutKind::Folder && b.expanded {
                    continue;
                }
                assert!(
                    !(a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y),
                    "folio overlap: {a:?} / {b:?}"
                );
            }
        }
        let rails = visible
            .iter()
            .filter(|n| n.kind == LayoutKind::Folder && !n.expanded)
            .count();
        assert_eq!(rails, 9);
        // Only cat02's directly visible items appear (its 8 nested apps belong to the
        // collapsed nested folder node).
        let apps: Vec<_> = visible
            .iter()
            .filter(|n| n.kind == LayoutKind::App)
            .collect();
        assert_eq!(apps.len(), 6);
        assert!(apps
            .iter()
            .all(|n| n.x >= FOLIO_ROW_X && n.x + n.w <= FOLIO_RECT.0 + FOLIO_RECT.2));
        // Every node stays inside the 1240×728 paper stage (rails + folio + rows may scroll
        // vertically inside the folio viewport; resting layout keeps first rows in place).
        assert!(visible
            .iter()
            .all(|n| n.x >= RAIL_X && n.x + n.w <= FOLIO_RECT.0 + FOLIO_RECT.2));
    }

    #[test]
    fn stage_geometry_matches_the_approved_overview() {
        let r = ROOT_RECT;
        assert_eq!((r.0 + r.2, r.1 + r.3), (722.0, 482.0));
        assert_eq!(LEFT_TOPS[4] + CARD_H, 630.0);
        assert_eq!(RIGHT_TOPS[4] + CARD_H, 642.0);
        let outer_left = LEFT_X + CARD_W;
        let outer_right = RIGHT_X;
        assert_eq!(ROOT_RECT.0 - outer_left, 126.0);
        assert_eq!(outer_right - (ROOT_RECT.0 + ROOT_RECT.2), 126.0);
    }

    fn synthetic_top_level(count: usize, expanded: Option<usize>, apps_per: usize) -> Layout {
        let mut nodes = vec![crate::ui::layout::LayoutNode {
            key: ROOT.to_string(),
            kind: LayoutKind::Root,
            x: 518.0,
            y: 300.0,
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
        let mut item_serial = 0usize;
        for i in 0..count {
            let fid = format!("f{i:02}");
            let open = expanded == Some(i);
            nodes.push(crate::ui::layout::LayoutNode {
                key: fid.clone(),
                kind: LayoutKind::Folder,
                x: 100.0 + (i % 6) as f32 * 170.0,
                y: 120.0 + (i / 6) as f32 * 95.0,
                w: 228.0,
                h: 52.0,
                depth: 1,
                color_idx: i % 10,
                parent: Some(ROOT.to_string()),
                item_index: None,
                folder_id: fid.clone(),
                expanded: open,
            });
            edges.push(crate::ui::layout::LayoutEdge {
                from: ROOT.to_string(),
                to: fid.clone(),
                color_idx: i % 10,
                depth: 1,
                route: Vec::new(),
            });
            if apps_per > 0 {
                for k in 0..apps_per {
                    let key = format!("{fid}-a{k}");
                    nodes.push(crate::ui::layout::LayoutNode {
                        key: key.clone(),
                        kind: LayoutKind::App,
                        x: 120.0 + (k % 5) as f32 * 40.0,
                        y: 180.0 + (i % 4) as f32 * 90.0 + (k / 5) as f32 * 20.0,
                        w: 120.0,
                        h: 30.0,
                        depth: 2,
                        color_idx: i % 10,
                        parent: Some(fid.clone()),
                        item_index: Some(item_serial),
                        folder_id: fid.clone(),
                        expanded: false,
                    });
                    edges.push(crate::ui::layout::LayoutEdge {
                        from: fid.clone(),
                        to: key,
                        color_idx: i % 10,
                        depth: 2,
                        route: Vec::new(),
                    });
                    item_serial += 1;
                }
            }
        }
        let index = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.key.clone(), i))
            .collect();
        let mut layout = Layout {
            nodes,
            index,
            edges,
            min_x: 0.0,
            max_x: 0.0,
            min_y: 0.0,
            max_y: 0.0,
        };
        rebuild_bounds(&mut layout);
        layout
    }

    fn assert_pairwise_disjoint(layout: &Layout) {
        let visible: Vec<_> = layout
            .nodes
            .iter()
            .filter(|n| n.w > 0.0 && n.h > 0.0)
            .collect();
        for (i, a) in visible.iter().enumerate() {
            for b in visible.iter().skip(i + 1) {
                let overlap =
                    a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y;
                assert!(!overlap, "overlap: {} / {}", a.key, b.key);
            }
        }
    }

    #[test]
    fn paper_overview_folio_and_dense_adapt_to_many_or_few_categories() {
        for count in [2usize, 7, 11, 16, 27, 30] {
            let mut layout = synthetic_top_level(count, None, 0);
            assert!(present_dense(&mut layout), "overview count {count}");
            assert_pairwise_disjoint(&layout);
            assert_eq!(layout.nodes[0].w, ROOT_RECT.2);

            let mut folio = synthetic_top_level(count, Some(count / 2), 12);
            assert!(present_dense(&mut folio), "folio count {count}");
            assert!(folio_active(&folio));
            let vis: Vec<_> = folio
                .nodes
                .iter()
                .filter(|n| n.w > 0.0 && n.h > 0.0)
                .collect();
            for (i, a) in vis.iter().enumerate() {
                for b in vis.iter().skip(i + 1) {
                    if (a.kind == LayoutKind::Folder && a.expanded)
                        || (b.kind == LayoutKind::Folder && b.expanded)
                    {
                        continue;
                    }
                    let overlap =
                        a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y;
                    assert!(!overlap, "folio overlap: {} / {}", a.key, b.key);
                }
            }
            // Every rail sits left of the root with its branch corridor clear of other cards.
            for n in folio
                .nodes
                .iter()
                .filter(|n| n.kind == LayoutKind::Folder && n.depth == 1 && !n.expanded)
            {
                assert!(
                    n.x + n.w <= ROOT_RECT.0 - 20.0,
                    "rail too close to root: {n:?}"
                );
                assert!(n.h >= 29.0);
            }

            let mut dense = synthetic_top_level(count, None, 5);
            let mut ordinal = 0usize;
            for n in &mut dense.nodes {
                if n.depth == 1 {
                    n.expanded = ordinal < 2 || (count > 4 && ordinal.is_multiple_of(3));
                    ordinal += 1;
                }
            }
            assert!(present_dense(&mut dense), "dense count {count}");
            assert!(dense_active(&dense), "dense_active count {count}");
            assert_pairwise_disjoint(&dense);
            let mut cols: Vec<_> = dense
                .nodes
                .iter()
                .filter(|n| n.kind == LayoutKind::Folder && n.depth == 1)
                .collect();
            cols.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
            for pair in cols.windows(2) {
                let gap = pair[1].x - (pair[0].x + pair[0].w);
                assert!(
                    gap >= 10.0,
                    "dense columns too close: gap {gap} for count {count}"
                );
            }
        }
    }

    #[test]
    fn camera_is_one_to_one_on_the_design_stage_and_centres_larger_clients() {
        assert_eq!(camera(1240.0, 760.0), (0.0, 0.0, 1.0));
        assert_eq!(camera(1400.0, 800.0), (80.0, 20.0, 1.0));
    }
}
