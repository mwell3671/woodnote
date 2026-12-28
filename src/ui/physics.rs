use std::collections::HashMap;

use super::layout::{Layout, LayoutKind};
use crate::folders::ROOT;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

const NODE_K: f32 = 104.0;
const NODE_C: f32 = 13.0;
/// Newly revealed cards use a lighter, quicker under-damped spring so they visibly pop out
/// of their parent, overshoot a little and settle, then return to the calm NODE_K/NODE_C.
const SPROUT_K: f32 = 250.0;
const SPROUT_C: f32 = 15.5;
/// Total window over which a newly expanded group emerges (seconds).
const SPROUT_WINDOW: f32 = 0.42;
const EDGE_K: f32 = 96.0;
const EDGE_C: f32 = 10.8;
pub const EDGE_PARTICLES: usize = 8;
const MAX_STEP: f32 = 1.0 / 120.0;
const BRANCH_SPRING_K: f32 = 64000.0;
const BRANCH_SPRING_C: f32 = 440.0;
const BRANCH_START_GAP: f32 = 8.0;
const BRANCH_OVERSHOOT: f32 = 6.0;

#[derive(Clone, Debug)]
pub struct NodeSpring {
    pub pos: Vec2,
    pub vel: Vec2,
    pub target: Vec2,
    pub depth: usize,
    pub kind: LayoutKind,
    pub w: f32,
    pub h: f32,
    /// Seconds until this newly revealed node is allowed to appear. Zero for ordinary nodes.
    pub spawn_delay: f32,
    /// True only during the lively pop-out phase after birth.
    pub sprouting: bool,
    pub branch_anim: bool,
    branch_start: Vec2,
    branch_dir: Vec2,
    branch_len: f32,
    branch_s: f32,
    branch_v: f32,
    branch_elapsed: f32,
}

#[derive(Clone, Debug)]
pub struct EdgeSpring {
    pub from: String,
    pub to: String,
    pub route: Vec<Vec2>,
    pub points: Vec<Vec2>,
    pub vels: Vec<Vec2>,
    /// Only edges whose endpoints or particles are still moving need integration and the
    /// expensive live soft-chain path. Dragging one branch must not wake every other edge.
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct Jelly {
    pub nodes: HashMap<String, NodeSpring>,
    pub edges: Vec<EdgeSpring>,
    /// Anchor node of the active direct-manipulation gesture.
    pub drag_key: Option<String>,
    /// Anchor plus every visible descendant dragged rigidly with it.
    pub drag_group: Vec<String>,
    drag_origins: HashMap<String, Vec2>,
    /// Parent → child links inside a dragged folder, with their rest offset at drag start.
    drag_links: Vec<(String, String, Vec2)>,
    drag_target: Vec2,
    drag_axis: Option<Vec2>,
    drag_segment_origins: HashMap<String, Vec2>,
    branch_queue: Vec<String>,
    branch_active: Option<String>,
    active: bool,
}

fn cubic(p0: Vec2, c1: Vec2, c2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    Vec2::new(
        a * p0.x + b * c1.x + c * c2.x + d * p3.x,
        a * p0.y + b * c1.y + c * c2.y + d * p3.y,
    )
}

/// Direction-aware cubic controls. The tangent follows the parent→child ray, so diagonal fan
/// branches flow naturally and a temporary backwards tether during a drag still stays smooth.
pub fn edge_controls(from: Vec2, to: Vec2) -> (Vec2, Vec2) {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < 1.0 {
        return (from, to);
    }
    let (ux, uy) = (dx / dist, dy / dist);
    let handle = (dist * 0.34).clamp(32.0, 170.0);
    // Keep the settled curve on the straight parent→child chord. Direction-aware tangents and
    // the live edge particles still provide softness during dragging/transitions, without a
    // static petal bow carrying an otherwise ordered edge into a neighbouring branch.
    let (ox, oy) = (0.0, 0.0);
    (
        Vec2::new(from.x + ux * handle + ox, from.y + uy * handle + oy),
        Vec2::new(to.x - ux * handle + ox, to.y - uy * handle + oy),
    )
}

fn edge_baseline_at(from: Vec2, to: Vec2, t: f32) -> Vec2 {
    let (c1, c2) = edge_controls(from, to);
    cubic(from, c1, c2, to, t)
}

/// Intersect the ray from a rectangle's centre toward a target point with its boundary.
pub fn rect_boundary_toward(rect: (f32, f32, f32, f32), toward: Vec2) -> Vec2 {
    let (x, y, w, h) = rect;
    let center = Vec2::new(x + w * 0.5, y + h * 0.5);
    let dx = toward.x - center.x;
    let dy = toward.y - center.y;
    if dx.abs() < 0.001 && dy.abs() < 0.001 {
        return Vec2::new(x + w, center.y);
    }
    let tx = if dx.abs() > 0.001 {
        w * 0.5 / dx.abs()
    } else {
        f32::INFINITY
    };
    let ty = if dy.abs() > 0.001 {
        h * 0.5 / dy.abs()
    } else {
        f32::INFINITY
    };
    let s = tx.min(ty);
    Vec2::new(center.x + dx * s, center.y + dy * s)
}

/// Edge endpoints on the facing boundaries of two axis-aligned cards, independent of whether
/// the branch grows right, diagonally up or diagonally down.
pub fn rect_edge_anchors(
    parent: (f32, f32, f32, f32),
    child: (f32, f32, f32, f32),
) -> (Vec2, Vec2) {
    let pc = Vec2::new(parent.0 + parent.2 * 0.5, parent.1 + parent.3 * 0.5);
    let cc = Vec2::new(child.0 + child.2 * 0.5, child.1 + child.3 * 0.5);
    if (cc.x - pc.x).abs() < 0.001 && (cc.y - pc.y).abs() < 0.001 {
        return (
            Vec2::new(parent.0 + parent.2, pc.y),
            Vec2::new(child.0, cc.y),
        );
    }
    (
        rect_boundary_toward(parent, cc),
        rect_boundary_toward(child, pc),
    )
}

fn baseline_between_nodes(a: &NodeSpring, b: &NodeSpring, t: f32) -> Vec2 {
    let (from, to) = rect_edge_anchors((a.pos.x, a.pos.y, a.w, a.h), (b.pos.x, b.pos.y, b.w, b.h));
    edge_baseline_at(from, to, t)
}

/// Taut, rest-state line points (endpoints + interior samples) for edit mode and
/// for edges whose life-mode particle cache is unavailable.
pub fn baseline_points(from: Vec2, to: Vec2) -> Vec<Vec2> {
    let mut pts = Vec::with_capacity(EDGE_PARTICLES + 2);
    pts.push(from);
    for i in 0..EDGE_PARTICLES {
        let t = (i + 1) as f32 / (EDGE_PARTICLES + 1) as f32;
        pts.push(edge_baseline_at(from, to, t));
    }
    pts.push(to);
    pts
}

impl Jelly {
    pub fn new(layout: &Layout) -> Self {
        let mut j = Self {
            nodes: HashMap::new(),
            edges: Vec::new(),
            drag_key: None,
            drag_group: Vec::new(),
            drag_origins: HashMap::new(),
            drag_links: Vec::new(),
            drag_target: Vec2::default(),
            drag_axis: None,
            drag_segment_origins: HashMap::new(),
            branch_queue: Vec::new(),
            branch_active: None,
            active: false,
        };
        j.sync_layout(layout, false);
        j.snap(layout);
        j
    }

    /// Update targets and topology after a layout recalculation. Existing nodes keep their
    /// visual position and velocity so drops, reflows and expansions spring into place.
    pub fn sync_layout(&mut self, layout: &Layout, keep_motion: bool) {
        self.sync_layout_mode(layout, keep_motion, false);
    }

    /// BranchTree expansion uses a collision-free local entrance queue instead of free flight.
    pub fn sync_layout_branch(&mut self, layout: &Layout, keep_motion: bool) {
        self.sync_layout_mode(layout, keep_motion, true);
    }

    fn sync_layout_mode(&mut self, layout: &Layout, keep_motion: bool, branch_sprouts: bool) {
        self.branch_queue.clear();
        self.branch_active = None;
        for n in self.nodes.values_mut().filter(|n| n.branch_anim) {
            n.branch_anim = false;
            n.pos = n.target;
            n.vel = Vec2::default();
        }
        let mut new_nodes: HashMap<String, NodeSpring> = HashMap::new();
        let mut changed = self.nodes.len() != layout.nodes.len();
        let new_count = layout
            .nodes
            .iter()
            .filter(|n| !self.nodes.contains_key(&n.key))
            .count();
        let snap_existing = branch_sprouts && keep_motion && new_count > 0;
        let window = (SPROUT_WINDOW + (new_count as f32 - 3.0).max(0.0) * 0.0005).min(0.85);
        let stagger = if new_count <= 1 {
            0.0
        } else {
            (window / (new_count - 1) as f32).clamp(0.0005, 0.040)
        };
        // Interleave newly revealed cards across their top-level branches so every round
        // emits at most one card from any single parent instead of emptying one branch at a time.
        let by_key: HashMap<&str, &crate::ui::layout::LayoutNode> =
            layout.nodes.iter().map(|n| (n.key.as_str(), n)).collect();
        let branch_of = |n: &crate::ui::layout::LayoutNode| -> String {
            if n.depth <= 1 {
                return n.key.clone();
            }
            let mut cur = n;
            for _ in 0..layout.nodes.len() {
                if cur.depth <= 1 {
                    return cur.key.clone();
                }
                let Some(pk) = cur.parent.as_deref() else {
                    break;
                };
                let Some(p) = by_key.get(pk).copied() else {
                    break;
                };
                cur = p;
            }
            n.key.clone()
        };
        let mut buckets: Vec<Vec<String>> = Vec::new();
        let mut bucket_index: HashMap<String, usize> = HashMap::new();
        for n in &layout.nodes {
            if self.nodes.contains_key(&n.key) {
                continue;
            }
            let branch = branch_of(n);
            let slot = *bucket_index.entry(branch).or_insert_with(|| {
                buckets.push(Vec::new());
                buckets.len() - 1
            });
            buckets[slot].push(n.key.clone());
        }
        let max_bucket = buckets.iter().map(Vec::len).max().unwrap_or(0);
        let mut delay_of: HashMap<&str, f32> = HashMap::new();
        let mut order_idx = 0usize;
        for round in 0..max_bucket {
            for b in &buckets {
                if let Some(k) = b.get(round) {
                    delay_of.insert(k.as_str(), order_idx as f32 * stagger);
                    order_idx += 1;
                }
            }
        }
        for n in &layout.nodes {
            let target = Vec2::new(n.x, n.y);
            if let Some(old) = self.nodes.get(&n.key) {
                let mut m = old.clone();
                if (old.target.x - target.x).abs() > 0.01
                    || (old.target.y - target.y).abs() > 0.01
                    || old.w != n.w
                    || old.h != n.h
                    || old.depth != n.depth
                {
                    changed = true;
                }
                m.target = target;
                m.depth = n.depth;
                m.kind = n.kind;
                m.w = n.w;
                m.h = n.h;
                if !keep_motion || snap_existing {
                    m.pos = target;
                    m.vel = Vec2::default();
                    m.spawn_delay = 0.0;
                    m.sprouting = false;
                    m.branch_anim = false;
                }
                new_nodes.insert(n.key.clone(), m);
            } else {
                changed = true;
                // A newly revealed child is born at its parent's current centre. When a whole
                // subtree is revealed, newly built parents already sit at the same origin, so
                // descendants emerge from the same focal folder. Pending nodes are invisible.
                let parent_target = n.parent.as_deref().and_then(|pk| layout.node(pk));
                let branch = keep_motion && branch_sprouts && parent_target.is_some();
                let birth = if branch {
                    let parent = parent_target.unwrap();
                    let right = n.x + n.w * 0.5 > parent.x + parent.w * 0.5;
                    if right {
                        Vec2::new(
                            parent.x + parent.w + BRANCH_START_GAP,
                            parent.y + (parent.h - n.h) * 0.5,
                        )
                    } else {
                        Vec2::new(
                            parent.x - BRANCH_START_GAP - n.w,
                            parent.y + (parent.h - n.h) * 0.5,
                        )
                    }
                } else if keep_motion {
                    n.parent
                        .as_ref()
                        .and_then(|pk| new_nodes.get(pk))
                        .map(|p| {
                            Vec2::new(
                                p.pos.x + p.w * 0.5 - n.w * 0.5,
                                p.pos.y + p.h * 0.5 - n.h * 0.5,
                            )
                        })
                        .unwrap_or(target)
                } else {
                    target
                };
                let delta = Vec2::new(target.x - birth.x, target.y - birth.y);
                let len = delta.x.hypot(delta.y);
                let dir = if len > 0.001 {
                    Vec2::new(delta.x / len, delta.y / len)
                } else {
                    Vec2::default()
                };
                let delay = if keep_motion && !branch {
                    delay_of.get(n.key.as_str()).copied().unwrap_or(0.0)
                } else {
                    0.0
                };
                new_nodes.insert(
                    n.key.clone(),
                    NodeSpring {
                        pos: birth,
                        vel: Vec2::default(),
                        target,
                        depth: n.depth,
                        kind: n.kind,
                        w: n.w,
                        h: n.h,
                        spawn_delay: delay,
                        sprouting: keep_motion && !branch,
                        branch_anim: branch,
                        branch_start: birth,
                        branch_dir: dir,
                        branch_len: len,
                        branch_s: 0.0,
                        branch_v: 0.0,
                        branch_elapsed: 0.0,
                    },
                );
            }
        }
        self.nodes = new_nodes;
        if self.edges.len() != layout.edges.len() {
            changed = true;
        }
        let mut old_edges: HashMap<String, EdgeSpring> = self
            .edges
            .drain(..)
            .map(|e| (format!("{}\u{1f}{}", e.from, e.to), e))
            .collect();
        for e in &layout.edges {
            let key = format!("{}\u{1f}{}", e.from, e.to);
            if let Some(old) = old_edges.remove(&key) {
                let mut old = old;
                if old.route != e.route {
                    old.route = e.route.clone();
                    old.active = true;
                }
                if snap_existing {
                    if let (Some(a), Some(b)) = (self.nodes.get(&e.from), self.nodes.get(&e.to)) {
                        for (k, point) in old.points.iter_mut().enumerate() {
                            let t = (k + 1) as f32 / (EDGE_PARTICLES + 1) as f32;
                            *point = baseline_between_nodes(a, b, t);
                        }
                        old.vels.fill(Vec2::default());
                        old.active = false;
                    }
                }
                self.edges.push(old);
            } else {
                changed = true;
                let a = self.nodes.get(&e.from);
                let b = self.nodes.get(&e.to);
                let mut points = Vec::with_capacity(EDGE_PARTICLES);
                for i in 0..EDGE_PARTICLES {
                    let t = (i + 1) as f32 / (EDGE_PARTICLES + 1) as f32;
                    points.push(match (a, b) {
                        (Some(a), Some(b)) => baseline_between_nodes(a, b, t),
                        _ => Vec2::default(),
                    });
                }
                self.edges.push(EdgeSpring {
                    from: e.from.clone(),
                    to: e.to.clone(),
                    route: e.route.clone(),
                    points,
                    vels: vec![Vec2::default(); EDGE_PARTICLES],
                    active: keep_motion,
                });
            }
        }
        if self
            .drag_key
            .as_ref()
            .is_some_and(|k| !self.nodes.contains_key(k))
        {
            self.drag_key = None;
            self.drag_group.clear();
            self.drag_origins.clear();
            self.drag_links.clear();
        }
        self.drag_group.retain(|k| self.nodes.contains_key(k));
        if branch_sprouts && keep_motion {
            let mut order: Vec<(String, usize, String, f32, f32)> = Vec::new();
            for (key, n) in &self.nodes {
                if !n.branch_anim {
                    continue;
                }
                let Some(node) = layout.node(key) else {
                    continue;
                };
                let parent = node.parent.as_deref().and_then(|pk| layout.node(pk));
                let (outward, vertical) = parent.map_or((0.0, 0.0), |p| {
                    (
                        (node.center().0 - p.center().0).abs(),
                        (node.center().1 - p.center().1).abs(),
                    )
                });
                order.push((
                    key.clone(),
                    n.depth,
                    node.parent.clone().unwrap_or_default(),
                    outward,
                    vertical,
                ));
            }
            order.sort_by(|a, b| {
                a.1.cmp(&b.1)
                    .then_with(|| a.2.cmp(&b.2))
                    .then_with(|| b.3.total_cmp(&a.3))
                    .then_with(|| b.4.total_cmp(&a.4))
                    .then_with(|| a.0.cmp(&b.0))
            });
            self.branch_queue = order.into_iter().map(|entry| entry.0).collect();
            if !self.branch_queue.is_empty() {
                self.active = true;
            }
        }
        if keep_motion && changed {
            // Reflow after search/collapse/refresh/insert may arrive while the previous spring
            // motion has already settled. Wake the integrator so nodes actually travel to their
            // new targets instead of freezing at stale coordinates.
            self.active = true;
            if !snap_existing {
                for e in &mut self.edges {
                    e.active = true;
                }
            }
        }
    }

    /// Immediately place every node and line at its rest state.
    pub fn snap(&mut self, layout: &Layout) {
        self.drag_key = None;
        self.drag_group.clear();
        self.drag_origins.clear();
        self.drag_links.clear();
        self.branch_queue.clear();
        self.branch_active = None;
        for n in &layout.nodes {
            if let Some(s) = self.nodes.get_mut(&n.key) {
                s.pos = Vec2::new(n.x, n.y);
                s.vel = Vec2::default();
                s.spawn_delay = 0.0;
                s.sprouting = false;
                s.branch_anim = false;
                s.branch_s = s.branch_len;
                s.branch_v = 0.0;
            }
        }
        for (i, e) in self.edges.iter_mut().enumerate() {
            if let Some(le) = layout.edges.get(i) {
                if let (Some(a), Some(b)) = (self.nodes.get(&le.from), self.nodes.get(&le.to)) {
                    for (k, pt) in e.points.iter_mut().enumerate() {
                        let t = (k + 1) as f32 / (EDGE_PARTICLES + 1) as f32;
                        *pt = baseline_between_nodes(a, b, t);
                    }
                }
                e.vels.iter_mut().for_each(|v| *v = Vec2::default());
                e.active = false;
            }
        }
        self.active = false;
    }

    pub fn begin_drag(&mut self, key: &str, pointer_world: Vec2, grab_offset: Vec2) {
        self.begin_drag_group(&[key.to_string()], pointer_world, grab_offset);
    }

    /// Start a direct-manipulation gesture. Every key moves rigidly with the anchor, starting
    /// immediately on this input event — no timer tick is needed for the cards to follow.
    pub fn begin_drag_group(&mut self, keys: &[String], pointer_world: Vec2, grab_offset: Vec2) {
        let Some(anchor) = keys.first() else { return };
        if !self.nodes.contains_key(anchor) {
            return;
        }
        self.drag_key = Some(anchor.clone());
        self.drag_group.clear();
        self.drag_origins.clear();
        self.drag_links.clear();
        for key in keys {
            if let Some(node) = self.nodes.get(key) {
                self.drag_group.push(key.clone());
                self.drag_origins.insert(key.clone(), node.pos);
            }
        }
        for edge in &self.edges {
            if !self.drag_group.contains(&edge.from) || !self.drag_group.contains(&edge.to) {
                continue;
            }
            if let (Some(parent), Some(child)) = (
                self.drag_origins.get(&edge.from),
                self.drag_origins.get(&edge.to),
            ) {
                self.drag_links.push((
                    edge.from.clone(),
                    edge.to.clone(),
                    Vec2::new(child.x - parent.x, child.y - parent.y),
                ));
            }
        }
        let mut links = std::mem::take(&mut self.drag_links);
        links.sort_by_key(|(_, child, _)| {
            self.nodes.get(child).map_or(usize::MAX, |node| node.depth)
        });
        self.drag_links = links;
        self.drag_axis = None;
        self.drag_segment_origins = self.drag_origins.clone();
        self.drag_target = self.drag_origins.get(anchor).copied().unwrap_or_default();
        self.move_drag_group(pointer_world, grab_offset);
    }

    fn move_drag_group(&mut self, pointer_world: Vec2, grab_offset: Vec2) {
        let Some(anchor) = self.drag_key.clone() else {
            return;
        };
        let next = Vec2::new(
            pointer_world.x - grab_offset.x,
            pointer_world.y - grab_offset.y,
        );
        let dx = next.x - self.drag_target.x;
        let dy = next.y - self.drag_target.y;
        let len = dx.hypot(dy);
        if len > 0.0001 {
            let dir = Vec2::new(dx / len, dy / len);
            let reverse = self
                .drag_axis
                .is_some_and(|axis| axis.x * dir.x + axis.y * dir.y < -0.1);
            if self.drag_axis.is_none() || reverse {
                self.drag_axis = Some(dir);
                self.drag_segment_origins = self
                    .drag_group
                    .iter()
                    .filter_map(|key| self.nodes.get(key).map(|n| (key.clone(), n.pos)))
                    .collect();
            }
        }
        self.drag_target = next;
        if let Some(node) = self.nodes.get_mut(&anchor) {
            node.pos = self.drag_target;
            node.vel = Vec2::default();
        }
        for e in &mut self.edges {
            if self.drag_group.iter().any(|k| k == &e.from || k == &e.to) {
                e.active = true;
            }
        }
        self.active = true;
    }

    pub fn update_drag(&mut self, pointer_world: Vec2, grab_offset: Vec2) {
        if self.drag_key.is_some() {
            self.move_drag_group(pointer_world, grab_offset);
        }
    }

    pub fn end_drag(&mut self) {
        self.drag_key = None;
        self.drag_group.clear();
        self.drag_origins.clear();
        self.drag_links.clear();
        self.drag_axis = None;
        self.drag_segment_origins.clear();
        self.active = true;
    }

    pub fn is_dragging(&self, key: &str) -> bool {
        self.drag_group.iter().any(|k| k == key)
    }

    pub fn node_pos(&self, key: &str) -> Option<Vec2> {
        self.nodes
            .get(key)
            .filter(|n| n.spawn_delay <= 0.0)
            .filter(|n| !n.branch_anim || self.branch_active.as_deref() == Some(key))
            .map(|n| n.pos)
    }

    /// Pending-to-emerge nodes are neither painted nor hit-testable.
    pub fn node_visible(&self, key: &str) -> bool {
        self.nodes.get(key).is_some_and(|n| {
            n.spawn_delay <= 0.0 && (!n.branch_anim || self.branch_active.as_deref() == Some(key))
        })
    }

    /// Fill `out` with edge `i` points without allocating a fresh vector per frame.
    pub fn edge_points_into(&self, i: usize, out: &mut Vec<Vec2>) {
        out.clear();
        let Some(e) = self.edges.get(i) else {
            return;
        };
        let Some(a) = self.nodes.get(&e.from) else {
            return;
        };
        let Some(b) = self.nodes.get(&e.to) else {
            return;
        };
        if !self.node_visible(&e.from) || !self.node_visible(&e.to) {
            return;
        }
        if !e.route.is_empty() && self.drag_key.is_none() && !self.active {
            out.extend(e.route.iter().copied());
            return;
        }
        let (from, to) =
            rect_edge_anchors((a.pos.x, a.pos.y, a.w, a.h), (b.pos.x, b.pos.y, b.w, b.h));
        out.push(from);
        out.extend(e.points.iter().copied());
        out.push(to);
    }

    /// Points for edge `i` from rendered node positions through its spring particles.
    pub fn edge_points(&self, i: usize) -> Vec<Vec2> {
        let mut out = Vec::with_capacity(EDGE_PARTICLES + 2);
        self.edge_points_into(i, &mut out);
        out
    }

    /// Add a small, depth-graded inertial kick when the user moves the camera.
    pub fn apply_pan_inertia(&mut self, delta_cam_px: Vec2, zoom: f32) {
        if delta_cam_px.x == 0.0 && delta_cam_px.y == 0.0 {
            return;
        }
        let z = zoom.max(0.4);
        let dx = -delta_cam_px.x / z;
        let dy = -delta_cam_px.y / z;
        for (key, n) in self.nodes.iter_mut() {
            if self.drag_group.iter().any(|k| k == key) || n.spawn_delay > 0.0 {
                continue;
            }
            let factor = if key == ROOT {
                0.0
            } else {
                (0.032 + n.depth as f32 * 0.012).min(0.085)
            };
            n.vel.x += dx * factor;
            n.vel.y += dy * factor;
        }
        for e in &mut self.edges {
            e.active = true;
        }
        self.active = true;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    fn still(&self) -> bool {
        if self.drag_key.is_some() || !self.branch_queue.is_empty() || self.branch_active.is_some()
        {
            return false;
        }
        for n in self.nodes.values() {
            if n.spawn_delay > 0.0
                || (n.pos.x - n.target.x).abs() > 0.08
                || (n.pos.y - n.target.y).abs() > 0.08
                || n.vel.x.abs() > 0.6
                || n.vel.y.abs() > 0.6
            {
                return false;
            }
        }
        for e in &self.edges {
            for (k, p) in e.points.iter().enumerate() {
                let v = &e.vels[k];
                if v.x.abs() > 0.8 || v.y.abs() > 0.8 {
                    return false;
                }
                let _ = p;
            }
        }
        true
    }

    /// Advance the simulation by `dt` seconds using fixed substeps.
    pub fn step(&mut self, dt: f32) {
        if !self.active {
            return;
        }
        let dt = dt.clamp(0.0, 0.05);
        if dt <= 0.0 {
            return;
        }
        let substeps = (dt / MAX_STEP).ceil().max(1.0) as usize;
        let h = dt / substeps as f32;
        let drag_c = 2.0 * NODE_K.sqrt();
        let drag_axis = self.drag_axis;
        if self.branch_active.is_none() && !self.branch_queue.is_empty() {
            self.branch_active = Some(self.branch_queue.remove(0));
        }
        for _ in 0..substeps {
            // Dragged descendants are critically damped followers of their parent's current
            // position plus the captured rest offset. Each depth is integrated in order and
            // capped to its parent's gesture-axis progress, so inertia cannot overtake.
            let links = self.drag_links.clone();
            for (parent_key, child_key, offset) in &links {
                let Some(parent_pos) = self.nodes.get(parent_key).map(|n| n.pos) else {
                    continue;
                };
                let target = Vec2::new(parent_pos.x + offset.x, parent_pos.y + offset.y);
                let parent_progress = drag_axis.map(|axis| {
                    let origin = self
                        .drag_segment_origins
                        .get(parent_key)
                        .copied()
                        .unwrap_or(parent_pos);
                    (parent_pos.x - origin.x) * axis.x + (parent_pos.y - origin.y) * axis.y
                });
                let child_origin = self.drag_segment_origins.get(child_key).copied();
                if let Some(n) = self.nodes.get_mut(child_key) {
                    if n.spawn_delay > 0.0 {
                        continue;
                    }
                    let ax = (target.x - n.pos.x) * NODE_K - n.vel.x * drag_c;
                    let ay = (target.y - n.pos.y) * NODE_K - n.vel.y * drag_c;
                    n.vel.x += ax * h;
                    n.vel.y += ay * h;
                    n.pos.x += n.vel.x * h;
                    n.pos.y += n.vel.y * h;
                    if let (Some(axis), Some(parent_progress), Some(origin)) =
                        (drag_axis, parent_progress, child_origin)
                    {
                        let child_progress =
                            (n.pos.x - origin.x) * axis.x + (n.pos.y - origin.y) * axis.y;
                        let excess = child_progress - parent_progress;
                        if excess > 0.0 {
                            n.pos.x -= axis.x * excess;
                            n.pos.y -= axis.y * excess;
                            let outward = n.vel.x * axis.x + n.vel.y * axis.y;
                            if outward > 0.0 {
                                n.vel.x -= axis.x * outward;
                                n.vel.y -= axis.y * outward;
                            }
                        }
                    }
                }
            }
            // BranchTree deals one card at a time along a short local segment. Only the active
            // card is visible; its scalar spring may overshoot by at most six logical pixels,
            // which is less than the reserved clearance to every already-placed neighbour.
            let mut branch_finished = false;
            if let Some(active) = self.branch_active.clone() {
                if let Some(n) = self.nodes.get_mut(&active) {
                    if n.branch_anim {
                        n.branch_elapsed += h;
                        let accel = (n.branch_len - n.branch_s) * BRANCH_SPRING_K
                            - n.branch_v * BRANCH_SPRING_C;
                        n.branch_v += accel * h;
                        n.branch_s += n.branch_v * h;
                        let limit = n.branch_len + BRANCH_OVERSHOOT;
                        if n.branch_s > limit {
                            n.branch_s = limit;
                            if n.branch_v > 0.0 {
                                n.branch_v = 0.0;
                            }
                        }
                        n.pos = Vec2::new(
                            n.branch_start.x + n.branch_dir.x * n.branch_s,
                            n.branch_start.y + n.branch_dir.y * n.branch_s,
                        );
                        if n.branch_elapsed >= 0.03
                            && ((n.branch_s - n.branch_len).abs() < 3.0 && n.branch_v.abs() < 35.0
                                || n.branch_elapsed > 0.075)
                        {
                            n.pos = n.target;
                            n.branch_anim = false;
                            branch_finished = true;
                        }
                    } else {
                        branch_finished = true;
                    }
                } else {
                    branch_finished = true;
                }
            }
            if branch_finished {
                self.branch_active = None;
            }
            // Free nodes spring to their rest targets. The dragged folder under the pointer
            // stays at its direct-manipulation position until release.
            let held_anchor = self.drag_key.as_deref();
            for (key, n) in self.nodes.iter_mut() {
                if n.branch_anim {
                    continue;
                }
                if n.spawn_delay > 0.0 {
                    // Waiting behind the parent: stays hidden until its turn to pop out.
                    n.spawn_delay = (n.spawn_delay - h).max(0.0);
                    n.vel = Vec2::default();
                    continue;
                }
                if held_anchor == Some(key.as_str())
                    || self.drag_links.iter().any(|(_, child, _)| child == key)
                {
                    continue;
                }
                let (k, c) = if n.sprouting {
                    (SPROUT_K, SPROUT_C)
                } else {
                    (NODE_K, NODE_C)
                };
                let ax = (n.target.x - n.pos.x) * k - n.vel.x * c;
                let ay = (n.target.y - n.pos.y) * k - n.vel.y * c;
                n.vel.x += ax * h;
                n.vel.y += ay * h;
                n.pos.x += n.vel.x * h;
                n.pos.y += n.vel.y * h;
                if n.sprouting {
                    let remaining = (n.target.x - n.pos.x).powi(2) + (n.target.y - n.pos.y).powi(2);
                    let speed = n.vel.x.powi(2) + n.vel.y.powi(2);
                    if remaining < 0.25 && speed < 0.30 {
                        n.sprouting = false;
                    }
                }
            }
            // Edge particles chase the direction-aware baseline between the *current* rendered
            // boundary anchors. This is what turns a dragged card into a soft, lagging tether.
            let nodes = &self.nodes;
            for e in self.edges.iter_mut() {
                if !e.active {
                    continue;
                }
                let Some(a) = nodes.get(&e.from) else {
                    continue;
                };
                let Some(b) = nodes.get(&e.to) else { continue };
                let (from, to) =
                    rect_edge_anchors((a.pos.x, a.pos.y, a.w, a.h), (b.pos.x, b.pos.y, b.w, b.h));
                let (c1, c2) = edge_controls(from, to);
                for k in 0..e.points.len() {
                    let t = (k + 1) as f32 / (EDGE_PARTICLES + 1) as f32;
                    let base = cubic(from, c1, c2, to, t);
                    let p = &mut e.points[k];
                    let v = &mut e.vels[k];
                    let ax = (base.x - p.x) * EDGE_K - v.x * EDGE_C;
                    let ay = (base.y - p.y) * EDGE_K - v.y * EDGE_C;
                    v.x += ax * h;
                    v.y += ay * h;
                    p.x += v.x * h;
                    p.y += v.y * h;
                }
            }
        }
        // Retire settled edges individually. The graph can stay active for a moving branch
        // while hundreds of unrelated edges sit at their exact rest positions.
        let nodes = &self.nodes;
        for e in self.edges.iter_mut() {
            if !e.active {
                continue;
            }
            let (Some(a), Some(b)) = (nodes.get(&e.from), nodes.get(&e.to)) else {
                e.active = false;
                continue;
            };
            let (from, to) =
                rect_edge_anchors((a.pos.x, a.pos.y, a.w, a.h), (b.pos.x, b.pos.y, b.w, b.h));
            let (c1, c2) = edge_controls(from, to);
            let mut moving = false;
            for (k, p) in e.points.iter().enumerate() {
                let t = (k + 1) as f32 / (EDGE_PARTICLES + 1) as f32;
                let base = cubic(from, c1, c2, to, t);
                let v = e.vels[k];
                if (base.x - p.x).abs() > 0.08
                    || (base.y - p.y).abs() > 0.08
                    || v.x.abs() > 0.25
                    || v.y.abs() > 0.25
                {
                    moving = true;
                    break;
                }
            }
            if !moving {
                e.active = false;
            }
        }
        if self.still() {
            self.active = false;
            for e in &mut self.edges {
                e.active = false;
            }
        }
    }

    pub fn set_active_for_wake(&mut self) {
        self.active = true;
    }

    /// Layout changes keep every card's current position/velocity, then briefly use the lively
    /// under-damped spring so branches visibly swing through the new direction and settle.
    pub fn bounce_all(&mut self) {
        self.branch_queue.clear();
        self.branch_active = None;
        for node in self.nodes.values_mut() {
            node.spawn_delay = 0.0;
            node.sprouting = true;
            node.branch_anim = false;
        }
        for e in &mut self.edges {
            e.active = true;
        }
        self.active = true;
    }

    pub fn edge_active(&self, index: usize) -> bool {
        self.edges.get(index).is_some_and(|e| e.active)
    }
}

/// Soft inertial camera for panning and zooming the infinite canvas.
#[derive(Clone, Debug)]
pub struct CameraSpring {
    pub x: f32,
    pub y: f32,
    pub tx: f32,
    pub ty: f32,
    vx: f32,
    vy: f32,
    pub zoom: f32,
    pub tzoom: f32,
    vz: f32,
    active: bool,
}

impl CameraSpring {
    pub fn new(x: f32, y: f32, zoom: f32) -> Self {
        Self {
            x,
            y,
            tx: x,
            ty: y,
            vx: 0.0,
            vy: 0.0,
            zoom,
            tzoom: zoom,
            vz: 0.0,
            active: false,
        }
    }

    pub fn set_target(&mut self, x: f32, y: f32) {
        if (x - self.tx).abs() > 0.0001 || (y - self.ty).abs() > 0.0001 {
            self.tx = x;
            self.ty = y;
            self.active = true;
        }
    }

    pub fn pan_target_by(&mut self, dx: f32, dy: f32) {
        self.tx += dx;
        self.ty += dy;
        self.active = true;
    }

    pub fn set_zoom_target(&mut self, z: f32) {
        // Overview fitting may need a very small zoom to include a dense tidy/ring layout.
        let z = z.clamp(0.02, 2.0);
        if (z - self.tzoom).abs() > 0.0001 {
            self.tzoom = z;
            self.active = true;
        }
    }

    pub fn jump_to(&mut self, x: f32, y: f32, zoom: f32) {
        self.x = x;
        self.y = y;
        self.tx = x;
        self.ty = y;
        self.vx = 0.0;
        self.vy = 0.0;
        self.zoom = zoom;
        self.tzoom = zoom;
        self.vz = 0.0;
        self.active = false;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn step(&mut self, dt: f32) -> Vec2 {
        if !self.active {
            return Vec2::default();
        }
        let dt = dt.clamp(0.0, 0.05);
        let substeps = (dt / MAX_STEP).ceil().max(1.0) as usize;
        let h = dt / substeps as f32;
        let old = Vec2::new(self.x, self.y);
        let k = 78.0;
        let c = 13.0;
        let kz = 120.0;
        let cz = 15.5;
        for _ in 0..substeps {
            let ax = (self.tx - self.x) * k - self.vx * c;
            let ay = (self.ty - self.y) * k - self.vy * c;
            self.vx += ax * h;
            self.vy += ay * h;
            self.x += self.vx * h;
            self.y += self.vy * h;
            let az = (self.tzoom - self.zoom) * kz - self.vz * cz;
            self.vz += az * h;
            self.zoom += self.vz * h;
        }
        self.zoom = self.zoom.clamp(0.02, 2.0);
        if (self.x - self.tx).abs() < 0.02
            && (self.y - self.ty).abs() < 0.02
            && self.vx.abs() < 0.15
            && self.vy.abs() < 0.15
            && (self.zoom - self.tzoom).abs() < 0.0002
            && self.vz.abs() < 0.001
        {
            self.x = self.tx;
            self.y = self.ty;
            self.vx = 0.0;
            self.vy = 0.0;
            self.zoom = self.tzoom;
            self.vz = 0.0;
            self.active = false;
        }
        Vec2::new(self.x - old.x, self.y - old.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::folders::FolderTree;
    use crate::model::{AppItem, ItemKind};
    use crate::ui::layout::compute_layout;
    use crate::ui::theme::WARM;
    use crate::view::{build_view, ViewOptions};

    fn layout_with_one_app() -> Layout {
        let mut tree = FolderTree::default_tree();
        tree.set_expanded("cat01", true);
        let mut c = Catalog::new();
        c.insert_or_replace(AppItem {
            id: "app".into(),
            kind: ItemKind::Exe,
            name: "Demo".into(),
            folder_id: "cat01".into(),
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
        });
        let v = build_view(&c, &tree, &ViewOptions::default());
        compute_layout(&c, &tree, &v)
    }

    fn folder_layout_with_apps(expanded: bool) -> Layout {
        let mut tree = FolderTree::default_tree();
        tree.set_expanded("cat02", expanded);
        let mut c = Catalog::new();
        for (id, name) in [("a", "Alpha"), ("b", "Beta"), ("g", "Gamma")] {
            c.insert_or_replace(AppItem {
                id: id.into(),
                kind: ItemKind::Exe,
                name: name.into(),
                folder_id: "cat02".into(),
                target: format!(r"C:\{id}.exe"),
                args: String::new(),
                notes: String::new(),
                hidden: false,
                pinned: true,
                folder_locked: false,
                status: "normal".into(),
                version: String::new(),
                publisher: String::new(),
                source: "t".into(),
            });
        }
        let v = build_view(&c, &tree, &ViewOptions::default());
        compute_layout(&c, &tree, &v)
    }

    fn nested_folder_layout() -> (Layout, String) {
        let mut tree = FolderTree::default_tree();
        let nested_id = tree.create("cat02", "Nested").unwrap();
        let mut c = Catalog::new();
        c.insert_or_replace(AppItem {
            id: "deep".into(),
            kind: ItemKind::Exe,
            name: "Deep".into(),
            folder_id: nested_id.clone(),
            target: r"C:\deep.exe".into(),
            args: String::new(),
            notes: String::new(),
            hidden: false,
            pinned: true,
            folder_locked: false,
            status: "normal".into(),
            version: String::new(),
            publisher: String::new(),
            source: "t".into(),
        });
        let v = build_view(&c, &tree, &ViewOptions::default());
        (compute_layout(&c, &tree, &v), nested_id)
    }

    fn drag_progress(j: &Jelly, key: &str, origins: &[(String, Vec2)], dir: Vec2) -> f32 {
        let origin = origins
            .iter()
            .find(|(k, _)| k == key)
            .expect("drag origin")
            .1;
        let pos = j.node_pos(key).expect("visible node");
        (pos.x - origin.x) * dir.x + (pos.y - origin.y) * dir.y
    }

    fn assert_folder_drag_order(j: &Jelly, origins: &[(String, Vec2)], dir: Vec2, context: &str) {
        let parent = drag_progress(j, "cat02", origins, dir);
        let child_key = &origins[1].0;
        let leaf_key = &origins[2].0;
        let child = drag_progress(j, child_key, origins, dir);
        let leaf = drag_progress(j, leaf_key, origins, dir);
        assert!(
            child <= parent + 0.001,
            "{context}: child overtook parent, parent={parent}, child={child}"
        );
        assert!(
            leaf <= child + 0.001,
            "{context}: grandchild overtook child, child={child}, grandchild={leaf}"
        );
    }

    #[test]
    fn layout_switch_flies_from_live_positions_with_jelly_overshoot() {
        use crate::settings::{CanvasDirection as D, CanvasPreset, CanvasStyle as S};
        let mut tree = FolderTree::default_tree();
        tree.set_expanded("cat02", true);
        let mut c = Catalog::new();
        for id in ["a", "b", "g"] {
            c.insert_or_replace(AppItem {
                id: id.into(),
                kind: ItemKind::Exe,
                name: id.into(),
                folder_id: "cat02".into(),
                target: format!(r"C:\{id}.exe"),
                args: String::new(),
                notes: String::new(),
                hidden: false,
                pinned: true,
                folder_locked: false,
                status: "normal".into(),
                version: String::new(),
                publisher: String::new(),
                source: "t".into(),
            });
        }
        let v = build_view(&c, &tree, &ViewOptions::default());
        let right = crate::ui::layout::compute_layout_with_options(
            &c,
            &tree,
            &v,
            &std::collections::HashSet::new(),
            CanvasPreset::new(D::Right, S::Repel),
            &crate::layout::NodeSizes::default(),
        );
        let left = crate::ui::layout::compute_layout_with_options(
            &c,
            &tree,
            &v,
            &std::collections::HashSet::new(),
            CanvasPreset::new(D::Left, S::Repel),
            &crate::layout::NodeSizes::default(),
        );
        let mut j = Jelly::new(&right);
        let start = j.node_pos("a").unwrap();
        let target_node = left.node("a").unwrap();
        let target = Vec2::new(target_node.x, target_node.y);
        j.sync_layout(&left, true);
        let retained = j.node_pos("a").unwrap();
        assert!((retained.x - start.x).abs() < 0.001 && (retained.y - start.y).abs() < 0.001);
        j.bounce_all();
        let dx = target.x - start.x;
        let dy = target.y - start.y;
        let total = dx.hypot(dy).max(1.0);
        let (ux, uy) = (dx / total, dy / total);
        let mut max_progress = 0.0f32;
        let mut saw_midflight = false;
        for _ in 0..420 {
            j.step(1.0 / 60.0);
            let p = j.node_pos("a").unwrap();
            let progress = (p.x - start.x) * ux + (p.y - start.y) * uy;
            if progress > total * 0.04 && progress < total * 0.86 {
                saw_midflight = true;
            }
            max_progress = max_progress.max(progress);
            if !j.is_active() {
                break;
            }
        }
        assert!(saw_midflight, "layout change must not jump in one frame");
        assert!(
            max_progress > total + 0.8,
            "missing jelly overshoot: {max_progress} vs {total}"
        );
        assert!(max_progress < total * 1.45, "overshoot must stay gentle");
        let end = j.node_pos("a").unwrap();
        assert!((end.x - target.x).abs() < 0.1 && (end.y - target.y).abs() < 0.1);
        assert!(!j.is_active());
    }

    #[test]
    fn dragging_one_card_only_wakes_its_edges_and_they_retire_at_rest() {
        let layout = folder_layout_with_apps(true);
        let mut j = Jelly::new(&layout);
        assert!(j.edges.iter().all(|e| !e.active));
        let app = layout.node("a").unwrap();
        j.begin_drag(
            "a",
            Vec2::new(app.x + 80.0, app.y + 40.0),
            Vec2::new(10.0, 10.0),
        );
        let awake: Vec<usize> = j
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e.active)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            awake.len(),
            1,
            "only the dragged leaf's incident edge moves"
        );
        assert!(j.edges[awake[0]].from == "cat02" && j.edges[awake[0]].to == "a");
        j.end_drag();
        for _ in 0..500 {
            j.step(1.0 / 60.0);
            if !j.is_active() {
                break;
            }
        }
        assert!(!j.is_active());
        assert!(j.edges.iter().all(|e| !e.active));
        j.apply_pan_inertia(Vec2::new(24.0, 0.0), 1.0);
        assert!(
            j.edges.iter().all(|e| e.active),
            "pan inertia moves every node"
        );
        j.snap(&layout);
        assert!(j.edges.iter().all(|e| !e.active));
    }

    #[test]
    fn newly_expanded_children_are_hidden_then_pop_from_parent_with_overshoot_and_settle() {
        let old = folder_layout_with_apps(false);
        let expanded = folder_layout_with_apps(true);
        let parent0 = old.node("cat02").unwrap().clone();
        let mut j = Jelly::new(&old);
        j.sync_layout(&expanded, true);
        assert!(j.is_active());
        // New cards start centred on their parent, not on their final radial destinations.
        let center_parent = Vec2::new(parent0.x + parent0.w * 0.5, parent0.y + parent0.h * 0.5);
        for id in ["a", "b", "g"] {
            let n = j.nodes.get(id).unwrap();
            let cx = n.pos.x + n.w * 0.5;
            let cy = n.pos.y + n.h * 0.5;
            assert!((cx - center_parent.x).abs() < 0.01 && (cy - center_parent.y).abs() < 0.01);
            assert!(n.sprouting);
            let target = j.nodes[id].target;
            assert!((target.x - n.pos.x).abs() + (target.y - n.pos.y).abs() > 20.0);
        }
        // Staggered: first child may appear right away; later ones stay hidden and un-hittable.
        assert!(j.node_pos("a").is_some());
        assert!(j.node_pos("b").is_none());
        assert!(j.node_pos("g").is_none());
        assert!(!j.node_visible("g"));
        let g_edge = j.edges.iter().position(|e| e.to == "g").unwrap();
        assert!(
            j.edge_points(g_edge).is_empty(),
            "pending child must not draw an edge yet"
        );
        let a_edge = j.edges.iter().position(|e| e.to == "a").unwrap();
        assert!(j.edge_points(a_edge).len() >= EDGE_PARTICLES + 2);
        let start_a = j.node_pos("a").unwrap();
        let target_a = j.nodes["a"].target;
        let dx = target_a.x - start_a.x;
        let dy = target_a.y - start_a.y;
        let total = (dx * dx + dy * dy).sqrt().max(1.0);
        let (ux, uy) = (dx / total, dy / total);
        j.step(1.0 / 60.0);
        let after = j.node_pos("a").unwrap();
        let travelled = (after.x - start_a.x) * ux + (after.y - start_a.y) * uy;
        assert!(
            travelled > 0.1 && travelled < total,
            "first frame should be mid-flight, got {travelled}/{total}"
        );
        // After a couple of frames the second child has appeared; eventually all emerge.
        for _ in 0..4 {
            j.step(1.0 / 60.0);
        }
        assert!(j.node_pos("b").is_some());
        let mut max_progress = travelled;
        for _ in 0..420 {
            j.step(1.0 / 60.0);
            if let Some(p) = j.node_pos("a") {
                max_progress = max_progress.max((p.x - start_a.x) * ux + (p.y - start_a.y) * uy);
            }
            if !j.is_active() {
                break;
            }
        }
        assert!(max_progress > total + 1.0, "new card should visibly overshoot its target: max={max_progress}, target distance={total}");
        assert!(
            max_progress < total * 1.35,
            "pop should stay gentle, got overshoot {}",
            max_progress - total
        );
        assert!(j.node_visible("g"));
        assert!(
            !j.is_active(),
            "all sprouting nodes must settle and stop the timer"
        );
        for id in ["a", "b", "g"] {
            let n = &j.nodes[id];
            assert!(!n.sprouting);
            assert!((n.pos.x - n.target.x).abs() < 0.1 && (n.pos.y - n.target.y).abs() < 0.1);
        }
    }

    #[test]
    fn large_multi_branch_reveal_interleaves_branches_and_bounds_total_delay() {
        let mut layout = Layout {
            nodes: Vec::new(),
            index: HashMap::new(),
            edges: Vec::new(),
            min_x: 0.0,
            max_x: 0.0,
            min_y: 0.0,
            max_y: 0.0,
        };
        layout.nodes.push(crate::ui::layout::LayoutNode {
            key: ROOT.to_string(),
            kind: LayoutKind::Root,
            x: 500.0,
            y: 300.0,
            w: 184.0,
            h: 72.0,
            depth: 0,
            color_idx: 0,
            parent: None,
            item_index: None,
            folder_id: ROOT.to_string(),
            expanded: true,
        });
        for b in 0..8usize {
            let fid = format!("folder-{b}");
            layout.nodes.push(crate::ui::layout::LayoutNode {
                key: fid.clone(),
                kind: LayoutKind::Folder,
                x: 80.0 + b as f32 * 110.0,
                y: 120.0,
                w: 96.0,
                h: 40.0,
                depth: 1,
                color_idx: b,
                parent: Some(ROOT.to_string()),
                item_index: None,
                folder_id: fid.clone(),
                expanded: true,
            });
            for k in 0..20usize {
                layout.nodes.push(crate::ui::layout::LayoutNode {
                    key: format!("{fid}-app-{k:02}"),
                    kind: LayoutKind::App,
                    x: 80.0 + b as f32 * 110.0,
                    y: 180.0 + k as f32 * 18.0,
                    w: 90.0,
                    h: 16.0,
                    depth: 2,
                    color_idx: b,
                    parent: Some(fid.clone()),
                    item_index: Some(b * 20 + k),
                    folder_id: fid.clone(),
                    expanded: false,
                });
            }
        }
        for (i, n) in layout.nodes.iter().enumerate() {
            layout.index.insert(n.key.clone(), i);
        }
        // Old layout has the root and top folders only (no children visible yet).
        let mut old = layout.clone();
        old.nodes.retain(|n| n.depth <= 1);
        old.index = old
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.key.clone(), i))
            .collect();
        old.edges.clear();
        let mut j = Jelly::new(&old);
        j.sync_layout(&layout, true);

        let first_branch_second = j.nodes["folder-0-app-01"].spawn_delay;
        let last_branch_first = j.nodes["folder-7-app-00"].spawn_delay;
        assert!(
            first_branch_second > last_branch_first,
            "round-robin should emit one card per branch before repeating a branch"
        );
        let max_delay = j
            .nodes
            .values()
            .map(|n| n.spawn_delay)
            .fold(0.0f32, f32::max);
        assert!(max_delay <= 0.85, "unbounded emergence delay: {max_delay}");
        assert!(max_delay > 0.2, "large reveal should still be staggered");
        for _ in 0..600 {
            j.step(1.0 / 60.0);
            if !j.is_active() {
                break;
            }
        }
        assert!(!j.is_active());
        assert!(layout.nodes.iter().all(|n| j.node_visible(&n.key)));
    }

    #[test]
    fn snap_and_motionless_sync_materialise_pending_children_immediately() {
        let old = folder_layout_with_apps(false);
        let expanded = folder_layout_with_apps(true);
        let mut a = Jelly::new(&old);
        a.sync_layout(&expanded, true);
        assert!(a.node_pos("g").is_none());
        a.snap(&expanded);
        for id in ["a", "b", "g"] {
            let n = &a.nodes[id];
            assert!(!n.sprouting);
            assert_eq!(n.spawn_delay, 0.0);
            assert_eq!((n.pos.x, n.pos.y), (n.target.x, n.target.y));
        }
        assert!(!a.is_active());
        let mut b = Jelly::new(&old);
        b.sync_layout(&expanded, false);
        for id in ["a", "b", "g"] {
            assert!(b.node_visible(id));
            assert!(!b.nodes[id].sprouting);
        }
        assert!(!b.is_active());
    }

    #[test]
    fn smooth_camera_accepts_dense_fit_zoom_and_moves_gradually() {
        let mut cam = CameraSpring::new(500.0, 300.0, 0.95);
        cam.set_target(40.0, 70.0);
        cam.set_zoom_target(0.38);
        cam.step(1.0 / 60.0);
        assert!(
            cam.x < 500.0 && cam.x > 40.0,
            "camera must not teleport: {}",
            cam.x
        );
        assert!(
            cam.zoom < 0.95 && cam.zoom > 0.38,
            "zoom must ease: {}",
            cam.zoom
        );
        for _ in 0..360 {
            cam.step(1.0 / 60.0);
            if !cam.is_active() {
                break;
            }
        }
        assert!(!cam.is_active());
        assert!((cam.x - 40.0).abs() < 0.05 && (cam.y - 70.0).abs() < 0.05);
        assert!((cam.zoom - 0.38).abs() < 0.002);
    }

    #[test]
    fn dragged_node_follows_on_the_same_event_and_rebounds_with_soft_overshoot() {
        let l = layout_with_one_app();
        let rest = l.node("app").unwrap().x;
        let mut j = Jelly::new(&l);
        j.begin_drag("app", Vec2::new(rest + 200.0, 10.0), Vec2::new(10.0, 10.0));
        let dragged = j.node_pos("app").unwrap().x;
        assert!(
            (dragged - (rest + 190.0)).abs() < 0.001,
            "real card must be at the pointer immediately, before any timer tick; got {dragged}"
        );
        for _ in 0..20 {
            j.step(1.0 / 60.0);
        }
        assert!(
            (j.node_pos("app").unwrap().x - dragged).abs() < 0.001,
            "held card stays hard under pointer while edges wobble"
        );
        j.end_drag();
        let mut min_x = f32::INFINITY;
        let mut crossed = false;
        let mut pos_before = dragged;
        for _ in 0..240 {
            j.step(1.0 / 60.0);
            let x = j.node_pos("app").unwrap().x;
            min_x = min_x.min(x);
            if x < rest - 0.3 && pos_before >= rest - 0.3 {
                crossed = true;
            }
            pos_before = x;
            if !j.is_active() {
                break;
            }
        }
        assert!(crossed, "release must overshoot past rest slightly");
        assert!(
            rest - min_x < 25.0,
            "overshoot must stay gentle, got {}",
            rest - min_x
        );
        assert!(!j.is_active(), "simulation must stop after settling");
        assert!((j.node_pos("app").unwrap().x - rest).abs() < 0.1);
    }

    #[test]
    fn folder_drag_pulls_descendants_through_the_spring_chain_not_rigidly() {
        let (l, nested_id) = nested_folder_layout();
        let folder0 = l.node("cat02").unwrap().clone();
        let nested0 = l.node(&nested_id).unwrap().clone();
        let deep0 = l.node("deep").unwrap().clone();
        let origins = vec![
            ("cat02".into(), Vec2::new(folder0.x, folder0.y)),
            (nested_id.clone(), Vec2::new(nested0.x, nested0.y)),
            ("deep".into(), Vec2::new(deep0.x, deep0.y)),
        ];
        let mut j = Jelly::new(&l);
        let pointer = Vec2::new(folder0.x + 50.0 + 180.0, folder0.y + 25.0 + 70.0);
        let grab = Vec2::new(50.0, 25.0);
        j.begin_drag_group(
            &["cat02".into(), nested_id.clone(), "deep".into()],
            pointer,
            grab,
        );
        let folder1 = j.node_pos("cat02").unwrap();
        let nested1 = j.node_pos(&nested_id).unwrap();
        let deep1 = j.node_pos("deep").unwrap();
        assert!((folder1.x - (folder0.x + 180.0)).abs() < 0.01);
        assert!((nested1.x - nested0.x).abs() < 0.001 && (deep1.x - deep0.x).abs() < 0.001);

        j.step(1.0 / 60.0);
        let nested2 = j.node_pos(&nested_id).unwrap();
        let deep2 = j.node_pos("deep").unwrap();
        let nested_move = (nested2.x - nested0.x).abs();
        let deep_move = (deep2.x - deep0.x).abs();
        assert!(
            nested_move > 0.01 && nested_move < 180.0 * 0.5,
            "child should lag and accelerate, moved {nested_move}"
        );
        assert!(
            deep_move < nested_move,
            "grandchild must be pulled by the lagging child, deep={deep_move} child={nested_move}"
        );
        assert!(j.nodes[&nested_id].vel.x.abs() > 0.0);
        for _ in 0..12 {
            j.step(1.0 / 60.0);
        }
        let nested3 = j.node_pos(&nested_id).unwrap();
        assert!(
            (nested3.x - nested0.x).abs() > nested_move,
            "child keeps accelerating under the stretched spring"
        );
        assert!((j.node_pos("cat02").unwrap().x - folder1.x).abs() < 0.001);
        for frame in 0..120 {
            j.step(1.0 / 60.0);
            assert_folder_drag_order(
                &j,
                &origins,
                Vec2::new(1.0, 0.0),
                &format!("held direct drag frame {frame}"),
            );
        }

        j.end_drag();
        for _ in 0..700 {
            j.step(1.0 / 60.0);
            if !j.is_active() {
                break;
            }
        }
        assert!(!j.is_active());
        for (key, original) in [
            ("cat02", &folder0),
            (nested_id.as_str(), &nested0),
            ("deep", &deep0),
        ] {
            let back = j.node_pos(key).unwrap();
            assert!(
                (back.x - original.x).abs() < 0.15,
                "{key} x {}",
                back.x - original.x
            );
            assert!(
                (back.y - original.y).abs() < 0.15,
                "{key} y {}",
                back.y - original.y
            );
        }
    }

    #[test]
    fn folder_drag_keeps_hierarchy_order_in_every_direction() {
        let (layout, nested_id) = nested_folder_layout();
        let keys = vec!["cat02".into(), nested_id.clone(), "deep".into()];
        let grab = Vec2::new(50.0, 25.0);
        for direction in [
            Vec2::new(1.0, 0.0),
            Vec2::new(-1.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, 1.0),
        ] {
            let length = direction.x.hypot(direction.y);
            let dir = Vec2::new(direction.x / length, direction.y / length);
            let mut j = Jelly::new(&layout);
            let anchor_rest = j.node_pos("cat02").unwrap();
            let origins: Vec<(String, Vec2)> = keys
                .iter()
                .map(|key| (key.clone(), j.node_pos(key).unwrap()))
                .collect();
            let pointer_start = Vec2::new(anchor_rest.x + grab.x, anchor_rest.y + grab.y);
            j.begin_drag_group(&keys, pointer_start, grab);
            assert_folder_drag_order(&j, &origins, dir, &format!("{dir:?} begin"));

            let total = 180.0;
            let ramp_frames = 36;
            for frame in 1..=ramp_frames {
                let distance = total * frame as f32 / ramp_frames as f32;
                let pointer = Vec2::new(
                    pointer_start.x + dir.x * distance,
                    pointer_start.y + dir.y * distance,
                );
                j.update_drag(pointer, grab);
                if frame == 1 {
                    let parent = drag_progress(&j, "cat02", &origins, dir);
                    let child = drag_progress(&j, &nested_id, &origins, dir);
                    let leaf = drag_progress(&j, "deep", &origins, dir);
                    assert!(parent > 0.01, "{dir:?}: anchor did not move first");
                    assert!(
                        child.abs() < 0.001 && leaf.abs() < 0.001,
                        "{dir:?}: descendants moved before their parent"
                    );
                }
                assert_folder_drag_order(&j, &origins, dir, &format!("{dir:?} input {frame}"));
                j.step(1.0 / 60.0);
                assert_folder_drag_order(&j, &origins, dir, &format!("{dir:?} step {frame}"));
            }
            for frame in 0..180 {
                j.step(1.0 / 60.0);
                assert_folder_drag_order(&j, &origins, dir, &format!("{dir:?} hold {frame}"));
            }
            assert!(drag_progress(&j, &nested_id, &origins, dir) > 1.0);
            assert!(drag_progress(&j, "deep", &origins, dir) > 0.1);

            j.end_drag();
            for _ in 0..1000 {
                j.step(1.0 / 60.0);
                if !j.is_active() {
                    break;
                }
            }
            assert!(!j.is_active(), "{dir:?}: release did not settle");
            for (key, origin) in &origins {
                let back = j.node_pos(key).unwrap();
                assert!(
                    (back.x - origin.x).abs() < 0.15 && (back.y - origin.y).abs() < 0.15,
                    "{dir:?}: {key} did not return to {origin:?}, got {back:?}"
                );
            }
        }
    }

    #[test]
    fn folder_drag_then_layout_sync_reaches_new_targets_without_stale_links() {
        let (layout, nested_id) = nested_folder_layout();
        let keys = vec!["cat02".into(), nested_id, "deep".into()];
        let grab = Vec2::new(50.0, 25.0);
        let mut j = Jelly::new(&layout);
        let anchor = j.node_pos("cat02").unwrap();
        let pointer_start = Vec2::new(anchor.x + grab.x, anchor.y + grab.y);
        j.begin_drag_group(&keys, pointer_start, grab);
        j.update_drag(
            Vec2::new(pointer_start.x + 160.0, pointer_start.y + 80.0),
            grab,
        );
        for _ in 0..40 {
            j.step(1.0 / 60.0);
        }
        j.end_drag();
        assert!(j.drag_links.is_empty());

        let mut new_layout = layout.clone();
        for node in &mut new_layout.nodes {
            node.x += 260.0;
            node.y -= 90.0;
        }
        j.sync_layout(&new_layout, true);
        for _ in 0..1000 {
            j.step(1.0 / 60.0);
            if !j.is_active() {
                break;
            }
        }
        assert!(!j.is_active(), "new layout did not settle");
        for node in &new_layout.nodes {
            let pos = j.node_pos(&node.key).unwrap();
            assert!(
                (pos.x - node.x).abs() < 0.1 && (pos.y - node.y).abs() < 0.1,
                "{} missed synced target ({}, {}), got ({}, {})",
                node.key,
                node.x,
                node.y,
                pos.x,
                pos.y
            );
        }
        assert!(j.drag_links.is_empty());
    }

    #[test]
    fn directional_edge_anchors_sit_on_card_boundaries() {
        let parent = (0.0, 0.0, 180.0, 72.0);
        for child in [
            (500.0, -260.0, 224.0, 36.0),
            (600.0, 320.0, 228.0, 52.0),
            (520.0, 30.0, 224.0, 36.0),
        ] {
            let (a, b) = rect_edge_anchors(parent, child);
            let on_boundary = |p: Vec2, r: (f32, f32, f32, f32)| {
                let on_x = (p.x - r.0).abs() < 0.01 || (p.x - (r.0 + r.2)).abs() < 0.01;
                let on_y = (p.y - r.1).abs() < 0.01 || (p.y - (r.1 + r.3)).abs() < 0.01;
                p.x >= r.0 - 0.01
                    && p.x <= r.0 + r.2 + 0.01
                    && p.y >= r.1 - 0.01
                    && p.y <= r.1 + r.3 + 0.01
                    && (on_x || on_y)
            };
            assert!(
                on_boundary(a, parent),
                "parent anchor {a:?} not on boundary"
            );
            assert!(on_boundary(b, child), "child anchor {b:?} not on boundary");
        }
    }

    #[test]
    fn cancel_drag_returns_to_same_rest() {
        let l = layout_with_one_app();
        let rest = l.nodes.iter().find(|n| n.key == "app").unwrap().clone();
        let mut j = Jelly::new(&l);
        j.begin_drag(
            "app",
            Vec2::new(rest.x + 150.0, rest.y + 80.0),
            Vec2::new(0.0, 0.0),
        );
        for _ in 0..15 {
            j.step(1.0 / 60.0);
        }
        j.end_drag();
        for _ in 0..300 {
            j.step(1.0 / 60.0);
            if !j.is_active() {
                break;
            }
        }
        let p = j.node_pos("app").unwrap();
        assert!((p.x - rest.x).abs() < 0.1 && (p.y - rest.y).abs() < 0.1);
    }

    #[test]
    fn frame_rate_independence_and_energy_decay() {
        let l = layout_with_one_app();
        let mut a = Jelly::new(&l);
        let mut b = Jelly::new(&l);
        for j in [&mut a, &mut b] {
            j.begin_drag(
                "app",
                Vec2::new(l.node("app").unwrap().x + 160.0, 20.0),
                Vec2::new(0.0, 0.0),
            );
            for _ in 0..12 {
                j.step(1.0 / 60.0);
            }
            j.end_drag();
        }
        for _ in 0..30 {
            a.step(1.0 / 60.0);
        }
        for _ in 0..120 {
            b.step(1.0 / 240.0);
        }
        let pa = a.node_pos("app").unwrap();
        let pb = b.node_pos("app").unwrap();
        assert!(
            (pa.x - pb.x).abs() < 1.2,
            "60Hz vs 240Hz diverged: {} vs {}",
            pa.x,
            pb.x
        );
        for _ in 0..120 {
            a.step(1.0 / 60.0);
        }
        let err = (a.node_pos("app").unwrap().x - l.node("app").unwrap().x).abs();
        assert!(err < 0.15);
        let _ = WARM;
    }

    #[test]
    fn edge_particles_lag_when_endpoint_is_pulled_and_settle() {
        let l = layout_with_one_app();
        let mut j = Jelly::new(&l);
        let before: Vec<Vec2> = j.edges.iter().flat_map(|e| e.points.clone()).collect();
        j.begin_drag(
            "app",
            Vec2::new(l.node("app").unwrap().x - 120.0, 250.0),
            Vec2::new(0.0, 0.0),
        );
        for _ in 0..18 {
            j.step(1.0 / 60.0);
        }
        let max_move = j
            .edges
            .iter()
            .flat_map(|e| e.points.iter())
            .zip(before.iter())
            .map(|(a, b)| ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt())
            .fold(0.0f32, f32::max);
        assert!(max_move > 1.0, "line should bend when endpoint moves");
        // At least one particle should still be off the baseline during the pull.
        let e = j.edges.iter().find(|e| e.to == "app").expect("app edge");
        let a = j.nodes.get(&e.from).unwrap();
        let b = j.nodes.get(&e.to).unwrap();
        let (from, to) =
            rect_edge_anchors((a.pos.x, a.pos.y, a.w, a.h), (b.pos.x, b.pos.y, b.w, b.h));
        let mut max_lag = 0.0f32;
        for (k, p) in e.points.iter().enumerate() {
            let t = (k + 1) as f32 / (EDGE_PARTICLES + 1) as f32;
            let base = edge_baseline_at(from, to, t);
            max_lag = max_lag.max(((p.x - base.x).powi(2) + (p.y - base.y).powi(2)).sqrt());
        }
        assert!(
            max_lag > 0.05,
            "internal spring points should lag baseline, got {max_lag}"
        );
        j.end_drag();
        for _ in 0..360 {
            j.step(1.0 / 60.0);
            if !j.is_active() {
                break;
            }
        }
        assert!(!j.is_active());
    }

    #[test]
    fn pan_inertia_offsets_nodes_then_springs_back() {
        let l = layout_with_one_app();
        let rest = l.node("app").unwrap().clone();
        let mut j = Jelly::new(&l);
        j.apply_pan_inertia(Vec2::new(120.0, 0.0), 1.0);
        j.active = true;
        j.step(1.0 / 60.0);
        let moved = j.node_pos("app").unwrap().x;
        assert!(moved < rest.x - 0.01, "node should lag opposite to pan");
        assert!(rest.x - moved < 15.0, "sway should stay subtle");
        for _ in 0..300 {
            j.step(1.0 / 60.0);
            if !j.is_active() {
                break;
            }
        }
        assert!(!j.is_active());
        assert!((j.node_pos("app").unwrap().x - rest.x).abs() < 0.1);
    }

    #[test]
    fn camera_spring_is_soft_and_settles() {
        let mut cam = CameraSpring::new(0.0, 0.0, 1.0);
        cam.pan_target_by(200.0, -80.0);
        let mut max_x = 0.0f32;
        let mut crossed = false;
        let mut prev = 0.0;
        for _ in 0..240 {
            cam.step(1.0 / 60.0);
            max_x = max_x.max(cam.x);
            if cam.x > 200.5 {
                crossed = true;
            }
            prev = cam.x;
            if !cam.is_active() {
                break;
            }
        }
        let _ = prev;
        assert!(crossed, "camera should overshoot slightly");
        assert!(
            max_x < 230.0,
            "camera overshoot must be gentle, got {max_x}"
        );
        assert!(!cam.is_active());
        assert!((cam.x - 200.0).abs() < 0.05 && (cam.y + 80.0).abs() < 0.05);
        cam.set_zoom_target(1.5);
        for _ in 0..240 {
            cam.step(1.0 / 60.0);
            if !cam.is_active() {
                break;
            }
        }
        assert!((cam.zoom - 1.5).abs() < 0.001);
    }

    #[test]
    fn folder_drag_reversal_and_zero_crossing_start_new_ordered_phase_without_snapback() {
        let (layout, nested_id) = nested_folder_layout();
        let keys = vec!["cat02".into(), nested_id.clone(), "deep".into()];
        let grab = Vec2::new(50.0, 25.0);
        for reverse in [Vec2::new(-1.0, 0.0), Vec2::new(-1.0, -1.0)] {
            let mut j = Jelly::new(&layout);
            let rest = keys
                .iter()
                .map(|k| (k.clone(), j.node_pos(k).unwrap()))
                .collect::<Vec<_>>();
            let start = Vec2::new(rest[0].1.x + grab.x, rest[0].1.y + grab.y);
            j.begin_drag_group(&keys, start, grab);
            let forward = Vec2::new(1.0, if reverse.y == 0.0 { 0.0 } else { 1.0 });
            for i in 1..=36 {
                let d = 180.0 * i as f32 / 36.0;
                j.update_drag(
                    Vec2::new(start.x + forward.x * d, start.y + forward.y * d),
                    grab,
                );
                j.step(1.0 / 60.0);
                assert_folder_drag_order(&j, &rest, forward, "outward");
            }
            // Reverse from the stretched pose. Progress is measured from this turning pose.
            let turn = keys
                .iter()
                .map(|k| (k.clone(), j.node_pos(k).unwrap()))
                .collect::<Vec<_>>();
            let len = reverse.x.hypot(reverse.y);
            let dir = Vec2::new(reverse.x / len, reverse.y / len);
            for i in 1..=48 {
                let d = 210.0 * i as f32 / 48.0;
                j.update_drag(
                    Vec2::new(
                        start.x + forward.x * 180.0 + dir.x * d,
                        start.y + forward.y * 180.0 + dir.y * d,
                    ),
                    grab,
                );
                j.step(1.0 / 60.0);
                assert_folder_drag_order(&j, &turn, dir, &format!("reverse {reverse:?} frame {i}"));
            }
        }
    }

    #[test]
    fn folder_drag_jitter_and_coalesced_variable_dt_stay_bounded() {
        let (layout, nested_id) = nested_folder_layout();
        let keys = vec!["cat02".into(), nested_id.clone(), "deep".into()];
        let grab = Vec2::new(50.0, 25.0);
        let diag = Vec2::new(
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        );
        for (dt, update_every) in [
            (1.0 / 30.0, 1usize),
            (1.0 / 60.0, 1),
            (1.0 / 120.0, 2),
            (0.05, 3),
        ] {
            let mut j = Jelly::new(&layout);
            let start = Vec2::new(
                j.node_pos("cat02").unwrap().x + grab.x,
                j.node_pos("cat02").unwrap().y + grab.y,
            );
            j.begin_drag_group(&keys, start, grab);
            let mut previous: Vec<Vec2> = keys.iter().map(|k| j.node_pos(k).unwrap()).collect();
            let mut max_step = 0.0f32;
            for tick in 1..=90 {
                let d = 180.0 * tick.min(60) as f32 / 60.0;
                let wobble = if tick > 40 {
                    ((tick % 4) as f32 - 1.5) * 4.0
                } else {
                    0.0
                };
                if tick % update_every == 0 {
                    j.update_drag(
                        Vec2::new(start.x + diag.x * d + wobble, start.y + diag.y * d - wobble),
                        grab,
                    );
                }
                j.step(dt);
                for (i, key) in keys.iter().enumerate() {
                    let now = j.node_pos(key).unwrap();
                    max_step = max_step.max((now.x - previous[i].x).hypot(now.y - previous[i].y));
                    previous[i] = now;
                }
            }
            assert!(
                max_step < 90.0,
                "dt={dt}, update={update_every}: discontinuous drag step {max_step}"
            );
            // Reverse back through the stretch origin with the same irregular frame clock.
            for tick in 1..=180 {
                let d = 180.0 - 380.0 * tick as f32 / 180.0;
                let wobble = if tick > 100 {
                    ((tick % 3) as f32 - 1.0) * 3.0
                } else {
                    0.0
                };
                if tick % update_every == 0 {
                    j.update_drag(
                        Vec2::new(start.x + diag.x * d + wobble, start.y + diag.y * d - wobble),
                        grab,
                    );
                }
                j.step(dt);
                for (i, key) in keys.iter().enumerate() {
                    let now = j.node_pos(key).unwrap();
                    max_step = max_step.max((now.x - previous[i].x).hypot(now.y - previous[i].y));
                    previous[i] = now;
                }
            }
            assert!(max_step < 100.0, "dt={dt}: reversal snapback {max_step}");
            j.end_drag();
            for _ in 0..400 {
                j.step(dt);
                if !j.is_active() {
                    break;
                }
            }
            assert!(!j.is_active(), "dt={dt}: did not settle");
        }
    }

    fn branch_games_layout(expanded: bool) -> Layout {
        let tree = FolderTree::default_tree();
        let mut c = Catalog::new();
        for i in 0..27 {
            c.insert_or_replace(AppItem {
                id: format!("g{i:02}"),
                kind: ItemKind::Exe,
                name: format!("Game {i:02}"),
                folder_id: "cat06".into(),
                target: format!(r"C:\games\g{i:02}.exe"),
                args: String::new(),
                notes: String::new(),
                hidden: false,
                pinned: true,
                folder_locked: false,
                status: "normal".into(),
                version: String::new(),
                publisher: String::new(),
                source: "test".into(),
            });
        }
        let v = build_view(&c, &tree, &ViewOptions::default());
        let collapsed = if expanded {
            std::collections::HashSet::new()
        } else {
            tree.folders
                .iter()
                .filter(|f| !f.id.is_empty())
                .map(|f| f.id.clone())
                .collect()
        };
        crate::ui::branch::compute_branch_layout(
            &c,
            &tree,
            &v,
            &collapsed,
            crate::settings::CanvasPreset::new(
                crate::settings::CanvasDirection::Center,
                crate::settings::CanvasStyle::Repel,
            ),
            &crate::layout::NodeSizes::default(),
        )
    }

    #[test]
    fn branch_tree_entrance_queue_never_overlaps_any_visible_pair_on_any_frame() {
        let old = branch_games_layout(false);
        let expanded = branch_games_layout(true);
        let mut j = Jelly::new(&old);
        j.sync_layout_branch(&expanded, true);
        assert!(j.is_active());
        assert_eq!(
            j.branch_queue.len() + usize::from(j.branch_active.is_some()),
            27
        );
        let mut visible_max = 0usize;
        for frame in 0..4000 {
            j.step(1.0 / 240.0);
            let visible: Vec<(&String, crate::ui::physics::Vec2)> = expanded
                .nodes
                .iter()
                .filter_map(|n| j.node_pos(&n.key).map(|p| (&n.key, p)))
                .collect();
            visible_max = visible_max.max(visible.len());
            for (i, (ka, pa)) in visible.iter().enumerate() {
                let a = expanded.node(ka).unwrap();
                for (kb, pb) in visible.iter().skip(i + 1) {
                    let b = expanded.node(kb).unwrap();
                    let overlap = pa.x < pb.x + b.w - 0.001
                        && pa.x + a.w > pb.x + 0.001
                        && pa.y < pb.y + b.h - 0.001
                        && pa.y + a.h > pb.y + 0.001;
                    assert!(
                        !overlap,
                        "frame {frame}: {} overlaps {} at ({}, {}) / ({}, {})",
                        ka, kb, pa.x, pa.y, pb.x, pb.y
                    );
                }
            }
            if !j.is_active() {
                break;
            }
        }
        assert!(!j.is_active(), "branch entrance queue did not settle");
        assert!(visible_max >= 15);
        for n in &expanded.nodes {
            let p = j.node_pos(&n.key).unwrap();
            assert!((p.x - n.x).abs() < 0.001 && (p.y - n.y).abs() < 0.001);
        }
        let mut off = Jelly::new(&old);
        off.sync_layout_branch(&expanded, false);
        off.snap(&expanded);
        for n in &expanded.nodes {
            let p = off.node_pos(&n.key).unwrap();
            assert_eq!((p.x, p.y), (n.x, n.y));
            let q = j.node_pos(&n.key).unwrap();
            assert!((p.x - q.x).abs() < 0.001 && (p.y - q.y).abs() < 0.001);
        }
    }
}
