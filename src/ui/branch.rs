//! BranchTree automatic expansion layout.
//!
//! A collapsed tree keeps the existing geometry verbatim. Once a folder opens, its direct
//! children are tiled as a compact two-dimensional child cluster beside the parent. Nested
//! folders contribute their own reserved rectangular blocks, so every branch owns a disjoint
//! region instead of competing for the same long vertical strip.

use std::collections::HashSet;

use crate::catalog::Catalog;
use crate::folders::{FolderTree, ROOT};
use crate::layout::NodeSizes;
use crate::settings::{CanvasDirection, CanvasPreset};
use crate::view::ViewData;

use super::layout::{compute_layout_with_options, Layout, LayoutKind, LayoutNode};
use super::physics::Vec2;

pub const CHILD_COL_GAP: f32 = 18.0;
pub const CHILD_ROW_GAP: f32 = 18.0;
pub const PARENT_CLUSTER_GAP: f32 = 76.0;
const BRANCH_CLUSTER_GAP: f32 = 34.0;
const TOP_GAP: f32 = 70.0;

#[derive(Clone)]
struct Block {
    width: f32,
    height: f32,
    nodes: Vec<(usize, f32, f32)>,
}

fn transpose_rows(blocks: &[Block], cols: usize) -> (f32, f32, Vec<(f32, f32)>) {
    let mut origins = vec![(0.0f32, 0.0f32); blocks.len()];
    let mut y = 0.0f32;
    let mut max_width = 0.0f32;
    for (row_index, row) in blocks.chunks(cols).enumerate() {
        let row_height = row.iter().map(|b| b.height).fold(0.0f32, f32::max);
        let mut x = 0.0f32;
        for (col, block) in row.iter().enumerate() {
            let index = row_index * cols + col;
            origins[index] = (x, y);
            x += block.width + CHILD_COL_GAP;
        }
        let row_width = (x - CHILD_COL_GAP).max(0.0);
        max_width = max_width.max(row_width);
        y += row_height + CHILD_ROW_GAP;
    }
    (max_width, (y - CHILD_ROW_GAP).max(0.0), origins)
}

fn choose_grid(blocks: &[Block]) -> (usize, f32, f32, Vec<(f32, f32)>) {
    let count = blocks.len();
    // Screen-first balance: 27 children become 6 columns x 5 rows instead of a tall 3x9 block.
    let desired_rows = if count <= 3 {
        1
    } else {
        ((count as f32 / 1.25).sqrt()).ceil() as usize
    };
    let cols = count.div_ceil(desired_rows.max(1)).clamp(1, count);
    let (width, height, origins) = transpose_rows(blocks, cols);
    (cols, width, height, origins)
}

fn build_block(index: usize, nodes: &[LayoutNode], children: &[Vec<usize>]) -> Block {
    let node = &nodes[index];
    let kids = &children[index];
    if kids.is_empty() {
        return Block {
            width: node.w,
            height: node.h,
            nodes: vec![(index, 0.0, 0.0)],
        };
    }
    let blocks: Vec<Block> = kids
        .iter()
        .map(|&child| build_block(child, nodes, children))
        .collect();
    let (_cols, cluster_w, cluster_h, origins) = choose_grid(&blocks);
    // Half a row gap above the first row and below the last reserves the horizontal routing
    // lane along every row's upper edge; it is part of the branch's own footprint.
    let padded_h = cluster_h + CHILD_ROW_GAP;
    let total_h = node.h.max(padded_h);
    let root_y = (total_h - node.h) * 0.5;
    let grid_top = (total_h - padded_h) * 0.5 + CHILD_ROW_GAP * 0.5;
    let grid_left = node.w + PARENT_CLUSTER_GAP;
    let mut placed = vec![(index, 0.0, root_y)];
    for (block, (ox, oy)) in blocks.into_iter().zip(origins) {
        for (i, x, y) in block.nodes {
            placed.push((i, grid_left + ox + x, grid_top + oy + y));
        }
    }
    Block {
        width: grid_left + cluster_w,
        height: total_h,
        nodes: placed,
    }
}

fn route_branches(layout: &mut Layout) {
    let node_count = layout.nodes.len();
    let keys: Vec<String> = layout.nodes.iter().map(|n| n.key.clone()).collect();
    let index = layout.index.clone();
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    for (edge_index, edge) in layout.edges.iter().enumerate() {
        if let (Some(&p), Some(&_c)) = (index.get(&edge.from), index.get(&edge.to)) {
            outgoing[p].push(edge_index);
        }
    }
    for (parent_index, edges) in outgoing.into_iter().enumerate() {
        if edges.is_empty() {
            continue;
        }
        let parent = layout.nodes[parent_index].clone();
        let mut right_edges: Vec<usize> = edges
            .iter()
            .copied()
            .filter(|&ei| {
                let child = &layout.nodes[index[&layout.edges[ei].to]];
                child.center().0 > parent.center().0
            })
            .collect();
        let mut left_edges: Vec<usize> = edges
            .iter()
            .copied()
            .filter(|&ei| {
                let child = &layout.nodes[index[&layout.edges[ei].to]];
                child.center().0 <= parent.center().0
            })
            .collect();
        // Stable top-to-bottom ports spread over the facing edge; no single-point bundle.
        right_edges.sort_by(|&a, &b| {
            layout.nodes[index[&layout.edges[a].to]]
                .center()
                .1
                .total_cmp(&layout.nodes[index[&layout.edges[b].to]].center().1)
                .then(a.cmp(&b))
        });
        left_edges.sort_by(|&a, &b| {
            layout.nodes[index[&layout.edges[a].to]]
                .center()
                .1
                .total_cmp(&layout.nodes[index[&layout.edges[b].to]].center().1)
                .then(a.cmp(&b))
        });
        for (right, list) in [(true, right_edges), (false, left_edges)] {
            let count = list.len();
            for (rank, ei) in list.into_iter().enumerate() {
                let child_key = &keys[index[&layout.edges[ei].to]];
                let child = layout.node(child_key).unwrap().clone();
                let f = (rank + 1) as f32 / (count + 1) as f32;
                let port_y = parent.y + parent.h * f;
                let target_y = child.center().1;
                let route = if right {
                    let port = Vec2::new(parent.x + parent.w, port_y);
                    let gap = child.x - (parent.x + parent.w);
                    if gap <= PARENT_CLUSTER_GAP + 2.0 {
                        vec![port, Vec2::new(child.x, target_y)]
                    } else {
                        let lane = PARENT_CLUSTER_GAP * (0.20 + 0.46 * f);
                        let spine = parent.x + parent.w + lane;
                        let gutter = child.x - CHILD_COL_GAP * 0.5;
                        let channel = child.y - CHILD_ROW_GAP * 0.5;
                        vec![
                            port,
                            Vec2::new(spine, port_y),
                            Vec2::new(spine, channel),
                            Vec2::new(gutter, channel),
                            Vec2::new(gutter, target_y),
                            Vec2::new(child.x, target_y),
                        ]
                    }
                } else {
                    let port = Vec2::new(parent.x, port_y);
                    let gap = parent.x - (child.x + child.w);
                    if gap <= PARENT_CLUSTER_GAP + 2.0 {
                        vec![port, Vec2::new(child.x + child.w, target_y)]
                    } else {
                        let lane = PARENT_CLUSTER_GAP * (0.20 + 0.46 * f);
                        let spine = parent.x - lane;
                        let gutter = child.x + child.w + CHILD_COL_GAP * 0.5;
                        let channel = child.y - CHILD_ROW_GAP * 0.5;
                        vec![
                            port,
                            Vec2::new(spine, port_y),
                            Vec2::new(spine, channel),
                            Vec2::new(gutter, channel),
                            Vec2::new(gutter, target_y),
                            Vec2::new(child.x + child.w, target_y),
                        ]
                    }
                };
                layout.edges[ei].route = route;
            }
        }
    }
}

/// Automatic BranchTree geometry: collapsed geometry is untouched; expanded folders tile their
/// direct children into a balanced grid beside the parent, with nested blocks occupying their
/// own reserved rectangles.
pub fn compute_branch_layout(
    catalog: &Catalog,
    folders: &FolderTree,
    view: &ViewData,
    collapsed: &HashSet<String>,
    preset: CanvasPreset,
    sizes: &NodeSizes,
) -> Layout {
    let mut layout = compute_layout_with_options(catalog, folders, view, collapsed, preset, sizes);
    let Some(&root) = layout.index.get(ROOT) else {
        return layout;
    };
    let mut children = vec![Vec::new(); layout.nodes.len()];
    for (i, node) in layout.nodes.iter().enumerate() {
        if i == root {
            continue;
        }
        if let Some(p) = node
            .parent
            .as_deref()
            .and_then(|k| layout.index.get(k).copied())
        {
            children[p].push(i);
        }
    }
    let has_open = children
        .iter()
        .enumerate()
        .any(|(i, kids)| !kids.is_empty() && layout.nodes[i].kind == LayoutKind::Folder);
    if !has_open {
        if preset.direction == CanvasDirection::Center {
            for edge in &mut layout.edges {
                edge.route.clear();
            }
        }
        return layout;
    }
    let tops = children[root].clone();
    if tops.is_empty() {
        return layout;
    }
    let blocks: Vec<Block> = tops
        .iter()
        .map(|&top| build_block(top, &layout.nodes, &children))
        .collect();
    let root_w = layout.nodes[root].w;
    let root_h = layout.nodes[root].h;
    let center_y = root_h * 0.5;
    let (right, left): (Vec<usize>, Vec<usize>) = match preset.direction {
        CanvasDirection::Right => ((0..tops.len()).collect(), Vec::new()),
        CanvasDirection::Left => (Vec::new(), (0..tops.len()).collect()),
        CanvasDirection::Center => {
            let (mut r, mut l) = (Vec::new(), Vec::new());
            let (mut rh, mut lh) = (0.0f32, 0.0f32);
            for (i, block) in blocks.iter().enumerate() {
                let h = block.height;
                if rh <= lh {
                    rh += h + BRANCH_CLUSTER_GAP;
                    r.push(i);
                } else {
                    lh += h + BRANCH_CLUSTER_GAP;
                    l.push(i);
                }
            }
            (r, l)
        }
    };
    let mut out_x = vec![0.0f32; layout.nodes.len()];
    let mut out_y = vec![0.0f32; layout.nodes.len()];
    let mut assigned = vec![false; layout.nodes.len()];
    // Large first-level sets (initial groups) use two columns per bank and several rows.
    // Collapsed category trees keep the familiar single-column banks, so the gathered view
    // stays exactly as before; once expanded, the same banks pack horizontally as needed.
    let side_cols = if tops.len() > 11 { 2 } else { 1 };
    for (is_right, group) in [(true, &right), (false, &left)] {
        if group.is_empty() {
            continue;
        }
        let mut placed: Vec<(usize, f32, f32)> = Vec::new();
        let mut y = 0.0f32;
        for row in group.chunks(side_cols) {
            let row_h = row.iter().map(|&i| blocks[i].height).fold(0.0f32, f32::max);
            let mut x = 0.0f32;
            for &i in row {
                placed.push((i, x, y));
                x += blocks[i].width + BRANCH_CLUSTER_GAP;
            }
            y += row_h + BRANCH_CLUSTER_GAP;
        }
        let total = (y - BRANCH_CLUSTER_GAP).max(0.0);
        let top = center_y - total * 0.5;
        for (i, local_x, local_y) in placed {
            for &(node_index, x, y) in &blocks[i].nodes {
                let width = layout.nodes[node_index].w;
                let (gx, gy) = if is_right {
                    (root_w + TOP_GAP + local_x + x, top + local_y + y)
                } else {
                    (-TOP_GAP - local_x - x - width, top + local_y + y)
                };
                out_x[node_index] = gx;
                out_y[node_index] = gy;
                assigned[node_index] = true;
            }
        }
    }
    for i in 0..layout.nodes.len() {
        if i == root {
            layout.nodes[i].x = 0.0;
            layout.nodes[i].y = 0.0;
        } else if assigned[i] {
            layout.nodes[i].x = out_x[i];
            layout.nodes[i].y = out_y[i];
        }
    }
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
    for edge in &mut layout.edges {
        edge.route.clear();
    }
    route_branches(&mut layout);
    layout
}

/// Pure overview camera used by both the window and numeric layout checks.
pub fn overview_camera(layout: &Layout, client_w: f32, client_h: f32) -> (f32, f32, f32) {
    let bw = (layout.max_x - layout.min_x).max(1.0);
    let bh = (layout.max_y - layout.min_y).max(1.0);
    let left = 72.0f32;
    let top = 108.0 + 22.0;
    let avail_w = (client_w - 144.0).max(200.0);
    let avail_h = (client_h - 32.0 - 24.0 - top).max(160.0);
    let z = (avail_w / bw).min(avail_h / bh).clamp(0.02, 1.12);
    let spare_w = avail_w - bw * z;
    let spare_h = avail_h - bh * z;
    let camx = left + spare_w.max(0.0) * 0.5 - layout.min_x * z;
    let camy = top + spare_h.max(0.0) * 0.5 - layout.min_y * z;
    (camx, camy, z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AppItem, ItemKind};
    use crate::view::{build_view, ViewOptions};

    fn item(id: &str, folder: &str) -> AppItem {
        AppItem {
            id: id.into(),
            kind: ItemKind::Exe,
            name: id.into(),
            folder_id: folder.into(),
            target: format!(r"C:\demo\{id}.exe"),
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

    fn games_fixture(count: usize) -> (Catalog, FolderTree, ViewData) {
        let tree = FolderTree::default_tree();
        let mut catalog = Catalog::new();
        for i in 0..count {
            catalog.insert_or_replace(item(&format!("game{i:02}"), "cat06"));
        }
        let view = build_view(&catalog, &tree, &ViewOptions::default());
        (catalog, tree, view)
    }

    fn screen_rect(node: &LayoutNode, cam: (f32, f32, f32)) -> (f32, f32, f32, f32) {
        (
            node.x * cam.2 + cam.0,
            node.y * cam.2 + cam.1,
            node.w * cam.2,
            node.h * cam.2,
        )
    }

    #[test]
    fn twenty_seven_games_form_a_compact_visible_grid_with_real_gaps() {
        let (catalog, tree, view) = games_fixture(27);
        let preset =
            CanvasPreset::new(CanvasDirection::Center, crate::settings::CanvasStyle::Repel);
        let layout = compute_branch_layout(
            &catalog,
            &tree,
            &view,
            &HashSet::new(),
            preset,
            &NodeSizes::default(),
        );
        let parent = layout.node("cat06").unwrap();
        let kids: Vec<&LayoutNode> = layout
            .nodes
            .iter()
            .filter(|n| n.parent.as_deref() == Some("cat06"))
            .collect();
        assert_eq!(kids.len(), 27);
        let cam = overview_camera(&layout, 1240.0, 760.0);
        println!(
            "cam={cam:?} bounds=({},{}..{}, {})",
            layout.min_x, layout.max_x, layout.min_y, layout.max_y
        );
        let xs: Vec<f32> = kids.iter().map(|n| n.x).collect();
        let mut columns: Vec<f32> = Vec::new();
        for x in xs {
            if !columns.iter().any(|c| (c - x).abs() < 0.1) {
                columns.push(x);
            }
        }
        columns.sort_by(|a, b| a.total_cmp(b));
        let tallest = columns
            .iter()
            .map(|x| kids.iter().filter(|n| (n.x - x).abs() < 0.1).count())
            .max()
            .unwrap();
        println!(
            "columns={} tallest={} zoom={} gaps: h={} v={}",
            columns.len(),
            tallest,
            cam.2,
            CHILD_COL_GAP * cam.2,
            CHILD_ROW_GAP * cam.2
        );
        assert!(columns.len() >= 6, "expected a horizontal 6-column cluster");
        assert!(tallest <= 5, "expected at most five rows per column");
        assert!(cam.2 >= 0.45);
        let screen_bounds_w = (layout.max_x - layout.min_x) * cam.2;
        let screen_bounds_h = (layout.max_y - layout.min_y) * cam.2;
        assert!(
            screen_bounds_w > screen_bounds_h * 2.0,
            "whole map must spread horizontally"
        );
        let p_rect = screen_rect(parent, cam);
        let mut cxmin = f32::INFINITY;
        let mut cxmax = f32::NEG_INFINITY;
        let mut cymin = f32::INFINITY;
        let mut cymax = f32::NEG_INFINITY;
        for i in 0..kids.len() {
            let a = screen_rect(kids[i], cam);
            cxmin = cxmin.min(a.0);
            cxmax = cxmax.max(a.0 + a.2);
            cymin = cymin.min(a.1);
            cymax = cymax.max(a.1 + a.3);
            assert!(
                a.0 >= 0.0 && a.1 >= 108.0 && a.0 + a.2 <= 1240.0 && a.1 + a.3 <= 728.0,
                "child outside visible canvas: {a:?}"
            );
            for other in kids.iter().skip(i + 1) {
                let b = screen_rect(other, cam);
                let dx = (b.0 - (a.0 + a.2)).max(a.0 - (b.0 + b.2));
                let dy = (b.1 - (a.1 + a.3)).max(a.1 - (b.1 + b.3));
                assert!(dx.max(dy) >= 8.0, "gap below 8: dx={dx} dy={dy}");
                assert!(dx >= 8.0 || dy >= 8.0);
            }
        }
        let pcenter = p_rect.1 + p_rect.3 * 0.5;
        let ccenter = (cymin + cymax) * 0.5;
        println!(
            "parent={p_rect:?} cluster=({cxmin},{cymin}..{cxmax},{cymax}) center_delta={}",
            pcenter - ccenter
        );
        assert!((pcenter - ccenter).abs() <= 2.0);
        assert!(p_rect.0 + p_rect.2 <= cxmin || p_rect.0 >= cxmax);
        for edge in &layout.edges {
            if edge.from != "cat06" {
                continue;
            }
            assert!(edge.route.len() >= 2);
            for w in edge.route.windows(2) {
                for k in 1..16 {
                    let t = k as f32 / 16.0;
                    let x = w[0].x + (w[1].x - w[0].x) * t;
                    let y = w[0].y + (w[1].y - w[0].y) * t;
                    for n in &layout.nodes {
                        if n.key == edge.from || n.key == edge.to {
                            continue;
                        }
                        assert!(
                            !(x > n.x + 1.0
                                && x < n.x + n.w - 1.0
                                && y > n.y + 1.0
                                && y < n.y + n.h - 1.0),
                            "edge {} -> {} crosses {}",
                            edge.from,
                            edge.to,
                            n.key
                        );
                    }
                }
            }
        }
    }
}
