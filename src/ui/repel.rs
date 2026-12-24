//! Dense ordered block packing with explicit orthogonal routing channels.
//! Each sibling group is tiled below its parent in a compact grid. Every parent owns one routing
//! lane per child column inside the gap above that grid; drops run only in gutters between
//! columns. Different parent blocks are disjoint, so routes cannot meet unrelated cards.

use super::physics::Vec2;

const V_GAP: f32 = 8.0;
const H_GAP: f32 = 10.0;
const LANE: f32 = 3.0;
const GUTTER: f32 = 8.0;

#[derive(Clone)]
pub(super) struct Block {
    pub w: f32,
    pub h: f32,
    pub places: Vec<(usize, f32, f32)>,
    pub routes: Vec<(usize, Vec<Vec2>)>,
}

fn tile_children(
    children: &[Block],
    cols: usize,
    parent_idx: usize,
    parent_w: f32,
    parent_h: f32,
) -> Block {
    let n = children.len();
    let rows = n.div_ceil(cols);
    let mut col_w = vec![0.0f32; cols];
    let mut row_h = vec![0.0f32; rows];
    for (i, b) in children.iter().enumerate() {
        let c = i % cols;
        let r = i / cols;
        col_w[c] = col_w[c].max(b.w);
        row_h[r] = row_h[r].max(b.h);
    }
    let grid_x = parent_w + H_GAP + GUTTER;
    let mut col_x = Vec::with_capacity(cols);
    let mut x = grid_x;
    for w in &col_w {
        col_x.push(x);
        x += w + 2.0 * GUTTER + H_GAP;
    }
    let grid_w = x - grid_x - H_GAP;
    let lanes = cols.min(n);
    let grid_y = parent_h + LANE + lanes as f32 * LANE + LANE;
    let mut row_y = Vec::with_capacity(rows);
    let mut y = grid_y;
    for h in &row_h {
        row_y.push(y);
        y += h + V_GAP;
    }
    let grid_h = y - grid_y - V_GAP;
    let w = (parent_w).max(grid_x + grid_w);
    let h = grid_y + grid_h;
    let mut places = vec![(parent_idx, 0.0f32, 0.0f32)];
    let mut routes = vec![(parent_idx, Vec::new())];
    for (i, b) in children.iter().enumerate() {
        let c = i % cols;
        let r = i / cols;
        let ox = col_x[c];
        let oy = row_y[r];
        for &(idx, px, py) in &b.places {
            places.push((idx, ox + px, oy + py));
        }
        for &(idx, ref pts) in &b.routes {
            routes.push((
                idx,
                pts.iter().map(|p| Vec2::new(ox + p.x, oy + p.y)).collect(),
            ));
        }
    }
    // One lane per occupied child column. Farther right gutters take upper lanes, so a
    // horizontal branch can never cross another branch's vertical drop.
    let parent_bottom = Vec2::new(parent_w * 0.5, parent_h);
    for (c, &column_x) in col_x.iter().take(lanes).enumerate() {
        let lane_y = parent_h + LANE + c as f32 * LANE;
        let gutter_x = column_x - GUTTER;
        for i in (c..n).step_by(cols) {
            let b = &children[i];
            let child_root_x = column_x;
            let child_root_y = row_y[i / cols];
            let cy = child_root_y + b.h * 0.5;
            let p0 = parent_bottom;
            let p1 = Vec2::new(parent_bottom.x, lane_y);
            let p2 = Vec2::new(gutter_x, lane_y);
            let p3 = Vec2::new(gutter_x, cy);
            let p4 = Vec2::new(child_root_x, cy);
            let mut pts = vec![p0];
            for p in [p1, p2, p3, p4] {
                if pts
                    .last()
                    .is_none_or(|q| (q.x - p.x).abs() > 0.001 || (q.y - p.y).abs() > 0.001)
                {
                    pts.push(p);
                }
            }
            // The child's own root id is its pre-order index; route slot 0 is unused for root.
            let target_idx = b.places[0].0;
            routes.push((target_idx, pts));
        }
    }
    Block {
        w,
        h,
        places,
        routes,
    }
}

fn best_cols(children: &[Block], parent_w: f32, parent_h: f32) -> usize {
    let n = children.len();
    if n <= 1 {
        return 1;
    }
    let mut best = 1usize;
    let mut best_score = f32::INFINITY;
    for cols in 1..=n {
        let b = tile_children(children, cols, 0, parent_w, parent_h);
        // Optimize the block's fit into the 1240x760 overview: compact area alone tends to
        // produce a tall single-column strip, while this balances width and height.
        let score = (b.w / 1240.0).max(b.h / 760.0);
        if score < best_score - 0.0001 {
            best_score = score;
            best = cols;
        }
    }
    best
}

fn build(order: &[(usize, f32, f32, usize, Vec<usize>)], pos: usize) -> Block {
    let (_, w, h, _, ref kids) = order[pos];
    if kids.is_empty() {
        return Block {
            w,
            h,
            places: vec![(pos, 0.0, 0.0)],
            routes: vec![(pos, Vec::new())],
        };
    }
    let children: Vec<Block> = kids.iter().map(|&k| build(order, k)).collect();
    let cols = best_cols(&children, w, h);
    tile_children(&children, cols, pos, w, h)
}

pub(super) fn pack(order: &[(usize, f32, f32, usize, Vec<usize>)]) -> Block {
    build(order, 0)
}

/// Pack a subset of root branches below a synthetic parent card of `parent_w x parent_h`.
/// The caller reflects the result into one quadrant around the real root centre.
pub(super) fn pack_group(
    order: &[(usize, f32, f32, usize, Vec<usize>)],
    roots: &[usize],
    parent_w: f32,
    parent_h: f32,
) -> Option<Block> {
    if roots.is_empty() {
        return None;
    }
    let children: Vec<Block> = roots.iter().map(|&k| build(order, k)).collect();
    let cols = best_cols(&children, parent_w, parent_h);
    Some(tile_children(&children, cols, 0, parent_w, parent_h))
}
