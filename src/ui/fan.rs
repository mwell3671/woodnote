//! Right-facing radial waterfall layout.
//!
//! The root stays on the left. Its visible children are spread over a wide fan on the right,
//! weighted by the size of each visible subtree. Every expanded folder continues to fan its
//! own children outward inside its angular sector, with radii that vary by branch size and a
//! stable ripple. Finally a deterministic rectangle-collision relaxation pushes colliding cards
//! farther out along their own ray until every pair has breathing room.

use crate::catalog::Catalog;
use crate::folders::{FolderTree, ROOT};
use crate::view::ViewData;

use super::layout::{
    Layout, LayoutEdge, LayoutKind, LayoutNode, APP_H, APP_W, FOLDER_H, FOLDER_W, FOLDER_W_NESTED,
    ROOT_H, ROOT_W,
};

const FAN_HALF_DEG: f32 = 58.0;
const HORIZONTAL_STRETCH: f32 = 2.0;
const TOP_BASE_RADIUS: f32 = 350.0;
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
    hint: u32,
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
    nodes: Vec<RadialNode>,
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
            hint: 1,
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
            hint: 1,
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
        let w = if depth <= 1 {
            FOLDER_W
        } else {
            FOLDER_W_NESTED
        };
        let hint = self.view.count_of(id).clamp(1, 80) as u32;
        let idx = self.nodes.len();
        self.nodes.push(RadialNode {
            key: id.to_string(),
            kind: LayoutKind::Folder,
            folder_id: id.to_string(),
            item_index: None,
            color_idx: self.view.color_of(id),
            w,
            h: FOLDER_H,
            depth,
            expanded,
            parent: Some(parent),
            children: Vec::new(),
            weight: 1,
            hint,
            angle: 0.0,
            radius: 0.0,
            ray_origin: (ROOT_W * 0.5, ROOT_H * 0.5),
            subtree_end: 0,
            x: 0.0,
            y: 0.0,
        });
        if expanded {
            let kids = self.collect_children(id, idx);
            let weight = kids
                .iter()
                .map(|&k| self.nodes[k].weight)
                .sum::<u32>()
                .max(1);
            self.nodes[idx].children = kids;
            self.nodes[idx].weight = weight;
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
            kids.push(child);
        }
        kids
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

    /// Place the root's immediate branches on the wide top-level fan, then lay out each
    /// expanded branch relative to its own right-edge anchor.
    fn place_radii(&mut self, parent: usize) {
        let kids = self.nodes[parent].children.clone();
        let origin = (ROOT_W * 0.5, ROOT_H * 0.5);
        for &k in &kids {
            let hint = self.nodes[k].hint as f32;
            let ripple = RIPPLE[k % RIPPLE.len()];
            let size_pull = (hint.sqrt() * 9.0).min(72.0);
            let radius = TOP_BASE_RADIUS + size_pull + ripple;
            let angle = self.nodes[k].angle;
            let (s, c) = angle.sin_cos();
            let cx = origin.0 + radius * c * HORIZONTAL_STRETCH;
            let cy = origin.1 + radius * s;
            {
                let n = &mut self.nodes[k];
                n.radius = radius;
                n.ray_origin = origin;
                n.x = cx - n.w * 0.5;
                n.y = cy - n.h * 0.5;
            }
        }
        for k in kids {
            self.place_descendants(k);
        }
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
        for n in self.nodes.iter().skip(1) {
            out.edges.push(LayoutEdge {
                from: self.nodes[n.parent.unwrap_or(0)].key.clone(),
                to: n.key.clone(),
                color_idx: n.color_idx,
                depth: n.depth,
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
) -> Layout {
    let mut b = FanBuilder {
        catalog,
        view,
        force_expand: view.query_active,
        collapsed,
        nodes: Vec::new(),
    };
    b.add_root();
    let kids = b.collect_children(ROOT, 0);
    b.nodes[0].children = kids;
    b.assign_subtree_ranges(0);
    let half = FAN_HALF_DEG.to_radians();
    b.assign_angles(0, -half, half);
    b.place_radii(0);
    b.relax_overlaps();
    let _ = tree;
    b.into_layout()
}
