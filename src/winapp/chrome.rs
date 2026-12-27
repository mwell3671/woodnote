//! Layout maths for the window chrome. Pure functions only, so spacing rules can be tested
//! without a window.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }
}

pub const BAR_H: f32 = 56.0;
pub const BAR_PAD: f32 = 20.0;
const ROW_Y: f32 = 13.0;
const ROW_H: f32 = 30.0;
const SEAL: f32 = 27.0;
const WINDOW_BUTTON_W: f32 = 30.0;
const WINDOW_PAD_RIGHT: f32 = 18.0;
const ACTION_GAP: f32 = 8.0;
const SEARCH_MIN: f32 = 180.0;

#[derive(Clone, Copy, Debug)]
pub struct ToolbarLayout {
    pub seal: Rect,
    pub wordmark: Rect,
    pub tabs: [Rect; 2],
    /// Life / edit segmented control; absent in the outline view.
    pub segment: Option<Rect>,
    pub search: Rect,
    pub refresh: Rect,
    pub create: Rect,
    pub more: Rect,
    pub window: [Rect; 3],
}

/// Widths of the labels the toolbar draws. Bold widths are used for both states of a control
/// so selecting a tab never moves its neighbours.
#[derive(Clone, Copy, Debug, Default)]
pub struct LabelWidths {
    pub wordmark: f32,
    pub tab_outline: f32,
    pub tab_canvas: f32,
    pub mode_life: f32,
    pub mode_edit: f32,
    pub refresh: f32,
    pub create: f32,
    pub more: f32,
}

pub fn toolbar_layout(w: f32, canvas: bool, labels: LabelWidths) -> ToolbarLayout {
    let row = |x: f32, width: f32| Rect::new(x, ROW_Y, width, ROW_H);
    let seal = Rect::new(BAR_PAD, (BAR_H - SEAL) * 0.5, SEAL, SEAL);
    let wordmark = row(seal.right() + 10.0, labels.wordmark);

    // The tabs fill the bar height so their active cinnabar underline can sit 10px above
    // the bottom rule. Brand margin 24px, views gap 2px, then 16px to the next group.
    let tabs_x = wordmark.right() + 24.0;
    let tab_outline = Rect::new(tabs_x, 0.0, labels.tab_outline + 22.0, BAR_H);
    let tab_canvas = Rect::new(
        tab_outline.right() + 2.0,
        0.0,
        labels.tab_canvas + 22.0,
        BAR_H,
    );
    let tabs = [tab_outline, tab_canvas];

    // Outlined pill switch: 1.5px rule, 2px inner padding, 23px pills, 13px side padding.
    let segment = canvas.then(|| {
        let width = labels.mode_life + labels.mode_edit + 2.0 * 26.0 + 7.0;
        Rect::new(tab_canvas.right() + 16.0, ROW_Y, width, ROW_H)
    });

    // Actions are laid out from the right edge inward, every child separated by 8px.
    let close = Rect::new(
        w - WINDOW_PAD_RIGHT - WINDOW_BUTTON_W,
        ROW_Y,
        WINDOW_BUTTON_W,
        ROW_H,
    );
    let maximize = Rect::new(
        close.x - ACTION_GAP - WINDOW_BUTTON_W,
        ROW_Y,
        WINDOW_BUTTON_W,
        ROW_H,
    );
    let minimize = Rect::new(
        maximize.x - ACTION_GAP - WINDOW_BUTTON_W,
        ROW_Y,
        WINDOW_BUTTON_W,
        ROW_H,
    );
    let window = [minimize, maximize, close];
    // The 1px separator plus its 4px/2px margins occupies 7px in the flex row.
    let sep_box_x = minimize.x - ACTION_GAP - 7.0;
    let more_width = 35.6 + labels.more;
    let more = Rect::new(
        sep_box_x - ACTION_GAP - more_width,
        ROW_Y,
        more_width,
        ROW_H,
    );
    let create_width = 45.6 + labels.create;
    let create = row(more.x - ACTION_GAP - create_width, create_width);
    let refresh_width = 35.0 + labels.refresh;
    let refresh = row(create.x - ACTION_GAP - refresh_width, refresh_width);

    let search_x = segment.map_or(tab_canvas.right() + 16.0, |s| s.right() + 18.0);
    let available = refresh.x - 16.0 - search_x;
    let search = Rect::new(search_x, 12.0, available.clamp(SEARCH_MIN, f32::MAX), 32.0);
    ToolbarLayout {
        seal,
        wordmark,
        tabs,
        segment,
        search,
        refresh,
        create,
        more,
        window,
    }
}

/// Status bar and content geometry shared by every view.
pub const STATUS_H: f32 = 32.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn labels() -> LabelWidths {
        LabelWidths {
            wordmark: 44.0,
            tab_outline: 52.0,
            tab_canvas: 52.0,
            mode_life: 24.0,
            mode_edit: 24.0,
            refresh: 26.0,
            create: 26.0,
            more: 26.0,
        }
    }

    fn assert_disjoint(a: Rect, b: Rect, what: &str) {
        let apart = a.right() <= b.x || b.right() <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
        assert!(apart, "{what} overlaps: {a:?} {b:?}");
    }

    #[test]
    fn controls_never_overlap_from_minimum_to_wide_windows() {
        for w in [1000.0, 1240.0, 1920.0] {
            for canvas in [false, true] {
                let l = toolbar_layout(w, canvas, labels());
                let mut rects = vec![
                    l.seal,
                    l.wordmark,
                    l.tabs[0],
                    l.tabs[1],
                    l.search,
                    l.refresh,
                    l.create,
                    l.more,
                    l.window[0],
                    l.window[1],
                    l.window[2],
                ];
                rects.extend(l.segment);
                for (i, a) in rects.iter().enumerate() {
                    for b in rects.iter().skip(i + 1) {
                        assert_disjoint(*a, *b, &format!("w={w} canvas={canvas}"));
                    }
                    assert!(
                        a.x >= 0.0 && a.right() <= w,
                        "control leaves the window: {a:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn search_keeps_a_useful_width() {
        let narrow = toolbar_layout(1000.0, true, labels());
        assert!(narrow.search.w >= SEARCH_MIN, "{:?}", narrow.search);
        let base = toolbar_layout(1240.0, true, labels());
        assert!(base.search.x >= 400.0 && base.search.x <= 420.0);
        let wide = toolbar_layout(1920.0, true, labels());
        assert!(wide.search.w > base.search.w + 500.0);
    }

    #[test]
    fn outline_view_has_no_mode_segment_and_tabs_follow_the_wordmark() {
        let outline = toolbar_layout(1240.0, false, labels());
        assert!(outline.segment.is_none());
        assert!(outline.tabs[0].x > outline.wordmark.right());
        let canvas = toolbar_layout(1240.0, true, labels());
        assert_eq!(canvas.segment.map(|s| s.w), Some(107.0));
        assert!(outline.search.x < canvas.search.x);
    }
}
