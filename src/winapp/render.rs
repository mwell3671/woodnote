#![allow(dead_code)]
use std::collections::HashMap;

use softquick::model::ItemKind;
use softquick::settings::{CanvasMode, ViewMode};
use softquick::ui::layout::LayoutKind;
use softquick::ui::physics::{edge_controls, rect_edge_anchors, Vec2};
use softquick::ui::theme::{Rgb, WARM};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, HDC, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowTextLengthW, MoveWindow, ShowWindow, SW_HIDE, SW_SHOW,
};

use super::{Action, DragDomain, EditorKind, HitRegion, WinApp};
use crate::gdi::BackBuffer;

const BAR_X: f32 = 16.0;
const BAR_Y: f32 = 12.0;
const BAR_H: f32 = 52.0;
const CONTENT_TOP: f32 = 72.0;
const STATUS_H: f32 = 32.0;
const OUTLINE_ROW_FOLDER: f32 = 42.0;
const OUTLINE_ROW_APP: f32 = 34.0;
const OUTLINE_INDENT: f32 = 24.0;

fn argb(c: Rgb, a: u8) -> u32 {
    c.argb(a)
}

/// Light dashed alignment guides with a breathing gap around the card being placed.
fn draw_dashed_guide(
    g: &mut crate::gdi::GdiPlus,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    argb_color: u32,
    skip: (f32, f32, f32, f32),
) {
    let (dx, dy) = (x2 - x1, y2 - y1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let dash = 7.0;
    let period = 12.0;
    let mut s = 0.0f32;
    while s < len {
        let e = (s + dash).min(len);
        let mid = (s + e) * 0.5;
        let mx = x1 + ux * mid;
        let my = y1 + uy * mid;
        let inside_gap =
            mx >= skip.0 && mx <= skip.0 + skip.2 && my >= skip.1 && my <= skip.1 + skip.3;
        if !inside_gap {
            g.draw_line(
                x1 + ux * s,
                y1 + uy * s,
                x1 + ux * e,
                y1 + uy * e,
                argb_color,
                1.0,
            );
        }
        s += period;
    }
}

impl WinApp {
    pub fn on_paint(&mut self, hwnd: HWND) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = windows::Win32::Foundation::RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            self.apply_viewport(rc.right - rc.left, rc.bottom - rc.top);
            let recreate = match &self.back {
                None => true,
                Some(b) => b.w != self.pixel_w || b.h != self.pixel_h,
            };
            if recreate {
                // Detach GDI+ from the old surface first, then allocate a pristine back-buffer.
                // Reusing/reselecting bitmaps in a GDI memory DC can leave an old graphics clip.
                self.gdip.end();
                self.back = None;
                self.back = BackBuffer::new(self.pixel_w, self.pixel_h);
                if let Some(b) = &self.back {
                    self.gdip.begin(b.dc);
                }
            }
            let has_back = self.back.is_some();
            if has_back {
                self.draw_all();
                if let Some(b) = &self.back {
                    b.present(hdc);
                }
            }
            let _ = EndPaint(hwnd, &ps);
        }
    }

    pub(super) fn draw_all(&mut self) {
        let w = self.client_w as f32;
        let h = self.client_h as f32;
        // All drawing below is authored in logical pixels; GDI+ maps it to the physical
        // back-buffer. On maximize/fullscreen the entire interface grows together.
        self.gdip.set_world_scale(self.ui_scale);
        {
            let g = &mut self.gdip;
            g.fill_round_rect_vgradient(
                0.0,
                0.0,
                w,
                h,
                0.0,
                WARM.canvas_top.opaque(),
                WARM.canvas_bottom.opaque(),
            );
            // A barely-there warm light bloom replaces the old decorative colour discs.
            g.fill_round_rect_vgradient(
                w * 0.18,
                0.0,
                w * 0.64,
                h * 0.2,
                0.0,
                WARM.paper.lighten(0.2).argb(42),
                WARM.paper.argb(0),
            );
        }
        self.node_screen.clear();
        self.outline_hits.clear();
        match self.core.settings.view {
            ViewMode::Outline => self.draw_outline(w, h),
            ViewMode::Canvas => self.draw_canvas(w, h),
        }
        self.draw_toolbar_v2(w, h);
        self.draw_status(w, h);
        if let Some(ed) = self.editor.clone() {
            self.draw_editor_backdrop(&ed);
        }
    }

    // ------------------------------------------------------------------ outline view
    fn draw_outline(&mut self, w: f32, h: f32) {
        let g = &mut self.gdip;
        let panel_y = 72.0;
        let panel_w = (w - 48.0).clamp(100.0, 960.0);
        let panel_x = ((w - panel_w) * 0.5).floor();
        let panel_h = (h - STATUS_H - panel_y - 8.0).max(80.0);
        self.outline_content = (panel_x, panel_y, panel_w, panel_h);
        // Soft layered shadow + centred warm paper sheet (a page, not a stretched dashboard).
        g.round_rect(
            panel_x + 1.0,
            panel_y + 7.0,
            panel_w - 2.0,
            panel_h,
            16.0,
            Some(WARM.shadow.argb(11)),
            None,
        );
        g.round_rect(
            panel_x,
            panel_y + 3.0,
            panel_w,
            panel_h,
            16.0,
            Some(WARM.shadow.argb(12)),
            None,
        );
        g.round_rect(
            panel_x,
            panel_y,
            panel_w,
            panel_h,
            16.0,
            Some(WARM.panel.argb(246)),
            Some((WARM.border.argb(210), 1.0)),
        );
        // A faint warm inner highlight line along the top.
        g.draw_line(
            panel_x + 26.0,
            panel_y + 1.2,
            panel_x + panel_w - 26.0,
            panel_y + 1.2,
            WARM.paper.lighten(0.9).argb(210),
            1.0,
        );

        let inner_x = panel_x + 16.0;
        let inner_y = panel_y + 11.0;
        let inner_w = panel_w - 32.0;
        let inner_h = panel_h - 22.0;

        // Row geometry first (heights vary slightly between folders and apps).
        let mut heights: Vec<f32> = Vec::with_capacity(self.core.rows.len());
        let mut total = 0.0f32;
        for r in &self.core.rows {
            let rh = match r.kind {
                softquick::ui::outline::RowKind::App => OUTLINE_ROW_APP,
                _ => OUTLINE_ROW_FOLDER,
            };
            heights.push(rh);
            total += rh;
        }
        let max_scroll = (total - inner_h + 6.0).max(0.0);
        self.outline_scroll_max = max_scroll;
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
        if self.scroll < 0.0 {
            self.scroll = 0.0;
        }

        let mut y = inner_y + 3.0 - self.scroll;
        let right_limit = inner_x + inner_w - 18.0;
        for (i, row) in self.core.rows.iter().enumerate() {
            let rh = heights[i];
            let row_x = inner_x + 2.0;
            let row_w = inner_w - 4.0;
            let top = y;
            let bottom = y + rh;
            // Only paint whole rows inside the paper page: never leave a half-cut title at the rim.
            if top >= inner_y - 0.5 && bottom <= inner_y + inner_h - 1.0 {
                let key = row.key.as_str();
                let rect_screen = (row_x, top + 1.0, row_w, rh - 2.0);
                let hovered = self.hover_key.as_deref() == Some(key);
                let selected = self.selected.as_deref() == Some(key);
                if selected || hovered {
                    let col = if selected {
                        WARM.accent_soft.argb(190)
                    } else {
                        WARM.panel_alt.argb(150)
                    };
                    g.fill_round_rect(
                        rect_screen.0,
                        rect_screen.1,
                        rect_screen.2,
                        rect_screen.3,
                        10.0,
                        col,
                    );
                }
                if selected {
                    let idx = row.color_idx.min(7);
                    let bcol = WARM.branch(idx);
                    g.fill_round_rect(
                        rect_screen.0 + 4.0,
                        rect_screen.1 + 6.0,
                        3.0,
                        rect_screen.3 - 12.0,
                        1.5,
                        bcol.argb(220),
                    );
                }
                let cy = top + rh * 0.5;
                match row.kind {
                    softquick::ui::outline::RowKind::Root => {
                        let x = row_x + 18.0;
                        g.fill_ellipse(x, cy - 8.0, 16.0, 16.0, WARM.root_fill.argb(240));
                        g.fill_ellipse(x + 6.2, cy - 3.6, 3.6, 3.6, WARM.root_text.argb(235));
                        g.draw_text_aligned(
                            x + 26.0,
                            top,
                            200.0,
                            rh,
                            &row.label,
                            16.0,
                            WARM.ink,
                            255,
                            true,
                            0,
                        );
                        let lw = g.measure_text(&row.label, 16.0, true);
                        let badge = format!("{}", row.count);
                        let bw = g.measure_text(&badge, 11.5, true) + 18.0;
                        let bh = 22.0;
                        let bx = x + 26.0 + lw + 10.0;
                        g.fill_round_rect(
                            bx,
                            cy - bh * 0.5,
                            bw,
                            bh,
                            bh * 0.5,
                            WARM.root_fill.argb(22),
                        );
                        g.draw_text_aligned(
                            bx,
                            cy - bh * 0.5,
                            bw,
                            bh,
                            &badge,
                            11.5,
                            WARM.ink_soft,
                            255,
                            true,
                            1,
                        );
                    }
                    softquick::ui::outline::RowKind::Folder => {
                        let depth = row.depth.max(1);
                        let x0 = row_x + 18.0 + (depth as f32 - 1.0) * OUTLINE_INDENT;
                        // ancestor guide lines
                        for d in 1..depth {
                            let gx = row_x + 25.0 + (d as f32 - 1.0) * OUTLINE_INDENT;
                            g.draw_line(gx, top, gx, bottom, WARM.border.argb(110), 1.0);
                        }
                        let idx = row.color_idx.min(7);
                        let bcol = WARM.branch(idx);
                        let bdeep = WARM.branch_deep(idx);
                        if row.expanded {
                            g.draw_line(
                                x0 + 1.0,
                                cy - 2.0,
                                x0 + 4.5,
                                cy + 1.5,
                                bdeep.argb(210),
                                1.6,
                            );
                            g.draw_line(
                                x0 + 4.5,
                                cy + 1.5,
                                x0 + 8.0,
                                cy - 2.0,
                                bdeep.argb(210),
                                1.6,
                            );
                        } else {
                            g.draw_line(x0 + 2.5, cy - 3.5, x0 + 6.0, cy, bdeep.argb(210), 1.6);
                            g.draw_line(x0 + 6.0, cy, x0 + 2.5, cy + 3.5, bdeep.argb(210), 1.6);
                        }
                        g.fill_ellipse(x0 + 15.0, cy - 4.2, 8.4, 8.4, bcol.argb(238));
                        let lx = x0 + 31.0;
                        let dark = if row.hidden_item { 130 } else { 255 };
                        g.draw_text_aligned(
                            lx,
                            top,
                            right_limit - lx,
                            rh,
                            &row.label,
                            15.0,
                            WARM.ink,
                            dark,
                            true,
                            0,
                        );
                        let lw = g.measure_text(&row.label, 15.0, true);
                        let badge = format!("{}", row.count);
                        let bw = g.measure_text(&badge, 11.5, true) + 18.0;
                        let bh = 22.0;
                        let bx = (lx + lw + 10.0).min(right_limit - bw - 4.0);
                        g.fill_round_rect(bx, cy - bh * 0.5, bw, bh, bh * 0.5, bcol.argb(62));
                        g.draw_text_aligned(
                            bx,
                            cy - bh * 0.5,
                            bw,
                            bh,
                            &badge,
                            11.5,
                            bdeep,
                            245,
                            true,
                            1,
                        );
                    }
                    softquick::ui::outline::RowKind::App => {
                        let depth = row.depth.max(1);
                        let x0 = row_x + 18.0 + (depth as f32 - 1.0) * OUTLINE_INDENT;
                        for d in 1..depth {
                            let gx = row_x + 25.0 + (d as f32 - 1.0) * OUTLINE_INDENT;
                            g.draw_line(gx, top, gx, bottom, WARM.border.argb(96), 1.0);
                        }
                        let idx = row.color_idx.min(7);
                        let bcol = WARM.branch(idx);
                        g.fill_ellipse(x0 + 5.5, cy - 2.8, 5.6, 5.6, bcol.argb(205));
                        let lx = x0 + 21.0;
                        let alpha = if row.hidden_item { 120 } else { 255 };
                        // Fixed secondary column: notes/publisher line up like a well-set ledger.
                        let secondary_x = inner_x + 266.0;
                        g.draw_text_aligned(
                            lx,
                            top,
                            (secondary_x - lx - 14.0).max(40.0),
                            rh,
                            &row.label,
                            13.8,
                            WARM.ink,
                            alpha,
                            false,
                            0,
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
                        if secondary_x < right_limit - 40.0 && !secondary.is_empty() {
                            g.draw_text_aligned(
                                secondary_x,
                                top,
                                right_limit - secondary_x,
                                rh,
                                &secondary,
                                12.0,
                                WARM.ink_soft,
                                if row.hidden_item { 110 } else { 218 },
                                false,
                                0,
                            );
                        }
                    }
                }
                self.outline_hits.push((
                    row.key.clone(),
                    rect_screen.0,
                    rect_screen.1,
                    rect_screen.2,
                    rect_screen.3,
                ));
            }
            y += rh;
        }

        // Scrollbar.
        self.outline_thumb = None;
        if max_scroll > 0.0 {
            let track_x = inner_x + inner_w - 8.0;
            let track_y = inner_y + 2.0;
            let track_h = inner_h - 4.0;
            g.fill_round_rect(track_x, track_y, 4.0, track_h, 2.0, WARM.border.argb(90));
            let frac = (inner_h / (total + 12.0)).clamp(0.08, 1.0);
            let thumb_h = (track_h * frac).max(34.0);
            let thumb_y = track_y
                + (track_h - thumb_h)
                    * if max_scroll > 0.0 {
                        self.scroll / max_scroll
                    } else {
                        0.0
                    };
            g.fill_round_rect(
                track_x - 0.5,
                thumb_y,
                5.0,
                thumb_h,
                2.5,
                WARM.accent.argb(155),
            );
            self.outline_thumb = Some((track_x - 6.0, track_y, 18.0, track_h));
        }

        // Drag feedback in the outline: highlight the folder that will receive the item and float a ghost label.
        if let Some(d) = &self.drag {
            if d.domain == DragDomain::Outline && d.active {
                if let Some(t) = d.target.as_deref() {
                    if let Some((_, rx, ry, rw, rh)) =
                        self.outline_hits.iter().find(|(k, _, _, _, _)| k == t)
                    {
                        let idx = self.core.view.color_of(t).min(12);
                        g.fill_round_rect(
                            rx - 1.0,
                            ry - 1.0,
                            rw + 2.0,
                            rh + 2.0,
                            11.0,
                            WARM.branch(idx).argb(42),
                        );
                        g.stroke_round_rect(
                            rx - 0.5,
                            ry - 0.5,
                            rw + 1.0,
                            rh + 1.0,
                            11.0,
                            WARM.branch(idx).argb(225),
                            2.0,
                        );
                    }
                }
                let gw = 178.0;
                let gh = 30.0;
                let gx = d.pointer.0 + 14.0;
                let gy = d.pointer.1 + 12.0;
                let idx = d.color_idx.min(7);
                g.fill_round_rect(gx + 2.0, gy + 5.0, gw, gh, 11.0, WARM.shadow.argb(44));
                g.fill_round_rect(gx, gy, gw, gh, 11.0, WARM.branch(idx).argb(238));
                g.stroke_round_rect(
                    gx + 0.5,
                    gy + 0.5,
                    gw - 1.0,
                    gh - 1.0,
                    10.5,
                    WARM.on_accent.argb(195),
                    1.2,
                );
                g.fill_ellipse(
                    gx + 15.0 - 3.0,
                    gy + gh * 0.5 - 3.0,
                    6.0,
                    6.0,
                    WARM.on_accent.argb(225),
                );
                g.draw_text_aligned(
                    gx + 26.0,
                    gy,
                    gw - 36.0,
                    gh,
                    &d.label,
                    12.6,
                    WARM.on_accent,
                    255,
                    true,
                    0,
                );
            }
        }

        // Empty / no-result hint.
        if self.core.view.total == 0 {
            let (msg, sub) = if self.core.view.query_active {
                ("没有找到匹配的软件", "试试更短的关键词，或按 Esc 清空搜索")
            } else {
                (
                    "这里还没有软件",
                    "点「刷新」扫描已安装软件，或试试「全盘深挖」",
                )
            };
            let cy = inner_y + inner_h * 0.5 - 18.0;
            g.draw_text_aligned(
                inner_x,
                cy,
                inner_w,
                30.0,
                msg,
                18.0,
                WARM.ink_soft,
                230,
                true,
                1,
            );
            g.draw_text_aligned(
                inner_x,
                cy + 34.0,
                inner_w,
                24.0,
                sub,
                12.0,
                WARM.muted,
                220,
                false,
                1,
            );
        }
    }

    // ------------------------------------------------------------------ canvas view
    fn draw_canvas(&mut self, w: f32, h: f32) {
        let camx = self.core.camera.x;
        let camy = self.core.camera.y;
        let z = self.core.camera.zoom.max(0.05);
        let view_top = 66.0;
        let view_bottom = h - STATUS_H;
        let paint_order = self.visual_order();
        let g = &mut self.gdip;

        // Edit mode shows a quiet 24px placement grid; life mode keeps the paper clean.
        if self.core.settings.canvas_mode == CanvasMode::Edit {
            let step = 24.0 * z;
            if step >= 9.0 {
                let grid_color = Rgb::new(199, 177, 149);
                let start_x = (camx % step + step) % step;
                let start_y = (camy % step + step) % step;
                let r = (0.8 + z * 0.3).clamp(0.8, 1.25);
                let mut yy = start_y;
                while yy < view_bottom {
                    if yy >= view_top {
                        let mut xx = start_x;
                        while xx < w {
                            g.fill_ellipse(xx - r, yy - r, r * 2.0, r * 2.0, grid_color.argb(64));
                            xx += step;
                        }
                    }
                    yy += step;
                }
            }
        }

        // Edges first. Resting branches are exact cubic Béziers (never spline overshoot).
        // Only lines whose endpoints/particles are actually in motion use the soft jelly curve.
        let jelly_ref = self.core.jelly.as_ref();
        let jelly_active =
            jelly_ref.map(|j| j.is_active()).unwrap_or(false) && self.core.settings.animation;
        let to_screen = |p: Vec2| -> (f32, f32) { (p.x * z + camx, p.y * z + camy) };
        for (i, e) in self.core.layout.edges.iter().enumerate() {
            if let Some(j) = jelly_ref {
                if !j.node_visible(&e.from) || !j.node_visible(&e.to) {
                    continue;
                }
            }
            let (from_w, to_w) = if let Some(j) = jelly_ref {
                let Some(a) = j.nodes.get(&e.from) else {
                    continue;
                };
                let Some(b) = j.nodes.get(&e.to) else {
                    continue;
                };
                rect_edge_anchors((a.pos.x, a.pos.y, a.w, a.h), (b.pos.x, b.pos.y, b.w, b.h))
            } else {
                let Some(a) = self.core.layout.node(&e.from) else {
                    continue;
                };
                let Some(b) = self.core.layout.node(&e.to) else {
                    continue;
                };
                rect_edge_anchors((a.x, a.y, a.w, a.h), (b.x, b.y, b.w, b.h))
            };
            let (c1_w, c2_w) = edge_controls(from_w, to_w);
            let corners = [
                to_screen(from_w),
                to_screen(c1_w),
                to_screen(c2_w),
                to_screen(to_w),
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
            let idx = e.color_idx.min(7);
            let col = WARM.branch(idx);
            let dragging = self.drag.as_ref().filter(|d| {
                d.domain == DragDomain::Canvas
                    && d.active
                    && self.core.settings.canvas_mode == CanvasMode::Life
            });
            let related = dragging
                .map(|d| e.from == d.key || e.to == d.key)
                .unwrap_or(false);
            let base_w = if e.depth <= 1 { 1.8 } else { 1.05 };
            let width = (base_w * z.clamp(0.75, 1.25)).clamp(0.85, 2.6);
            let (alpha, glow): (u8, bool) = if dragging.is_some() {
                if related {
                    if e.depth <= 1 {
                        (225, true)
                    } else {
                        (172, false)
                    }
                } else {
                    (58, false)
                }
            } else {
                (if e.depth <= 1 { 190 } else { 90 }, false)
            };
            let use_jelly_curve = jelly_active && (dragging.is_none() || related);
            if use_jelly_curve {
                if let Some(j) = jelly_ref {
                    let pts_world = j.edge_points(i);
                    if pts_world.len() >= 2 {
                        let pts: Vec<(f32, f32)> =
                            pts_world.iter().map(|&p| to_screen(p)).collect();
                        if glow {
                            g.draw_soft_chain(&pts, col.argb(26), width + 3.0);
                        }
                        g.draw_soft_chain(
                            &pts,
                            col.argb(alpha),
                            if glow { width + 0.35 } else { width },
                        );
                        continue;
                    }
                }
            }
            let p = corners;
            if glow {
                g.draw_bezier(p[0], p[1], p[2], p[3], col.argb(26), width + 3.0);
            }
            g.draw_bezier(p[0], p[1], p[2], p[3], col.argb(alpha), width);
        }

        // Nodes.
        let mut boxes: HashMap<String, (f32, f32, f32, f32)> =
            HashMap::with_capacity(self.core.layout.nodes.len());
        // Paint selected / hovered nodes last so a hand-placed node can never be hidden beneath a sibling.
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
            boxes.insert(n.key.clone(), (sx, sy, sw, sh));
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
            let hovered = self.hover_key.as_deref() == Some(n.key.as_str());
            let selected = self.selected.as_deref() == Some(n.key.as_str());
            let target_here = self
                .drag
                .as_ref()
                .and_then(|d| d.target.as_deref())
                .map(|t| t == n.key.as_str())
                .unwrap_or(false);
            let target_valid = self.drag.as_ref().map(|d| d.target_valid).unwrap_or(true);
            match n.kind {
                LayoutKind::Root => {
                    let r = (20.0 * z).clamp(9.0, 34.0);
                    g.fill_round_rect(sx + 1.5 * z, sy + 9.0 * z, sw, sh, r, WARM.shadow.argb(24));
                    g.fill_round_rect(sx + 1.0 * z, sy + 4.5 * z, sw, sh, r, WARM.shadow.argb(20));
                    g.fill_round_rect_vgradient(
                        sx,
                        sy,
                        sw,
                        sh,
                        r,
                        WARM.root_fill.lighten(0.08).opaque(),
                        WARM.root_fill_2.opaque(),
                    );
                    if hovered || selected {
                        g.stroke_round_rect(
                            sx + 1.0,
                            sy + 1.0,
                            sw - 2.0,
                            sh - 2.0,
                            r - 1.0,
                            WARM.accent.argb(if selected { 230 } else { 150 }),
                            if selected { 2.0 } else { 1.4 },
                        );
                    }
                    if target_here {
                        let col = if target_valid {
                            WARM.accent
                        } else {
                            WARM.danger
                        };
                        g.stroke_round_rect(
                            sx - 4.0,
                            sy - 4.0,
                            sw + 8.0,
                            sh + 8.0,
                            r + 4.0,
                            col.argb(235),
                            2.4,
                        );
                    }
                    if z >= 0.42 {
                        let fs = (18.0 * z).clamp(9.0, 25.0);
                        g.draw_text_aligned(
                            sx + 23.0 * z,
                            sy + 9.0 * z,
                            sw - 56.0 * z,
                            27.0 * z,
                            "全部软件",
                            fs,
                            WARM.root_text,
                            255,
                            true,
                            0,
                        );
                        let sub = format!("{} 个软件", self.core.view.total);
                        g.draw_text_aligned(
                            sx + 23.0 * z,
                            sy + 40.0 * z,
                            sw - 34.0 * z,
                            18.0 * z,
                            &sub,
                            (11.5 * z).clamp(7.0, 15.0),
                            WARM.root_text,
                            184,
                            false,
                            0,
                        );
                    } else if z > 0.18 {
                        // Dense multi-branch view: keep the title legible instead of a black pill.
                        g.draw_text_aligned(
                            sx + 16.0 * z,
                            sy,
                            sw - 24.0 * z,
                            sh,
                            "全部软件",
                            9.8,
                            WARM.root_text,
                            255,
                            true,
                            0,
                        );
                    }
                    // Tiny three-branch emblem on the right edge of the root card.
                    if z > 0.55 {
                        let ex = sx + sw - 30.0 * z;
                        let ey = sy + sh * 0.5;
                        let c = WARM.accent.lighten(0.26);
                        g.draw_line(
                            ex - 8.0 * z,
                            ey,
                            ex + 5.0 * z,
                            ey,
                            c.argb(210),
                            (1.5 * z).clamp(1.0, 2.5),
                        );
                        g.draw_line(
                            ex - 1.0 * z,
                            ey,
                            ex - 1.0 * z,
                            ey - 8.0 * z,
                            c.argb(210),
                            (1.5 * z).clamp(1.0, 2.5),
                        );
                        g.draw_line(
                            ex - 1.0 * z,
                            ey,
                            ex + 3.0 * z,
                            ey + 8.0 * z,
                            c.argb(210),
                            (1.5 * z).clamp(1.0, 2.5),
                        );
                        g.fill_ellipse(ex - 11.0 * z, ey - 2.2 * z, 4.4 * z, 4.4 * z, c.argb(235));
                        g.fill_ellipse(ex - 3.0 * z, ey - 10.0 * z, 4.6 * z, 4.6 * z, c.argb(235));
                        g.fill_ellipse(ex + 1.0 * z, ey + 6.2 * z, 4.2 * z, 4.2 * z, c.argb(235));
                    }
                }
                LayoutKind::Folder => {
                    let idx = n.color_idx.min(7);
                    let base = if hovered {
                        WARM.branch_fill_hover(idx)
                    } else {
                        WARM.branch_fill(idx)
                    };
                    let deep = WARM.branch_deep(idx);
                    let r = (16.0 * z).clamp(7.0, 28.0);
                    g.fill_round_rect(sx + 1.0 * z, sy + 4.0 * z, sw, sh, r, WARM.shadow.argb(18));
                    g.fill_round_rect(sx, sy, sw, sh, r, base.opaque());
                    let border_col = if selected {
                        deep.argb(235)
                    } else if hovered {
                        WARM.branch(idx).argb(215)
                    } else {
                        WARM.branch(idx).argb(145)
                    };
                    g.stroke_round_rect(
                        sx,
                        sy,
                        sw,
                        sh,
                        r,
                        border_col,
                        if selected {
                            2.0
                        } else if hovered {
                            1.6
                        } else {
                            1.25
                        },
                    );
                    if target_here {
                        let col = if target_valid {
                            WARM.accent
                        } else {
                            WARM.danger
                        };
                        g.stroke_round_rect(
                            sx - 4.0,
                            sy - 4.0,
                            sw + 8.0,
                            sh + 8.0,
                            r + 4.0,
                            col.argb(95),
                            5.0,
                        );
                        g.stroke_round_rect(
                            sx - 3.0,
                            sy - 3.0,
                            sw + 6.0,
                            sh + 6.0,
                            r + 3.0,
                            col.argb(240),
                            2.4,
                        );
                    }
                    if z >= 0.42 {
                        let cy = sy + sh * 0.5;
                        let dot_r = (3.6 * z).clamp(2.2, 5.5);
                        g.fill_ellipse(
                            sx + 19.0 * z - dot_r,
                            cy - dot_r,
                            dot_r * 2.0,
                            dot_r * 2.0,
                            WARM.branch(idx).argb(235),
                        );
                        let name = self.core.folders.name_of(&n.key).to_string();
                        let fs = (15.0 * z).clamp(8.0, 22.0);
                        let lx = sx + 34.0 * z;
                        g.draw_text_aligned(
                            lx,
                            sy,
                            sw - 88.0 * z,
                            sh,
                            &name,
                            fs,
                            WARM.ink,
                            255,
                            true,
                            0,
                        );
                        // Count badge.
                        let count = self.core.view.count_of(&n.key);
                        let badge = format!("{count}");
                        let bf = (11.5 * z).clamp(7.0, 16.0);
                        let bw = g.measure_text(&badge, bf, true) + 18.0 * z;
                        let bx = sx + sw - 14.0 * z - bw;
                        let bh = (22.0 * z).clamp(13.0, 28.0);
                        g.fill_round_rect(
                            bx,
                            cy - bh * 0.5,
                            bw,
                            bh,
                            bh * 0.5,
                            WARM.branch(idx).argb(64),
                        );
                        g.draw_text_aligned(
                            bx,
                            cy - bh * 0.5,
                            bw,
                            bh,
                            &badge,
                            bf,
                            deep,
                            245,
                            true,
                            1,
                        );
                        // Collapse chevron when the folder has children.
                        let has_children = self
                            .core
                            .view
                            .children
                            .get(&n.key)
                            .map(|v| !v.is_empty())
                            .unwrap_or(false)
                            || !self.core.view.items_in(&n.key).is_empty();
                        if has_children {
                            let ax = bx - 14.0 * z;
                            let lw = (3.6 * z).clamp(1.7, 4.2);
                            if n.expanded {
                                g.draw_line(
                                    ax - lw,
                                    cy - lw * 0.4,
                                    ax,
                                    cy + lw * 0.6,
                                    deep.argb(185),
                                    lw,
                                );
                                g.draw_line(
                                    ax,
                                    cy + lw * 0.6,
                                    ax + lw,
                                    cy - lw * 0.4,
                                    deep.argb(185),
                                    lw,
                                );
                            } else {
                                g.draw_line(
                                    ax - lw * 0.4,
                                    cy - lw,
                                    ax + lw * 0.6,
                                    cy,
                                    deep.argb(185),
                                    lw,
                                );
                                g.draw_line(
                                    ax + lw * 0.6,
                                    cy,
                                    ax - lw * 0.4,
                                    cy + lw,
                                    deep.argb(185),
                                    lw,
                                );
                            }
                        }
                    } else if z > 0.18 {
                        let name = self.core.folders.name_of(&n.key);
                        g.draw_text_aligned(
                            sx + 16.0 * z,
                            sy,
                            sw - 24.0 * z,
                            sh,
                            name,
                            9.8,
                            deep,
                            255,
                            true,
                            0,
                        );
                    }
                }
                LayoutKind::App => {
                    let idx = n.color_idx.min(7);
                    let item_idx = n.item_index.unwrap_or(usize::MAX);
                    let Some(item) = self.core.catalog.items.get(item_idx) else {
                        continue;
                    };
                    let r = (11.0 * z).clamp(4.0, 22.0);
                    let alpha = if item.hidden { 155 } else { 250 };
                    let fill = if hovered || selected {
                        WARM.paper.lighten(0.72)
                    } else {
                        WARM.paper
                    };
                    if hovered {
                        g.fill_round_rect(
                            sx + 0.8 * z,
                            sy + 2.5 * z,
                            sw,
                            sh,
                            r,
                            WARM.shadow.argb(15),
                        );
                    }
                    g.fill_round_rect(sx, sy, sw, sh, r, fill.argb(alpha));
                    let border = if selected {
                        WARM.accent.argb(225)
                    } else if hovered {
                        WARM.branch(idx).argb(180)
                    } else {
                        WARM.branch(idx).argb(70)
                    };
                    g.stroke_round_rect(
                        sx,
                        sy,
                        sw,
                        sh,
                        r,
                        border,
                        if selected { 1.6 } else { 1.0 },
                    );
                    // Even a densely expanded branch fitted to the window keeps real labels
                    // (tiny but readable) instead of turning into anonymous white pills.
                    if z > 0.18 {
                        let cy = sy + sh * 0.5;
                        let dr = (2.5 * z).clamp(1.2, 3.8);
                        g.fill_ellipse(
                            sx + 16.0 * z - dr,
                            cy - dr,
                            dr * 2.0,
                            dr * 2.0,
                            WARM.branch(idx).argb(if item.hidden { 120 } else { 215 }),
                        );
                        let fs = (13.6 * z).clamp(8.4, 20.0);
                        let tx = sx + 26.0 * z;
                        let tw = sw - 38.0 * z;
                        g.draw_text_aligned(
                            tx,
                            sy,
                            tw,
                            sh,
                            &item.name,
                            fs,
                            WARM.ink,
                            if item.hidden { 150 } else { 255 },
                            false,
                            0,
                        );
                        if item.kind == ItemKind::Other {
                            let tag = "仅记录";
                            let ts = (9.8 * z).clamp(6.5, 13.0);
                            let tw2 = g.measure_text(tag, ts, true) + 12.0 * z;
                            let bx = sx + sw - 10.0 * z - tw2;
                            let bh = (17.0 * z).clamp(11.0, 22.0);
                            g.fill_round_rect(
                                bx,
                                cy - bh * 0.5,
                                tw2,
                                bh,
                                bh * 0.5,
                                WARM.muted.argb(28),
                            );
                            g.draw_text_aligned(
                                bx,
                                cy - bh * 0.5,
                                tw2,
                                bh,
                                tag,
                                ts,
                                WARM.muted,
                                235,
                                true,
                                1,
                            );
                        } else if !item.notes.is_empty() {
                            let dr2 = (2.2 * z).max(1.4);
                            g.fill_ellipse(
                                sx + sw - 17.0 * z,
                                cy - dr2,
                                dr2 * 2.0,
                                dr2 * 2.0,
                                WARM.accent.argb(195),
                            );
                        }
                    }
                }
            }
        }

        // Edit mode: only draw alignment guides that were actually matched to another node.
        if self.core.settings.canvas_mode == CanvasMode::Edit {
            if let Some(d) = &self.drag {
                if d.domain == DragDomain::Canvas && d.active {
                    let gap = self
                        .core
                        .layout
                        .node(&d.key)
                        .map(|n| {
                            let gx = n.x * z + camx - 7.0;
                            let gy = n.y * z + camy - 5.0;
                            (gx, gy, n.w * z + 14.0, n.h * z + 10.0)
                        })
                        .unwrap_or((-9999.0, -9999.0, 0.0, 0.0));
                    if let Some(gx) = d.guide_v {
                        let sx = gx * z + camx;
                        draw_dashed_guide(
                            g,
                            sx,
                            view_top,
                            sx,
                            view_bottom,
                            WARM.accent.argb(92),
                            gap,
                        );
                    }
                    if let Some(gy) = d.guide_h {
                        let sy = gy * z + camy;
                        draw_dashed_guide(g, 0.0, sy, w, sy, WARM.accent.argb(92), gap);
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
                WARM.ink_soft,
                225,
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
                WARM.muted,
                220,
                false,
                1,
            );
        }
    }

    // ------------------------------------------------------------------ toolbar
    fn draw_toolbar(&mut self, w: f32, _h: f32) {
        let g = &mut self.gdip;
        let bx = BAR_X;
        let by = BAR_Y;
        let bw = (w - 28.0).max(100.0);
        let bh = BAR_H;
        // floating bar shadow + body
        g.round_rect(
            bx + 1.0,
            by + 5.0,
            bw - 2.0,
            bh,
            19.0,
            Some(WARM.shadow.argb(18)),
            None,
        );
        g.round_rect(bx, by + 2.0, bw, bh, 19.0, Some(WARM.shadow.argb(15)), None);
        g.fill_round_rect_vgradient(
            bx,
            by,
            bw,
            bh,
            19.0,
            WARM.panel.argb(252),
            WARM.paper.argb(250),
        );
        g.stroke_round_rect(
            bx + 0.5,
            by + 0.5,
            bw - 1.0,
            bh - 1.0,
            18.5,
            WARM.border.argb(225),
            1.0,
        );

        let cy = by + bh * 0.5;
        let inner_y = by + 11.0;
        let inner_h = 32.0;

        // Brand mark: a tiny branching dot constellation.
        let logo_x = bx + 15.0;
        let logo_y = by + 13.0;
        g.fill_round_rect(
            logo_x + 1.0,
            logo_y + 3.0,
            28.0,
            28.0,
            9.5,
            WARM.shadow.argb(26),
        );
        g.fill_round_rect_vgradient(
            logo_x,
            logo_y,
            28.0,
            28.0,
            9.5,
            WARM.accent.lighten(0.12).opaque(),
            WARM.accent.darken(0.13).opaque(),
        );
        let lc = WARM.on_accent;
        g.draw_line(
            logo_x + 8.0,
            logo_y + 15.0,
            logo_x + 18.0,
            logo_y + 15.0,
            lc.argb(225),
            1.8,
        );
        g.draw_line(
            logo_x + 18.0,
            logo_y + 15.0,
            logo_x + 18.0,
            logo_y + 9.0,
            lc.argb(225),
            1.8,
        );
        g.draw_line(
            logo_x + 18.0,
            logo_y + 15.0,
            logo_x + 21.0,
            logo_y + 21.0,
            lc.argb(225),
            1.8,
        );
        g.fill_ellipse(logo_x + 5.8, logo_y + 12.8, 4.6, 4.6, lc.argb(245));
        g.fill_ellipse(logo_x + 15.8, logo_y + 6.8, 4.6, 4.6, lc.argb(245));
        g.fill_ellipse(logo_x + 18.8, logo_y + 18.8, 4.6, 4.6, lc.argb(245));
        g.draw_text_aligned(
            logo_x + 37.0,
            by + 14.0,
            86.0,
            26.0,
            "软件速查",
            16.0,
            WARM.ink,
            255,
            true,
            0,
        );
        if w > 1120.0 {
            g.draw_text_aligned(
                logo_x + 122.0,
                by + 19.0,
                76.0,
                18.0,
                "SOFTQUICK",
                9.4,
                WARM.muted,
                190,
                true,
                0,
            );
        }

        let mut hits: Vec<HitRegion> = Vec::new();
        let mut x = bx + 116.0;

        // View switch.
        let view_labels = ["文件夹树", "瀑布树图"];
        let vfs = 12.6;
        let mut widths = [0.0f32; 2];
        for i in 0..2 {
            widths[i] = (g.measure_text(view_labels[i], vfs, true) + 30.0).max(76.0);
        }
        let total_w = widths[0] + widths[1] + 4.0;
        g.fill_round_rect(x, inner_y, total_w, inner_h, 16.0, WARM.panel_alt.opaque());
        g.stroke_round_rect(
            x + 0.5,
            inner_y + 0.5,
            total_w - 1.0,
            inner_h - 1.0,
            15.5,
            WARM.border.argb(170),
            1.0,
        );
        let mut sx = x + 2.0;
        for i in 0..2 {
            let selected = (i == 0 && self.core.settings.view == ViewMode::Outline)
                || (i == 1 && self.core.settings.view == ViewMode::Canvas);
            let action = if i == 0 {
                Action::ViewOutline
            } else {
                Action::ViewCanvas
            };
            let rect = (sx, inner_y + 2.0, widths[i], inner_h - 4.0);
            if selected {
                g.fill_round_rect(
                    rect.0 + 0.6,
                    rect.1 + 1.8,
                    rect.2 - 1.2,
                    rect.3 - 1.8,
                    13.6,
                    WARM.shadow.argb(26),
                );
                g.fill_round_rect_vgradient(
                    rect.0,
                    rect.1,
                    rect.2,
                    rect.3,
                    13.6,
                    WARM.accent.lighten(0.08).opaque(),
                    WARM.accent.darken(0.06).opaque(),
                );
                g.draw_text_aligned(
                    rect.0,
                    rect.1,
                    rect.2,
                    rect.3,
                    view_labels[i],
                    vfs,
                    WARM.on_accent,
                    255,
                    true,
                    1,
                );
            } else {
                let hov = self.hover_action == Some(action);
                if hov {
                    g.fill_round_rect(rect.0, rect.1, rect.2, rect.3, 13.6, WARM.paper.argb(190));
                }
                g.draw_text_aligned(
                    rect.0,
                    rect.1,
                    rect.2,
                    rect.3,
                    view_labels[i],
                    vfs,
                    WARM.ink_soft,
                    235,
                    false,
                    1,
                );
            }
            hits.push(HitRegion {
                x: rect.0,
                y: rect.1,
                w: rect.2,
                h: rect.3,
                action,
            });
            sx += widths[i] + 4.0;
        }
        x += total_w + 9.0;

        // Mode switch (canvas only).
        if self.core.settings.view == ViewMode::Canvas {
            let mode_labels = ["生命", "编辑"];
            let mw = (g.measure_text("生命", 12.4, true) + 28.0).max(54.0);
            let total_m = mw * 2.0 + 4.0;
            g.fill_round_rect(x, inner_y, total_m, inner_h, 16.0, WARM.panel_alt.opaque());
            g.stroke_round_rect(
                x + 0.5,
                inner_y + 0.5,
                total_m - 1.0,
                inner_h - 1.0,
                15.5,
                WARM.border.argb(170),
                1.0,
            );
            for i in 0..2 {
                let selected = (i == 0 && self.core.settings.canvas_mode == CanvasMode::Life)
                    || (i == 1 && self.core.settings.canvas_mode == CanvasMode::Edit);
                let action = if i == 0 {
                    Action::ModeLife
                } else {
                    Action::ModeEdit
                };
                let rect = (
                    x + 2.0 + i as f32 * (mw + 4.0),
                    inner_y + 2.0,
                    mw,
                    inner_h - 4.0,
                );
                if selected {
                    let top = if i == 0 {
                        WARM.success.lighten(0.04)
                    } else {
                        WARM.root_fill.lighten(0.12)
                    };
                    let bottom = if i == 0 {
                        WARM.success.darken(0.17)
                    } else {
                        WARM.root_fill.darken(0.04)
                    };
                    g.fill_round_rect(
                        rect.0 + 0.6,
                        rect.1 + 1.8,
                        rect.2 - 1.2,
                        rect.3 - 1.8,
                        13.6,
                        WARM.shadow.argb(25),
                    );
                    g.fill_round_rect_vgradient(
                        rect.0,
                        rect.1,
                        rect.2,
                        rect.3,
                        13.6,
                        top.opaque(),
                        bottom.opaque(),
                    );
                    g.draw_text_aligned(
                        rect.0,
                        rect.1,
                        rect.2,
                        rect.3,
                        mode_labels[i],
                        12.4,
                        WARM.on_accent,
                        255,
                        true,
                        1,
                    );
                } else {
                    if self.hover_action == Some(action) {
                        g.fill_round_rect(
                            rect.0,
                            rect.1,
                            rect.2,
                            rect.3,
                            13.6,
                            WARM.paper.argb(190),
                        );
                    }
                    g.draw_text_aligned(
                        rect.0,
                        rect.1,
                        rect.2,
                        rect.3,
                        mode_labels[i],
                        12.4,
                        WARM.ink_soft,
                        235,
                        false,
                        1,
                    );
                }
                hits.push(HitRegion {
                    x: rect.0,
                    y: rect.1,
                    w: rect.2,
                    h: rect.3,
                    action,
                });
            }
            x += total_m + 9.0;
        }

        // Right-side action buttons, measured right-to-left.
        let btn_specs: [(Action, String, Rgb, Rgb, bool); 4] = [
            (
                Action::NewFolder,
                "+ 新建".into(),
                WARM.accent_soft.lighten(0.08),
                WARM.accent.darken(0.24),
                true,
            ),
            (
                Action::Refresh,
                if self.scanning {
                    "刷新中…".into()
                } else {
                    "刷新".into()
                },
                WARM.panel_alt.lighten(0.18),
                WARM.ink_soft,
                false,
            ),
            (
                Action::DeepScan,
                if self.deep_rx.is_some() {
                    "停止深挖".into()
                } else {
                    "全盘深挖".into()
                },
                if self.deep_rx.is_some() {
                    WARM.danger.lighten(0.72)
                } else {
                    WARM.panel_alt.lighten(0.18)
                },
                if self.deep_rx.is_some() {
                    WARM.danger.darken(0.15)
                } else {
                    WARM.ink_soft
                },
                false,
            ),
            (
                Action::More,
                "更多".into(),
                WARM.panel_alt.lighten(0.18),
                WARM.ink_soft,
                false,
            ),
        ];
        let fs_btn = 12.4;
        let mut bwidths = [0.0f32; 4];
        for i in 0..4 {
            bwidths[i] = g.measure_text(&btn_specs[i].1, fs_btn, btn_specs[i].4)
                + if i == 3 { 34.0 } else { 24.0 };
        }
        let gap = 6.0;
        let total_buttons = bwidths.iter().sum::<f32>() + gap * 3.0;
        let buttons_start = bx + bw - 12.0 - total_buttons;

        // Search field takes remaining width.
        let search_x = x;
        let search_w = (buttons_start - 9.0 - search_x).max(120.0);
        g.fill_round_rect(
            search_x,
            inner_y,
            search_w,
            inner_h,
            16.0,
            WARM.panel_alt.opaque(),
        );
        g.stroke_round_rect(
            search_x + 0.5,
            inner_y + 0.5,
            search_w - 1.0,
            inner_h - 1.0,
            15.5,
            WARM.border.argb(205),
            1.0,
        );
        // magnifier
        let mx = search_x + 16.0;
        let my = inner_y + inner_h * 0.5 - 1.0;
        g.draw_ellipse(mx - 5.2, my - 5.6, 9.2, 9.2, WARM.ink_soft.argb(190), 1.5);
        g.draw_line(
            mx + 2.4,
            my + 1.8,
            mx + 6.2,
            my + 5.4,
            WARM.ink_soft.argb(200),
            1.7,
        );
        if !self.search_hwnd.0.is_null() {
            unsafe {
                let ex = (search_x + 30.0).round() as i32;
                let ey = (inner_y + 4.0).round() as i32;
                let ew = ((search_w - 42.0).round() as i32).max(20);
                let eh = ((inner_h - 8.0).round() as i32).max(16);
                let _ = MoveWindow(self.search_hwnd, ex, ey, ew, eh, true);
            }
        }

        // Buttons.
        let mut bxx = buttons_start;
        for (i, spec) in btn_specs.iter().enumerate() {
            let (action, label, fill, text, primary) = spec;
            let rect = (bxx, inner_y, bwidths[i], inner_h);
            let hovered = self.hover_action == Some(*action);
            let fill2 = if hovered { fill.lighten(0.22) } else { *fill };
            g.fill_round_rect(
                rect.0,
                rect.1 + 1.5,
                rect.2,
                rect.3 - 1.5,
                15.5,
                WARM.shadow.argb(if *primary { 22 } else { 12 }),
            );
            g.fill_round_rect(rect.0, rect.1, rect.2, rect.3, 15.5, fill2.opaque());
            g.stroke_round_rect(
                rect.0 + 0.5,
                rect.1 + 0.5,
                rect.2 - 1.0,
                rect.3 - 1.0,
                15.0,
                if *primary {
                    WARM.accent.argb(if hovered { 180 } else { 105 })
                } else {
                    WARM.border.argb(210)
                },
                1.0,
            );
            let mut text_x = rect.0;
            let mut text_w = rect.2;
            if *action == Action::More {
                // vector ellipsis, no emoji
                let cx = rect.0 + 15.0;
                let cyb = rect.1 + rect.3 * 0.5;
                for k in -1..=1 {
                    g.fill_ellipse(
                        cx + k as f32 * 4.2 - 1.3,
                        cyb - 1.3,
                        2.6,
                        2.6,
                        text.argb(205),
                    );
                }
                text_x = rect.0 + 23.0;
                text_w = rect.2 - 29.0;
            }
            g.draw_text_aligned(
                text_x,
                rect.1,
                text_w,
                rect.3,
                label,
                fs_btn,
                *text,
                255,
                *primary,
                if *action == Action::More { 0 } else { 1 },
            );
            hits.push(HitRegion {
                x: rect.0,
                y: rect.1,
                w: rect.2,
                h: rect.3,
                action: *action,
            });
            bxx += bwidths[i] + gap;
        }
        self.toolbar_hits = hits;
        let _ = cy;
    }

    // ------------------------------------------------------------------ refined toolbar
    fn draw_toolbar_v2(&mut self, w: f32, _h: f32) {
        let g = &mut self.gdip;
        let bx = BAR_X;
        let by = BAR_Y;
        let bw = (w - 32.0).max(120.0);
        let bh = BAR_H;
        g.round_rect(
            bx + 1.0,
            by + 7.0,
            bw - 2.0,
            bh,
            16.0,
            Some(WARM.shadow.argb(7)),
            None,
        );
        g.round_rect(bx, by + 3.5, bw, bh, 16.0, Some(WARM.shadow.argb(9)), None);
        g.fill_round_rect_vgradient(
            bx,
            by,
            bw,
            bh,
            16.0,
            WARM.panel.opaque(),
            WARM.panel.lighten(0.08).opaque(),
        );
        g.stroke_round_rect(
            bx + 0.5,
            by + 0.5,
            bw - 1.0,
            bh - 1.0,
            15.5,
            WARM.border.argb(225),
            1.0,
        );

        let inner_y = by + 10.0;
        let inner_h = 32.0;
        let cy = inner_y + inner_h * 0.5;

        // Brand: flat terracotta seal + ink wordmark, generous breathing room.
        let lx = bx + 16.0;
        let ly = by + 12.0;
        g.fill_round_rect(lx + 0.8, ly + 2.2, 28.0, 28.0, 9.0, WARM.shadow.argb(20));
        g.fill_round_rect(lx, ly, 28.0, 28.0, 9.0, WARM.accent.opaque());
        let lc = WARM.on_accent;
        g.draw_line(lx + 8.0, ly + 15.0, lx + 18.0, ly + 15.0, lc.argb(225), 1.7);
        g.draw_line(lx + 18.0, ly + 15.0, lx + 18.0, ly + 9.0, lc.argb(225), 1.7);
        g.draw_line(
            lx + 18.0,
            ly + 15.0,
            lx + 21.0,
            ly + 21.0,
            lc.argb(225),
            1.7,
        );
        g.fill_ellipse(lx + 5.8, ly + 12.8, 4.4, 4.4, lc.argb(245));
        g.fill_ellipse(lx + 15.8, ly + 6.8, 4.4, 4.4, lc.argb(245));
        g.fill_ellipse(lx + 18.8, ly + 18.8, 4.4, 4.4, lc.argb(245));
        g.draw_text_aligned(
            lx + 38.0,
            by + 14.0,
            86.0,
            25.0,
            "软件速查",
            16.5,
            WARM.ink,
            255,
            true,
            0,
        );

        let mut hits: Vec<HitRegion> = Vec::new();
        let mut x = bx + 152.0;

        // View switch: editorial text tabs with a single terracotta underline.
        let view_labels = ["文件夹树", "瀑布树图"];
        let vfs = 13.0;
        let widths = [
            (g.measure_text(view_labels[0], vfs, true) + 32.0).max(80.0),
            (g.measure_text(view_labels[1], vfs, true) + 32.0).max(80.0),
        ];
        let mut tx = x;
        for i in 0..2 {
            let selected = (i == 0 && self.core.settings.view == ViewMode::Outline)
                || (i == 1 && self.core.settings.view == ViewMode::Canvas);
            let action = if i == 0 {
                Action::ViewOutline
            } else {
                Action::ViewCanvas
            };
            let rect = (tx, inner_y + 1.0, widths[i], inner_h - 2.0);
            let hovered = self.hover_action == Some(action);
            if hovered && !selected {
                g.fill_round_rect(
                    rect.0,
                    rect.1,
                    rect.2,
                    rect.3,
                    8.0,
                    WARM.panel_alt.argb(160),
                );
            }
            if selected {
                g.draw_text_aligned(
                    rect.0,
                    rect.1,
                    rect.2,
                    rect.3,
                    view_labels[i],
                    vfs,
                    WARM.ink,
                    255,
                    true,
                    1,
                );
                let ul_w = widths[i] - 30.0;
                g.fill_round_rect(
                    rect.0 + 15.0,
                    cy + 11.5,
                    ul_w,
                    2.0,
                    1.0,
                    WARM.accent.argb(225),
                );
            } else {
                g.draw_text_aligned(
                    rect.0,
                    rect.1,
                    rect.2,
                    rect.3,
                    view_labels[i],
                    vfs,
                    WARM.ink_soft,
                    238,
                    false,
                    1,
                );
            }
            hits.push(HitRegion {
                x: rect.0,
                y: rect.1,
                w: rect.2,
                h: rect.3,
                action,
            });
            tx += widths[i];
        }
        x = tx + 10.0;

        // Canvas mode: a tiny two-position tactile tray, selected thumb in paper white.
        if self.core.settings.view == ViewMode::Canvas {
            let mode_labels = ["生命", "编辑"];
            let tw = 56.0;
            let tray_w = tw * 2.0 + 6.0;
            g.fill_round_rect(
                x,
                inner_y + 1.0,
                tray_w,
                inner_h - 2.0,
                10.0,
                WARM.panel_alt.opaque(),
            );
            g.stroke_round_rect(
                x + 0.5,
                inner_y + 1.5,
                tray_w - 1.0,
                inner_h - 3.0,
                9.5,
                WARM.border.argb(165),
                1.0,
            );
            for i in 0..2 {
                let selected = (i == 0 && self.core.settings.canvas_mode == CanvasMode::Life)
                    || (i == 1 && self.core.settings.canvas_mode == CanvasMode::Edit);
                let action = if i == 0 {
                    Action::ModeLife
                } else {
                    Action::ModeEdit
                };
                let rect = (
                    x + 3.0 + i as f32 * (tw + 1.0),
                    inner_y + 3.0,
                    tw,
                    inner_h - 6.0,
                );
                let dot_col = if i == 0 { WARM.success } else { WARM.ink_soft };
                if selected {
                    g.fill_round_rect(
                        rect.0 + 0.4,
                        rect.1 + 1.4,
                        rect.2 - 0.8,
                        rect.3,
                        8.0,
                        WARM.shadow.argb(18),
                    );
                    g.fill_round_rect(rect.0, rect.1, rect.2, rect.3, 8.0, WARM.paper.opaque());
                    g.stroke_round_rect(
                        rect.0 + 0.5,
                        rect.1 + 0.5,
                        rect.2 - 1.0,
                        rect.3 - 1.0,
                        7.5,
                        WARM.border.argb(185),
                        1.0,
                    );
                } else if self.hover_action == Some(action) {
                    g.fill_round_rect(rect.0, rect.1, rect.2, rect.3, 8.0, WARM.paper.argb(120));
                }
                let text_w = g.measure_text(mode_labels[i], 12.4, selected);
                let group = 10.0 + text_w;
                let gx = rect.0 + (rect.2 - group) * 0.5;
                g.fill_ellipse(
                    gx,
                    cy - 2.7,
                    5.4,
                    5.4,
                    dot_col.argb(if selected { 235 } else { 140 }),
                );
                g.draw_text_aligned(
                    gx + 10.0,
                    rect.1,
                    text_w + 4.0,
                    rect.3,
                    mode_labels[i],
                    12.4,
                    if selected { WARM.ink } else { WARM.ink_soft },
                    if selected { 255 } else { 230 },
                    selected,
                    0,
                );
                hits.push(HitRegion {
                    x: rect.0,
                    y: rect.1,
                    w: rect.2,
                    h: rect.3,
                    action,
                });
            }
            x += tray_w + 9.0;
        }

        // Right-side actions.
        let btn_labels = [
            "+ 新建".to_string(),
            if self.scanning {
                "刷新中…".into()
            } else {
                "刷新".into()
            },
            if self.deep_rx.is_some() {
                "停止深挖".into()
            } else {
                "全盘深挖".into()
            },
            "更多".to_string(),
        ];
        let actions = [
            Action::NewFolder,
            Action::Refresh,
            Action::DeepScan,
            Action::More,
        ];
        let fs_btn = 12.6;
        let mut bwid = [0.0f32; 4];
        for i in 0..4 {
            let bold = i == 0;
            bwid[i] = g.measure_text(&btn_labels[i], fs_btn, bold)
                + if i == 3 {
                    38.0
                } else if i == 0 {
                    28.0
                } else {
                    22.0
                };
        }
        let gap = 4.0;
        let total_buttons = bwid.iter().sum::<f32>() + gap * 3.0;
        let buttons_start = bx + bw - 12.0 - total_buttons;

        // Search: flat warm inset, not a pill-within-a-pill.
        let search_x = x;
        let available = (buttons_start - 10.0 - search_x).max(120.0);
        let search_w = available.min(360.0);
        g.fill_round_rect(
            search_x,
            inner_y,
            search_w,
            inner_h,
            10.0,
            WARM.panel_alt.opaque(),
        );
        g.stroke_round_rect(
            search_x + 0.5,
            inner_y + 0.5,
            search_w - 1.0,
            inner_h - 1.0,
            9.5,
            WARM.border.argb(190),
            1.0,
        );
        let mx = search_x + 15.0;
        let my = cy - 1.0;
        g.draw_ellipse(mx - 5.0, my - 5.4, 8.8, 8.8, WARM.ink_soft.argb(190), 1.45);
        g.draw_line(
            mx + 2.2,
            my + 1.7,
            mx + 5.8,
            my + 5.1,
            WARM.ink_soft.argb(200),
            1.6,
        );
        self.search_rect = (search_x, inner_y, search_w, inner_h);
        if !self.search_hwnd.0.is_null() {
            unsafe {
                let has_text = GetWindowTextLengthW(self.search_hwnd) > 0;
                let focused = GetFocus() == self.search_hwnd;
                if has_text || focused {
                    let _ = ShowWindow(self.search_hwnd, SW_SHOW);
                    let ex = (search_x + 28.0).round() as i32;
                    let ey = (inner_y + 4.0).round() as i32;
                    let ew = ((search_w - 38.0).round() as i32).max(20);
                    let eh = ((inner_h - 8.0).round() as i32).max(16);
                    let s = self.ui_scale;
                    let _ = MoveWindow(
                        self.search_hwnd,
                        (ex as f32 * s).round() as i32,
                        (ey as f32 * s).round() as i32,
                        (ew as f32 * s).round() as i32,
                        (eh as f32 * s).round() as i32,
                        true,
                    );
                } else {
                    let _ = ShowWindow(self.search_hwnd, SW_HIDE);
                }
            }
        }
        if self.core.query.is_empty() {
            // Placeholder is drawn by the themed parent whenever the native edit is hidden.
            let focused =
                unsafe { !self.search_hwnd.0.is_null() && GetFocus() == self.search_hwnd };
            if !focused {
                g.draw_text_aligned(
                    search_x + 29.0,
                    inner_y,
                    search_w - 40.0,
                    inner_h,
                    "搜索软件…",
                    12.6,
                    WARM.ink_soft,
                    185,
                    false,
                    0,
                );
            }
        }

        let mut bx_btn = buttons_start;
        for i in 0..4 {
            let action = actions[i];
            let hovered = self.hover_action == Some(action);
            let rect = (bx_btn, inner_y, bwid[i], inner_h);
            match action {
                Action::NewFolder => {
                    let base = if hovered {
                        WARM.accent.darken(0.08)
                    } else {
                        WARM.accent
                    };
                    g.fill_round_rect(
                        rect.0,
                        rect.1 + 1.5,
                        rect.2,
                        rect.3,
                        10.0,
                        WARM.shadow.argb(18),
                    );
                    g.fill_round_rect(rect.0, rect.1, rect.2, rect.3, 10.0, base.opaque());
                    g.draw_text_aligned(
                        rect.0,
                        rect.1,
                        rect.2,
                        rect.3,
                        &btn_labels[i],
                        fs_btn,
                        WARM.on_accent,
                        255,
                        true,
                        1,
                    );
                }
                _ => {
                    if hovered {
                        g.fill_round_rect(
                            rect.0,
                            rect.1,
                            rect.2,
                            rect.3,
                            10.0,
                            WARM.panel_alt.argb(225),
                        );
                    }
                    let col = if action == Action::DeepScan && self.deep_rx.is_some() {
                        WARM.danger
                    } else {
                        WARM.ink_soft
                    };
                    if action == Action::More {
                        let cx = rect.0 + 15.0;
                        for k in -1..=1 {
                            g.fill_ellipse(
                                cx + k as f32 * 4.0 - 1.35,
                                cy - 1.35,
                                2.7,
                                2.7,
                                col.argb(205),
                            );
                        }
                        g.draw_text_aligned(
                            rect.0 + 26.0,
                            rect.1,
                            rect.2 - 32.0,
                            rect.3,
                            &btn_labels[i],
                            fs_btn,
                            col,
                            245,
                            false,
                            0,
                        );
                    } else {
                        g.draw_text_aligned(
                            rect.0,
                            rect.1,
                            rect.2,
                            rect.3,
                            &btn_labels[i],
                            fs_btn,
                            col,
                            245,
                            false,
                            1,
                        );
                    }
                }
            }
            hits.push(HitRegion {
                x: rect.0,
                y: rect.1,
                w: rect.2,
                h: rect.3,
                action,
            });
            bx_btn += bwid[i] + gap;
        }
        self.toolbar_hits = hits;
    }

    // ------------------------------------------------------------------ status bar
    fn draw_status(&mut self, w: f32, h: f32) {
        let g = &mut self.gdip;
        let y0 = h - STATUS_H;
        g.fill_rect(0.0, y0, w, STATUS_H, WARM.paper.argb(218));
        g.draw_line(0.0, y0 + 0.5, w, y0 + 0.5, WARM.border.argb(205), 1.0);
        let cy = y0 + 1.5;
        let hh = STATUS_H - 3.0;
        let scanning = self.scanning || self.deep_rx.is_some();
        if scanning {
            g.fill_ellipse(23.0, cy + hh * 0.5 - 3.2, 6.4, 6.4, WARM.accent.argb(225));
        }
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
        } else {
            self.status.clone()
        };
        let left_col = if self.status_error {
            WARM.danger
        } else {
            WARM.ink_soft
        };
        g.draw_text_aligned(
            if scanning { 36.0 } else { 24.0 },
            cy,
            w * 0.66,
            hh,
            &left,
            12.0,
            left_col,
            238,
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
                        if self.core.settings.manual_layout {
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
            w - rw - 24.0,
            cy,
            rw,
            hh,
            &right,
            12.0,
            WARM.ink_soft,
            238,
            false,
            2,
        );
    }

    fn draw_editor_backdrop(&mut self, ed: &super::EditorState) {
        let g = &mut self.gdip;
        let (ex, ey, ew, eh) = ed.rect;
        match &ed.kind {
            EditorKind::RenameFolder(_) => {
                g.fill_round_rect(
                    (ex - 3) as f32,
                    (ey - 3) as f32,
                    (ew + 6) as f32,
                    (eh + 6) as f32,
                    9.0,
                    WARM.panel.opaque(),
                );
                g.stroke_round_rect(
                    (ex - 3) as f32 + 0.5,
                    (ey - 3) as f32 + 0.5,
                    (ew + 5) as f32,
                    (eh + 5) as f32,
                    8.5,
                    WARM.accent.argb(210),
                    1.5,
                );
            }
            EditorKind::EditNotes(id) => {
                let w = self.client_w as f32;
                let h = self.client_h as f32;
                g.fill_rect(0.0, 0.0, w, h, WARM.root_fill.argb(112));
                let cx = ex as f32 - 26.0;
                let cy = ey as f32 - 78.0;
                let cw = ew as f32 + 52.0;
                let ch = eh as f32 + 142.0;
                g.round_rect(
                    cx + 2.0,
                    cy + 10.0,
                    cw,
                    ch,
                    22.0,
                    Some(WARM.shadow.argb(55)),
                    None,
                );
                g.round_rect(
                    cx,
                    cy,
                    cw,
                    ch,
                    22.0,
                    Some(WARM.panel.opaque()),
                    Some((WARM.border.argb(230), 1.0)),
                );
                g.draw_text_aligned(
                    cx + 26.0,
                    cy + 17.0,
                    cw - 52.0,
                    30.0,
                    "编辑备注",
                    18.0,
                    WARM.ink,
                    255,
                    true,
                    0,
                );
                let name = self
                    .core
                    .catalog
                    .get(id)
                    .map(|i| i.name.clone())
                    .unwrap_or_default();
                g.draw_text_aligned(
                    cx + 26.0,
                    cy + 47.0,
                    cw - 52.0,
                    20.0,
                    &name,
                    11.5,
                    WARM.muted,
                    235,
                    false,
                    0,
                );
                g.draw_text_aligned(
                    cx + 26.0,
                    cy + ch - 38.0,
                    cw - 52.0,
                    24.0,
                    "Ctrl+Enter 保存  ·  Esc 取消",
                    11.2,
                    WARM.muted,
                    220,
                    false,
                    2,
                );
            }
        }
    }
}

impl WinApp {
    pub fn on_ctlcolor(&mut self, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        use windows::Win32::Graphics::Gdi::{SetBkColor, SetTextColor};
        let ctrl = HWND(lparam.0 as *mut _);
        let is_search = ctrl == self.search_hwnd;
        let bg = if is_search {
            WARM.panel_alt
        } else {
            WARM.panel
        };
        unsafe {
            let hdc = HDC(wparam.0 as *mut _);
            let _ = SetTextColor(
                hdc,
                COLORREF(
                    (WARM.ink.0 as u32) | ((WARM.ink.1 as u32) << 8) | ((WARM.ink.2 as u32) << 16),
                ),
            );
            let _ = SetBkColor(
                hdc,
                COLORREF((bg.0 as u32) | ((bg.1 as u32) << 8) | ((bg.2 as u32) << 16)),
            );
        }
        if is_search {
            LRESULT(self.search_brush.0 as isize)
        } else {
            LRESULT(self.editor_brush.0 as isize)
        }
    }
}
