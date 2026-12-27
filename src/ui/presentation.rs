//! Presentation pass for the approved two-wing overview. Physics and rendering both work from
//! these real node rectangles; only the resting coordinates of a fully gathered overview are set.
use crate::folders::ROOT;
use crate::settings::{CanvasDirection, CanvasMode, CanvasPreset, CanvasStyle, ViewMode};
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

fn qualifies(layout: &Layout, view: ViewMode, mode: CanvasMode, preset: CanvasPreset) -> bool {
    view == ViewMode::Canvas
        && mode == CanvasMode::Life
        && preset == CanvasPreset::new(CanvasDirection::Center, CanvasStyle::Repel)
        && layout.nodes.len() == 11
        && layout.nodes[0].key == ROOT
        && layout.nodes[0].kind == LayoutKind::Root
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

/// The first run's 10 gathered categories sit as two wings around the ink seal. Any expanded
/// branch, search, manual arrangement, side preset or differently shaped tree is left alone.
pub fn apply(
    layout: &mut Layout,
    view: ViewMode,
    mode: CanvasMode,
    preset: CanvasPreset,
    manual: bool,
    searching: bool,
) -> bool {
    if manual || searching || !qualifies(layout, view, mode, preset) {
        return false;
    }
    let (x, y, w, h) = ROOT_RECT;
    layout.nodes[0].x = x;
    layout.nodes[0].y = y;
    layout.nodes[0].w = w;
    layout.nodes[0].h = h;
    for (i, node) in layout.nodes.iter_mut().skip(1).enumerate() {
        let (x, y) = if i < 5 {
            (LEFT_X, LEFT_TOPS[i])
        } else {
            (RIGHT_X, RIGHT_TOPS[i - 5])
        };
        node.x = x;
        node.y = y;
        node.w = CARD_W;
        node.h = CARD_H;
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

/// At the base 1240×760 size the design coordinates map 1:1. Larger windows keep the
/// composition at its authored size and centre it in the client area.
pub fn camera(w: f32, h: f32) -> (f32, f32, f32) {
    ((w - STAGE_W) * 0.5, (h - STAGE_H) * 0.5, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn camera_is_one_to_one_on_the_design_stage_and_centres_larger_clients() {
        assert_eq!(camera(1240.0, 760.0), (0.0, 0.0, 1.0));
        assert_eq!(camera(1400.0, 800.0), (80.0, 20.0, 1.0));
    }
}
