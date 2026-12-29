//! 木笺最终样稿的 GDI+ 绘制层。这里只负责排版、颜色和纸面质感；节点坐标、弹簧、
//! 扇出、归类判断继续由既有的 layout/fan/physics/repel 与输入层负责。
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowTextLengthW, IsZoomed, MoveWindow, ShowWindow, SW_HIDE, SW_SHOW,
};
use woodnote::model::ItemKind;
use woodnote::settings::{CanvasDirection, CanvasMode, CanvasRender, CanvasStyle, ViewMode};
use woodnote::ui::display_font::Display;
use woodnote::ui::layout::LayoutKind;
use woodnote::ui::outline::RowKind;
use woodnote::ui::theme::{Rgb, WARM};

use super::chrome::{self, Rect};
use super::{Action, DragDomain, EditorKind, HitRegion, WinApp};
use crate::gdi::GdiPlus;

const INK: Rgb = WARM.ink;
const PAPER: Rgb = WARM.paper;
const SEAL: Rgb = WARM.seal;
const CINNABAR: Rgb = WARM.cinnabar;

/// Left-aligned UI-face text with matched byte ranges drawn in cinnabar. Never uses the
/// embedded display serif subset, so arbitrary app names stay covered by the system UI face.
pub(super) fn draw_text_highlighted(
    g: &mut GdiPlus,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    text: &str,
    size: f32,
    color: Rgb,
    alpha: u8,
    bold: bool,
    align: i32,
    ranges: &[(usize, usize)],
    highlight: Rgb,
) {
    if ranges.is_empty() || align != 0 || text.is_empty() {
        g.draw_text_aligned(x, y, w, h, text, size, color, alpha, bold, align);
        return;
    }
    if ranges.len() == 1 && ranges[0] == (0, text.len()) {
        g.draw_text_aligned(x, y, w, h, text, size, highlight, alpha, bold, align);
        return;
    }
    // Lay out the full string once so kerning and glyph advances match normal rows, then
    // tint only the matched slices at their measured offsets.
    g.draw_text_aligned(x, y, w, h, text, size, color, alpha, bold, align);
    for &(start, end) in ranges {
        if end <= start
            || end > text.len()
            || !text.is_char_boundary(start)
            || !text.is_char_boundary(end)
        {
            continue;
        }
        let offset = g.measure_text(&text[..start], size, bold);
        let pen_x = x + offset;
        g.draw_text_aligned(
            pen_x,
            y,
            (x + w - pen_x).max(1.0),
            h,
            &text[start..end],
            size,
            highlight,
            alpha,
            bold,
            0,
        );
    }
}

/// Row heights and vertical margins shared by painting and hit-test regression tests.
/// Returns `(row_height, margin_top, advance)` per row in `core.rows` order.
pub(super) fn outline_metrics(
    rows: &[woodnote::ui::outline::OutlineRow],
    selected: Option<&str>,
) -> Vec<(f32, f32, f32)> {
    rows.iter()
        .map(|row| {
            let is_selected = selected == Some(row.key.as_str());
            let (rh, mt, mb) = match row.kind {
                RowKind::Root => (48.0, 0.0, 0.0),
                RowKind::App => (32.0, 0.0, 0.0),
                RowKind::Folder if is_selected => (38.0, 6.0, 2.0),
                RowKind::Folder => (38.0, 0.0, 0.0),
            };
            (rh, mt, rh + mt + mb)
        })
        .collect()
}

pub(super) fn category_kicker(folder_id: &str, name: &str) -> String {
    match folder_id {
        "cat01" => "01 / OFFICE & STUDY".into(),
        "cat02" => "02 / DEV & DATA".into(),
        "cat03" => "03 / DESIGN & CRAFT".into(),
        "cat04" => "04 / NETWORK & TALK".into(),
        "cat05" => "05 / SOUND & SCREEN".into(),
        "cat06" => "06 / GAMES & STORES".into(),
        "cat07" => "07 / SYSTEM TOOLS".into(),
        "cat08" => "08 / SAFE & SOUND".into(),
        "cat09" => "09 / BUILT-IN".into(),
        woodnote::folders::F_INBOX => "10 / UNFILED".into(),
        id if id.starts_with(woodnote::grouping::LETTER_PREFIX) => {
            id[woodnote::grouping::LETTER_PREFIX.len()..].to_string()
        }
        _ => name.trim().to_string(),
    }
}

pub(super) fn draw_kicker_text(
    g: &mut GdiPlus,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    text: &str,
    size: f32,
    color: Rgb,
) {
    let size = if text.chars().count() <= 2 {
        size * 1.2
    } else {
        size
    };
    if text.is_ascii() {
        g.draw_display_text(x, y, w, h, text, size, color, 255, 0);
    } else {
        g.draw_text_aligned(x, y, w, h, text, size, color, 255, false, 0);
    }
}

pub(super) fn uses_large_root_seal(nw: f32, nh: f32) -> bool {
    nw >= 195.0 && nh >= 160.0
}

pub(super) fn rect_visible_in_viewport(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    viewport_w: f32,
    view_top: f32,
    view_bottom: f32,
) -> bool {
    x + w >= 0.0 && x <= viewport_w && y + h >= view_top && y <= view_bottom
}

pub(super) fn hard_shadow(
    g: &mut GdiPlus,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    dx: f32,
    dy: f32,
    argb: u32,
) {
    g.fill_round_rect(x + dx, y + dy, w, h, r, argb);
}

pub(super) fn paper_fill(g: &mut GdiPlus, x: f32, y: f32, w: f32, h: f32, r: f32, sheen: u8) {
    g.fill_round_rect(x, y, w, h, r, PAPER.opaque());
    if sheen > 0 {
        g.fill_round_rect_vgradient(x, y, w, h, r, WARM.paper_hi.argb(sheen), PAPER.argb(0));
    }
    let inset = r.min(w * 0.25).min(h * 0.25).max(1.0);
    g.draw_paper_grain(
        x + inset,
        y + inset,
        (w - inset * 2.0).max(1.0),
        (h - inset * 2.0).max(1.0),
    );
}

pub(super) fn paper_mode_switch_layout(
    fold_track_right: f32,
    seg_w: f32,
) -> (Rect, [(CanvasRender, Rect); 3]) {
    let track = Rect::new(fold_track_right + 14.0, 70.0, seg_w * 3.0 + 6.6, 28.0);
    let modes = [
        CanvasRender::PaperFolio,
        CanvasRender::PaperColumns,
        CanvasRender::BranchTree,
    ];
    let make = |i: usize| {
        let hit = Rect::new(track.x + 3.3 + i as f32 * seg_w, 70.0, seg_w, 28.0);
        (modes[i], hit)
    };
    (track, [make(0), make(1), make(2)])
}

fn clip_halfplane(
    pts: Vec<(f32, f32)>,
    dx: f32,
    dy: f32,
    threshold: f32,
    keep_greater: bool,
) -> Vec<(f32, f32)> {
    let value = |p: (f32, f32)| p.0 * dx + p.1 * dy - threshold;
    let inside = |v: f32| if keep_greater { v >= 0.0 } else { v <= 0.0 };
    let mut out = Vec::with_capacity(pts.len() + 1);
    if pts.is_empty() {
        return out;
    }
    let first = pts[0];
    let mut prev = first;
    for cur in pts.iter().skip(1).copied().chain(std::iter::once(first)) {
        let vp = value(prev);
        let vc = value(cur);
        let ip = inside(vp);
        let ic = inside(vc);
        if ip != ic {
            let t = vp / (vp - vc);
            out.push((prev.0 + (cur.0 - prev.0) * t, prev.1 + (cur.1 - prev.1) * t));
        }
        if ic {
            out.push(cur);
        }
        prev = cur;
    }
    out
}

impl WinApp {
    pub(super) fn draw_backdrop_v2(&mut self, w: f32, h: f32) {
        let g = &mut self.gdip;
        let show_image = self.core.settings.view == ViewMode::Canvas && g.has_background();
        if show_image {
            g.draw_background(0.0, 0.0, w, h);
            return;
        }
        g.fill_round_rect_vgradient(
            0.0,
            0.0,
            w,
            h,
            0.0,
            WARM.desk_top.opaque(),
            WARM.desk_bottom.opaque(),
        );
        g.draw_grain(0.0, 0.0, w, h);
        g.draw_paper_grain(0.0, 0.0, w, h);
        // repeating-linear-gradient: faint dark 1px rows every 13px, white 2px rows every 29px.
        let mut y = 0.0;
        while y < h {
            g.fill_rect(0.0, y, w, 1.0, WARM.desk_grain.argb(9));
            y += 13.0;
        }
        y = 0.0;
        while y < h {
            g.fill_rect(0.0, y, w, 2.0, Rgb::new(255, 255, 255).argb(11));
            y += 29.0;
        }
        // The stage's diagonal light plane at 118deg: 16% paper from 60–78%, then 5% to the end.
        let dx = 118.0f32.to_radians().sin();
        let dy = -118.0f32.to_radians().cos();
        let len = w * dx + h * dy;
        let rect = vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
        let strong = clip_halfplane(
            clip_halfplane(rect.clone(), dx, dy, 0.60 * len, true),
            dx,
            dy,
            0.78 * len,
            false,
        );
        if strong.len() >= 3 {
            g.fill_polygon(&strong, PAPER.argb(41));
        }
        let soft = clip_halfplane(rect, dx, dy, 0.78 * len, true);
        if soft.len() >= 3 {
            g.fill_polygon(&soft, PAPER.argb(13));
        }
    }

    pub(super) fn draw_toolbar_v2(&mut self, w: f32, _h: f32) {
        let canvas = self.core.settings.view == ViewMode::Canvas;
        let editing = canvas && self.core.settings.canvas_mode == CanvasMode::Edit;
        let g = &mut self.gdip;
        g.fill_rect(0.0, 0.0, w, chrome::BAR_H, PAPER.opaque());
        g.draw_paper_grain(0.0, 0.0, w, chrome::BAR_H);
        g.draw_line(0.0, 55.25, w, 55.25, SEAL.opaque(), 1.5);

        // GDI+'s pixel advances for YaHei bold and the embedded serif run a little wider
        // than Chrome's flex boxes at these sizes; trim the layout widths only (text is
        // still drawn at its authored size) so the groups line up with the measured mock.
        let labels = chrome::LabelWidths {
            wordmark: (g.measure_display_text(Display::Brand.text(), 21.0) - 7.0).max(24.0),
            tab_outline: (g.measure_text("文件夹树", 13.0, true) - 4.0).max(24.0),
            tab_canvas: (g.measure_text("瀑布树图", 13.0, true) - 4.0).max(24.0),
            mode_life: g.measure_text("生命", 12.0, true),
            mode_edit: g.measure_text("编辑", 12.0, true),
            refresh: g.measure_text("刷新", 13.0, false),
            create: g.measure_text("新建", 13.0, true),
            more: g.measure_text("更多", 13.0, false),
        };
        let l = chrome::toolbar_layout(w, canvas, labels);
        let mut hits = Vec::new();

        // Brand: the one cinnabar seal and the serif wordmark.
        let s = l.seal;
        hard_shadow(g, s.x, s.y, s.w, s.h, 4.0, 1.5, 1.5, SEAL.argb(71));
        g.fill_round_rect(s.x, s.y, s.w, s.h, 4.0, CINNABAR.opaque());
        g.draw_display_text(
            s.x,
            s.y - 0.5,
            s.w,
            s.h,
            Display::Seal.text(),
            15.0,
            PAPER,
            255,
            1,
        );
        g.draw_display_text(
            l.wordmark.x - 2.0,
            l.wordmark.y - 5.0,
            l.wordmark.w + 18.0,
            40.0,
            Display::Brand.text(),
            21.0,
            INK,
            255,
            0,
        );

        for (i, (action, label)) in [
            (Action::ViewOutline, "文件夹树"),
            (Action::ViewCanvas, "瀑布树图"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = l.tabs[i];
            let selected = (i == 0) != canvas;
            // Draw slightly wider than the underline box: GDI+ measures this bold face a
            // little wider than Chrome, and centred NoWrap text would otherwise ellipsize.
            g.draw_text_aligned(
                r.x - 2.0,
                r.y,
                r.w + 4.0,
                r.h,
                label,
                13.0,
                if selected { INK } else { WARM.ink_3 },
                255,
                selected,
                1,
            );
            if selected {
                let uw = (r.w - 22.0).max(12.0);
                g.fill_round_rect(
                    r.x + 11.0,
                    r.y + r.h - 12.25,
                    uw,
                    2.5,
                    1.25,
                    CINNABAR.opaque(),
                );
            }
            hits.push(HitRegion {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                action,
            });
        }

        // Life/edit pill switch: ink thumb with paper lettering, not a raised white thumb.
        if let Some(t) = l.segment {
            g.fill_round_rect(t.x, t.y, t.w, t.h, t.h * 0.5, PAPER.opaque());
            g.draw_paper_grain(t.x + 4.0, t.y + 4.0, t.w - 8.0, t.h - 8.0);
            g.stroke_round_rect(
                t.x + 0.75,
                t.y + 0.75,
                t.w - 1.5,
                t.h - 1.5,
                (t.h - 1.5) * 0.5,
                SEAL.opaque(),
                1.5,
            );
            let inset = 2.85;
            let life_w = labels.mode_life + 26.0;
            let edit_w = labels.mode_edit + 26.0;
            for (i, (action, label)) in [(Action::ModeLife, "生命"), (Action::ModeEdit, "编辑")]
                .into_iter()
                .enumerate()
            {
                let pill_x = if i == 0 {
                    t.x + inset
                } else {
                    t.x + inset + life_w + 1.0
                };
                let pill_w = if i == 0 { life_w } else { edit_w };
                let pill_y = t.y + (t.h - 23.0) * 0.5;
                let lit = (i == 1) == editing;
                if lit {
                    g.fill_round_rect(pill_x, pill_y, pill_w, 23.0, 11.5, INK.opaque());
                }
                g.draw_text_aligned(
                    pill_x,
                    pill_y,
                    pill_w,
                    23.0,
                    label,
                    12.0,
                    if lit { PAPER } else { WARM.ink_3 },
                    255,
                    lit,
                    1,
                );
                hits.push(HitRegion {
                    x: pill_x,
                    y: t.y,
                    w: pill_w,
                    h: t.h,
                    action,
                });
            }
        }

        // Recessed search slot with a 2px hard paper shadow and an outline magnifier.
        let q = l.search;
        let focused = unsafe { !self.search_hwnd.0.is_null() && GetFocus() == self.search_hwnd };
        hard_shadow(g, q.x, q.y, q.w, q.h, 6.0, 2.0, 2.0, SEAL.argb(26));
        g.fill_round_rect(q.x, q.y, q.w, q.h, 6.0, WARM.paper_lo.opaque());
        g.draw_paper_grain(q.x + 6.0, q.y + 6.0, q.w - 12.0, q.h - 12.0);
        g.stroke_round_rect(
            q.x + 0.65,
            q.y + 0.65,
            q.w - 1.3,
            q.h - 1.3,
            5.35,
            if focused {
                CINNABAR.opaque()
            } else {
                SEAL.opaque()
            },
            1.3,
        );
        let ix = q.x + 12.0;
        let iy = q.y + (q.h - 15.0) * 0.5;
        let ic = WARM.ink_3.argb(184);
        g.draw_ellipse(
            ix + 7.0 * 0.9375 - 4.6 * 0.9375,
            iy + 7.0 * 0.9375 - 4.6 * 0.9375,
            9.2 * 0.9375,
            9.2 * 0.9375,
            ic,
            1.6,
        );
        g.draw_line(
            ix + 10.4 * 0.9375,
            iy + 10.4 * 0.9375,
            ix + 14.0 * 0.9375,
            iy + 14.0 * 0.9375,
            ic,
            1.6,
        );
        self.search_rect = (q.x, q.y, q.w, q.h);
        if !self.search_hwnd.0.is_null() {
            unsafe {
                let has_text = GetWindowTextLengthW(self.search_hwnd) > 0;
                if has_text || focused {
                    let _ = ShowWindow(self.search_hwnd, SW_SHOW);
                    let s = self.ui_scale;
                    let ex = ((q.x + 35.0) * s).round() as i32;
                    let ey = ((q.y + 4.0) * s).round() as i32;
                    let ew = (((q.w - 47.0) * s).round() as i32).max(20);
                    let eh = (((q.h - 8.0) * s).round() as i32).max(16);
                    let _ = MoveWindow(self.search_hwnd, ex, ey, ew, eh, true);
                } else {
                    let _ = ShowWindow(self.search_hwnd, SW_HIDE);
                }
            }
        }
        if self.core.query.is_empty() && !focused {
            g.draw_text_aligned(
                q.x + 36.0,
                q.y,
                q.w - 46.0,
                q.h,
                "搜索软件、备注、发布者…",
                12.5,
                WARM.ink_3,
                255,
                false,
                0,
            );
        }

        // Refresh: a quiet ghost action.
        let r = l.refresh;
        let busy = self.scanning;
        let rc = if busy { WARM.ink_4 } else { WARM.ink_2 };
        let rox = r.x + 7.0;
        let roy = r.y + (r.h - 15.0) * 0.5;
        g.draw_arc(
            rox + 7.5,
            roy + 7.5,
            5.2 * 0.9375,
            0.0,
            316.0,
            rc.argb(if busy { 170 } else { 255 }),
            1.5,
        );
        g.draw_polyline(
            &[
                (rox + 12.2 * 0.9375, roy + 1.9 * 0.9375),
                (rox + 12.2 * 0.9375, roy + 5.0 * 0.9375),
                (rox + 9.1 * 0.9375, roy + 5.0 * 0.9375),
            ],
            rc.argb(if busy { 170 } else { 255 }),
            1.5,
        );
        g.draw_text_aligned(
            r.x + 28.0,
            r.y,
            r.w - 30.0,
            r.h,
            if busy { "刷新中…" } else { "刷新" },
            13.0,
            rc,
            255,
            false,
            0,
        );
        hits.push(HitRegion {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            action: Action::Refresh,
        });

        // New: the only ink-solid primary button in the bar.
        let c = l.create;
        hard_shadow(g, c.x, c.y, c.w, c.h, 4.0, 2.0, 2.0, SEAL.argb(61));
        g.fill_round_rect(c.x, c.y, c.w, c.h, 4.0, INK.opaque());
        g.stroke_round_rect(
            c.x + 0.65,
            c.y + 0.65,
            c.w - 1.3,
            c.h - 1.3,
            3.45,
            Rgb::new(20, 17, 15).opaque(),
            1.3,
        );
        let pox = c.x + 13.0;
        let poy = c.y + (c.h - 11.0) * 0.5;
        g.draw_line(
            pox + 5.5,
            poy + 1.375,
            pox + 5.5,
            poy + 9.625,
            PAPER.argb(255),
            1.65,
        );
        g.draw_line(
            pox + 1.375,
            poy + 5.5,
            pox + 9.625,
            poy + 5.5,
            PAPER.argb(255),
            1.65,
        );
        g.draw_text_aligned(
            c.x + 30.0,
            c.y,
            c.w - 32.0,
            c.h,
            "新建",
            13.0,
            PAPER,
            255,
            true,
            0,
        );
        hits.push(HitRegion {
            x: c.x,
            y: c.y,
            w: c.w,
            h: c.h,
            action: Action::NewFolder,
        });

        // More: three dots + label, with the open state outlined on paper_lo.
        let m = l.more;
        let open = self.menu.as_ref().is_some_and(|mm| mm.from_more);
        let mc = if open { INK } else { WARM.ink_2 };
        if open {
            g.fill_round_rect(m.x, m.y, m.w, m.h, 4.0, WARM.paper_lo.opaque());
            g.stroke_round_rect(
                m.x + 0.65,
                m.y + 0.65,
                m.w - 1.3,
                m.h - 1.3,
                3.35,
                SEAL.argb(140),
                1.3,
            );
        }
        let mox = m.x + 7.0;
        let moy = m.y + m.h * 0.5;
        for k in [-1.0f32, 0.0, 1.0] {
            let dx = mox + 7.0 + k * 4.025 - 1.18;
            g.fill_ellipse(dx, moy - 1.18, 2.36, 2.36, mc.opaque());
        }
        g.draw_text_aligned(
            m.x + 26.0,
            m.y,
            m.w - 28.0,
            m.h,
            "更多",
            13.0,
            mc,
            255,
            false,
            0,
        );
        hits.push(HitRegion {
            x: m.x,
            y: m.y,
            w: m.w,
            h: m.h,
            action: Action::More,
        });

        // Hairline separator between More and the window keys.
        let sep_x = l.window[0].x - 11.0;
        g.fill_rect(sep_x, l.window[0].y + 6.0, 1.0, 18.0, SEAL.argb(56));

        let zoomed = unsafe { IsZoomed(self.hwnd).as_bool() };
        for (i, action) in [
            Action::TitleMinimize,
            Action::TitleMaximize,
            Action::TitleClose,
        ]
        .into_iter()
        .enumerate()
        {
            let r = l.window[i];
            let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
            let ink = WARM.ink_2.argb(255);
            match action {
                Action::TitleMinimize => {
                    g.draw_line(cx - 4.5, cy + 0.5, cx + 4.5, cy + 0.5, ink, 1.4)
                }
                Action::TitleMaximize => {
                    if zoomed {
                        g.stroke_round_rect(cx - 4.0, cy - 1.2, 7.0, 6.0, 1.2, ink, 1.3);
                        g.draw_line(cx - 2.2, cy - 1.2, cx - 2.2, cy - 3.5, ink, 1.3);
                        g.draw_line(cx - 2.2, cy - 3.5, cx + 4.0, cy - 3.5, ink, 1.3);
                        g.draw_line(cx + 4.0, cy - 3.5, cx + 4.0, cy + 1.8, ink, 1.3);
                    } else {
                        g.stroke_round_rect(cx - 4.0, cy - 4.0, 8.0, 8.0, 1.2, ink, 1.4);
                    }
                }
                _ => {
                    g.draw_line(cx - 3.8, cy - 3.8, cx + 3.8, cy + 3.8, ink, 1.5);
                    g.draw_line(cx + 3.8, cy - 3.8, cx - 3.8, cy + 3.8, ink, 1.5);
                }
            }
            hits.push(HitRegion {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                action,
            });
        }
        self.toolbar_hits = hits;
    }

    pub(super) fn draw_canvas_controls_v2(&mut self, _w: f32) {
        if !self.canvas_controls_visible() {
            return;
        }
        let g = &mut self.gdip;
        let all_open = self.core.canvas_all_expanded();
        let mut hits = Vec::new();
        let life_w = g.measure_text("合枝", 12.0, true) + 28.0;
        let open_w = g.measure_text("开枝", 12.0, true) + 28.0;
        let track = Rect::new(24.0, 70.0, life_w + open_w + 4.0 + 2.6, 28.0);
        hard_shadow(
            g,
            track.x,
            track.y,
            track.w,
            track.h,
            14.0,
            2.0,
            2.0,
            SEAL.argb(41),
        );
        g.fill_round_rect(track.x, track.y, track.w, track.h, 14.0, PAPER.opaque());
        g.draw_paper_grain(track.x + 5.0, track.y + 5.0, track.w - 10.0, track.h - 10.0);
        g.stroke_round_rect(
            track.x + 0.65,
            track.y + 0.65,
            track.w - 1.3,
            track.h - 1.3,
            13.35,
            SEAL.opaque(),
            1.3,
        );
        let px = track.x + 1.3 + 2.0;
        for (i, (action, label, w)) in [
            (Action::GatherBranches, "合枝", life_w),
            (Action::ExpandBranches, "开枝", open_w),
        ]
        .into_iter()
        .enumerate()
        {
            let x = if i == 0 { px } else { px + life_w };
            let lit = (i == 1) == all_open;
            if lit {
                g.fill_round_rect(x, track.y + 2.7, w, 22.6, 11.3, INK.opaque());
            }
            g.draw_text_aligned(
                x,
                track.y + 2.7,
                w,
                22.6,
                label,
                12.0,
                if lit { PAPER } else { WARM.ink_3 },
                255,
                true,
                1,
            );
            hits.push(HitRegion {
                x,
                y: track.y,
                w,
                h: track.h,
                action,
            });
        }
        self.branch_slider_rect = (track.x, track.y, track.w, track.h);

        let seg_w = ["纸叶", "纸列", "枝图"]
            .into_iter()
            .map(|label| g.measure_text(label, 12.0, true))
            .fold(0.0f32, f32::max)
            + 28.0;
        let (mode_track, segs) = paper_mode_switch_layout(track.right(), seg_w);
        hard_shadow(
            g,
            mode_track.x,
            mode_track.y,
            mode_track.w,
            mode_track.h,
            14.0,
            2.0,
            2.0,
            SEAL.argb(41),
        );
        g.fill_round_rect(
            mode_track.x,
            mode_track.y,
            mode_track.w,
            mode_track.h,
            14.0,
            PAPER.opaque(),
        );
        g.draw_paper_grain(
            mode_track.x + 5.0,
            mode_track.y + 5.0,
            mode_track.w - 10.0,
            mode_track.h - 10.0,
        );
        g.stroke_round_rect(
            mode_track.x + 0.65,
            mode_track.y + 0.65,
            mode_track.w - 1.3,
            mode_track.h - 1.3,
            13.35,
            SEAL.opaque(),
            1.3,
        );
        for (mode, hit) in segs {
            let lit = self.core.settings.canvas_render == mode;
            if lit {
                g.fill_round_rect(hit.x, hit.y + 2.7, hit.w, 22.6, 11.3, INK.opaque());
            }
            g.draw_text_aligned(
                hit.x,
                hit.y + 2.7,
                hit.w,
                22.6,
                mode.label(),
                12.0,
                if lit { PAPER } else { WARM.ink_3 },
                255,
                true,
                1,
            );
            hits.push(HitRegion {
                x: hit.x,
                y: hit.y,
                w: hit.w,
                h: hit.h,
                action: Action::SelectCanvasRender(mode),
            });
        }
        self.toolbar_hits.extend(hits);
    }

    pub(super) fn draw_hover_overlay_v2(&mut self) {
        let pressed = self.pressed_action;
        let Some(action) = self.hover_action.or(pressed) else {
            return;
        };
        if action == Action::More && self.menu.as_ref().is_some_and(|m| m.from_more) {
            return;
        }
        let Some(hit) = self.toolbar_hits.iter().rev().find(|h| h.action == action) else {
            return;
        };
        let color = if action == Action::TitleClose && self.hover_action.is_some() {
            CINNABAR.argb(44)
        } else if pressed == Some(action) {
            INK.argb(34)
        } else {
            INK.argb(18)
        };
        let r = if matches!(
            action,
            Action::GatherBranches
                | Action::ExpandBranches
                | Action::ToggleLayoutMenu
                | Action::SelectCanvasRender(_)
        ) {
            13.0
        } else {
            5.0
        };
        self.gdip.fill_round_rect(
            hit.x + 1.0,
            hit.y + 1.0,
            (hit.w - 2.0).max(1.0),
            (hit.h - 2.0).max(1.0),
            r,
            color,
        );
    }

    pub(super) fn draw_status_v2(&mut self, w: f32, h: f32) {
        let g = &mut self.gdip;
        let y0 = h - chrome::STATUS_H;
        g.fill_rect(0.0, y0, w, chrome::STATUS_H, PAPER.opaque());
        g.draw_line(0.0, y0 + 0.65, w, y0 + 0.65, SEAL.opaque(), 1.3);
        let cy = y0 + 1.0;
        let hh = chrome::STATUS_H - 2.0;
        let scanning = self.scanning || self.deep_rx.is_some();
        if scanning {
            let mid = y0 + chrome::STATUS_H * 0.5;
            g.fill_ellipse(
                chrome::BAR_PAD - 3.0,
                mid - 3.0,
                6.0,
                6.0,
                CINNABAR.opaque(),
            );
        }
        let search_line = self.core.search_status_line();
        let left = if let Some(p) = &self.deep_progress {
            let mut cur = p.current_dir.clone();
            if cur.chars().count() > 48 {
                cur = format!(
                    "…{}",
                    cur.chars()
                        .rev()
                        .take(47)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect::<String>()
                );
            }
            format!("全盘深挖中 · 候选 {} · 正在检查 {}", p.candidates, cur)
        } else if let Some(line) = search_line.clone() {
            line
        } else {
            self.status.clone()
        };
        g.draw_text_aligned(
            if scanning { 28.0 } else { chrome::BAR_PAD },
            cy,
            w * 0.66,
            hh,
            &left,
            12.0,
            if self.status_error && search_line.is_none() {
                WARM.rouge
            } else {
                WARM.ink_2
            },
            255,
            false,
            0,
        );
        let right = match self.core.settings.view {
            ViewMode::Outline => format!("{} 项 · 全部列出", self.core.view.total),
            ViewMode::Canvas => {
                if self.core.settings.canvas_mode == CanvasMode::Life {
                    format!(
                        "{} 项 · 生命模式{}",
                        self.core.view.total,
                        if self.core.settings.animation {
                            ""
                        } else {
                            " · 动效关"
                        }
                    )
                } else {
                    format!(
                        "{} 项 · {}",
                        self.core.view.total,
                        if self.core.manual_layout() {
                            "手工布局"
                        } else {
                            "自动布局"
                        }
                    )
                }
            }
        };
        let rw = 340.0f32.min(w * 0.32);
        g.draw_text_aligned(
            w - rw - chrome::BAR_PAD,
            cy,
            rw,
            hh,
            &right,
            12.0,
            WARM.ink_3,
            255,
            false,
            2,
        );
    }

    // ---------------------------------------------------------------- folder catalogue
    pub(super) fn draw_outline_v2(&mut self, w: f32, h: f32) {
        let editing_folder = match &self.editor {
            Some(ed) => match &ed.kind {
                EditorKind::RenameFolder(id) => Some(id.clone()),
                _ => None,
            },
            None => None,
        };
        let g = &mut self.gdip;
        let sx = 56.0f32;
        let sy = 86.0f32;
        let sw = (w - sx * 2.0).max(520.0);
        let sh = (h - sy - 44.0).max(280.0);
        let ix = sx + 42.0;
        let iw = sw - 84.0;
        let ir = ix + iw;
        self.outline_content = (sx, sy, sw, sh);

        hard_shadow(g, sx, sy, sw, sh, 5.0, 6.0, 7.0, SEAL.argb(61));
        paper_fill(g, sx, sy, sw, sh, 5.0, 140);
        g.stroke_round_rect(
            sx + 0.9,
            sy + 0.9,
            sw - 1.8,
            sh - 1.8,
            4.1,
            SEAL.opaque(),
            1.8,
        );

        // Header bottom sits at the same offset as the mock; the removed catalogue eyebrow
        // simply leaves breathing room rather than pulling the sheet upward.
        let border_y = sy + 99.0;
        let header_bottom = sy + 82.0;
        let btn_text_w = g.measure_text("本地分类", 12.0, true);
        let btn = (
            ir - (btn_text_w + 48.6),
            header_bottom - 32.0,
            btn_text_w + 48.6,
            32.0,
        );
        self.local_button_rect = btn;
        hard_shadow(g, btn.0, btn.1, btn.2, btn.3, 6.0, 2.0, 2.0, SEAL.argb(36));
        g.fill_round_rect(btn.0, btn.1, btn.2, btn.3, 6.0, WARM.paper_hi.opaque());
        g.draw_paper_grain(btn.0 + 5.0, btn.1 + 5.0, btn.2 - 10.0, btn.3 - 10.0);
        g.stroke_round_rect(
            btn.0 + 0.65,
            btn.1 + 0.65,
            btn.2 - 1.3,
            btn.3 - 1.3,
            5.35,
            SEAL.opaque(),
            1.3,
        );
        g.draw_text_aligned(
            btn.0 + 14.0,
            btn.1,
            btn_text_w + 2.0,
            btn.3,
            "本地分类",
            12.0,
            INK,
            255,
            true,
            0,
        );
        let bcx = btn.0 + btn.2 - 14.0 - 5.0;
        let bcy = btn.1 + btn.3 * 0.5;
        g.draw_polyline(
            &[
                (bcx - 3.0, bcy - 1.4),
                (bcx, bcy + 1.6),
                (bcx + 3.0, bcy - 1.4),
            ],
            WARM.ink_3.opaque(),
            1.4,
        );

        g.draw_display_text(
            ix,
            sy + 23.0,
            300.0,
            16.0,
            "WOODNOTE / CATALOGUE",
            10.0,
            WARM.ink_3,
            255,
            0,
        );
        g.draw_display_text(
            ix,
            header_bottom - 54.0,
            280.0,
            70.0,
            Display::OutlineHeading.text(),
            38.0,
            INK,
            255,
            0,
        );
        let num_text = format!("{}", self.core.view.total);
        let num_w = g.measure_display_text(&num_text, 42.0);
        let unit = "项 · 全部软件";
        let unit_w = g.measure_text(unit, 12.0, false);
        let group_right = btn.0 - 26.0;
        let group_x = group_right - num_w - 6.0 - unit_w;
        g.draw_display_text(
            group_x - 2.0,
            header_bottom - 59.0,
            num_w + 4.0,
            72.0,
            &num_text,
            42.0,
            INK,
            255,
            2,
        );
        g.draw_text_aligned(
            group_x + num_w + 6.0,
            header_bottom - 25.0,
            unit_w + 4.0,
            22.0,
            unit,
            12.0,
            WARM.ink_3,
            255,
            false,
            0,
        );
        g.draw_line(ix, border_y + 1.0, ir, border_y + 1.0, SEAL.opaque(), 2.0);
        g.draw_line(
            ix,
            border_y + 1.0,
            ix + 62.0,
            border_y + 1.0,
            CINNABAR.opaque(),
            2.0,
        );

        let rows_top = sy + 101.0;
        let rows_bottom = sy + sh - 22.0;
        let visible_h = (rows_bottom - rows_top).max(1.0);
        let metrics = outline_metrics(&self.core.rows, self.selected.as_deref());
        let content_h: f32 = metrics.iter().map(|m| m.2).sum();
        let max_scroll = (content_h - visible_h).max(0.0);
        self.outline_scroll_max = max_scroll;
        self.scroll = self.scroll.clamp(0.0, max_scroll);

        let row_x = ix;
        let row_w = iw;
        let right_limit = row_x + row_w;
        let mut y = rows_top - self.scroll;
        let mut hits = Vec::with_capacity(self.core.rows.len());
        self.folder_labels.clear();
        for (i, row) in self.core.rows.iter().enumerate() {
            let (rh, mt, advance) = metrics[i];
            let top = y + mt;
            let bottom = top + rh;
            y += advance;
            // Only whole rows are drawn inside the paper viewport.
            if top < rows_top - 0.5 || bottom > rows_bottom + 0.5 {
                continue;
            }
            let cy = top + rh * 0.5;
            let selected = self.selected.as_deref() == Some(row.key.as_str());
            let hovered = self.hover_key.as_deref() == Some(row.key.as_str());
            match row.kind {
                RowKind::Root => {
                    let ms = 25.0;
                    g.fill_round_rect(row_x, cy - ms * 0.5, ms, ms, 3.0, INK.opaque());
                    g.draw_display_text(
                        row_x,
                        cy - ms * 0.5 - 0.5,
                        ms,
                        ms,
                        Display::Seal.text(),
                        14.0,
                        PAPER,
                        255,
                        1,
                    );
                    let lx = row_x + ms + 11.0;
                    g.draw_display_text(
                        lx,
                        top - 1.0,
                        360.0,
                        rh + 2.0,
                        Display::RootLabel.text(),
                        24.0,
                        INK,
                        255,
                        0,
                    );
                    let count = format!("{}", row.count);
                    g.draw_display_text(
                        right_limit - 120.0,
                        top - 1.0,
                        120.0,
                        rh + 2.0,
                        &count,
                        24.0,
                        WARM.ink_2,
                        255,
                        2,
                    );
                    g.draw_line(
                        row_x,
                        bottom - 0.5,
                        right_limit,
                        bottom - 0.5,
                        WARM.rule.opaque(),
                        1.0,
                    );
                }
                RowKind::Folder => {
                    let depth = row.depth.max(1);
                    let x0 = row_x + 26.0 + (depth as f32 - 1.0) * 24.0;
                    let pigment = WARM.branch(row.color_idx);
                    if selected {
                        g.fill_round_rect(row_x, top, row_w, rh, 4.0, WARM.cinnabar_tint.opaque());
                        g.fill_round_rect(
                            row_x + 5.0,
                            top + 7.0,
                            3.0,
                            rh - 14.0,
                            1.5,
                            CINNABAR.opaque(),
                        );
                    } else if hovered {
                        g.fill_round_rect(row_x, top, row_w, rh, 4.0, WARM.paper_lo.argb(160));
                    }
                    let soft = WARM.ink_3.argb(245);
                    if row.expanded {
                        g.draw_polyline(
                            &[
                                (x0 + 1.8, cy - 1.9),
                                (x0 + 5.0, cy + 1.3),
                                (x0 + 8.2, cy - 1.9),
                            ],
                            soft,
                            1.5,
                        );
                    } else {
                        g.draw_polyline(
                            &[(x0 + 2.1, cy - 3.2), (x0 + 5.3, cy), (x0 + 2.1, cy + 3.2)],
                            soft,
                            1.5,
                        );
                    }
                    let mx = x0 + 19.0;
                    let dark = WARM.branch_deep(row.color_idx);
                    g.fill_round_rect(mx, cy - 5.5, 11.0, 11.0, 2.0, pigment.opaque());
                    g.stroke_round_rect(mx + 0.5, cy - 5.0, 10.0, 10.0, 1.6, SEAL.argb(71), 1.0);
                    let lx = mx + 11.0 + 10.0;
                    let fs = if depth == 1 { 17.0 } else { 15.5 };
                    self.folder_labels.insert(
                        row.key.clone(),
                        super::LabelLayout {
                            x: lx,
                            y: top,
                            w: (ir - lx).max(40.0),
                            h: rh,
                            font_px: fs,
                        },
                    );
                    if editing_folder.as_deref() != Some(row.key.as_str()) {
                        g.draw_text_aligned(
                            lx,
                            top,
                            (ir - lx - 48.0).max(40.0),
                            rh,
                            &row.label,
                            fs,
                            INK,
                            255,
                            true,
                            0,
                        );
                    }
                    let badge = format!("{}", row.count);
                    g.draw_display_text(
                        right_limit - 8.0 - 92.0,
                        top - 0.5,
                        92.0,
                        rh + 1.0,
                        &badge,
                        19.0,
                        dark,
                        255,
                        2,
                    );
                }
                RowKind::App => {
                    let depth = row.depth.max(1);
                    let shift = (depth as f32 - 1.0) * 24.0;
                    if hovered || selected {
                        g.fill_round_rect(
                            row_x,
                            top + 1.0,
                            row_w,
                            rh - 2.0,
                            3.0,
                            WARM.paper_lo.argb(166),
                        );
                    }
                    let pigment = WARM.branch(row.color_idx);
                    let dcx = row_x + 55.0 + shift + 6.0;
                    g.fill_ellipse(dcx - 4.0, cy - 4.0, 8.0, 8.0, SEAL.argb(46));
                    g.fill_ellipse(dcx - 3.0, cy - 3.0, 6.0, 6.0, pigment.opaque());
                    let alpha = if row.hidden_item { 130 } else { 255 };
                    let name_x = row_x + 79.0 + shift;
                    let highlights = self
                        .core
                        .view
                        .highlight_ranges
                        .get(&row.key)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    draw_text_highlighted(
                        g, name_x, top, 320.0, rh, &row.label, 13.5, INK, alpha, false, 0,
                        highlights, CINNABAR,
                    );
                    let mut secondary = String::new();
                    if let Some(idx_item) = row.item_index {
                        if let Some(it) = self.core.catalog.items.get(idx_item) {
                            if it.kind == ItemKind::Other {
                                secondary = "仅安装记录".into();
                            } else if !row.notes.is_empty() {
                                secondary = row.notes.replace(['\n', '\r', '\t'], " ");
                            } else if !it.publisher.is_empty() {
                                secondary = it.publisher.clone();
                            } else {
                                secondary = it.kind.label().into();
                            }
                        }
                    }
                    let note_x = name_x + 320.0 + 12.0;
                    let note_w = (right_limit - 8.0 - note_x).max(0.0);
                    if note_w > 20.0 && !secondary.is_empty() {
                        g.draw_text_aligned(
                            note_x,
                            top,
                            note_w,
                            rh,
                            &secondary,
                            12.5,
                            WARM.ink_3,
                            if row.hidden_item { 140 } else { 255 },
                            false,
                            0,
                        );
                    }
                    let ends_section = self
                        .core
                        .rows
                        .get(i + 1)
                        .is_none_or(|next| next.kind != RowKind::App || next.depth < row.depth);
                    if ends_section {
                        g.draw_line(
                            row_x + 46.0,
                            bottom - 0.5,
                            right_limit - 8.0,
                            bottom - 0.5,
                            WARM.hairline.opaque(),
                            1.0,
                        );
                    }
                }
            }
            hits.push((i, row.key.clone(), row_x, top, row_w, rh));
        }
        self.outline_hits = hits;

        // Scroll thumb: a thin dark ink bar on a warm translucent track.
        self.outline_thumb = None;
        self.outline_track = None;
        if max_scroll > 0.0 {
            let tx = sx + sw - 16.0 - 4.0;
            let ty = sy + 108.0;
            let th = (sh - 108.0 - 24.0).max(40.0);
            g.fill_round_rect(tx, ty, 4.0, th, 2.0, WARM.rule.argb(140));
            let thumb_h = (th * (visible_h / content_h.max(1.0))).clamp(34.0, th);
            let travel = (th - thumb_h).max(0.0);
            let thumb_y = ty
                + if max_scroll > 0.0 {
                    travel * (self.scroll / max_scroll)
                } else {
                    0.0
                };
            g.fill_round_rect(tx, thumb_y, 4.0, thumb_h, 2.0, WARM.ink_3.opaque());
            self.outline_track = Some((tx, ty, 4.0, th));
            self.outline_thumb = Some((tx, thumb_y, 4.0, thumb_h));
        }

        if let Some(d) = &self.drag {
            if d.domain == DragDomain::Outline && d.active {
                if let Some(t) = d.target.as_deref() {
                    if let Some((_, _, rx, ry, rw, rh)) =
                        self.outline_hits.iter().find(|(_, k, _, _, _, _)| k == t)
                    {
                        g.fill_round_rect(
                            rx - 1.0,
                            ry - 1.0,
                            rw + 2.0,
                            rh + 2.0,
                            5.0,
                            CINNABAR.argb(30),
                        );
                        g.draw_dashed_round_rect(
                            rx - 0.5,
                            ry - 0.5,
                            rw + 1.0,
                            rh + 1.0,
                            5.0,
                            CINNABAR.argb(235),
                            1.8,
                        );
                    }
                }
                let gw = 178.0;
                let gh = 30.0;
                let gx = d.pointer.0 + 14.0;
                let gy = d.pointer.1 + 12.0;
                let pigment = WARM.branch(d.color_idx);
                hard_shadow(g, gx, gy, gw, gh, 5.0, 3.0, 4.0, SEAL.argb(61));
                paper_fill(g, gx, gy, gw, gh, 5.0, 100);
                g.fill_round_rect(gx, gy, 4.0, gh, 2.0, pigment.opaque());
                g.stroke_round_rect(
                    gx + 0.65,
                    gy + 0.65,
                    gw - 1.3,
                    gh - 1.3,
                    4.35,
                    SEAL.opaque(),
                    1.3,
                );
                g.draw_text_aligned(
                    gx + 16.0,
                    gy,
                    gw - 24.0,
                    gh,
                    &d.label,
                    12.5,
                    INK,
                    255,
                    false,
                    0,
                );
            }
        }

        if self.core.view.total == 0 {
            let (msg, sub) = if self.core.view.query_active {
                ("没有找到匹配的软件", "试试更短的关键词，或按 Esc 清空搜索")
            } else {
                (
                    "这里还没有软件",
                    "点「刷新」扫描已安装软件，或试试「全盘深挖」",
                )
            };
            let cyy = rows_top + visible_h * 0.5 - 18.0;
            g.draw_text_aligned(ix, cyy, iw, 30.0, msg, 18.0, WARM.ink_2, 255, true, 1);
            g.draw_text_aligned(
                ix,
                cyy + 34.0,
                iw,
                24.0,
                sub,
                12.0,
                WARM.ink_3,
                255,
                false,
                1,
            );
        }
    }

    // ---------------------------------------------------------------- living overview & fan
    pub(super) fn draw_canvas_v2(&mut self, w: f32, h: f32, use_plates: bool) {
        if self.core.view.query_active {
            super::search_results::draw(self, w, h);
            return;
        }
        let render = self.core.settings.canvas_render;
        if render == CanvasRender::PaperColumns {
            self.draw_columns_canvas_v2(w, h, use_plates);
            return;
        }
        if render == CanvasRender::PaperFolio
            && self
                .core
                .active_folders()
                .ordered_children(woodnote::folders::ROOT)
                .into_iter()
                .any(|id| self.core.canvas_is_expanded(&id))
        {
            super::paper_folio::draw(self, w, h, use_plates);
            return;
        }
        let editing_folder = match &self.editor {
            Some(ed) => match &ed.kind {
                EditorKind::RenameFolder(id) => Some(id.clone()),
                _ => None,
            },
            None => None,
        };
        let camx = self.core.camera.x;
        let camy = self.core.camera.y;
        let z = self.core.camera.zoom.max(0.02).min(1.6);
        // The live canvas runs under the floating controls all the way to the top bar. The
        // controls are repainted above this layer after the tree, so only glyphs truly beneath
        // a pill are covered; there is no invisible clipping shelf at y≈108.
        let view_top = super::CANVAS_CLIP_TOP;
        let view_bottom = h - chrome::STATUS_H;
        let paint_order = self.visual_order();
        let jelly_ref = self.core.jelly.as_ref();
        let jelly_active = jelly_ref.is_some_and(|j| j.is_active()) && self.core.settings.animation;
        let canvas_dragging = self.drag.as_ref().is_some_and(|d| {
            d.domain == DragDomain::Canvas
                && d.active
                && self.core.settings.canvas_mode == CanvasMode::Life
        });
        let full_overview = false;
        let overview = full_overview && !jelly_active && !canvas_dragging;
        let selected_key = self.selected.clone();
        let root_world = self
            .core
            .layout
            .node("")
            .map(|n| (n.x, n.y, n.w, n.h))
            .unwrap_or((0.0, 0.0, 184.0, 72.0));
        let g = &mut self.gdip;

        if self.core.settings.canvas_mode == CanvasMode::Edit {
            let step = 24.0 * z;
            if step >= 9.0 {
                let start_x = (camx % step + step) % step;
                let start_y = (camy % step + step) % step;
                let r = (0.8 + z * 0.3).clamp(0.8, 1.25);
                let mut yy = start_y;
                while yy < view_bottom {
                    if yy >= view_top {
                        let mut xx = start_x;
                        while xx < w {
                            g.fill_ellipse(
                                xx - r,
                                yy - r,
                                r * 2.0,
                                r * 2.0,
                                WARM.desk_grain.argb(64),
                            );
                            xx += step;
                        }
                    }
                    yy += step;
                }
            }
        }

        let to_screen = |p: (f32, f32)| -> (f32, f32) { (p.0 * z + camx, p.1 * z + camy) };
        let mut soft_count = 0u64;
        let mut straight_count = 0u64;

        if overview {
            // Root-to-wing cubic curves measured from overview.html. Endpoint dots sit under the
            // cards, so only their outer half peeks past the border as in the mock.
            let root_ys = [350.0f32, 370.0, 391.0, 412.0, 432.0];
            let mut dots: Vec<((f32, f32), bool, usize)> = Vec::new();
            for (i, edge) in self.core.layout.edges.iter().enumerate() {
                let Some(node) = self.core.layout.node(&edge.to) else {
                    continue;
                };
                let idx = edge.color_idx.min(9);
                let _ = i;
                let is_left = node.x + node.w * 0.5 < root_world.0 + root_world.2 * 0.5;
                let rank = if is_left {
                    idx.min(4)
                } else {
                    idx.saturating_sub(5).min(4)
                };
                let ry = root_ys[rank];
                let (start_world, c1_world, c2_world, end_world) = if is_left {
                    (
                        (root_world.0, ry),
                        (456.0, ry),
                        (460.0, node.y + node.h * 0.5),
                        (node.x + node.w, node.y + node.h * 0.5),
                    )
                } else {
                    (
                        (root_world.0 + root_world.2, ry),
                        (784.0, ry),
                        (780.0, node.y + node.h * 0.5),
                        (node.x, node.y + node.h * 0.5),
                    )
                };
                let p = [
                    to_screen(start_world),
                    to_screen(c1_world),
                    to_screen(c2_world),
                    to_screen(end_world),
                ];
                let sel = selected_key.as_deref() == Some(edge.to.as_str());
                let col = if sel { CINNABAR } else { WARM.branch_deep(idx) };
                g.draw_bezier(
                    p[0],
                    p[1],
                    p[2],
                    p[3],
                    col.argb(if sel { 255 } else { 209 }),
                    if sel { 2.3 * z } else { 1.9 * z },
                );
                dots.push((p[3], sel, idx));
            }
            for (anchor, sel, idx) in dots {
                let r = if sel { 4.0 * z } else { 3.4 * z };
                let col = if sel { CINNABAR } else { WARM.branch_deep(idx) };
                g.fill_ellipse(anchor.0 - r, anchor.1 - r, r * 2.0, r * 2.0, col.opaque());
            }
        } else {
            let mut world_pts: Vec<woodnote::ui::physics::Vec2> = Vec::with_capacity(12);
            let mut screen_pts: Vec<(f32, f32)> = Vec::with_capacity(12);
            let mut branch_segments: std::collections::HashSet<((i32, i32), (i32, i32))> =
                std::collections::HashSet::new();
            for (i, e) in self.core.layout.edges.iter().enumerate() {
                if let Some(j) = jelly_ref {
                    if !j.node_visible(&e.from) || !j.node_visible(&e.to) {
                        continue;
                    }
                }
                let (from_w, to_w) = if let Some(j) = jelly_ref {
                    let (Some(a), Some(b)) = (j.nodes.get(&e.from), j.nodes.get(&e.to)) else {
                        continue;
                    };
                    woodnote::ui::physics::rect_edge_anchors(
                        (a.pos.x, a.pos.y, a.w, a.h),
                        (b.pos.x, b.pos.y, b.w, b.h),
                    )
                } else {
                    let (Some(a), Some(b)) =
                        (self.core.layout.node(&e.from), self.core.layout.node(&e.to))
                    else {
                        continue;
                    };
                    woodnote::ui::physics::rect_edge_anchors(
                        (a.x, a.y, a.w, a.h),
                        (b.x, b.y, b.w, b.h),
                    )
                };
                let (c1_w, c2_w) = woodnote::ui::physics::edge_controls(from_w, to_w);
                let corners = [
                    to_screen((from_w.x, from_w.y)),
                    to_screen((c1_w.x, c1_w.y)),
                    to_screen((c2_w.x, c2_w.y)),
                    to_screen((to_w.x, to_w.y)),
                ];
                let minx = corners.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
                let maxx = corners
                    .iter()
                    .map(|p| p.0)
                    .fold(f32::NEG_INFINITY, f32::max);
                let miny = corners.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
                let maxy = corners
                    .iter()
                    .map(|p| p.1)
                    .fold(f32::NEG_INFINITY, f32::max);
                if maxx < -30.0
                    || minx > w + 30.0
                    || maxy < view_top - 30.0
                    || miny > view_bottom + 30.0
                {
                    continue;
                }
                let idx = e.color_idx.min(9);
                let dragging = self.drag.as_ref().filter(|d| {
                    d.domain == DragDomain::Canvas
                        && d.active
                        && self.core.settings.canvas_mode == CanvasMode::Life
                });
                let related = dragging.is_some_and(|d| {
                    e.from == d.key
                        || e.to == d.key
                        || self
                            .core
                            .layout
                            .node(&e.to)
                            .is_some_and(|n| n.folder_id == d.key)
                        || e.from == d.key
                });
                let sel = selected_key.as_deref() == Some(e.to.as_str());
                let branch_static = self.core.settings.canvas_render == CanvasRender::BranchTree
                    && !e.route.is_empty()
                    && dragging.is_none()
                    && jelly_ref.is_none_or(|j| !j.is_active());
                if branch_static {
                    screen_pts.clear();
                    for pair in e.route.windows(2) {
                        let q = |p: woodnote::ui::physics::Vec2| {
                            ((p.x * 100.0).round() as i32, (p.y * 100.0).round() as i32)
                        };
                        let (mut a, mut b) = (q(pair[0]), q(pair[1]));
                        if a > b {
                            std::mem::swap(&mut a, &mut b);
                        }
                        if !branch_segments.insert((a, b)) {
                            continue;
                        }
                        let p0 = to_screen((pair[0].x, pair[0].y));
                        let p1 = to_screen((pair[1].x, pair[1].y));
                        if let Some(&last) = screen_pts.last() {
                            if (last.0 - p0.0).abs() > 0.01 || (last.1 - p0.1).abs() > 0.01 {
                                screen_pts.push(p0);
                            }
                        } else {
                            screen_pts.push(p0);
                        }
                        screen_pts.push(p1);
                    }
                    if screen_pts.len() >= 2 {
                        // 120/255 alpha = 47%: visible branch pigment without the old dark
                        // overlapping bundle. Every leaf keeps its own final short stub.
                        g.draw_orthogonal(
                            &screen_pts,
                            WARM.branch_deep(e.color_idx.min(9)).argb(120),
                            1.2,
                        );
                        soft_count += 1;
                    }
                    continue;
                }
                let col = if related || (sel && dragging.is_none()) {
                    CINNABAR
                } else {
                    WARM.branch_deep(idx)
                };
                let base_w = if related || (sel && dragging.is_none()) {
                    if e.depth <= 1 {
                        2.3
                    } else {
                        1.55
                    }
                } else if e.depth <= 1 {
                    1.9
                } else {
                    1.15
                };
                let width = (base_w * z.clamp(0.78, 1.2)).clamp(0.85, 2.6);
                let (alpha, glow): (u8, bool) = if dragging.is_some() {
                    if related {
                        (245, e.depth <= 1)
                    } else {
                        (58, false)
                    }
                } else if sel {
                    (255, false)
                } else {
                    (if e.depth <= 1 { 209 } else { 160 }, false)
                };
                // Once a centred map opens into the live fan, the colour-bin packing routes can
                // curl far outside the actual subtree. Draw resting links as clean elastic
                // chords; while dragging, the particle chain still drives the line.
                let skip_center_route = self.core.settings.canvas_preset.direction
                    == CanvasDirection::Center
                    && self.core.settings.canvas_render != CanvasRender::BranchTree;
                let routed_static = !e.route.is_empty()
                    && !skip_center_route
                    && dragging.is_none()
                    && jelly_ref.is_none_or(|j| !j.is_active());
                if routed_static {
                    screen_pts.clear();
                    screen_pts.extend(e.route.iter().map(|&p| to_screen((p.x, p.y))));
                    if screen_pts.len() >= 2 {
                        if glow {
                            g.draw_soft_chain(&screen_pts, col.argb(28), width + 3.0);
                        }
                        g.draw_soft_chain(&screen_pts, col.argb(alpha), width);
                        soft_count += 1;
                        continue;
                    }
                }
                // Layout transitions draw clean chord curves directly to live endpoints;
                // soft particle chains are reserved for active direct-manipulation drags.
                let use_jelly_curve = jelly_active && dragging.is_some();
                if use_jelly_curve {
                    if let Some(j) = jelly_ref {
                        j.edge_points_into(i, &mut world_pts);
                        if world_pts.len() >= 2 {
                            screen_pts.clear();
                            screen_pts.extend(world_pts.iter().map(|&p| to_screen((p.x, p.y))));
                            if glow {
                                g.draw_soft_chain(&screen_pts, col.argb(28), width + 3.0);
                            }
                            g.draw_soft_chain(&screen_pts, col.argb(alpha), width);
                            soft_count += 1;
                            continue;
                        }
                    }
                }
                if glow {
                    g.draw_bezier(
                        corners[0],
                        corners[1],
                        corners[2],
                        corners[3],
                        col.argb(28),
                        width + 3.0,
                    );
                }
                g.draw_bezier(
                    corners[0],
                    corners[1],
                    corners[2],
                    corners[3],
                    col.argb(alpha),
                    width,
                );
                straight_count += 1;
            }
        }

        let nodes_start = std::time::Instant::now();
        for ni in paint_order {
            let n = &self.core.layout.nodes[ni];
            let (wx, wy) = if let Some(j) = self.core.jelly.as_ref() {
                let Some(p) = j.node_pos(&n.key) else {
                    continue;
                };
                (p.x, p.y)
            } else {
                (n.x, n.y)
            };
            let sx = wx * z + camx;
            let sy = wy * z + camy;
            let sw = n.w * z;
            let sh = n.h * z;
            if sx + sw < -40.0
                || sx > w + 40.0
                || sy + sh < view_top - 30.0
                || sy > view_bottom + 30.0
            {
                continue;
            }
            let pad = 4.0;
            self.node_screen.insert(
                n.key.clone(),
                (sx - pad, sy - pad, sw + pad * 2.0, sh + pad * 2.0),
            );
            let editing_this = editing_folder.as_deref() == Some(n.key.as_str());
            let hovered = !editing_this && self.hover_key.as_deref() == Some(n.key.as_str());
            let selected = selected_key.as_deref() == Some(n.key.as_str());
            let target_here = self
                .drag
                .as_ref()
                .and_then(|d| d.target.as_deref())
                .is_some_and(|t| t == n.key.as_str());
            let target_valid = self.drag.as_ref().is_none_or(|d| d.target_valid);
            match n.kind {
                LayoutKind::Root => {
                    let r = (8.0 * z).clamp(4.0, 12.0);
                    hard_shadow(g, sx, sy, sw, sh, r, 6.0 * z, 7.0 * z, SEAL.argb(77));
                    let top = Rgb::new(58, 48, 41);
                    let bottom = Rgb::new(26, 22, 18);
                    g.fill_round_rect_vgradient(sx, sy, sw, sh, r, top.opaque(), bottom.opaque());
                    let inset = (0.75 * z).max(0.5);
                    g.stroke_round_rect(
                        sx + inset,
                        sy + inset,
                        sw - inset * 2.0,
                        sh - inset * 2.0,
                        (r - inset).max(1.0),
                        Rgb::new(15, 13, 11).opaque(),
                        1.5 * z,
                    );
                    let bi = (5.0 * z).max(1.0);
                    g.stroke_round_rect(
                        sx + bi,
                        sy + bi,
                        sw - bi * 2.0,
                        sh - bi * 2.0,
                        (4.0 * z).max(1.0),
                        PAPER.argb(36),
                        (1.0 * z).max(0.7),
                    );
                    if target_here {
                        let col = if target_valid { CINNABAR } else { WARM.rouge };
                        g.draw_dashed_round_rect(
                            sx - 4.0,
                            sy - 4.0,
                            sw + 8.0,
                            sh + 8.0,
                            r + 4.0,
                            col.argb(240),
                            2.2,
                        );
                    }
                    if render == CanvasRender::PaperFolio || uses_large_root_seal(n.w, n.h) {
                        g.draw_display_text(
                            sx + 22.0 * z,
                            sy + 21.0 * z,
                            132.0 * z,
                            16.0 * z,
                            "WOODNOTE",
                            10.0 * z,
                            PAPER,
                            148,
                            0,
                        );
                        let title_size = 54.0 * z;
                        g.draw_display_text(
                            sx + 15.0 * z,
                            sy + 24.5 * z,
                            sw - 24.0 * z,
                            96.0 * z,
                            Display::Root.text(),
                            title_size,
                            PAPER,
                            255,
                            0,
                        );
                        let stamp = 28.0 * z;
                        let stx = sx + sw - 15.0 * z - stamp;
                        let sty = sy + 15.0 * z;
                        g.fill_round_rect(
                            stx + 1.2 * z,
                            sty + 1.2 * z,
                            stamp,
                            stamp,
                            3.0 * z,
                            Rgb::new(0, 0, 0).argb(77),
                        );
                        g.fill_round_rect(stx, sty, stamp, stamp, 3.0 * z, CINNABAR.opaque());
                        g.stroke_round_rect(
                            stx + 0.8 * z,
                            sty + 0.8 * z,
                            stamp - 1.6 * z,
                            stamp - 1.6 * z,
                            2.4 * z,
                            PAPER.argb(56),
                            (0.9 * z).max(0.6),
                        );
                        g.draw_display_text(
                            stx,
                            sty - 0.6 * z,
                            stamp,
                            stamp,
                            Display::Seal.text(),
                            15.0 * z,
                            PAPER,
                            255,
                            1,
                        );
                        let meta_y = sy + (106.0 * z);
                        let bar_x = sx + 22.0 * z;
                        let bar_y = sy + 118.0 * z;
                        g.fill_round_rect(
                            bar_x,
                            bar_y,
                            26.0 * z,
                            (2.5 * z).max(1.2),
                            1.25 * z,
                            WARM.cinnabar_hi.opaque(),
                        );
                        let label_x = bar_x + 35.0 * z;
                        g.draw_display_text(
                            label_x,
                            meta_y,
                            120.0 * z,
                            26.0 * z,
                            Display::RootLabel.text(),
                            15.0 * z,
                            PAPER,
                            240,
                            0,
                        );
                        let lw = g.measure_display_text(Display::RootLabel.text(), 15.0 * z);
                        let dot_x = label_x + lw + 9.0 * z;
                        let dot_w = g.measure_text("·", 12.0 * z, false);
                        g.draw_text_aligned(
                            dot_x,
                            meta_y,
                            dot_w + 2.0,
                            26.0 * z,
                            "·",
                            12.0 * z,
                            PAPER,
                            194,
                            false,
                            0,
                        );
                        let count_text = format!("{} 项", self.core.view.total);
                        g.draw_text_aligned(
                            dot_x + dot_w + 9.0 * z,
                            meta_y,
                            sw - (dot_x - sx) - dot_w,
                            26.0 * z,
                            &count_text,
                            12.0 * z,
                            PAPER,
                            194,
                            false,
                            0,
                        );
                    } else if z >= 0.42 {
                        // Compact ink seal for the live fan: same ornaments, fitted to the 184×72 node.
                        let kfs = (7.5 * z).clamp(5.5, 10.0);
                        g.draw_display_text(
                            sx + 12.0 * z,
                            sy + 7.0 * z,
                            110.0 * z,
                            13.0 * z,
                            "WOODNOTE",
                            kfs,
                            PAPER,
                            148,
                            0,
                        );
                        let title_size = (20.0 * z).clamp(13.0, 22.0);
                        g.draw_display_text(
                            sx + 11.0 * z,
                            sy + 13.0 * z,
                            sw - 18.0 * z,
                            40.0 * z,
                            Display::Root.text(),
                            title_size,
                            PAPER,
                            255,
                            0,
                        );
                        let stamp = (21.0 * z).max(14.0);
                        let stx = sx + sw - 10.0 * z - stamp;
                        let sty = sy + 10.0 * z;
                        g.fill_round_rect(
                            stx,
                            sty,
                            stamp,
                            stamp,
                            (2.5 * z).max(1.8),
                            CINNABAR.opaque(),
                        );
                        g.draw_display_text(
                            stx,
                            sty - 0.4 * z,
                            stamp,
                            stamp,
                            Display::Seal.text(),
                            (11.5 * z).clamp(8.0, 15.0),
                            PAPER,
                            255,
                            1,
                        );
                        let meta_y = sy + 48.0 * z;
                        let bar_x = sx + 12.0 * z;
                        let bar_y = sy + 56.0 * z;
                        g.fill_round_rect(
                            bar_x,
                            bar_y,
                            18.0 * z,
                            (2.2 * z).max(1.0),
                            1.1 * z,
                            WARM.cinnabar_hi.opaque(),
                        );
                        let label_x = bar_x + 24.0 * z;
                        let lfs = (12.0 * z).clamp(8.5, 15.0);
                        g.draw_display_text(
                            label_x,
                            meta_y,
                            100.0 * z,
                            20.0 * z,
                            Display::RootLabel.text(),
                            lfs,
                            PAPER,
                            240,
                            0,
                        );
                        let lw = g.measure_display_text(Display::RootLabel.text(), lfs);
                        let dot_x = label_x + lw + 5.0 * z;
                        let ufs = (9.0 * z).clamp(7.5, 12.0);
                        let dot_w = g.measure_text("·", ufs, false);
                        g.draw_text_aligned(
                            dot_x,
                            meta_y,
                            dot_w + 2.0,
                            20.0 * z,
                            "·",
                            ufs,
                            PAPER,
                            194,
                            false,
                            0,
                        );
                        let count_text = format!("{} 项", self.core.view.total);
                        g.draw_text_aligned(
                            dot_x + dot_w + 5.0 * z,
                            meta_y,
                            (sw - (dot_x - sx) - dot_w - 4.0).max(8.0),
                            20.0 * z,
                            &count_text,
                            ufs,
                            PAPER,
                            194,
                            false,
                            0,
                        );
                    } else {
                        g.draw_display_text(
                            sx + 4.0,
                            sy,
                            sw - 8.0,
                            sh,
                            Display::Root.text(),
                            (20.0 * z).clamp(12.0, 20.0),
                            PAPER,
                            255,
                            1,
                        );
                    }
                }
                LayoutKind::Folder => {
                    let idx = n.color_idx.min(9);
                    let pigment = WARM.branch(idx);
                    let deep = WARM.branch_deep(idx);
                    let is_left = n.x + n.w * 0.5 < root_world.0 + root_world.2 * 0.5;
                    let r = (6.0 * z).clamp(3.0, 8.0);
                    if z >= 0.42 {
                        // An open branch keeps the mock folio's cinnabar rim even when another
                        // card (for example one of its children) owns the selection.
                        let folio_accent = selected || (n.expanded && !full_overview);
                        let (sdx, sdy, scol) = if folio_accent {
                            (3.0 * z, 4.0 * z, CINNABAR.argb(71))
                        } else {
                            (3.0 * z, 4.0 * z, SEAL.argb(43))
                        };
                        let base = if hovered { WARM.paper_hi } else { PAPER };
                        let grain_inset = (r * 0.8).max(2.0);
                        if use_plates {
                            let scale = g.world_scale();
                            let pw = (sw * scale).round().max(1.0) as i32;
                            let ph = (sh * scale).round().max(1.0) as i32;
                            let px = (sx * scale).round() as i32;
                            let py = (sy * scale).round() as i32;
                            let margin = ((10.0 * z) * scale).ceil() as i32 + 2;
                            let r_px = r * scale;
                            let sdx_px = sdx * scale;
                            let sdy_px = sdy * scale;
                            let inset_px = grain_inset * scale;
                            let key = super::plates::PlateKey::new(
                                pw,
                                ph,
                                margin,
                                r_px,
                                scol,
                                sdx_px,
                                sdy_px,
                                base.opaque(),
                                132,
                                inset_px,
                            );
                            self.plate_cache.draw(
                                g,
                                key,
                                px,
                                py,
                                move |g, px, py, pw, ph, _, _, inset_px| {
                                    g.fill_round_rect(px + sdx_px, py + sdy_px, pw, ph, r_px, scol);
                                    g.fill_round_rect(px, py, pw, ph, r_px, base.opaque());
                                    g.fill_round_rect_vgradient(
                                        px,
                                        py,
                                        pw,
                                        ph,
                                        r_px,
                                        WARM.paper_hi.argb(132),
                                        PAPER.argb(0),
                                    );
                                    g.draw_paper_grain(
                                        px + inset_px,
                                        py + inset_px,
                                        (pw - inset_px * 2.0).max(1.0),
                                        (ph - inset_px * 2.0).max(1.0),
                                    );
                                },
                            );
                        } else {
                            hard_shadow(g, sx, sy, sw, sh, r, sdx, sdy, scol);
                            g.fill_round_rect(sx, sy, sw, sh, r, base.opaque());
                            g.fill_round_rect_vgradient(
                                sx,
                                sy,
                                sw,
                                sh,
                                r,
                                WARM.paper_hi.argb(132),
                                PAPER.argb(0),
                            );
                            g.draw_paper_grain(
                                sx + grain_inset,
                                sy + grain_inset,
                                sw - grain_inset * 2.0,
                                sh - grain_inset * 2.0,
                            );
                        }
                        let spine_w = (8.0 * z).max(4.0);
                        g.set_round_clip(sx, sy, sw, sh, r);
                        if is_left {
                            g.fill_rect(sx + sw - spine_w, sy, spine_w + 0.5, sh, pigment.opaque());
                        } else {
                            g.fill_rect(sx - 0.5, sy, spine_w + 0.5, sh, pigment.opaque());
                        }
                        g.restore_clip();
                        let inset = (0.75 * z).max(0.55);
                        if folio_accent {
                            g.stroke_round_rect(
                                sx + inset,
                                sy + inset,
                                sw - inset * 2.0,
                                sh - inset * 2.0,
                                (r - inset).max(1.0),
                                CINNABAR.opaque(),
                                (1.7 * z).max(1.2),
                            );
                        } else {
                            g.stroke_round_rect(
                                sx + inset,
                                sy + inset,
                                sw - inset * 2.0,
                                sh - inset * 2.0,
                                (r - inset).max(1.0),
                                SEAL.opaque(),
                                (1.5 * z).max(1.0),
                            );
                        }
                        if target_here {
                            let col = if target_valid { CINNABAR } else { WARM.rouge };
                            g.draw_dashed_round_rect(
                                sx - 3.0,
                                sy - 3.0,
                                sw + 6.0,
                                sh + 6.0,
                                r + 3.0,
                                col.argb(245),
                                2.0,
                            );
                        }
                        let cy = sy + sh * 0.5;
                        let (pad_l, pad_r, fs, kfs, cf, k_rect, t_rect) = if full_overview {
                            (
                                if is_left { 24.0 * z } else { 28.0 * z },
                                if is_left { 28.0 * z } else { 24.0 * z },
                                21.0 * z,
                                10.0 * z,
                                27.0 * z,
                                (sy + 19.0 * z, 15.0 * z),
                                (sy + 33.0 * z, 32.0 * z),
                            )
                        } else if sh < 60.0 {
                            let fs = (sh * 0.34).clamp(10.5, 14.5);
                            let kfs = (sh * 0.22).clamp(6.5, 9.0);
                            let cf = (sh * 0.52).clamp(13.0, 20.0);
                            (
                                16.0 * z,
                                16.0 * z,
                                fs,
                                kfs,
                                cf,
                                (sy + sh * 0.06, sh * 0.32),
                                (sy + sh * 0.38, sh * 0.58),
                            )
                        } else {
                            // Existing fan cards are 228×52 in world space (not the 336×82 overview
                            // slips); fit both text tiers inside that height instead of letting the
                            // larger mock offsets overflow the card.
                            let fs = (16.0 * z).clamp(11.5, 18.0);
                            let kfs = (8.5 * z).clamp(6.0, 10.0);
                            let cf = (23.0 * z).clamp(14.0, 26.0);
                            let pl = if is_left { 16.0 * z } else { 18.0 * z };
                            let pr = if is_left { 18.0 * z } else { 16.0 * z };
                            (
                                pl,
                                pr,
                                fs,
                                kfs,
                                cf,
                                (sy + sh * 0.095, sh * 0.36),
                                (sy + sh * 0.34, sh * 0.60),
                            )
                        };
                        let lx = sx + pad_l;
                        let chev_w = (11.0 * z).clamp(8.0, 11.0);
                        let count_w = if full_overview {
                            86.0 * z
                        } else {
                            (76.0 * z).max(52.0)
                        };
                        let content_r = sx + sw - pad_r;
                        let chev_x = content_r - chev_w;
                        let count_r = chev_x - 7.0 * z;
                        let name = self.core.folder_name(&n.key).to_string();
                        let lw = (count_r - count_w - lx).max(24.0);
                        let kicker = category_kicker(&n.key, &name);
                        draw_kicker_text(g, lx, k_rect.0, lw, k_rect.1, &kicker, kfs, deep);
                        self.folder_labels.insert(
                            n.key.clone(),
                            super::LabelLayout {
                                x: lx,
                                y: sy,
                                w: lw,
                                h: sh,
                                font_px: fs,
                            },
                        );
                        if !editing_this {
                            g.draw_text_aligned(
                                lx, t_rect.0, lw, t_rect.1, &name, fs, INK, 255, true, 0,
                            );
                        }
                        let count = self.core.view.count_of(&n.key);
                        let badge = format!("{count}");
                        let cc = if selected { CINNABAR } else { deep };
                        g.draw_display_text(
                            count_r - count_w,
                            sy,
                            count_w,
                            sh,
                            &badge,
                            cf,
                            cc,
                            255,
                            2,
                        );
                        let ccy = cy + 0.4 * z;
                        let cw = chev_w / 12.0;
                        let ch_col = if folio_accent {
                            CINNABAR.opaque()
                        } else {
                            WARM.ink_3.argb(230)
                        };
                        if n.expanded {
                            g.draw_polyline(
                                &[
                                    (chev_x + 2.3 * cw, ccy - 1.8 * cw),
                                    (chev_x + 6.0 * cw, ccy + 1.9 * cw),
                                    (chev_x + 9.7 * cw, ccy - 1.8 * cw),
                                ],
                                ch_col,
                                (1.55 * z).max(1.0),
                            );
                        } else {
                            g.draw_polyline(
                                &[
                                    (chev_x + 4.0 * cw, ccy - 3.7 * cw),
                                    (chev_x + 7.7 * cw, ccy),
                                    (chev_x + 4.0 * cw, ccy + 3.7 * cw),
                                ],
                                ch_col,
                                (1.6 * z).max(1.0),
                            );
                        }
                        if selected {
                            let label = if n.expanded { "展开中" } else { "选中" };
                            let sw_ = if n.expanded { 47.0 * z } else { 36.0 * z };
                            let sh_: f32 = 19.0 * z;
                            let stamp_x = sx + sw - 22.0 * z - sw_;
                            let stamp_y = sy - 11.0 * z;
                            hard_shadow(
                                g,
                                stamp_x,
                                stamp_y,
                                sw_,
                                sh_,
                                3.0 * z,
                                1.0 * z,
                                1.0 * z,
                                SEAL.argb(56),
                            );
                            g.fill_round_rect(
                                stamp_x,
                                stamp_y,
                                sw_,
                                sh_,
                                3.0 * z,
                                CINNABAR.opaque(),
                            );
                            g.stroke_round_rect(
                                stamp_x + 0.4 * z,
                                stamp_y + 0.4 * z,
                                sw_ - 0.8 * z,
                                sh_ - 0.8 * z,
                                2.6 * z,
                                WARM.cinnabar_lo.argb(220),
                                (0.8 * z).max(0.5),
                            );
                            g.draw_text_aligned(
                                stamp_x,
                                stamp_y - 0.3 * z,
                                sw_,
                                sh_,
                                label,
                                10.0 * z,
                                PAPER,
                                255,
                                true,
                                1,
                            );
                        }
                        if n.expanded && !selected {
                            let label = "展开中";
                            let sw_ = 47.0 * z;
                            let sh_: f32 = 19.0 * z;
                            let stamp_x = sx + sw - 22.0 * z - sw_;
                            let stamp_y = sy - 11.0 * z;
                            hard_shadow(
                                g,
                                stamp_x,
                                stamp_y,
                                sw_,
                                sh_,
                                3.0 * z,
                                1.0 * z,
                                1.0 * z,
                                SEAL.argb(56),
                            );
                            g.fill_round_rect(
                                stamp_x,
                                stamp_y,
                                sw_,
                                sh_,
                                3.0 * z,
                                CINNABAR.opaque(),
                            );
                            g.draw_text_aligned(
                                stamp_x,
                                stamp_y - 0.3 * z,
                                sw_,
                                sh_,
                                label,
                                10.0 * z,
                                PAPER,
                                255,
                                true,
                                1,
                            );
                        }
                    } else {
                        // Compact semantic display for dense maps; refined in the dense-view pass.
                        let _ = deep;
                        g.fill_round_rect(sx + 2.0 * z, sy + 3.0 * z, sw, sh, r, SEAL.argb(43));
                        g.fill_round_rect(sx, sy, sw, sh, r, PAPER.opaque());
                        g.fill_rect(sx, sy, sw, (4.0 * z).max(2.0), pigment.opaque());
                        g.stroke_round_rect(
                            sx + 0.5,
                            sy + 0.5,
                            sw - 1.0,
                            sh - 1.0,
                            r,
                            if selected {
                                CINNABAR.opaque()
                            } else {
                                SEAL.argb(220)
                            },
                            if selected { 1.6 } else { 1.0 },
                        );
                        let name = self.core.folder_name(&n.key);
                        let lx = sx + (6.0 * z).max(3.0);
                        let fs = (10.0 * z).clamp(5.5, 10.0);
                        let tw = (sw - (lx - sx) - (6.0 * z)).max(16.0);
                        g.draw_text_aligned(lx, sy, tw, sh, name, fs, INK, 255, true, 0);
                        let badge = format!("{}", self.core.view.count_of(&n.key));
                        let bw = g.measure_display_text(&badge, fs + 2.0);
                        g.draw_display_text(
                            sx + sw - bw - 4.0,
                            sy,
                            bw + 3.0,
                            sh,
                            &badge,
                            fs + 2.0,
                            if selected { CINNABAR } else { deep },
                            255,
                            2,
                        );
                    }
                }
                LayoutKind::App => {
                    let idx = n.color_idx.min(9);
                    let Some(item) = n.item_index.and_then(|ii| self.core.catalog.items.get(ii))
                    else {
                        continue;
                    };
                    let pigment = WARM.branch(idx);
                    let r = (4.0 * z).clamp(1.8, 6.0);
                    let alpha = if item.hidden { 150 } else { 255 };
                    let lifted = hovered || selected;
                    let highlights = self
                        .core
                        .view
                        .highlight_ranges
                        .get(&item.id)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    if z >= 0.42 {
                        let _ = (r, lifted, alpha);
                        super::paper_fan::draw_child_slip(
                            g,
                            if use_plates {
                                Some(&mut self.plate_cache)
                            } else {
                                None
                            },
                            &super::paper_fan::ChildSlipSpec {
                                x: sx,
                                y: sy,
                                w: sw,
                                h: sh,
                                z,
                                pigment,
                                selected,
                                hovered,
                                dimmed: item.hidden,
                                name: &item.name,
                                highlight: highlights,
                                is_record_only: item.kind == ItemKind::Other,
                                has_notes: !item.notes.is_empty(),
                            },
                        );
                    } else {
                        g.fill_round_rect(sx, sy, sw, sh, r, WARM.paper_hi.argb(alpha));
                        g.fill_rect(
                            sx,
                            sy,
                            (2.0 * z).max(1.0),
                            sh,
                            if selected {
                                CINNABAR.argb(alpha)
                            } else {
                                pigment.argb(alpha)
                            },
                        );
                        let fs = (8.5 * z).clamp(5.2, 7.4);
                        draw_text_highlighted(
                            g,
                            sx + 5.0,
                            sy,
                            sw - 8.0,
                            sh,
                            &item.name,
                            fs,
                            INK,
                            if item.hidden { 140 } else { 245 },
                            false,
                            0,
                            highlights,
                            CINNABAR,
                        );
                    }
                }
            }
        }

        // Edit mode's subtle resize affordance and alignment guides.
        if self.core.settings.canvas_mode == CanvasMode::Edit {
            if let Some(key) = self.selected.as_deref() {
                if let Some(n) = self.core.layout.node(key) {
                    if n.kind != LayoutKind::Root {
                        let hs = if self.resize.is_some() { 15.0 } else { 12.0 };
                        let hx = (n.x + n.w) * z + camx - hs * 0.5;
                        let hy = (n.y + n.h) * z + camy - hs * 0.5;
                        g.fill_round_rect(hx + 1.0, hy + 1.5, hs, hs, 3.5, SEAL.argb(56));
                        g.fill_round_rect(hx, hy, hs, hs, 3.5, CINNABAR.opaque());
                        g.stroke_round_rect(
                            hx + 0.6,
                            hy + 0.6,
                            hs - 1.2,
                            hs - 1.2,
                            3.0,
                            PAPER.opaque(),
                            1.3,
                        );
                        g.draw_line(
                            hx + hs * 0.32,
                            hy + hs * 0.68,
                            hx + hs * 0.68,
                            hy + hs * 0.32,
                            PAPER.opaque(),
                            1.3,
                        );
                    }
                }
            }
            if let Some(d) = &self.drag {
                if d.domain == DragDomain::Canvas && d.active {
                    let gap = self
                        .core
                        .layout
                        .node(&d.key)
                        .map(|n| {
                            (
                                (n.x * z + camx - 7.0),
                                (n.y * z + camy - 5.0),
                                n.w * z + 14.0,
                                n.h * z + 10.0,
                            )
                        })
                        .unwrap_or((-9999.0, -9999.0, 0.0, 0.0));
                    let dashed = |g: &mut GdiPlus,
                                  x1: f32,
                                  y1: f32,
                                  x2: f32,
                                  y2: f32,
                                  skip: (f32, f32, f32, f32)| {
                        let (dx, dy) = (x2 - x1, y2 - y1);
                        let len = (dx * dx + dy * dy).sqrt();
                        if len < 1.0 {
                            return;
                        }
                        let (ux, uy) = (dx / len, dy / len);
                        let mut s = 0.0;
                        while s < len {
                            let e = (s + 7.0).min(len);
                            let mid = (s + e) * 0.5;
                            let (mx, my) = (x1 + ux * mid, y1 + uy * mid);
                            if !(mx >= skip.0
                                && mx <= skip.0 + skip.2
                                && my >= skip.1
                                && my <= skip.1 + skip.3)
                            {
                                g.draw_line(
                                    x1 + ux * s,
                                    y1 + uy * s,
                                    x1 + ux * e,
                                    y1 + uy * e,
                                    CINNABAR.argb(110),
                                    1.0,
                                );
                            }
                            s += 12.0;
                        }
                    };
                    if let Some(gx) = d.guide_v {
                        let px = gx * z + camx;
                        dashed(g, px, view_top, px, view_bottom, gap);
                    }
                    if let Some(gy) = d.guide_h {
                        let py = gy * z + camy;
                        dashed(g, 0.0, py, w, py, gap);
                    }
                }
            }
        }

        if self.core.view.total == 0 && self.core.view.query_active {
            let cy = (view_top + view_bottom) * 0.5 - 20.0;
            g.draw_text_aligned(
                0.0,
                cy,
                w,
                30.0,
                "没有找到匹配的软件",
                19.0,
                WARM.ink_2,
                255,
                true,
                1,
            );
            g.draw_text_aligned(
                0.0,
                cy + 34.0,
                w,
                24.0,
                "按 Esc 清空搜索，回到完整树图",
                12.0,
                WARM.ink_3,
                230,
                false,
                1,
            );
        }
        let _ = soft_count;
        let _ = straight_count;
        if let Some(stats) = self.frame_stats.as_mut() {
            stats.nodes_ns += nodes_start.elapsed().as_nanos();
            stats.soft_edges += soft_count;
            stats.straight_edges += straight_count;
        }
    }

    fn draw_columns_canvas_v2(&mut self, w: f32, h: f32, _use_plates: bool) {
        use woodnote::ui::presentation as pres;
        let camx = self.core.camera.x;
        let camy = self.core.camera.y;
        let z = self.core.camera.zoom.clamp(0.5, 1.4);
        let view_top = super::CANVAS_CLIP_TOP;
        let view_bottom = h - chrome::STATUS_H;
        let selected = self.selected.clone();
        let hover = self.hover_key.clone();
        let layout = &self.core.layout;
        let root = &layout.nodes[0];
        let columns: Vec<usize> = layout
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.kind == LayoutKind::Folder && n.depth == 1)
            .map(|(i, _)| i)
            .collect();
        let owners = pres::top_column_owners(layout, &columns);
        let mut col_app_counts = vec![0usize; columns.len()];
        for (ni, n) in layout.nodes.iter().enumerate() {
            if n.kind == LayoutKind::App && n.w > 0.0 && n.h > 0.0 {
                if let Some(cpos) = owners[ni] {
                    col_app_counts[cpos] += 1;
                }
            }
        }
        let g = &mut self.gdip;
        self.node_screen.clear();
        self.folder_labels.clear();

        // Resting live nodes come from Jelly when a spring is still in flight.
        let cur = |key: &str| -> Option<(f32, f32)> {
            if let Some(j) = self.core.jelly.as_ref() {
                j.node_pos(key).map(|p| (p.x, p.y))
            } else {
                layout.node(key).map(|n| (n.x, n.y))
            }
        };
        let scr = |p: (f32, f32)| -> (f32, f32) { (p.0 * z + camx, p.1 * z + camy) };

        // The mock's ten root-to-column branches: ink-dark deep pigments, cinnabar only on
        // the selected branch, tiny dots resting on each paper column's top lip.
        for &ci in &columns {
            let col = &layout.nodes[ci];
            let Some((wx, wy)) = cur(&col.key) else {
                continue;
            };
            let cx = wx + col.w * 0.5;
            let dot_sx = cx * z + camx;
            let dot_sy = wy * z + camy;
            if dot_sx < -10.0
                || dot_sx > w + 10.0
                || dot_sy < view_top - 40.0
                || dot_sy > view_bottom
            {
                continue;
            }
            let sel = selected.as_deref() == Some(col.key.as_str());
            let color = if sel {
                CINNABAR
            } else {
                WARM.branch_deep(col.color_idx.min(9))
            };
            let width = if sel { 2.4 * z } else { 1.8 * z };
            let alpha = if sel { 255 } else { 209 };
            let is_mid = (cx - pres::STAGE_W * 0.5).abs() < 0.01;
            let start_x = if cx < pres::STAGE_W * 0.5 {
                548.0
            } else {
                692.0
            };
            let pts = if is_mid {
                [
                    scr((cx, 180.0)),
                    scr((cx, 180.0)),
                    scr((cx, wy)),
                    scr((cx, wy)),
                ]
            } else {
                [
                    scr((start_x, 170.0)),
                    scr((start_x + (cx - start_x) * 0.30, 150.0)),
                    scr((start_x + (cx - start_x) * 0.72, 150.0)),
                    scr((cx, wy)),
                ]
            };
            let minx = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
            let maxx = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
            let miny = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
            let maxy = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
            if maxx < -8.0 || minx > w + 8.0 || maxy < view_top || miny > view_bottom {
                continue;
            }
            if is_mid {
                g.draw_line(
                    pts[0].0,
                    pts[0].1,
                    pts[3].0,
                    pts[3].1,
                    color.argb(alpha),
                    width,
                );
            } else {
                g.draw_bezier(pts[0], pts[1], pts[2], pts[3], color.argb(alpha), width);
            }
            let dot = pts[3];
            let r = 3.4 * z;
            g.fill_ellipse(
                dot.0 - r,
                dot.1 - r,
                r * 2.0,
                r * 2.0,
                WARM.branch_deep(col.color_idx.min(9)).opaque(),
            );
        }

        // Compact ink seal: same ornaments as the overview, in the dense-root 160×110 frame.
        let (rx, ry) = cur(&root.key).unwrap_or((root.x, root.y));
        let sx = rx * z + camx;
        let sy = ry * z + camy;
        let sw = pres::DENSE_ROOT_RECT.2 * z;
        let sh = pres::DENSE_ROOT_RECT.3 * z;
        if rect_visible_in_viewport(
            sx - 8.0,
            sy - 8.0,
            sw + 16.0,
            sh + 16.0,
            w,
            view_top,
            view_bottom,
        ) {
            self.node_screen
                .insert(root.key.clone(), (sx - 2.0, sy - 2.0, sw + 4.0, sh + 4.0));
            let r = 7.0 * z;
            hard_shadow(g, sx, sy, sw, sh, r, 4.0 * z, 5.0 * z, SEAL.argb(77));
            g.fill_round_rect_vgradient(
                sx,
                sy,
                sw,
                sh,
                r,
                Rgb::new(58, 48, 41).opaque(),
                Rgb::new(26, 22, 18).opaque(),
            );
            g.stroke_round_rect(
                sx + 0.75 * z,
                sy + 0.75 * z,
                sw - 1.5 * z,
                sh - 1.5 * z,
                r - 0.75 * z,
                Rgb::new(15, 13, 11).opaque(),
                1.5 * z,
            );
            g.stroke_round_rect(
                sx + 4.0 * z,
                sy + 4.0 * z,
                sw - 8.0 * z,
                sh - 8.0 * z,
                3.0 * z,
                PAPER.argb(36),
                1.0 * z,
            );
            g.draw_display_text(
                sx + 15.0 * z,
                sy + 9.0 * z,
                118.0 * z,
                16.0 * z,
                "WOODNOTE",
                7.5 * z,
                PAPER,
                148,
                0,
            );
            g.draw_display_text(
                sx + 15.0 * z,
                sy + 23.0 * z,
                sw - 25.0 * z,
                48.0 * z,
                Display::Root.text(),
                33.0 * z,
                PAPER,
                255,
                0,
            );
            let stamp = 22.0 * z;
            let stx = sx + sw - 11.0 * z - stamp;
            let sty = sy + 11.0 * z;
            g.fill_round_rect(
                stx + 1.0 * z,
                sty + 1.0 * z,
                stamp,
                stamp,
                2.0 * z,
                Rgb::new(0, 0, 0).argb(77),
            );
            g.fill_round_rect(stx, sty, stamp, stamp, 2.0 * z, CINNABAR.opaque());
            g.stroke_round_rect(
                stx + 0.6 * z,
                sty + 0.6 * z,
                stamp - 1.2 * z,
                stamp - 1.2 * z,
                1.6 * z,
                PAPER.argb(56),
                0.8 * z,
            );
            g.draw_display_text(
                stx,
                sty - 0.4 * z,
                stamp,
                stamp,
                Display::Seal.text(),
                12.0 * z,
                PAPER,
                255,
                1,
            );
            let meta_y = sy + 60.0 * z;
            let bar_x = sx + 16.0 * z;
            let bar_y = sy + 68.0 * z;
            g.fill_round_rect(
                bar_x,
                bar_y,
                16.0 * z,
                2.0 * z,
                1.0 * z,
                WARM.cinnabar_hi.opaque(),
            );
            let label_x = bar_x + 22.0 * z;
            g.draw_display_text(
                label_x,
                meta_y,
                84.0 * z,
                19.0 * z,
                Display::RootLabel.text(),
                11.5 * z,
                PAPER,
                240,
                0,
            );
            let lw = g.measure_display_text(Display::RootLabel.text(), 11.5 * z);
            let dot_x = label_x + lw + 5.0 * z;
            let dot_w = g.measure_text("·", 10.0 * z, false);
            g.draw_text_aligned(
                dot_x,
                meta_y,
                dot_w + 2.0 * z,
                19.0 * z,
                "·",
                10.0 * z,
                PAPER,
                194,
                false,
                0,
            );
            let count_text = format!("{} 项", self.core.view.total);
            g.draw_text_aligned(
                dot_x + dot_w + 5.0 * z,
                meta_y,
                (sx + sw - 12.0 * z - (dot_x + dot_w + 5.0 * z)).max(8.0),
                19.0 * z,
                &count_text,
                10.0 * z,
                PAPER,
                194,
                false,
                0,
            );
        }

        // Columns and headers. Each paper column hosts the real app nodes beneath its header.
        for (cpos, &ci) in columns.iter().enumerate() {
            let col = &layout.nodes[ci];
            let Some((wx, wy)) = cur(&col.key) else {
                continue;
            };
            let cx = wx * z + camx;
            let cy = wy * z + camy;
            let cw = col.w * z;
            let apps = col_app_counts[cpos];
            let gaps = apps.saturating_sub(1) as f32;
            let ch = (pres::DENSE_HEAD_H
                + 3.0
                + apps as f32 * pres::DENSE_SLIP_H
                + gaps * pres::DENSE_SLIP_GAP
                + 3.0
                + 1.3)
                * z;
            if !rect_visible_in_viewport(cx - 4.0, cy, cw + 8.0, ch, w, view_top, view_bottom) {
                continue;
            }
            let is_selected = selected.as_deref() == Some(col.key.as_str());
            let is_hover = hover.as_deref() == Some(col.key.as_str());
            let pigment = WARM.branch(col.color_idx);
            let deep = WARM.branch_deep(col.color_idx.min(9));
            let rr = 3.0 * z;
            hard_shadow(
                g,
                cx,
                cy,
                cw,
                ch,
                rr,
                2.0 * z,
                3.0 * z,
                if is_selected {
                    CINNABAR.argb(64)
                } else {
                    SEAL.argb(43)
                },
            );
            paper_fill(g, cx, cy, cw, ch, rr, if is_hover { 120 } else { 72 });
            g.stroke_round_rect(
                cx + 0.65 * z,
                cy + 0.65 * z,
                cw - 1.3 * z,
                ch - 1.3 * z,
                rr - 0.65 * z,
                if is_selected {
                    CINNABAR.opaque()
                } else {
                    SEAL.opaque()
                },
                1.3 * z,
            );
            g.set_round_clip(cx, cy, cw, ch, rr);
            g.fill_rect(cx, cy, cw, 4.0 * z, pigment.opaque());
            g.restore_clip();
            let header_top = cy + 4.0 * z;
            g.draw_line(
                cx + 1.0 * z,
                header_top + 22.5 * z,
                cx + cw - 1.0 * z,
                header_top + 22.5 * z,
                SEAL.opaque(),
                1.2 * z,
            );
            let mid_y = header_top + 11.4 * z;
            g.fill_round_rect(
                cx + 7.0 * z,
                mid_y - 2.5 * z,
                5.0 * z,
                5.0 * z,
                1.0 * z,
                pigment.opaque(),
            );
            let name_x = cx + 16.0 * z;
            let count_rect_x = cx + cw - 5.0 * z - 20.0 * z;
            let name_w = (count_rect_x - 3.0 * z - name_x).max(10.0 * z);
            let name = self.core.folder_name(&col.key).to_string();
            g.draw_text_aligned(
                name_x,
                header_top - 1.5 * z,
                name_w,
                25.0 * z,
                &name,
                9.5 * z,
                INK,
                255,
                true,
                0,
            );
            let badge = format!("{}", self.core.view.count_of(&col.key));
            g.draw_display_text(
                count_rect_x,
                header_top - 2.0 * z,
                20.0 * z,
                26.0 * z,
                &badge,
                13.0 * z,
                if is_selected { CINNABAR } else { deep },
                255,
                2,
            );
            if self.drag.as_ref().and_then(|d| d.target.as_deref()) == Some(col.key.as_str()) {
                let ok = self.drag.as_ref().is_none_or(|d| d.target_valid);
                let dc = if ok { CINNABAR } else { WARM.rouge };
                g.draw_dashed_round_rect(
                    cx - 3.0,
                    cy - 3.0,
                    cw + 6.0,
                    34.0 * z,
                    6.0,
                    dc.opaque(),
                    2.0 * z,
                );
            }
            self.folder_labels.insert(
                col.key.clone(),
                super::LabelLayout {
                    x: name_x,
                    y: header_top,
                    w: name_w,
                    h: 23.0 * z,
                    font_px: 9.5 * z,
                },
            );
            self.node_screen.insert(
                col.key.clone(),
                (cx - 2.0, cy - 2.0, cw + 4.0, 27.0 * z + 4.0),
            );
        }

        // Tiny semantic slips: real App nodes, same names/notes status, read-only miniature type.
        let slip_text = Rgb::new(42, 35, 29);
        let mut slips = 0u64;
        for (ni, n) in layout.nodes.iter().enumerate() {
            if n.kind != LayoutKind::App || n.w <= 0.0 || n.h <= 0.0 {
                continue;
            }
            let Some((wx, wy)) = cur(&n.key) else {
                continue;
            };
            let ax = wx * z + camx;
            let ay = wy * z + camy;
            let aw = n.w * z;
            let ah = n.h * z;
            if !rect_visible_in_viewport(ax, ay, aw, ah, w, view_top, view_bottom) {
                continue;
            }
            let Some(cpos) = owners[ni] else {
                continue;
            };
            let col = &layout.nodes[columns[cpos]];
            let col_selected = selected.as_deref() == Some(col.key.as_str());
            let app_selected = selected.as_deref() == Some(n.key.as_str());
            let spinner = col_selected || app_selected;
            let pigment = if spinner {
                CINNABAR
            } else {
                WARM.branch(col.color_idx)
            };
            let rr = 1.5 * z;
            let Some(item) = n.item_index.and_then(|i| self.core.catalog.items.get(i)) else {
                continue;
            };
            let white = if app_selected || hover.as_deref() == Some(n.key.as_str()) {
                244u8
            } else {
                199u8
            };
            g.fill_round_rect(ax, ay, aw, ah, rr, WARM.paper_hi.argb(white));
            g.set_round_clip(ax, ay, aw, ah, rr);
            g.fill_rect(ax, ay, 2.0 * z, ah, pigment.opaque());
            g.restore_clip();
            g.stroke_round_rect(
                ax + 0.4 * z,
                ay + 0.4 * z,
                aw - 0.8 * z,
                ah - 0.8 * z,
                rr,
                if app_selected {
                    CINNABAR.opaque()
                } else {
                    SEAL.argb(97)
                },
                if app_selected { 1.25 * z } else { 0.8 * z },
            );
            let tx = ax + 6.0 * z;
            let tw = (aw - 6.0 * z - 3.8 * z).max(10.0);
            g.draw_text_aligned(
                tx,
                ay - 2.0 * z,
                tw,
                ah + 4.0 * z,
                &item.name,
                7.0 * z,
                slip_text,
                if item.hidden { 150 } else { 255 },
                false,
                0,
            );
            self.node_screen
                .insert(n.key.clone(), (ax - 1.0, ay - 1.0, aw + 2.0, ah + 2.0));
            slips += 1;
        }
        if let Some(stats) = self.frame_stats.as_mut() {
            stats.simple_nodes += slips;
            stats.detail_nodes += 1 + columns.len() as u64;
        }
    }
}

const PM_ROW: f32 = 34.0;
const PM_PAD: f32 = 6.0;
const PM_SEP: f32 = 11.0;

fn paper_menu_layout(
    items: &[super::menu::MenuItem],
    origin: (f32, f32),
    viewport: (f32, f32),
    width: f32,
    height_only: bool,
) -> super::menu::MenuGeometry {
    let height: f32 = PM_PAD * 2.0
        + items
            .iter()
            .map(|i| if i.separator { PM_SEP } else { PM_ROW })
            .sum::<f32>();
    let w = width.min(viewport.0 - 16.0);
    let h = height.min(viewport.1 - 16.0);
    let (x, y) = if height_only {
        (origin.0, origin.1)
    } else {
        (
            origin.0.min(viewport.0 - 8.0 - w).max(8.0),
            origin.1.min(viewport.1 - 8.0 - h).max(8.0),
        )
    };
    let mut rows = Vec::with_capacity(items.len());
    let mut cursor = y + PM_PAD;
    for item in items {
        let rh = if item.separator { PM_SEP } else { PM_ROW };
        rows.push(Rect::new(x, cursor, w, rh));
        cursor += rh;
    }
    super::menu::MenuGeometry {
        panel: Rect::new(x, y, w, h),
        rows,
    }
}

fn draw_paper_menu_panel(
    g: &mut GdiPlus,
    items: &[super::menu::MenuItem],
    geo: &super::menu::MenuGeometry,
    hover: Option<usize>,
    open_parent: Option<usize>,
) {
    let p = geo.panel;
    hard_shadow(g, p.x, p.y, p.w, p.h, 6.0, 5.0, 6.0, SEAL.argb(61));
    paper_fill(g, p.x, p.y, p.w, p.h, 6.0, 0);
    g.stroke_round_rect(
        p.x + 0.75,
        p.y + 0.75,
        p.w - 1.5,
        p.h - 1.5,
        5.25,
        SEAL.opaque(),
        1.5,
    );
    for (i, item) in items.iter().enumerate() {
        let row = geo.rows[i];
        if item.separator {
            let mid = row.y + row.h * 0.5;
            g.fill_rect(
                row.x + 12.0,
                mid,
                (row.w - 24.0).max(1.0),
                1.0,
                WARM.hairline.opaque(),
            );
            continue;
        }
        let lit = item.enabled && (hover == Some(i) || open_parent == Some(i));
        if lit {
            g.fill_rect(
                row.x + 1.5,
                row.y,
                (row.w - 3.0).max(1.0),
                row.h,
                WARM.paper_lo.opaque(),
            );
        }
        let cy = row.y + row.h * 0.5;
        let bx = row.x + 14.0;
        let by = cy - 7.0;
        if item.checked {
            g.fill_round_rect(bx, by, 14.0, 14.0, 2.0, CINNABAR.opaque());
            g.stroke_round_rect(
                bx + 0.4,
                by + 0.4,
                13.2,
                13.2,
                1.8,
                WARM.cinnabar_lo.opaque(),
                0.8,
            );
            g.draw_polyline(
                &[
                    (bx + 3.2, by + 7.2),
                    (bx + 5.8, by + 9.7),
                    (bx + 10.8, by + 4.3),
                ],
                PAPER.opaque(),
                1.8,
            );
        } else {
            g.stroke_round_rect(
                bx + 0.7,
                by + 0.7,
                12.6,
                12.6,
                1.4,
                WARM.ink_2.opaque(),
                1.4,
            );
        }
        let tx = row.x + 40.0;
        let label_col = if item.enabled { INK } else { WARM.ink_4 };
        g.draw_text_aligned(
            tx,
            row.y,
            (row.x + row.w - 16.0 - tx).max(20.0),
            row.h,
            &item.label,
            13.0,
            label_col,
            255,
            false,
            0,
        );
        if !item.shortcut.is_empty() {
            let sw = g.measure_text(item.shortcut, 12.0, false);
            g.draw_text_aligned(
                row.x + row.w - 14.0 - sw,
                row.y,
                sw + 1.0,
                row.h,
                item.shortcut,
                12.0,
                WARM.ink_4,
                255,
                false,
                2,
            );
        }
        if item.has_children() {
            let ax = row.x + row.w - 14.0 - 10.0;
            let ay = cy - 5.0;
            g.draw_polyline(
                &[
                    (ax + 3.8, ay + 2.2),
                    (ax + 7.4, ay + 5.0),
                    (ax + 3.8, ay + 7.8),
                ],
                WARM.ink_3.opaque(),
                1.4,
            );
        }
    }
}

impl WinApp {
    pub(super) fn draw_popup_menu_v2(&mut self, w: f32, h: f32) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let main = paper_menu_layout(&menu.items, menu.origin, (w, h), 278.0, false);
        menu.main = Some(main);
        let submenu = match (menu.sub, menu.main.as_ref()) {
            (Some(i), Some(main)) => {
                let children = &menu.items[i].children;
                let probe = paper_menu_layout(children, (0.0, 0.0), (w, h), 248.0, true);
                let size = (probe.panel.w, probe.panel.h);
                let fits_right = main.panel.x + main.panel.w + 7.0 + size.0 <= w - 8.0;
                let x = if fits_right {
                    main.panel.x + main.panel.w + 7.0
                } else {
                    main.panel.x - 7.0 - size.0
                };
                let parent = main.rows[i];
                let y = (parent.y - 6.0).min(h - 8.0 - size.1).max(8.0);
                Some(paper_menu_layout(children, (x, y), (w, h), 248.0, false))
            }
            _ => None,
        };
        menu.submenu = submenu;
        let (hover, open_parent) = (menu.hover, menu.sub);
        let Some(main) = menu.main.clone() else {
            return;
        };
        let sub = menu.sub.zip(menu.submenu.clone());
        let items = &menu.items;
        draw_paper_menu_panel(&mut self.gdip, items, &main, hover, open_parent);
        if let Some((i, geometry)) = sub {
            draw_paper_menu_panel(
                &mut self.gdip,
                &items[i].children,
                &geometry,
                menu.sub_hover,
                None,
            );
        }
    }

    pub(super) fn draw_layout_menu_v2(&mut self, w: f32, h: f32) {
        self.layout_menu_hits.clear();
        let (ax, ay, aw, ah) = self.layout_button_rect;
        if aw <= 0.0 || !self.layout_menu_open {
            return;
        }
        let current = self.core.settings.canvas_preset;
        let hovered = self.hover_action;
        let g = &mut self.gdip;
        let width = 196.0;
        let x = ax.min((w - width - 12.0).max(8.0));
        let y = (ay + ah + 6.0).min(h - 140.0).max(8.0);
        let sep_y = y + 6.0 + PM_ROW * 2.0 + 5.0;
        let reset_y = sep_y + 6.0;
        let height = 6.0 + PM_ROW * 2.0 + PM_SEP + PM_ROW + 6.0;
        let panel = Rect::new(x, y, width, height);
        hard_shadow(g, x, y, width, height, 6.0, 5.0, 6.0, SEAL.argb(61));
        paper_fill(g, x, y, width, height, 6.0, 0);
        g.stroke_round_rect(
            x + 0.75,
            y + 0.75,
            width - 1.5,
            height - 1.5,
            5.25,
            SEAL.opaque(),
            1.5,
        );
        let _ = panel;
        let mut hits = Vec::new();
        for (i, (style, label)) in [
            (CanvasStyle::Repel, "互斥排列"),
            (CanvasStyle::Tidy, "整齐排列"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = Rect::new(x + 1.5, y + 6.0 + i as f32 * PM_ROW, width - 3.0, PM_ROW);
            let action = Action::LayoutStyle(style);
            let checked = current.style == style;
            let cy = row.y + PM_ROW * 0.5;
            if hovered == Some(action) {
                g.fill_rect(row.x, row.y, row.w, row.h, WARM.paper_lo.opaque());
            }
            let bx = row.x + 12.5;
            let by = cy - 7.0;
            if checked {
                g.fill_round_rect(bx, by, 14.0, 14.0, 2.0, CINNABAR.opaque());
                g.stroke_round_rect(
                    bx + 0.4,
                    by + 0.4,
                    13.2,
                    13.2,
                    1.8,
                    WARM.cinnabar_lo.opaque(),
                    0.8,
                );
                g.draw_polyline(
                    &[
                        (bx + 3.2, by + 7.2),
                        (bx + 5.8, by + 9.7),
                        (bx + 10.8, by + 4.3),
                    ],
                    PAPER.opaque(),
                    1.8,
                );
            } else {
                g.stroke_round_rect(
                    bx + 0.7,
                    by + 0.7,
                    12.6,
                    12.6,
                    1.4,
                    WARM.ink_2.opaque(),
                    1.4,
                );
            }
            g.draw_text_aligned(
                row.x + 38.5,
                row.y,
                row.w - 50.0,
                row.h,
                label,
                13.0,
                INK,
                255,
                false,
                0,
            );
            hits.push(HitRegion {
                x: row.x,
                y: row.y,
                w: row.w,
                h: row.h,
                action,
            });
        }
        g.fill_rect(x + 12.0, sep_y, width - 24.0, 1.0, WARM.hairline.opaque());
        let reset = Rect::new(x + 1.5, reset_y, width - 3.0, PM_ROW);
        let manual = self.core.manual_layout();
        let rcol = if manual { INK } else { WARM.ink_4 };
        if manual && hovered == Some(Action::ResetCurrentLayout) {
            g.fill_rect(reset.x, reset.y, reset.w, reset.h, WARM.paper_lo.opaque());
        }
        g.draw_text_aligned(
            reset.x + 38.5,
            reset.y,
            reset.w - 50.0,
            reset.h,
            "重置当前布局…",
            13.0,
            rcol,
            255,
            false,
            0,
        );
        if manual {
            hits.push(HitRegion {
                x: reset.x,
                y: reset.y,
                w: reset.w,
                h: reset.h,
                action: Action::ResetCurrentLayout,
            });
        }
        self.layout_menu_hits = hits;
    }
}
