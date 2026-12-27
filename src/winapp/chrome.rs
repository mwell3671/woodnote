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
const SEAL: f32 = 26.0;
const SEGMENT_W: f32 = 118.0;
const WINDOW_BUTTON_W: f32 = 34.0;
const SEARCH_MIN: f32 = 180.0;
const SEARCH_MAX: f32 = 420.0;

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
    pub refresh: f32,
    pub create: f32,
}

pub fn toolbar_layout(w: f32, canvas: bool, labels: LabelWidths) -> ToolbarLayout {
    let row = |x: f32, width: f32| Rect::new(x, ROW_Y, width, ROW_H);
    let seal = Rect::new(BAR_PAD, (BAR_H - SEAL) * 0.5, SEAL, SEAL);
    let wordmark = row(seal.right() + 10.0, labels.wordmark);

    let tab_outline = row(wordmark.right() + 28.0, labels.tab_outline + 22.0);
    let tab_canvas = row(tab_outline.right() + 4.0, labels.tab_canvas + 22.0);
    let tabs = [tab_outline, tab_canvas];

    let segment = canvas.then(|| {
        let x = if canvas {
            tab_canvas.right() + 18.0
        } else {
            0.0
        };
        Rect::new(x, ROW_Y + 1.0, SEGMENT_W, ROW_H - 2.0)
    });
    let left_end = segment.map_or(tab_canvas.right(), |s| s.right());

    let window_x = w - BAR_PAD - WINDOW_BUTTON_W * 3.0;
    let window = [
        Rect::new(window_x, ROW_Y, WINDOW_BUTTON_W, ROW_H),
        Rect::new(window_x + WINDOW_BUTTON_W, ROW_Y, WINDOW_BUTTON_W, ROW_H),
        Rect::new(
            window_x + WINDOW_BUTTON_W * 2.0,
            ROW_Y,
            WINDOW_BUTTON_W,
            ROW_H,
        ),
    ];
    let more = Rect::new(window_x - 10.0 - 34.0, ROW_Y, 34.0, ROW_H);
    let create = row(more.x - 8.0 - (labels.create + 30.0), labels.create + 30.0);
    let refresh = row(
        create.x - 6.0 - (labels.refresh + 24.0),
        labels.refresh + 24.0,
    );

    let search_x = left_end + 20.0;
    let available = refresh.x - 16.0 - search_x;
    let search = row(search_x, available.clamp(SEARCH_MIN, SEARCH_MAX));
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
            wordmark: 34.0,
            tab_outline: 52.0,
            tab_canvas: 52.0,
            refresh: 26.0,
            create: 26.0,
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
        let wide = toolbar_layout(1920.0, true, labels());
        assert_eq!(wide.search.w, SEARCH_MAX);
    }

    #[test]
    fn outline_view_has_no_mode_segment_and_tabs_follow_the_wordmark() {
        let outline = toolbar_layout(1240.0, false, labels());
        assert!(outline.segment.is_none());
        assert!(outline.tabs[0].x > outline.wordmark.right());
        let canvas = toolbar_layout(1240.0, true, labels());
        assert_eq!(canvas.segment.map(|s| s.w), Some(SEGMENT_W));
    }
}
