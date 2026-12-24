#![allow(dead_code)]
//! Right-facing radial waterfall layout.
//!
//! The root stays on the left. Its visible children are spread over a wide fan on the right,
//! weighted by the size of each visible subtree. Every expanded folder continues to fan its
//! own children outward inside its angular sector, with radii that vary by branch size and a
//! stable ripple. Finally a deterministic rectangle-collision relaxation pushes colliding cards
//! farther out along their own ray until every pair has breathing room.

use crate::catalog::Catalog;
use crate::folders::{FolderTree, ROOT};
use crate::layout::NodeSizes;
use crate::settings::{CanvasDirection, CanvasPreset, CanvasStyle};
use crate::view::ViewData;

use super::layout::{
    Layout, LayoutEdge, LayoutKind, LayoutNode, APP_H, APP_W, FOLDER_H, FOLDER_W, FOLDER_W_NESTED,
    GAP_APP, GAP_GROUP, GAP_X, ROOT_H, ROOT_W,
};

const HORIZONTAL_STRETCH: f32 = 2.0;
pub(super) const TOP_BASE_RADIUS: f32 = 350.0;
const DEEP_BASE_RADIUS: f32 = 265.0;
const DEEP_RING_STEP: f32 = 220.0;
const MAX_PER_RING: usize = 10;
/// How far a deeper child may sit above/below its parent before the ring narrows. Together
/// with the ring spacing this keeps a 32-leaf branch readable in one 1240x760 window.
const MAX_RING_VERTICAL: f32 = 420.0;
const DEEP_HALF_ANGLE_DEG: f32 = 50.0;
const GLOBAL_ANGLE_LIMIT_DEG: f32 = 78.0;
const RIPPLE: [f32; 6] = [0.0, 22.0, 8.0, 34.0, 14.0, 28.0];
const CARD_GAP: f32 = 16.0;
const PUSH_STEP: f32 = 12.0;
const MAX_RELAX_PASSES: usize = 8000;
/// Compact stepped fan: five radial tiers, each one deliberate step farther out. The layout
/// searches these tiers for the densest symmetric pattern that leaves every top-level card
/// clear; length is allowed to vary instead of forcing all folders onto one circle.
pub(super) const SIDE_STAIR_STEP: f32 = 180.0;
const SIDE_STAIR_LEVELS: u8 = 6;
const SIDE_STAIR_OFFSET: u8 = 6;

use super::physics::Vec2;

#[derive(Clone, Debug)]
struct RadialNode {
    key: String,
    kind: LayoutKind,
    folder_id: String,
    item_index: Option<usize>,
    color_idx: usize,
    w: f32,
    h: f32,
    depth: usize,
    expanded: bool,
    parent: Option<usize>,
    children: Vec<usize>,
    weight: u32,
    angle: f32,
    radius: f32,
    /// The fan centre this card radiates from (root centre for top-level branches, the parent
    /// anchor for deeper rings). Collision relaxation pushes along this ray.
    ray_origin: (f32, f32),
    /// Pre-order nodes are contiguous: descendants occupy `index+1 .. subtree_end`.
    subtree_end: usize,
    x: f32,
    y: f32,
}

struct FanBuilder<'a> {
    catalog: &'a Catalog,
    view: &'a ViewData,
    force_expand: bool,
    collapsed: &'a std::collections::HashSet<String>,
    sizes: &'a NodeSizes,
    nodes: Vec<RadialNode>,
    routes: Vec<Vec<Vec2>>,
}

fn rects_collide(a: &RadialNode, b: &RadialNode, gap: f32) -> bool {
    a.x < b.x + b.w + gap && a.x + a.w + gap > b.x && a.y < b.y + b.h + gap && a.y + a.h + gap > b.y
}

impl FanBuilder<'_> {
    fn add_root(&mut self) {
        self.nodes.push(RadialNode {
            key: ROOT.to_string(),
            kind: LayoutKind::Root,
            folder_id: ROOT.to_string(),
            item_index: None,
            color_idx: 0,
            w: ROOT_W,
            h: ROOT_H,
            depth: 0,
            expanded: true,
            parent: None,
            children: Vec::new(),
            weight: 1,
            angle: 0.0,
            radius: 0.0,
            ray_origin: (ROOT_W * 0.5, ROOT_H * 0.5),
            subtree_end: 0,
            x: 0.0,
            y: 0.0,
        });
    }

    fn add_app(&mut self, item_index: usize, parent: usize) -> usize {
        // Filled by the caller, which has access to the catalog item.
        let placeholder_color = self.view.color_of("");
        let depth = self.nodes[parent].depth + 1;
        let idx = self.nodes.len();
        self.nodes.push(RadialNode {
            key: String::new(),
            kind: LayoutKind::App,
            folder_id: String::new(),
            item_index: Some(item_index),
            color_idx: placeholder_color,
            w: APP_W,
            h: APP_H,
            depth,
            expanded: false,
            parent: Some(parent),
            children: Vec::new(),
            weight: 1,
            angle: 0.0,
            radius: 0.0,
            ray_origin: (ROOT_W * 0.5, ROOT_H * 0.5),
            subtree_end: 0,
            x: 0.0,
            y: 0.0,
        });
        idx
    }

    fn add_folder(&mut self, id: &str, parent: usize, depth: usize, expanded: bool) -> usize {
        let default_w = if depth <= 1 {
            FOLDER_W
        } else {
            FOLDER_W_NESTED
        };
        let (w, h) = self.sizes.get(id).unwrap_or((default_w, FOLDER_H));
        let count = self.view.count_of(id).max(1) as u32;
        let idx = self.nodes.len();
        self.nodes.push(RadialNode {
            key: id.to_string(),
            kind: LayoutKind::Folder,
            folder_id: id.to_string(),
            item_index: None,
            color_idx: self.view.color_of(id),
            w,
            h,
            depth,
            expanded,
            parent: Some(parent),
            children: Vec::new(),
            // Sector share follows visible software only; folders are routing containers and
            // must not gain extra angle just because they are expanded into child folders.
            weight: count,
            angle: 0.0,
            radius: 0.0,
            ray_origin: (ROOT_W * 0.5, ROOT_H * 0.5),
            subtree_end: 0,
            x: 0.0,
            y: 0.0,
        });
        if expanded {
            let kids = self.collect_children(id, idx);
            self.nodes[idx].children = kids;
        }
        idx
    }
}

impl FanBuilder<'_> {
    fn collect_children(&mut self, folder_id: &str, parent: usize) -> Vec<usize> {
        let mut kids = Vec::new();
        if let Some(folders) = self.view.children.get(folder_id) {
            for fid in folders {
                let depth = self.nodes[parent].depth + 1;
                let expanded = self.force_expand || !self.collapsed.contains(fid);
                let child = self.add_folder(fid, parent, depth, expanded);
                kids.push(child);
            }
        }
        for &item_index in self.view.items_in(folder_id) {
            let child = self.add_app(item_index, parent);
            let item = &self.catalog.items[item_index];
            let n = &mut self.nodes[child];
            n.key = item.id.clone();
            n.folder_id = item.folder_id.clone();
            n.color_idx = self.view.color_of(&item.folder_id);
            if let Some((w, h)) = self.sizes.get(&item.id) {
                n.w = w;
                n.h = h;
            }
            kids.push(child);
        }
        kids
    }

    /// Equal-angle sibling sectors, used before the canvas is fully opened. The root's children
    /// therefore form a regular polygon regardless of how many hidden software items each owns.
    fn assign_angles_evenly(&mut self, parent: usize, lo: f32, hi: f32) {
        let kids = self.nodes[parent].children.clone();
        if kids.is_empty() {
            return;
        }
        let span = (hi - lo) / kids.len() as f32;
        for (i, &k) in kids.iter().enumerate() {
            let a = lo + i as f32 * span;
            let b = a + span;
            self.nodes[k].angle = (a + b) * 0.5;
            self.assign_angles_evenly(k, a, b);
        }
    }

    fn assign_angles(&mut self, parent: usize, lo: f32, hi: f32) {
        let kids = self.nodes[parent].children.clone();
        if kids.is_empty() {
            return;
        }
        let total: f32 = kids
            .iter()
            .map(|&k| self.nodes[k].weight.max(1) as f32)
            .sum::<f32>()
            .max(1.0);
        let mut cursor = lo;
        for k in kids {
            let share = self.nodes[k].weight.max(1) as f32 / total;
            let span = (hi - lo) * share;
            let a = cursor;
            let b = cursor + span;
            self.nodes[k].angle = (a + b) * 0.5;
            cursor = b;
            self.assign_angles(k, a, b);
        }
    }

    /// Compact stepped side fan. Directions spread smoothly around the horizontal centre;
    /// radial lengths occupy deliberate steps instead of one artificial circle. For even fan
    /// symmetry the left and right halves of the fan share a radial pattern, so the overall
    /// height centroid stays on the axis. The densest clear pattern wins: no tight pile near the
    /// root, no lone branch flung far away just to resolve a collision.
    fn place_radii(&mut self, parent: usize) {
        let kids = self.nodes[parent].children.clone();
        let n = kids.len();
        if n == 0 {
            return;
        }
        let origin = (ROOT_W * 0.5, ROOT_H * 0.5);
        let half = if n <= 1 {
            0.0
        } else {
            ((30.0 + 4.2 * n as f32).min(78.0)).to_radians()
        };
        let angles: Vec<f32> = if n == 1 {
            vec![0.0]
        } else {
            (0..n)
                .map(|i| -half + 2.0 * half * i as f32 / (n - 1) as f32)
                .collect()
        };
        let dims: Vec<(f32, f32)> = kids
            .iter()
            .map(|&k| (self.nodes[k].w, self.nodes[k].h))
            .collect();
        let h = n.div_ceil(2);
        let mut best: Option<(u64, Vec<u8>)> = None;
        if h <= 6 {
            let patterns = (SIDE_STAIR_LEVELS as u64).pow(h as u32);
            for code in 0..patterns {
                let mut half_levels = vec![0u8; h];
                let mut rest = code;
                for slot in &mut half_levels {
                    *slot = (rest % SIDE_STAIR_LEVELS as u64) as u8;
                    rest /= SIDE_STAIR_LEVELS as u64;
                }
                let mut levels = vec![0u8; n];
                for i in 0..n {
                    levels[i] = half_levels[if i < h { i } else { n - 1 - i }];
                }
                let score = Self::stair_score(&levels, &angles, &dims, origin);
                if best.as_ref().is_none_or(|(old, _)| score < *old) {
                    best = Some((score, levels));
                }
            }
        }
        let levels = best.map(|(_, levels)| levels).unwrap_or_else(|| {
            // Very wide top-level counts stay deterministic and bounded in search cost.
            let mut half_levels: Vec<u8> = (0..h).map(|i| (i % 4) as u8).collect();
            half_levels[h - 1] = 3;
            (0..n)
                .map(|i| half_levels[if i < h { i } else { n - 1 - i }])
                .collect()
        });
        for (i, &k) in kids.iter().enumerate() {
            let radius = TOP_BASE_RADIUS + (levels[i] + SIDE_STAIR_OFFSET) as f32 * SIDE_STAIR_STEP;
            let angle = angles[i];
            let (s, c) = angle.sin_cos();
            let cx = origin.0 + radius * c * HORIZONTAL_STRETCH;
            let cy = origin.1 + radius * s;
            {
                let node = &mut self.nodes[k];
                node.angle = angle;
                node.radius = radius;
                node.ray_origin = origin;
                node.x = cx - node.w * 0.5;
                node.y = cy - node.h * 0.5;
            }
        }
        for k in kids {
            self.place_descendants(k);
        }
    }

    fn stair_score(levels: &[u8], angles: &[f32], dims: &[(f32, f32)], origin: (f32, f32)) -> u64 {
        let n = levels.len();
        let mut rects = Vec::with_capacity(n);
        for i in 0..n {
            let radius = TOP_BASE_RADIUS + (levels[i] + SIDE_STAIR_OFFSET) as f32 * SIDE_STAIR_STEP;
            let (s, c) = angles[i].sin_cos();
            let cx = origin.0 + radius * c * HORIZONTAL_STRETCH;
            let cy = origin.1 + radius * s;
            let (w, h) = dims[i];
            rects.push((cx - w * 0.5, cy - h * 0.5, w, h));
        }
        let mut collisions = 0u64;
        for (i, r) in rects.iter().enumerate() {
            let overlaps_root = r.0 < ROOT_W + CARD_GAP
                && r.0 + r.2 + CARD_GAP > 0.0
                && r.1 < ROOT_H + CARD_GAP
                && r.1 + r.3 + CARD_GAP > 0.0;
            if overlaps_root {
                collisions += 1;
            }
            for other in &rects[..i] {
                if r.0 < other.0 + other.2 + CARD_GAP
                    && r.0 + r.2 + CARD_GAP > other.0
                    && r.1 < other.1 + other.3 + CARD_GAP
                    && r.1 + r.3 + CARD_GAP > other.1
                {
                    collisions += 1;
                }
            }
        }
        let center_pair = if n > 0 && n.is_multiple_of(2) {
            Some(n / 2 - 1)
        } else {
            None
        };
        let mut equal_neighbours = 0u64;
        let mut big_jumps = 0u64;
        for i in 0..n.saturating_sub(1) {
            let diff = levels[i].abs_diff(levels[i + 1]);
            if diff == 0 && center_pair != Some(i) {
                equal_neighbours += 1;
            }
            if diff > 1 {
                big_jumps += (diff - 1) as u64;
            }
        }
        let used = levels
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>()
            .len() as u64;
        let target_levels = n.div_ceil(2).min(3) as u64;
        let missing_levels = target_levels.saturating_sub(used);
        let max_level = levels.iter().copied().max().unwrap_or(0) as u64;
        let sum_levels: u64 = levels.iter().map(|&v| v as u64).sum();
        // Between equally compact staircase patterns prefer the one whose longest steps
        // sit nearer the horizontal centre. Long outer rails at the extreme angles are what
        // made the silhouette look like one branch shooting upward and another downward.
        let rail_penalty: f32 = levels
            .iter()
            .enumerate()
            .map(|(i, &level)| level as f32 * angles[i].sin().abs())
            .sum();
        collisions * 10_000_000
            + equal_neighbours * 100_000
            + missing_levels * 5_000
            + big_jumps * 400
            + max_level * 100
            + sum_levels * 5
            + (rail_penalty * 100.0).round() as u64
    }

    /// Children of an expanded folder radiate outward from that folder's right edge. Dense
    /// sibling sets are split across alternating radial rings; each ring fans around the
    /// parent's direction and narrows as it moves outward to cap its vertical spread. This is
    /// what keeps 32–49 apps readable on one screen instead of pushing a single ring off-page.
    fn place_descendants(&mut self, parent: usize) {
        let kids = self.nodes[parent].children.clone();
        let n = kids.len();
        if n == 0 {
            return;
        }
        let anchor = (
            self.nodes[parent].x + self.nodes[parent].w,
            self.nodes[parent].y + self.nodes[parent].h * 0.5,
        );
        let parent_angle = self.nodes[parent].angle;
        let rings = n.div_ceil(MAX_PER_RING);
        let global_limit = GLOBAL_ANGLE_LIMIT_DEG.to_radians();
        let desired = DEEP_HALF_ANGLE_DEG.to_radians();
        for (slot, &k) in kids.iter().enumerate() {
            let ring = slot % rings;
            let order_in_ring = slot / rings;
            let members_in_ring = (n - 1 - ring) / rings + 1;
            let ripple = RIPPLE[k % RIPPLE.len()];
            let distance = DEEP_BASE_RADIUS + ring as f32 * DEEP_RING_STEP + ripple * 0.25;
            let half = if rings == 1 {
                match n {
                    0 | 1 => 0.0,
                    2 => 20.0f32.to_radians(),
                    3..=4 => 30.0f32.to_radians(),
                    _ => 40.0f32.to_radians(),
                }
            } else {
                desired.min((MAX_RING_VERTICAL / distance).min(1.0).asin())
            };
            let centre = parent_angle.clamp(-global_limit + half, global_limit - half);
            let t = if members_in_ring <= 1 {
                0.0
            } else {
                -1.0 + 2.0 * order_in_ring as f32 / (members_in_ring - 1) as f32
            };
            let angle = centre + t * half;
            let (s, c) = angle.sin_cos();
            let cx = anchor.0 + distance * c;
            let cy = anchor.1 + distance * s;
            {
                let node = &mut self.nodes[k];
                node.angle = angle;
                node.radius = distance;
                node.ray_origin = anchor;
                node.x = cx - node.w * 0.5;
                node.y = cy - node.h * 0.5;
            }
        }
        for k in kids {
            self.place_descendants(k);
        }
    }

    #[allow(dead_code)]
    fn relax_overlaps(&mut self) {
        let origin = (ROOT_W * 0.5, ROOT_H * 0.5);
        let dist2 = |n: &RadialNode| -> f32 {
            let dx = n.x + n.w * 0.5 - origin.0;
            let dy = n.y + n.h * 0.5 - origin.1;
            dx * dx + dy * dy
        };
        for _ in 0..MAX_RELAX_PASSES {
            let mut moved = false;
            for i in 1..self.nodes.len() {
                if rects_collide(&self.nodes[i], &self.nodes[0], CARD_GAP) {
                    self.push_out(i);
                    moved = true;
                }
                for j in (i + 1)..self.nodes.len() {
                    if !rects_collide(&self.nodes[i], &self.nodes[j], CARD_GAP) {
                        continue;
                    }
                    let ri = dist2(&self.nodes[i]);
                    let rj = dist2(&self.nodes[j]);
                    // Push the already-farther card out along its own ray. Ties go to the later
                    // node, which keeps the procedure deterministic and terminating.
                    let mover = if rj + 0.01 >= ri { j } else { i };
                    self.push_out(mover);
                    moved = true;
                }
            }
            if !moved {
                return;
            }
        }
    }

    /// Move a card outward along its own ray. A folder carries its whole visible subtree by
    /// the same delta, preserving parent/child spacing and attached edges while relaxing.
    fn push_out(&mut self, index: usize) {
        let (dx, dy, end) = {
            let node = &self.nodes[index];
            let (ox, oy) = node.ray_origin;
            let dx = node.x + node.w * 0.5 - ox;
            let dy = node.y + node.h * 0.5 - oy;
            let len = (dx * dx + dy * dy).sqrt().max(0.001);
            (
                dx / len * PUSH_STEP,
                dy / len * PUSH_STEP,
                node.subtree_end.max(index + 1),
            )
        };
        let stop = end.min(self.nodes.len());
        for node in &mut self.nodes[index..stop] {
            node.x += dx;
            node.y += dy;
        }
    }

    fn assign_subtree_ranges(&mut self, index: usize) -> usize {
        let kids = self.nodes[index].children.clone();
        let mut end = index + 1;
        for child in kids {
            let child_end = self.assign_subtree_ranges(child);
            end = end.max(child_end);
        }
        self.nodes[index].subtree_end = end;
        end
    }

    fn assign_ordered_sectors(&mut self, parent: usize, lo: f32, hi: f32, weighted: bool) {
        let kids = self.nodes[parent].children.clone();
        if kids.is_empty() {
            return;
        }
        let total: f32 = if weighted {
            kids.iter()
                .map(|&k| self.nodes[k].weight.max(1) as f32)
                .sum::<f32>()
                .max(1.0)
        } else {
            kids.len() as f32
        };
        let mut cursor = lo;
        for k in kids {
            let share = if weighted {
                self.nodes[k].weight.max(1) as f32 / total
            } else {
                1.0 / total
            };
            let next = cursor + (hi - lo) * share;
            self.nodes[k].angle = (cursor + next) * 0.5;
            self.assign_ordered_sectors(k, cursor, next, true);
            cursor = next;
        }
    }

    fn assign_repel_depths(
        &mut self,
        parent: usize,
        top_radii: &[f32],
        step: f32,
        center_style: bool,
    ) {
        let kids = self.nodes[parent].children.clone();
        for (slot, k) in kids.into_iter().enumerate() {
            let radius = if parent == 0 {
                if center_style {
                    TOP_BASE_RADIUS + RIPPLE[slot % RIPPLE.len()] * 2.0
                } else {
                    top_radii[slot]
                }
            } else {
                self.nodes[parent].radius + step
            };
            self.nodes[k].radius = radius;
            self.assign_repel_depths(k, top_radii, step, center_style);
        }
    }

    fn position_repel_tree(&mut self, origin: (f32, f32), stretch: f32, scale: f32) {
        for node in self.nodes.iter_mut().skip(1) {
            let radius = node.radius * scale;
            let (s, c) = node.angle.sin_cos();
            let cx = origin.0 + radius * c * stretch;
            let cy = origin.1 + radius * s;
            node.x = cx - node.w * 0.5;
            node.y = cy - node.h * 0.5;
            node.ray_origin = origin;
        }
    }

    fn repel_clear(&self) -> bool {
        let n = self.nodes.len();
        for i in 0..n {
            for j in (i + 1)..n {
                if rects_collide(&self.nodes[i], &self.nodes[j], CARD_GAP) {
                    return false;
                }
            }
        }
        true
    }

    fn place_routed_center(&mut self) {
        let order: Vec<(usize, f32, f32, usize, Vec<usize>)> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (i, n.w, n.h, n.parent.unwrap_or(0), n.children.clone()))
            .collect();
        let mut bins: [Vec<usize>; 4] = Default::default();
        let mut loads = [0usize; 4];
        let mut ranked = self.nodes[0].children.clone();
        ranked.sort_by_key(|&k| {
            let end = self.nodes[k].subtree_end.max(k + 1).min(self.nodes.len());
            (usize::MAX - (end - k), k)
        });
        for k in ranked {
            let mut best = 0;
            for b in 1..4 {
                if loads[b] < loads[best] {
                    best = b;
                }
            }
            loads[best] += self.nodes[k].subtree_end.max(k + 1).saturating_sub(k);
            bins[best].push(k);
        }
        for bin in &mut bins {
            bin.sort_by_key(|k| {
                self.nodes[0]
                    .children
                    .iter()
                    .position(|x| x == k)
                    .unwrap_or(0)
            });
        }
        self.routes = vec![Vec::new(); self.nodes.len()];
        let signs = [(1.0f32, 1.0f32), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)];
        for (bin, (sx, sy)) in bins.iter().zip(signs) {
            let Some(block) = super::repel::pack_group(&order, bin, ROOT_W, ROOT_H) else {
                continue;
            };
            for &(idx, x, y) in block.places.iter().skip(1) {
                let n = &mut self.nodes[idx];
                n.x = if sx > 0.0 { x } else { ROOT_W - x - n.w };
                n.y = if sy > 0.0 { y } else { ROOT_H - y - n.h };
                n.radius = 0.0;
                n.angle = 0.0;
            }
            for (idx, pts) in block.routes.into_iter().skip(1) {
                let mapped: Vec<Vec2> = pts
                    .into_iter()
                    .map(|p| {
                        Vec2::new(
                            if sx > 0.0 { p.x } else { ROOT_W - p.x },
                            if sy > 0.0 { p.y } else { ROOT_H - p.y },
                        )
                    })
                    .collect();
                self.routes[idx] = mapped;
            }
        }
        for i in 0..self.nodes.len() {
            let p = self.nodes[i].parent.unwrap_or(0);
            self.nodes[i].ray_origin = (
                self.nodes[p].x + self.nodes[p].w * 0.5,
                self.nodes[p].y + self.nodes[p].h * 0.5,
            );
        }
    }

    fn place_routed_blocks(&mut self) {
        let order: Vec<(usize, f32, f32, usize, Vec<usize>)> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (i, n.w, n.h, n.parent.unwrap_or(0), n.children.clone()))
            .collect();
        let block = super::repel::pack(&order);
        self.routes = vec![Vec::new(); self.nodes.len()];
        for (idx, x, y) in &block.places {
            if let Some(n) = self.nodes.get_mut(*idx) {
                n.x = *x;
                n.y = *y;
                n.radius = 0.0;
                n.angle = 0.0;
            }
        }
        for (idx, pts) in &block.routes {
            if let Some(slot) = self.routes.get_mut(*idx) {
                *slot = pts.clone();
            }
        }
        for i in 0..self.nodes.len() {
            let p = self.nodes[i].parent.unwrap_or(0);
            self.nodes[i].ray_origin = (
                self.nodes[p].x + self.nodes[p].w * 0.5,
                self.nodes[p].y + self.nodes[p].h * 0.5,
            );
        }
        self.nodes[0].ray_origin = (ROOT_W * 0.5, ROOT_H * 0.5);
    }

    /// Ordered layered blocks. Each subtree gets one vertical band; children are stacked in
    /// sibling order in the next column and the parent is centred on them. Bands never overlap,
    /// edges only join adjacent columns, and no card or edge enters another subtree's band.
    fn place_ordered_blocks(&mut self, direction: CanvasDirection) {
        fn place(builder: &mut FanBuilder<'_>, index: usize, x: f32, top: f32) -> f32 {
            const V_GAP: f32 = 10.0;
            let w = builder.nodes[index].w;
            let h = builder.nodes[index].h;
            let kids = builder.nodes[index].children.clone();
            builder.nodes[index].x = x;
            if kids.is_empty() {
                builder.nodes[index].y = top;
                return h;
            }
            let child_x = x + w + GAP_X;
            let mut y = top;
            let mut total = 0.0f32;
            for &kid in &kids {
                let band = place(builder, kid, child_x, y);
                y += band + V_GAP;
                total += band + V_GAP;
            }
            total -= V_GAP;
            let band = h.max(total);
            builder.nodes[index].y = top + (band - h) * 0.5;
            // Straight edges must leave the parent's right side and enter each child's left
            // side. If a fan is too steep it would clip a sibling card in the child column,
            // so push that whole child block outward until its edge is horizontal-dominant.
            let parent_cx = x + w * 0.5;
            let parent_cy = builder.nodes[index].y + h * 0.5;
            // Near-axis children sit farther right; children toward the top/bottom of the
            // band sit closer to the parent. A straight parent→child ray can therefore never
            // meet another child card first: anything between their y values starts farther
            // right than the destination. This keeps the fan compact without clipping cards.
            let mut max_dy = 0.0f32;
            for &kid in &kids {
                let ch = builder.nodes[kid].h;
                let dy = builder.nodes[kid].y + ch * 0.5 - parent_cy;
                max_dy = max_dy.max(dy.abs());
            }
            const STAGGER: f32 = 2.6;
            for &kid in &kids {
                let ch = builder.nodes[kid].h;
                let dy = (builder.nodes[kid].y + ch * 0.5 - parent_cy).abs();
                let shift = (max_dy - dy) * STAGGER;
                if shift > 0.0 {
                    let end = builder.nodes[kid].subtree_end.max(kid + 1);
                    let end = end.min(builder.nodes.len());
                    for node in &mut builder.nodes[kid..end] {
                        node.x += shift;
                    }
                }
            }
            let _ = parent_cx;
            band
        }
        let root_band = place(self, 0, 0.0, 0.0);
        let root_y = (root_band - self.nodes[0].h) * 0.5;
        if root_y != 0.0 {
            for node in &mut self.nodes {
                node.y -= root_y;
            }
        }
        for i in 0..self.nodes.len() {
            self.nodes[i].radius = 0.0;
            self.nodes[i].angle = 0.0;
        }
        for i in 0..self.nodes.len() {
            let Some(parent) = self.nodes[i].parent else {
                continue;
            };
            let px = self.nodes[parent].x + self.nodes[parent].w * 0.5;
            let py = self.nodes[parent].y + self.nodes[parent].h * 0.5;
            self.nodes[i].ray_origin = (px, py);
        }
        self.nodes[0].ray_origin = (ROOT_W * 0.5, ROOT_H * 0.5);
        let _ = direction;
    }

    /// Crossing-free radial repel. Every subtree owns one contiguous angular corridor and
    /// keeps sibling order; descendants only move farther out in their own corridor. Side
    /// variants retain the stepped top-level radii but no longer let descendants wander into
    /// neighbouring branches. A uniform outward scale clears card collisions without
    /// changing any direction or crossing order.
    fn place_ordered_repel(&mut self, direction: CanvasDirection, style: CanvasStyle) {
        let kids = self.nodes[0].children.clone();
        let n = kids.len();
        if n == 0 {
            return;
        }
        let origin = (ROOT_W * 0.5, ROOT_H * 0.5);
        let center = direction == CanvasDirection::Center;
        let top_radii = if !center && style == CanvasStyle::Repel {
            self.place_radii(0);
            kids.iter()
                .map(|&k| self.nodes[k].radius)
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let half = if n <= 1 {
            0.0
        } else {
            ((30.0 + 4.2 * n as f32).min(78.0)).to_radians()
        };
        if center {
            let start = -std::f32::consts::FRAC_PI_2;
            self.assign_ordered_sectors(0, start, start + std::f32::consts::TAU, true);
        } else {
            self.assign_ordered_sectors(0, -half, half, false);
        }
        let step = if center { 360.0 } else { 390.0 };
        self.assign_repel_depths(0, &top_radii, step, center);
        let stretch = if center { 1.0 } else { HORIZONTAL_STRETCH };
        let mut scale = 1.0f32;
        for _ in 0..120 {
            self.position_repel_tree(origin, stretch, scale);
            if self.repel_clear() {
                break;
            }
            scale *= 1.06;
        }
    }

    /// Same-sign soft-body equilibrium: every card repels every other card, while weak
    /// parent-child springs keep branches connected to the root. Unlike angular sectors, no
    /// branch owns a wedge, so dense groups push out evenly in every direction instead of
    /// collecting into piles at two ends. Rectangles then get a final strict non-overlap pass.
    #[allow(dead_code)]
    fn place_center(&mut self) {
        let n = self.nodes.len();
        if n <= 1 {
            return;
        }
        let origin = (ROOT_W * 0.5, ROOT_H * 0.5);
        let mut pos = vec![[origin.0, origin.1]; n];
        let mut vel = vec![[0.0f32, 0.0f32]; n];
        for i in 1..n {
            let p = self.nodes[i].parent.unwrap_or(0);
            let rest = if p == 0 {
                TOP_BASE_RADIUS * 0.88
            } else {
                DEEP_BASE_RADIUS * 0.9
            };
            // Golden-angle seeding makes sibling groups spread around the full circle instead
            // of starting on top of each other. The force pass below removes the seed pattern.
            let angle = i as f32 * 2.399_963_2 + self.nodes[i].depth as f32 * 0.55;
            pos[i] = [
                pos[p][0] + rest * angle.cos(),
                pos[p][1] + rest * angle.sin(),
            ];
        }
        const REPULSION: f32 = 165_000.0;
        const SOFTENING: f32 = 850.0;
        const SPRING_K: f32 = 0.065;
        const DT: f32 = 0.062;
        const DAMPING: f32 = 0.91;
        for _ in 0..720 {
            let mut acc = vec![[0.0f32, 0.0f32]; n];
            for i in 0..n {
                for j in (i + 1)..n {
                    let mut dx = pos[j][0] - pos[i][0];
                    let mut dy = pos[j][1] - pos[i][1];
                    let mut d2 = dx * dx + dy * dy;
                    if d2 < 0.01 {
                        // Deterministic escape from an exact coincidence.
                        let a = (i * 37 + j * 17) as f32 * 0.618;
                        dx = a.cos();
                        dy = a.sin();
                        d2 = 1.0;
                    }
                    let inv = 1.0 / d2.sqrt();
                    let (ux, uy) = (dx * inv, dy * inv);
                    let magnitude = REPULSION / (d2 + SOFTENING);
                    if i != 0 {
                        acc[i][0] -= ux * magnitude;
                        acc[i][1] -= uy * magnitude;
                    }
                    if j != 0 {
                        acc[j][0] += ux * magnitude;
                        acc[j][1] += uy * magnitude;
                    }
                }
            }
            for i in 1..n {
                let p = self.nodes[i].parent.unwrap_or(0);
                let dx = pos[i][0] - pos[p][0];
                let dy = pos[i][1] - pos[p][1];
                let dist = (dx * dx + dy * dy).sqrt().max(0.01);
                let rest = if p == 0 {
                    TOP_BASE_RADIUS * 0.9
                } else {
                    DEEP_BASE_RADIUS * 0.94
                };
                let force = SPRING_K * (dist - rest);
                let (ux, uy) = (dx / dist, dy / dist);
                acc[i][0] -= ux * force;
                acc[i][1] -= uy * force;
                if p != 0 {
                    acc[p][0] += ux * force * 0.55;
                    acc[p][1] += uy * force * 0.55;
                }
                // A tiny pull toward the home depth keeps runaway chains bounded without
                // overpowering the pairwise repulsion.
                let home = TOP_BASE_RADIUS + (self.nodes[i].depth.saturating_sub(1)) as f32 * 290.0;
                let radial = (pos[i][0] - origin.0).hypot(pos[i][1] - origin.1);
                let pull = (radial - home) * 0.012;
                if radial > 0.01 {
                    acc[i][0] -= (pos[i][0] - origin.0) / radial * pull;
                    acc[i][1] -= (pos[i][1] - origin.1) / radial * pull;
                }
            }
            for i in 1..n {
                vel[i][0] = (vel[i][0] + acc[i][0] * DT) * DAMPING;
                vel[i][1] = (vel[i][1] + acc[i][1] * DT) * DAMPING;
                let speed = vel[i][0].hypot(vel[i][1]);
                if speed > 32.0 {
                    let s = 32.0 / speed;
                    vel[i][0] *= s;
                    vel[i][1] *= s;
                }
                pos[i][0] += vel[i][0] * DT;
                pos[i][1] += vel[i][1] * DT;
            }
        }
        // Keep the force equilibrium's direction for every card, then settle inner cards
        // first and slide an overlapping card outward along its own ray. Earlier cards never
        // move again, so this is a deterministic one-way packing and cannot cycle.
        let gap = CARD_GAP;
        let mut order: Vec<usize> = (1..n).collect();
        order.sort_by(|&a, &b| {
            let da = (pos[a][0] - origin.0).powi(2) + (pos[a][1] - origin.1).powi(2);
            let db = (pos[b][0] - origin.0).powi(2) + (pos[b][1] - origin.1).powi(2);
            da.total_cmp(&db).then_with(|| a.cmp(&b))
        });
        let mut placed: Vec<usize> = vec![0];
        for i in order {
            let w = self.nodes[i].w;
            let h = self.nodes[i].h;
            let mut cx = pos[i][0];
            let mut cy = pos[i][1];
            let mut step = 0usize;
            loop {
                let ax = cx - w * 0.5;
                let ay = cy - h * 0.5;
                let blocked = placed.iter().any(|&k| {
                    let b = &self.nodes[k];
                    let bx = pos[k][0] - b.w * 0.5;
                    let by = pos[k][1] - b.h * 0.5;
                    ax < bx + b.w + gap
                        && ax + w + gap > bx
                        && ay < by + b.h + gap
                        && ay + h + gap > by
                });
                if !blocked {
                    break;
                }
                let dx = cx - origin.0;
                let dy = cy - origin.1;
                let len = (dx * dx + dy * dy).sqrt();
                let (ux, uy) = if len > 0.5 {
                    (dx / len, dy / len)
                } else {
                    let a = (i as f32 + 1.0) * 2.399_963_2;
                    (a.cos(), a.sin())
                };
                cx += ux * 3.0;
                cy += uy * 3.0;
                step += 1;
                if step > 500_000 {
                    break;
                }
            }
            pos[i] = [cx, cy];
            placed.push(i);
        }
        for (i, node) in self.nodes.iter_mut().enumerate().skip(1) {
            node.x = pos[i][0] - node.w * 0.5;
            node.y = pos[i][1] - node.h * 0.5;
            node.ray_origin = origin;
            node.radius = (pos[i][0] - origin.0).hypot(pos[i][1] - origin.1);
            node.angle = (pos[i][1] - origin.1).atan2(pos[i][0] - origin.0);
        }
    }

    fn place_tidy(&mut self, direction: CanvasDirection) {
        let max_depth = self.nodes.iter().map(|n| n.depth).max().unwrap_or(0);
        let mut col_w = vec![0.0f32; max_depth + 1];
        let mut row_h = 0.0f32;
        for n in &self.nodes {
            col_w[n.depth] = col_w[n.depth].max(n.w);
            row_h = row_h.max(n.h);
        }
        let mut xs = vec![0.0f32; max_depth + 1];
        for d in 1..=max_depth {
            xs[d] = xs[d - 1] + col_w[d - 1] + GAP_X;
        }
        let row_step = row_h + GAP_GROUP.max(GAP_APP);
        let mut next_y = vec![0.0f32; max_depth + 1];
        for n in &mut self.nodes {
            n.x = xs[n.depth];
            n.y = next_y[n.depth];
            next_y[n.depth] += row_step;
            n.angle = 0.0;
            n.radius = 0.0;
            n.ray_origin = (n.x + n.w * 0.5, n.y + n.h * 0.5);
        }
        if direction == CanvasDirection::Left {
            for n in &mut self.nodes {
                n.x = ROOT_W - n.x - n.w;
            }
        }
    }

    /// Centre tidy: before full expansion every sibling group gets equal angles, so five
    /// visible folders form a regular pentagon. Only once every branch is open does a branch's
    /// sector widen in proportion to its visible software count (target 3:25). All cards at one
    /// depth share a ring radius; radii grow until no rectangles touch.
    fn place_center_tidy(&mut self) {
        let n = self.nodes.len();
        if n <= 1 {
            return;
        }
        let origin = (ROOT_W * 0.5, ROOT_H * 0.5);
        let start = -std::f32::consts::FRAC_PI_2;
        let end = start + std::f32::consts::TAU;
        if self.collapsed.is_empty() {
            self.assign_angles(0, start, end);
        } else {
            self.assign_angles_evenly(0, start, end);
        }
        let max_depth = self
            .nodes
            .iter()
            .map(|node| node.depth)
            .max()
            .unwrap_or(0)
            .max(1);
        let base: Vec<f32> = (0..=max_depth)
            .map(|depth| {
                if depth == 0 {
                    0.0
                } else {
                    TOP_BASE_RADIUS + (depth - 1) as f32 * DEEP_RING_STEP
                }
            })
            .collect();
        let mut scale = 1.0f32;
        for _ in 0..400 {
            for (i, node) in self.nodes.iter_mut().enumerate() {
                if i == 0 {
                    node.x = 0.0;
                    node.y = 0.0;
                    node.radius = 0.0;
                    node.ray_origin = origin;
                    continue;
                }
                let radius = base[node.depth] * scale;
                let (sin, cos) = node.angle.sin_cos();
                node.x = origin.0 + radius * cos - node.w * 0.5;
                node.y = origin.1 + radius * sin - node.h * 0.5;
                node.radius = radius;
                node.ray_origin = origin;
            }
            let mut clear = true;
            'pair: for i in 0..n {
                for j in (i + 1)..n {
                    if rects_collide(&self.nodes[i], &self.nodes[j], CARD_GAP) {
                        clear = false;
                        break 'pair;
                    }
                }
            }
            if clear {
                return;
            }
            scale *= 1.06;
        }
    }

    fn into_layout(self) -> Layout {
        let mut out = Layout {
            nodes: Vec::with_capacity(self.nodes.len()),
            index: std::collections::HashMap::with_capacity(self.nodes.len()),
            edges: Vec::with_capacity(self.nodes.len().saturating_sub(1)),
            min_x: f32::INFINITY,
            max_x: f32::NEG_INFINITY,
            min_y: f32::INFINITY,
            max_y: f32::NEG_INFINITY,
        };
        for (i, n) in self.nodes.iter().enumerate() {
            out.min_x = out.min_x.min(n.x);
            out.max_x = out.max_x.max(n.x + n.w);
            out.min_y = out.min_y.min(n.y);
            out.max_y = out.max_y.max(n.y + n.h);
            out.index.insert(n.key.clone(), i);
            out.nodes.push(LayoutNode {
                key: n.key.clone(),
                kind: n.kind,
                x: n.x,
                y: n.y,
                w: n.w,
                h: n.h,
                depth: n.depth,
                color_idx: n.color_idx,
                parent: n.parent.map(|p| self.nodes[p].key.clone()),
                item_index: n.item_index,
                folder_id: n.folder_id.clone(),
                expanded: n.expanded,
            });
        }
        for (i, n) in self.nodes.iter().enumerate().skip(1) {
            out.edges.push(LayoutEdge {
                from: self.nodes[n.parent.unwrap_or(0)].key.clone(),
                to: n.key.clone(),
                color_idx: n.color_idx,
                depth: n.depth,
                route: self.routes.get(i).cloned().unwrap_or_default(),
            });
        }
        out
    }
}

pub(super) fn compute_fan_layout(
    catalog: &Catalog,
    tree: &FolderTree,
    view: &ViewData,
    collapsed: &std::collections::HashSet<String>,
    preset: CanvasPreset,
    sizes: &NodeSizes,
) -> Layout {
    let mut b = FanBuilder {
        catalog,
        view,
        force_expand: view.query_active,
        collapsed,
        sizes,
        nodes: Vec::new(),
        routes: Vec::new(),
    };
    b.add_root();
    let kids = b.collect_children(ROOT, 0);
    b.nodes[0].children = kids;
    b.assign_subtree_ranges(0);
    let _ = tree;
    match (preset.direction, preset.style) {
        (CanvasDirection::Right | CanvasDirection::Left, CanvasStyle::Repel) => {
            b.place_routed_blocks();
            let mut out = b.into_layout();
            if preset.direction == CanvasDirection::Left {
                for n in &mut out.nodes {
                    n.x = ROOT_W - n.x - n.w;
                }
                for edge in &mut out.edges {
                    for p in &mut edge.route {
                        p.x = ROOT_W - p.x;
                    }
                    edge.route.reverse();
                }
                out.min_x = f32::INFINITY;
                out.max_x = f32::NEG_INFINITY;
                for n in &out.nodes {
                    out.min_x = out.min_x.min(n.x);
                    out.max_x = out.max_x.max(n.x + n.w);
                }
            }
            out
        }
        (CanvasDirection::Right | CanvasDirection::Left, CanvasStyle::Tidy) => {
            b.place_tidy(preset.direction);
            b.into_layout()
        }
        (CanvasDirection::Center, CanvasStyle::Repel) => {
            b.place_routed_center();
            b.into_layout()
        }
        (CanvasDirection::Center, CanvasStyle::Tidy) => {
            b.place_center_tidy();
            b.into_layout()
        }
    }
}
