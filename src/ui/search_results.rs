//! Screen-space geometry for the transient unified search-results paper leaf.

pub const SHEET_TOP: f32 = 108.0;
pub const SHEET_BOTTOM_MARGIN: f32 = 14.0;
pub const STATUS_H: f32 = 32.0;
pub const SIDE_MARGIN: f32 = 40.0;
pub const MAX_SHEET_WIDTH: f32 = 900.0;
pub const HEADER_H: f32 = 82.0;
pub const ROW_H: f32 = 52.0;
pub const ROW_SIDE_PAD: f32 = 18.0;
pub const ROWS_BOTTOM_PAD: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetGeometry {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub rows_top: f32,
    pub rows_bottom: f32,
}

impl SheetGeometry {
    pub fn rows_height(&self) -> f32 {
        (self.rows_bottom - self.rows_top).max(0.0)
    }

    pub fn row_rect(&self, rank: usize, scroll: f32) -> (f32, f32, f32, f32) {
        (
            self.x + ROW_SIDE_PAD,
            self.rows_top + rank as f32 * ROW_H - scroll,
            (self.w - ROW_SIDE_PAD * 2.0).max(1.0),
            ROW_H,
        )
    }
}

pub fn sheet(w: f32, h: f32) -> SheetGeometry {
    let bottom = (h - STATUS_H - SHEET_BOTTOM_MARGIN).max(SHEET_TOP + 180.0);
    let available_w = (w - SIDE_MARGIN * 2.0).max(240.0);
    let width = MAX_SHEET_WIDTH.min(available_w);
    let x = (w - width) * 0.5;
    let height = (bottom - SHEET_TOP).max(180.0);
    SheetGeometry {
        x,
        y: SHEET_TOP,
        w: width,
        h: height,
        rows_top: SHEET_TOP + HEADER_H,
        rows_bottom: SHEET_TOP + height - ROWS_BOTTOM_PAD,
    }
}

pub fn max_scroll(row_count: usize, viewport_height: f32) -> f32 {
    (row_count as f32 * ROW_H - viewport_height.max(0.0)).max(0.0)
}

pub fn reveal_scroll(
    index: usize,
    row_count: usize,
    viewport_height: f32,
    current: f32,
) -> f32 {
    let view = viewport_height.max(1.0);
    let limit = max_scroll(row_count, view);
    let mut scroll = current.clamp(0.0, limit);
    let top = index as f32 * ROW_H;
    let bottom = top + ROW_H;
    if top < scroll {
        scroll = top;
    } else if bottom > scroll + view {
        scroll = bottom - view;
    }
    scroll.clamp(0.0, limit)
}

pub fn scroll_by_rows(
    current: f32,
    delta_rows: f32,
    row_count: usize,
    viewport_height: f32,
) -> f32 {
    let limit = max_scroll(row_count, viewport_height);
    (current - delta_rows * ROW_H).clamp(0.0, limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_geometry_centres_a_readable_paper_page() {
        let g = sheet(1260.0, 760.0);
        assert_eq!(g.x, 180.0);
        assert_eq!(g.y, SHEET_TOP);
        assert_eq!(g.w, MAX_SHEET_WIDTH);
        assert_eq!(g.h, 760.0 - STATUS_H - SHEET_BOTTOM_MARGIN - SHEET_TOP);
        assert_eq!(g.rows_top, SHEET_TOP + HEADER_H);
        assert_eq!(g.rows_bottom, g.y + g.h - ROWS_BOTTOM_PAD);
        assert!(g.rows_height() > ROW_H * 9.0);
        let narrow = sheet(600.0, 520.0);
        assert!(narrow.x >= 0.0);
        assert!(narrow.x + narrow.w <= 600.0);
        assert!(narrow.rows_height() > 0.0);
    }

    #[test]
    fn row_rects_scroll_and_reveal_selected_result() {
        let g = sheet(1260.0, 760.0);
        let visible = g.rows_height();
        assert_eq!(g.row_rect(0, 0.0).1, g.rows_top);
        assert_eq!(g.row_rect(3, 0.0).1, g.rows_top + ROW_H * 3.0);
        let max_s = max_scroll(20, visible);
        assert!(max_s > 0.0);
        assert_eq!(max_scroll(3, visible), 0.0);
        let revealed = reveal_scroll(12, 20, visible, 0.0);
        assert!(revealed > 0.0);
        let row_top = 12.0 * ROW_H;
        let row_bottom = row_top + ROW_H;
        assert!(row_top >= revealed - 0.01);
        assert!(row_bottom <= revealed + visible + 0.01);
        assert_eq!(reveal_scroll(0, 20, visible, revealed), 0.0);
        assert_eq!(scroll_by_rows(100.0, 1.0, 20, visible), 100.0 - ROW_H);
        assert_eq!(scroll_by_rows(100.0, -1.0, 20, visible), 100.0 + ROW_H);
        assert_eq!(scroll_by_rows(0.0, 1.0, 20, visible), 0.0);
        assert_eq!(scroll_by_rows(max_s, 1.0, 20, visible), max_s - ROW_H);
        assert_eq!(scroll_by_rows(max_s, -1.0, 20, visible), max_s);
        assert_eq!(scroll_by_rows(max_s + 50.0, 0.0, 20, visible), max_s);
    }
}
