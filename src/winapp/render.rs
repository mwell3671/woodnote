#![allow(dead_code)]
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Instant;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, HDC, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowTextLengthW, IsZoomed, MoveWindow, ShowWindow, SW_HIDE, SW_SHOW,
};
use woodnote::model::ItemKind;
use woodnote::settings::{CanvasDirection, CanvasMode, CanvasStyle, ViewMode};
use woodnote::ui::layout::LayoutKind;
use woodnote::ui::physics::{edge_controls, rect_edge_anchors, Vec2};
use woodnote::ui::theme::{Rgb, WARM};

use super::{Action, DragDomain, EditorKind, HitRegion, LabelLayout, Modal, WinApp};
use crate::gdi::{BackBuffer, Elevation};

use super::chrome;
use woodnote::ui::display_font::Display;

const BAR_X: f32 = 16.0;
const BAR_Y: f32 = 12.0;
const BAR_H: f32 = 52.0;
const CONTENT_TOP: f32 = 72.0;
const STATUS_H: f32 = 32.0;
const OUTLINE_ROW_FOLDER: f32 = 42.0;
const OUTLINE_ROW_APP: f32 = 34.0;
const OUTLINE_INDENT: f32 = 24.0;

fn draw_menu_panel(
    g: &mut crate::gdi::GdiPlus,
    items: &[super::menu::MenuItem],
    geometry: &super::menu::MenuGeometry,
    hover: Option<usize>,
    open_parent: Option<usize>,
) {
    use super::menu::{ARROW_COLUMN, CHECK_COLUMN, PAD, PAD_X};
    use woodnote::ui::theme::{radius, type_scale::BODY, type_scale::CAPTION};
    let p = geometry.panel;
    g.shadow(p.x, p.y, p.w, p.h, Elevation::Panel);
    g.fill_round_rect(p.x, p.y, p.w, p.h, radius::MENU, WARM.paper_hi.opaque());
    g.stroke_round_rect(
        p.x + 0.5,
        p.y + 0.5,
        p.w - 1.0,
        p.h - 1.0,
        radius::MENU - 0.5,
        WARM.hairline.opaque(),
        1.0,
    );
    let has_arrow = items.iter().any(super::menu::MenuItem::has_children);
    for (i, item) in items.iter().enumerate() {
        let row = geometry.rows[i];
        if item.separator {
            let mid = row.y + row.h * 0.5;
            g.draw_line(
                row.x + PAD_X,
                mid,
                row.x + row.w - PAD_X,
                mid,
                WARM.hairline.opaque(),
                1.0,
            );
            continue;
        }
        let lit = item.enabled && (hover == Some(i) || open_parent == Some(i));
        if lit {
            g.fill_round_rect(
                row.x + PAD,
                row.y + 2.0,
                row.w - PAD * 2.0,
                row.h - 4.0,
                radius::CONTROL,
                WARM.paper_lo.opaque(),
            );
        }
        let cy = row.y + row.h * 0.5;
        if item.checked {
            g.fill_round_rect(
                row.x + PAD_X,
                cy - 4.0,
                8.0,
                8.0,
                1.5,
                WARM.cinnabar.opaque(),
            );
        }
        let mut reserve = PAD_X + if has_arrow { ARROW_COLUMN } else { 0.0 };
        let mut shortcut_w = 0.0;
        if !item.shortcut.is_empty() {
            shortcut_w = g.measure_text(item.shortcut, CAPTION, false);
            reserve += shortcut_w + 12.0;
        }
        let tx = row.x + PAD_X + CHECK_COLUMN;
        g.draw_text_aligned(
            tx,
            row.y,
            (row.x + row.w - reserve - tx).max(12.0),
            row.h,
            &item.label,
            BODY,
            if item.enabled { WARM.ink } else { WARM.ink_4 },
            255,
            false,
            0,
        );
        if !item.shortcut.is_empty() {
            g.draw_text_aligned(
                row.x + row.w - reserve + 12.0,
                row.y,
                shortcut_w,
                row.h,
                item.shortcut,
                CAPTION,
                WARM.ink_4,
                255,
                false,
                2,
            );
        }
        if item.has_children() {
            let ax = row.x + row.w - 16.0;
            g.draw_line(ax - 2.0, cy - 4.0, ax + 2.0, cy, WARM.ink_3.argb(235), 1.4);
            g.draw_line(ax + 2.0, cy, ax - 2.0, cy + 4.0, WARM.ink_3.argb(235), 1.4);
        }
    }
}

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
        let paint_start = Instant::now();
        let mut present_elapsed = 0u128;
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = windows::Win32::Foundation::RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            self.apply_viewport(rc.right - rc.left, rc.bottom - rc.top);
            self.pump_motion();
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
            let outline_partial = has_back
                && self.core.settings.view == ViewMode::Outline
                && (ps.rcPaint.left > 0
                    || ps.rcPaint.top > 0
                    || ps.rcPaint.right < self.pixel_w
                    || ps.rcPaint.bottom < self.pixel_h);
            if outline_partial {
                let s = self.ui_scale.max(0.1);
                self.gdip.set_clip_rect(
                    ps.rcPaint.left as f32 / s,
                    ps.rcPaint.top as f32 / s,
                    (ps.rcPaint.right - ps.rcPaint.left) as f32 / s,
                    (ps.rcPaint.bottom - ps.rcPaint.top) as f32 / s,
                );
            }
            if has_back {
                self.draw_all();
                if outline_partial {
                    self.gdip.reset_clip();
                }
                if let Some(b) = &self.back {
                    let t = Instant::now();
                    b.present(hdc);
                    present_elapsed = t.elapsed().as_nanos();
                }
            }
            let _ = EndPaint(hwnd, &ps);
        }
        if let Some(stats) = self.frame_stats.as_mut() {
            let now = Instant::now();
            stats.frames += 1;
            stats.present_ns += present_elapsed;
            stats.paint_ns += now.duration_since(paint_start).as_nanos();
            if let Some(prev) = stats.last_frame {
                stats
                    .gaps_ms
                    .push(now.duration_since(prev).as_secs_f32() * 1000.0);
            }
            stats.last_frame = Some(now);
        }
    }

    fn draw_backdrop(&mut self, w: f32, h: f32) {
        let g = &mut self.gdip;
        let show_image = self.core.settings.view == ViewMode::Canvas && g.has_background();
        if show_image {
            g.draw_background(0.0, 0.0, w, h);
            return;
        }
        // 木案：温润的浅木色，横向直纹只做质感，不能抢纸笺的风头。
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
        g.fill_round_rect_vgradient(
            0.0,
            0.0,
            w,
            140.0,
            0.0,
            WARM.desk_light.argb(46),
            WARM.desk_light.argb(0),
        );
    }

    fn frame_cache_key(&self) -> super::FrameCacheKey {
        let search_focused =
            unsafe { !self.search_hwnd.0.is_null() && GetFocus() == self.search_hwnd };
        let query_empty =
            unsafe { self.search_hwnd.0.is_null() || GetWindowTextLengthW(self.search_hwnd) == 0 };
        super::FrameCacheKey {
            pixel_w: self.pixel_w,
            pixel_h: self.pixel_h,
            scale_bits: self.ui_scale.to_bits(),
            background: self.core.settings.canvas_background.clone(),
            background_gen: self.background_generation,
            preset: self.core.settings.canvas_preset,
            more_open: self.menu.as_ref().is_some_and(|m| m.from_more),
            grouping: self.core.settings.grouping,
            scanning: self.scanning || self.deep_rx.is_some(),
            query_empty,
            search_focused,
            animation: self.core.settings.animation,
            total: self.core.view.total,
            zoomed: unsafe { IsZoomed(self.hwnd).as_bool() },
        }
    }

    fn scene_can_be_cached(&self) -> bool {
        !self.core.view.query_active
            && !self.core.camera.is_active()
            && self
                .core
                .jelly
                .as_ref()
                .is_none_or(|jelly| !jelly.is_active())
            && self.drag.is_none()
            && self.resize.is_none()
            && self.pan.is_none()
            && self.editor.is_none()
    }

    /// Fingerprint of everything baked into the dynamic canvas pixels. A top-bar hover is
    /// deliberately absent: it is painted as a separate overlay after restoring this frame.
    fn scene_fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.core.layout_revision.hash(&mut h);
        self.core.settings.canvas_render.as_str().hash(&mut h);
        (self.core.settings.canvas_mode as u8).hash(&mut h);
        self.core.camera.x.to_bits().hash(&mut h);
        self.core.camera.y.to_bits().hash(&mut h);
        self.core.camera.zoom.to_bits().hash(&mut h);
        self.selected.hash(&mut h);
        self.hover_key.hash(&mut h);
        self.drag.as_ref().map(|d| &d.target).hash(&mut h);
        self.editor.is_some().hash(&mut h);
        for n in &self.core.layout.nodes {
            n.key.hash(&mut h);
            n.color_idx.hash(&mut h);
            n.expanded.hash(&mut h);
            let (x, y, w, hgt) = if let Some(jelly) = self.core.jelly.as_ref() {
                match jelly.node_pos(&n.key) {
                    Some(p) => (p.x, p.y, n.w, n.h),
                    None => continue,
                }
            } else {
                (n.x, n.y, n.w, n.h)
            };
            x.to_bits().hash(&mut h);
            y.to_bits().hash(&mut h);
            w.to_bits().hash(&mut h);
            hgt.to_bits().hash(&mut h);
        }
        h.finish()
    }

    fn capture_scene_cache(&mut self, key: super::FrameCacheKey, fingerprint: u64) {
        let needs_surface = self
            .scene_cache
            .as_ref()
            .is_none_or(|b| b.w != self.pixel_w || b.h != self.pixel_h);
        if needs_surface {
            self.scene_cache = BackBuffer::new(self.pixel_w, self.pixel_h);
        }
        let Some(back_dc) = self.back.as_ref().map(|b| b.dc) else {
            return;
        };
        let Some(scene) = self.scene_cache.as_ref() else {
            return;
        };
        self.gdip.end();
        if let Some(back) = self.back.as_ref() {
            back.present(scene.dc);
        }
        self.gdip.begin(back_dc);
        self.gdip.set_world_scale(self.ui_scale);
        self.scene_cache_key = Some((key, fingerprint));
    }

    fn rebuild_frame_cache(&mut self, key: super::FrameCacheKey) {
        self.gdip.end();
        let cache = BackBuffer::new(self.pixel_w, self.pixel_h);
        self.frame_cache = cache;
        self.frame_cache_key = Some(key);
        let Some(back_dc) = self.back.as_ref().map(|b| b.dc) else {
            return;
        };
        let Some(cache_dc) = self.frame_cache.as_ref().map(|b| b.dc) else {
            return;
        };
        self.gdip.begin(cache_dc);
        self.gdip.set_world_scale(self.ui_scale);
        let w = self.client_w as f32;
        let h = self.client_h as f32;
        // The expensive layer is deliberately neutral. Pointer hover is drawn afterwards in
        // the live frame, so moving across buttons never reloads or rescales the wallpaper.
        let hovered = self.hover_action.take();
        self.draw_backdrop_v2(w, h);
        self.draw_toolbar_v2(w, h);
        self.hover_action = hovered;
        self.gdip.end();
        self.gdip.begin(back_dc);
        self.gdip.set_world_scale(self.ui_scale);
    }

    pub(super) fn draw_all(&mut self) {
        let w = self.client_w as f32;
        let h = self.client_h as f32;
        // All drawing below is authored in logical pixels; GDI+ maps it to the physical
        // back-buffer. On maximize/fullscreen the entire interface grows together.
        self.gdip.set_world_scale(self.ui_scale);
        self.plate_cache.begin_frame();
        let live_canvas = self.core.settings.view == ViewMode::Canvas
            && self.core.settings.canvas_mode == CanvasMode::Life
            && self.back.is_some();
        if live_canvas {
            let key = self.frame_cache_key();
            let cache_ok = self.frame_cache_key.as_ref() == Some(&key)
                && self
                    .frame_cache
                    .as_ref()
                    .is_some_and(|b| b.w == self.pixel_w && b.h == self.pixel_h);
            if !cache_ok {
                let stage = Instant::now();
                self.rebuild_frame_cache(key.clone());
                if let Some(stats) = self.frame_stats.as_mut() {
                    stats.bg_ns += stage.elapsed().as_nanos();
                }
            }
            let sceneable = self.scene_can_be_cached();
            if !sceneable {
                self.settle_full_redraw_pending = true;
            }
            let fingerprint = self.scene_fingerprint();
            let scene_ok = sceneable
                && !self.settle_full_redraw_pending
                && self
                    .scene_cache_key
                    .as_ref()
                    .is_some_and(|(k, fp)| k == &key && *fp == fingerprint)
                && self
                    .scene_cache
                    .as_ref()
                    .is_some_and(|b| b.w == self.pixel_w && b.h == self.pixel_h);
            if scene_ok {
                let stage = Instant::now();
                if let (Some(scene), Some(back)) = (self.scene_cache.as_ref(), self.back.as_ref()) {
                    scene.present(back.dc);
                }
                self.toolbar_hits.retain(|h| {
                    !matches!(
                        h.action,
                        Action::GatherBranches
                            | Action::ExpandBranches
                            | Action::ToggleLayoutMenu
                            | Action::SelectCanvasRender(_)
                    )
                });
                self.draw_canvas_controls_v2(w);
                self.draw_status_v2(w, h);
                self.draw_hover_overlay_v2();
                if let Some(stats) = self.frame_stats.as_mut() {
                    stats.canvas_ns += stage.elapsed().as_nanos();
                    stats.scene_hits += 1;
                }
            } else {
                let stage = Instant::now();
                if let (Some(cache), Some(back)) = (self.frame_cache.as_ref(), self.back.as_ref()) {
                    cache.present(back.dc);
                }
                self.node_screen.clear();
                self.outline_hits.clear();
                self.folder_labels.clear();
                // Canvas extends to the toolbar's bottom edge. Floating controls are painted
                // after the tree, so they are real occluders only where their paper sits.
                self.gdip.set_clip_rect(
                    0.0,
                    super::CANVAS_CLIP_TOP,
                    w,
                    (h - STATUS_H - super::CANVAS_CLIP_TOP).max(1.0),
                );
                self.draw_canvas_v2(w, h, !sceneable);
                self.gdip.reset_clip();
                if sceneable {
                    self.settle_full_redraw_pending = false;
                    self.capture_scene_cache(key, fingerprint);
                }
                self.toolbar_hits.retain(|h| {
                    !matches!(
                        h.action,
                        Action::GatherBranches
                            | Action::ExpandBranches
                            | Action::ToggleLayoutMenu
                            | Action::SelectCanvasRender(_)
                    )
                });
                self.draw_canvas_controls_v2(w);
                self.draw_status_v2(w, h);
                self.draw_hover_overlay_v2();
                if let Some(stats) = self.frame_stats.as_mut() {
                    stats.canvas_ns += stage.elapsed().as_nanos();
                }
            }
            if self.menu.is_some() {
                self.draw_popup_menu_v2(w, h);
            }
            if self.local_menu_open && self.core.settings.view == ViewMode::Outline {
                self.draw_local_menu();
            }
            if self.modal.is_some() {
                self.draw_modal_overlays_paper(w, h);
            }
            return;
        }
        let stage = Instant::now();
        self.draw_backdrop_v2(w, h);
        if let Some(stats) = self.frame_stats.as_mut() {
            stats.bg_ns += stage.elapsed().as_nanos();
        }
        let stage = Instant::now();
        self.node_screen.clear();
        self.outline_hits.clear();
        self.folder_labels.clear();
        match self.core.settings.view {
            ViewMode::Outline => self.draw_outline_v2(w, h),
            ViewMode::Canvas => {
                self.gdip.set_clip_rect(
                    0.0,
                    super::CANVAS_CLIP_TOP,
                    w,
                    (h - STATUS_H - super::CANVAS_CLIP_TOP).max(1.0),
                );
                self.draw_canvas_v2(w, h, false);
                self.gdip.reset_clip();
            }
        }
        if let Some(stats) = self.frame_stats.as_mut() {
            stats.canvas_ns += stage.elapsed().as_nanos();
        }
        let stage = Instant::now();
        self.draw_toolbar_v2(w, h);
        self.draw_canvas_controls_v2(w);
        self.draw_status_v2(w, h);
        if let Some(ed) = self.editor.clone() {
            self.draw_editor_backdrop_paper(&ed);
        }
        if self.menu.is_some() {
            self.draw_popup_menu_v2(w, h);
        }
        if self.local_menu_open && self.core.settings.view == ViewMode::Outline {
            self.draw_local_menu();
        }
        if self.modal.is_some() {
            self.draw_modal_overlays_paper(w, h);
        }
        if let Some(stats) = self.frame_stats.as_mut() {
            stats.chrome_ns += stage.elapsed().as_nanos();
        }
    }

    fn draw_modal_overlays(&mut self, w: f32, h: f32) {
        match self.modal {
            Some(Modal::CloseConfirm) => self.draw_close_confirm(w, h),
            Some(Modal::ResetLayout) => self.draw_reset_confirm(w, h),
            Some(Modal::LocalOverwrite) | Some(Modal::LocalResult) => self.draw_local_dialog(w, h),
            Some(Modal::Settings) => self.draw_settings_overlay(w, h),
            Some(Modal::About) => self.draw_about_paper(w, h),
            None => {}
        }
    }

    fn draw_settings_overlay(&mut self, w: f32, h: f32) {
        let (card, close) = self.settings_layout();
        let auto_on = self.core.settings.auto_update;
        let status = self.update_status.clone();
        let g = &mut self.gdip;
        g.fill_rect(0.0, 0.0, w, h, WARM.seal.argb(92));
        g.round_rect(
            card.0 + 2.0,
            card.1 + 10.0,
            card.2,
            card.3,
            22.0,
            Some(WARM.shadow.argb(56)),
            None,
        );
        g.round_rect(
            card.0,
            card.1,
            card.2,
            card.3,
            22.0,
            Some(WARM.paper.opaque()),
            Some((WARM.hairline.argb(235), 1.2)),
        );
        g.draw_text_aligned(
            card.0 + 32.0,
            card.1 + 22.0,
            240.0,
            34.0,
            "设置",
            22.0,
            WARM.ink,
            255,
            true,
            0,
        );
        g.draw_text_aligned(
            card.0 + 32.0,
            card.1 + 58.0,
            card.2 - 100.0,
            22.0,
            &format!("木笺 · Woodnote  v{}", env!("CARGO_PKG_VERSION")),
            11.8,
            WARM.ink_3,
            235,
            false,
            0,
        );
        g.fill_round_rect(
            close.0,
            close.1,
            close.2,
            close.3,
            9.0,
            WARM.paper_lo.opaque(),
        );
        g.stroke_round_rect(
            close.0 + 0.5,
            close.1 + 0.5,
            close.2 - 1.0,
            close.3 - 1.0,
            8.5,
            WARM.hairline.argb(210),
            1.0,
        );
        let cx = close.0 + close.2 * 0.5;
        let cy = close.1 + close.3 * 0.5;
        g.draw_line(
            cx - 5.0,
            cy - 5.0,
            cx + 5.0,
            cy + 5.0,
            WARM.ink_2.argb(235),
            1.7,
        );
        g.draw_line(
            cx + 5.0,
            cy - 5.0,
            cx - 5.0,
            cy + 5.0,
            WARM.ink_2.argb(235),
            1.7,
        );

        let row = (card.0 + 32.0, card.1 + 102.0, card.2 - 64.0, 48.0);
        g.fill_round_rect(
            row.0,
            row.1,
            row.2,
            row.3,
            12.0,
            if auto_on {
                WARM.cinnabar.argb(20)
            } else {
                WARM.paper_lo.argb(190)
            },
        );
        g.stroke_round_rect(
            row.0 + 0.5,
            row.1 + 0.5,
            row.2 - 1.0,
            row.3 - 1.0,
            11.5,
            if auto_on {
                WARM.cinnabar.argb(125)
            } else {
                WARM.hairline.argb(190)
            },
            1.0,
        );
        let bx = row.0 + 16.0;
        let by = row.1 + 13.0;
        g.fill_round_rect(
            bx,
            by,
            22.0,
            22.0,
            6.0,
            if auto_on {
                WARM.cinnabar.opaque()
            } else {
                WARM.paper.opaque()
            },
        );
        g.stroke_round_rect(
            bx + 0.5,
            by + 0.5,
            21.0,
            21.0,
            5.5,
            if auto_on { WARM.cinnabar } else { WARM.rule }.argb(230),
            1.2,
        );
        if auto_on {
            g.draw_line(
                bx + 5.0,
                by + 11.5,
                bx + 9.5,
                by + 16.0,
                WARM.inverse.argb(255),
                2.0,
            );
            g.draw_line(
                bx + 9.5,
                by + 16.0,
                bx + 17.5,
                by + 6.5,
                WARM.inverse.argb(255),
                2.0,
            );
        }
        g.draw_text_aligned(
            row.0 + 50.0,
            row.1,
            row.2 - 60.0,
            row.3,
            "自动更新",
            15.0,
            WARM.ink,
            255,
            true,
            0,
        );
        let status_color = if status.contains("失败") || status.contains("无法") {
            WARM.rouge
        } else {
            WARM.ink_2
        };
        g.draw_text_aligned(
            card.0 + 36.0,
            card.1 + 164.0,
            card.2 - 72.0,
            24.0,
            &format!("状态：{status}"),
            12.2,
            status_color,
            240,
            false,
            0,
        );
        g.draw_text_aligned(
            card.0 + 36.0,
            card.1 + 204.0,
            card.2 - 72.0,
            22.0,
            "启动后立即检查一次，之后每 5 分钟在后台检查。",
            12.0,
            WARM.ink_2,
            235,
            false,
            0,
        );
        g.draw_text_aligned(
            card.0 + 36.0,
            card.1 + 229.0,
            card.2 - 72.0,
            22.0,
            "先试 GitHub，10 秒连不上再试 Gitee；下载后校验签名。",
            12.0,
            WARM.ink_2,
            235,
            false,
            0,
        );
    }

    fn draw_close_confirm(&mut self, w: f32, h: f32) {
        let (card, cancel, confirm) = self.close_confirm_layout();
        let g = &mut self.gdip;
        g.fill_rect(0.0, 0.0, w, h, WARM.seal.argb(104));
        g.round_rect(
            card.0 + 2.0,
            card.1 + 10.0,
            card.2,
            card.3,
            22.0,
            Some(WARM.shadow.argb(60)),
            None,
        );
        g.round_rect(
            card.0,
            card.1,
            card.2,
            card.3,
            22.0,
            Some(WARM.paper.opaque()),
            Some((WARM.hairline.argb(235), 1.2)),
        );
        g.draw_text_aligned(
            card.0 + 32.0,
            card.1 + 26.0,
            card.2 - 64.0,
            34.0,
            "关闭木笺？",
            21.0,
            WARM.ink,
            255,
            true,
            0,
        );
        g.draw_text_aligned(
            card.0 + 32.0,
            card.1 + 74.0,
            card.2 - 64.0,
            24.0,
            "备注、改名、布局和卡片大小都会先保存。",
            12.6,
            WARM.ink_2,
            240,
            false,
            0,
        );
        g.draw_text_aligned(
            card.0 + 32.0,
            card.1 + 100.0,
            card.2 - 64.0,
            24.0,
            "确定要退出吗？",
            12.6,
            WARM.ink_2,
            240,
            false,
            0,
        );
        g.fill_round_rect(
            cancel.0,
            cancel.1,
            cancel.2,
            cancel.3,
            10.0,
            WARM.paper_lo.opaque(),
        );
        g.stroke_round_rect(
            cancel.0 + 0.5,
            cancel.1 + 0.5,
            cancel.2 - 1.0,
            cancel.3 - 1.0,
            9.5,
            WARM.hairline.argb(220),
            1.0,
        );
        g.draw_text_aligned(
            cancel.0, cancel.1, cancel.2, cancel.3, "取消", 13.0, WARM.ink_2, 255, false, 1,
        );
        g.fill_round_rect(
            confirm.0,
            confirm.1,
            confirm.2,
            confirm.3,
            10.0,
            WARM.cinnabar.opaque(),
        );
        g.draw_text_aligned(
            confirm.0,
            confirm.1,
            confirm.2,
            confirm.3,
            "关闭木笺",
            13.0,
            WARM.inverse,
            255,
            true,
            1,
        );
    }

    fn draw_reset_confirm(&mut self, w: f32, h: f32) {
        let (card, cancel, confirm) = self.reset_layout_layout();
        let name = self.core.settings.canvas_preset.name();
        let g = &mut self.gdip;
        g.fill_rect(0.0, 0.0, w, h, WARM.seal.argb(104));
        g.round_rect(
            card.0 + 2.0,
            card.1 + 10.0,
            card.2,
            card.3,
            22.0,
            Some(WARM.shadow.argb(60)),
            None,
        );
        g.round_rect(
            card.0,
            card.1,
            card.2,
            card.3,
            22.0,
            Some(WARM.paper.opaque()),
            Some((WARM.hairline.argb(235), 1.2)),
        );
        g.draw_text_aligned(
            card.0 + 32.0,
            card.1 + 26.0,
            card.2 - 64.0,
            34.0,
            "重置当前布局？",
            21.0,
            WARM.ink,
            255,
            true,
            0,
        );
        for (line, text) in [
            (74.0, format!("只清除「{name}」的手工位置。")),
            (
                102.0,
                "这个布局会恢复初始自动排列；卡片大小、分类和备注不变。".to_string(),
            ),
            (130.0, "其他布局的手工位置全部保留。".to_string()),
        ] {
            g.draw_text_aligned(
                card.0 + 32.0,
                card.1 + line,
                card.2 - 64.0,
                24.0,
                &text,
                12.6,
                WARM.ink_2,
                240,
                false,
                0,
            );
        }
        g.fill_round_rect(
            cancel.0,
            cancel.1,
            cancel.2,
            cancel.3,
            10.0,
            WARM.paper_lo.opaque(),
        );
        g.stroke_round_rect(
            cancel.0 + 0.5,
            cancel.1 + 0.5,
            cancel.2 - 1.0,
            cancel.3 - 1.0,
            9.5,
            WARM.hairline.argb(220),
            1.0,
        );
        g.draw_text_aligned(
            cancel.0, cancel.1, cancel.2, cancel.3, "取消", 13.0, WARM.ink_2, 255, false, 1,
        );
        g.fill_round_rect(
            confirm.0,
            confirm.1,
            confirm.2,
            confirm.3,
            10.0,
            WARM.cinnabar.opaque(),
        );
        g.draw_text_aligned(
            confirm.0,
            confirm.1,
            confirm.2,
            confirm.3,
            "确认重置",
            13.0,
            WARM.inverse,
            255,
            true,
            1,
        );
    }

    // ------------------------------------------------------------------ outline view
    fn draw_outline(&mut self, w: f32, h: f32) {
        let editing_folder = match &self.editor {
            Some(ed) => match &ed.kind {
                EditorKind::RenameFolder(id) => Some(id.clone()),
                _ => None,
            },
            None => None,
        };
        let g = &mut self.gdip;
        use woodnote::ui::theme::{display_scale, radius, type_scale};
        let panel_y = 70.0;
        let panel_w = (w - 56.0).clamp(100.0, 980.0);
        let panel_x = ((w - panel_w) * 0.5).floor();
        let panel_h = (h - STATUS_H - panel_y - 10.0).max(80.0);
        self.outline_content = (panel_x, panel_y, panel_w, panel_h);
        // 纸页：一张摊在木案上的笺纸，柔影加发丝边线。
        g.shadow(panel_x, panel_y, panel_w, panel_h, Elevation::Dialog);
        g.fill_round_rect(
            panel_x,
            panel_y,
            panel_w,
            panel_h,
            radius::PANEL,
            WARM.paper.opaque(),
        );
        g.stroke_round_rect(
            panel_x + 0.5,
            panel_y + 0.5,
            panel_w - 1.0,
            panel_h - 1.0,
            radius::PANEL - 0.5,
            WARM.hairline.opaque(),
            1.0,
        );
        // 页边装订处一线淡朱砂，像目录书脊。
        g.draw_line(
            panel_x + 15.0,
            panel_y + 18.0,
            panel_x + 15.0,
            panel_y + panel_h - 18.0,
            WARM.cinnabar.argb(70),
            1.0,
        );

        let inner_x = panel_x + 32.0;
        let inner_y = panel_y + 60.0;
        let inner_w = panel_w - 64.0;
        let inner_h = panel_h - 72.0;
        let btn = (panel_x + panel_w - 168.0, panel_y + 14.0, 136.0, 30.0);
        self.local_button_rect = btn;
        let hot = self.local_menu_open || self.hover_action == Some(super::Action::LocalGroupsMenu);
        g.fill_round_rect(
            btn.0,
            btn.1,
            btn.2,
            btn.3,
            radius::CONTROL,
            if hot {
                WARM.paper_hi.opaque()
            } else {
                WARM.paper_lo.opaque()
            },
        );
        g.stroke_round_rect(
            btn.0 + 0.5,
            btn.1 + 0.5,
            btn.2 - 1.0,
            btn.3 - 1.0,
            radius::CONTROL - 0.5,
            if hot {
                WARM.cinnabar.argb(170)
            } else {
                WARM.rule.argb(220)
            },
            1.0,
        );
        g.draw_text_aligned(
            btn.0,
            btn.1,
            btn.2,
            btn.3,
            "本地分类 ▾",
            type_scale::CAPTION,
            if hot { WARM.cinnabar } else { WARM.ink_2 },
            255,
            false,
            1,
        );
        // 栏头：宋体标题、安静的条目数、底部一道墨线。
        g.draw_display_text(
            inner_x,
            panel_y + 12.0,
            220.0,
            34.0,
            Display::OutlineHeading.text(),
            display_scale::MEDIUM,
            WARM.ink,
            255,
            0,
        );
        let heading_w =
            g.measure_display_text(Display::OutlineHeading.text(), display_scale::MEDIUM);
        let total_text = format!("共 {} 项", self.core.view.total);
        g.draw_text_aligned(
            inner_x + heading_w + 12.0,
            panel_y + 16.0,
            180.0,
            26.0,
            &total_text,
            type_scale::CAPTION,
            WARM.ink_3,
            255,
            false,
            0,
        );
        g.draw_line(
            inner_x,
            panel_y + 51.5,
            inner_x + inner_w,
            panel_y + 51.5,
            WARM.rule.argb(200),
            1.0,
        );

        // Row geometry first (heights vary slightly between folders and apps).
        let mut heights: Vec<f32> = Vec::with_capacity(self.core.rows.len());
        let mut total = 0.0f32;
        for r in &self.core.rows {
            let rh = match r.kind {
                woodnote::ui::outline::RowKind::App => OUTLINE_ROW_APP,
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
                        WARM.cinnabar_tint.opaque()
                    } else {
                        WARM.paper_lo.argb(200)
                    };
                    g.fill_round_rect(
                        rect_screen.0,
                        rect_screen.1,
                        rect_screen.2,
                        rect_screen.3,
                        5.0,
                        col,
                    );
                }
                if selected {
                    g.fill_round_rect(
                        rect_screen.0 + 2.0,
                        rect_screen.1 + 5.0,
                        3.0,
                        rect_screen.3 - 10.0,
                        1.5,
                        WARM.cinnabar.opaque(),
                    );
                }
                let cy = top + rh * 0.5;
                match row.kind {
                    woodnote::ui::outline::RowKind::Root => {
                        // 总目录：一枚小墨印、宋体总标题、右对齐的条目总数。
                        let x = row_x + 14.0;
                        g.fill_round_rect(x, cy - 10.0, 20.0, 20.0, 4.0, WARM.seal.opaque());
                        g.draw_display_text(
                            x,
                            cy - 11.0,
                            20.0,
                            20.0,
                            Display::Seal.text(),
                            13.0,
                            WARM.inverse,
                            255,
                            1,
                        );
                        let lx = x + 32.0;
                        g.draw_display_text(
                            lx,
                            top,
                            220.0,
                            rh,
                            Display::RootLabel.text(),
                            16.0,
                            WARM.ink,
                            255,
                            0,
                        );
                        let count = format!("{}", row.count);
                        g.draw_text_aligned(
                            right_limit - 80.0,
                            top,
                            80.0,
                            rh,
                            &count,
                            type_scale::CAPTION,
                            WARM.ink_3,
                            255,
                            false,
                            2,
                        );
                        g.draw_line(
                            row_x + 10.0,
                            bottom - 0.5,
                            right_limit - 4.0,
                            bottom - 0.5,
                            WARM.rule.argb(180),
                            1.0,
                        );
                    }
                    woodnote::ui::outline::RowKind::Folder => {
                        let depth = row.depth.max(1);
                        let x0 = row_x + 18.0 + (depth as f32 - 1.0) * OUTLINE_INDENT;
                        for d in 1..depth {
                            let gx = row_x + 25.0 + (d as f32 - 1.0) * OUTLINE_INDENT;
                            g.draw_line(
                                gx,
                                top + 2.0,
                                gx,
                                bottom - 2.0,
                                WARM.hairline.argb(160),
                                1.0,
                            );
                        }
                        let idx = row.color_idx.min(7);
                        let bcol = WARM.branch(idx);
                        let ink_soft = WARM.ink_3.argb(235);
                        if row.expanded {
                            g.draw_line(x0 + 1.0, cy - 2.0, x0 + 4.5, cy + 1.5, ink_soft, 1.5);
                            g.draw_line(x0 + 4.5, cy + 1.5, x0 + 8.0, cy - 2.0, ink_soft, 1.5);
                        } else {
                            g.draw_line(x0 + 2.5, cy - 3.5, x0 + 6.0, cy, ink_soft, 1.5);
                            g.draw_line(x0 + 6.0, cy, x0 + 2.5, cy + 3.5, ink_soft, 1.5);
                        }
                        // 小方色块，不用圆胶囊。
                        g.fill_round_rect(x0 + 15.0, cy - 3.5, 7.5, 7.5, 1.5, bcol.opaque());
                        let lx = x0 + 32.0;
                        let is_top = depth == 1;
                        let font_px = if is_top { 15.0 } else { 14.0 };
                        let dark = if row.hidden_item { 130 } else { 255 };
                        self.folder_labels.insert(
                            row.key.clone(),
                            LabelLayout {
                                x: lx,
                                y: top,
                                w: (right_limit - lx).max(40.0),
                                h: rh,
                                font_px,
                            },
                        );
                        if editing_folder.as_deref() != Some(row.key.as_str()) {
                            g.draw_text_aligned(
                                lx,
                                top,
                                (right_limit - lx - 42.0).max(40.0),
                                rh,
                                &row.label,
                                font_px,
                                WARM.ink,
                                dark,
                                is_top,
                                0,
                            );
                        }
                        let badge = format!("{}", row.count);
                        let cw = g.measure_text(&badge, type_scale::CAPTION, false);
                        g.draw_text_aligned(
                            right_limit - cw,
                            top,
                            cw,
                            rh,
                            &badge,
                            type_scale::CAPTION,
                            WARM.ink_3,
                            255,
                            false,
                            2,
                        );
                        if is_top {
                            g.draw_line(
                                row_x + 40.0,
                                bottom - 0.5,
                                right_limit - 4.0,
                                bottom - 0.5,
                                WARM.hairline.argb(190),
                                1.0,
                            );
                        }
                    }
                    woodnote::ui::outline::RowKind::App => {
                        let depth = row.depth.max(1);
                        let x0 = row_x + 18.0 + (depth as f32 - 1.0) * OUTLINE_INDENT;
                        for d in 1..depth {
                            let gx = row_x + 25.0 + (d as f32 - 1.0) * OUTLINE_INDENT;
                            g.draw_line(
                                gx,
                                top + 2.0,
                                gx,
                                bottom - 2.0,
                                WARM.hairline.argb(120),
                                1.0,
                            );
                        }
                        let idx = row.color_idx.min(7);
                        let bcol = WARM.branch(idx);
                        g.fill_ellipse(x0 + 5.0, cy - 2.6, 5.2, 5.2, bcol.argb(235));
                        let lx = x0 + 20.0;
                        let alpha = if row.hidden_item { 130 } else { 255 };
                        // 名称列与备注列固定分栏，像排好的账页。
                        let secondary_x = inner_x + 372.0;
                        g.draw_text_aligned(
                            lx,
                            top,
                            (secondary_x - lx - 16.0).max(40.0),
                            rh,
                            &row.label,
                            type_scale::BODY,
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
                                type_scale::CAPTION,
                                WARM.ink_3,
                                if row.hidden_item { 140 } else { 255 },
                                false,
                                0,
                            );
                        }
                    }
                }
                self.outline_hits.push((
                    i,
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
            g.fill_round_rect(
                track_x + 1.0,
                track_y,
                3.0,
                track_h,
                1.5,
                WARM.hairline.argb(150),
            );
            let frac = (inner_h / (total + 12.0)).clamp(0.08, 1.0);
            let thumb_h = (track_h * frac).max(34.0);
            let thumb_y = track_y
                + (track_h - thumb_h)
                    * if max_scroll > 0.0 {
                        self.scroll / max_scroll
                    } else {
                        0.0
                    };
            g.fill_round_rect(track_x, thumb_y, 5.0, thumb_h, 2.5, WARM.ink_3.argb(190));
            self.outline_thumb = Some((track_x - 6.0, track_y, 18.0, track_h));
        }

        // Drag feedback in the outline: highlight the folder that will receive the item and float a ghost label.
        if let Some(d) = &self.drag {
            if d.domain == DragDomain::Outline && d.active {
                if let Some(t) = d.target.as_deref() {
                    if let Some((_, _, rx, ry, rw, rh)) =
                        self.outline_hits.iter().find(|(_, k, _, _, _, _)| k == t)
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
                    WARM.inverse.argb(195),
                    1.2,
                );
                g.fill_ellipse(
                    gx + 15.0 - 3.0,
                    gy + gh * 0.5 - 3.0,
                    6.0,
                    6.0,
                    WARM.inverse.argb(225),
                );
                g.draw_text_aligned(
                    gx + 26.0,
                    gy,
                    gw - 36.0,
                    gh,
                    &d.label,
                    12.6,
                    WARM.inverse,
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
                inner_x, cy, inner_w, 30.0, msg, 18.0, WARM.ink_2, 230, true, 1,
            );
            g.draw_text_aligned(
                inner_x,
                cy + 34.0,
                inner_w,
                24.0,
                sub,
                12.0,
                WARM.ink_3,
                220,
                false,
                1,
            );
        }
    }

    // ------------------------------------------------------------------ canvas view
    fn draw_canvas(&mut self, w: f32, h: f32) {
        let editing_folder = match &self.editor {
            Some(ed) => match &ed.kind {
                EditorKind::RenameFolder(id) => Some(id.clone()),
                _ => None,
            },
            None => None,
        };
        let camx = self.core.camera.x;
        let camy = self.core.camera.y;
        let z = self.core.camera.zoom.max(0.02);
        let view_top = self.canvas_view_top();
        let view_bottom = h - STATUS_H;
        let paint_order = self.visual_order();
        let mut soft_count = 0u64;
        let mut straight_count = 0u64;
        let edges_start = Instant::now();
        let g = &mut self.gdip;

        // Edit mode shows a quiet 24px placement grid; life mode keeps the paper clean.
        if self.core.settings.canvas_mode == CanvasMode::Edit {
            let step = 24.0 * z;
            if step >= 9.0 {
                let grid_color = WARM.desk_grain;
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
        let mut world_pts: Vec<Vec2> = Vec::with_capacity(12);
        let mut screen_pts: Vec<(f32, f32)> = Vec::with_capacity(12);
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
            let dragging = self.drag.as_ref().filter(|d| {
                d.domain == DragDomain::Canvas
                    && d.active
                    && self.core.settings.canvas_mode == CanvasMode::Life
            });
            let related = dragging
                .map(|d| e.from == d.key || e.to == d.key)
                .unwrap_or(false);
            // 枝线以墨为骨、染本枝颜料；拖拽相关线时回到明亮的颜料色。
            let col = if related {
                WARM.branch(idx)
            } else {
                WARM.branch_line(idx)
            };
            let base_w = if e.depth <= 1 { 1.8 } else { 1.05 };
            let width = (base_w * z.clamp(0.75, 1.25)).clamp(0.85, 2.4);
            let (alpha, glow): (u8, bool) = if dragging.is_some() {
                if related {
                    if e.depth <= 1 {
                        (235, true)
                    } else {
                        (190, false)
                    }
                } else {
                    (54, false)
                }
            } else {
                (if e.depth <= 1 { 210 } else { 125 }, false)
            };
            let routed_static = !e.route.is_empty()
                && dragging.is_none()
                && jelly_ref.is_none_or(|j| !j.is_active());
            if routed_static {
                screen_pts.clear();
                screen_pts.extend(e.route.iter().map(|&p| to_screen(p)));
                if screen_pts.len() >= 2 {
                    if glow {
                        g.draw_soft_chain(&screen_pts, col.argb(26), width + 3.0);
                    }
                    g.draw_soft_chain(&screen_pts, col.argb(alpha), width);
                    soft_count += 1;
                    continue;
                }
            }
            let use_jelly_curve = jelly_active && (dragging.is_none() || related);
            if use_jelly_curve {
                if let Some(j) = jelly_ref {
                    j.edge_points_into(i, &mut world_pts);
                    if world_pts.len() >= 2 {
                        screen_pts.clear();
                        screen_pts.extend(world_pts.iter().map(|&p| to_screen(p)));
                        if glow {
                            g.draw_soft_chain(&screen_pts, col.argb(26), width + 3.0);
                        }
                        g.draw_soft_chain(
                            &screen_pts,
                            col.argb(alpha),
                            if glow { width + 0.35 } else { width },
                        );
                        soft_count += 1;
                        continue;
                    }
                }
            }
            let p = corners;
            if glow {
                g.draw_bezier(p[0], p[1], p[2], p[3], col.argb(26), width + 3.0);
            }
            g.draw_bezier(p[0], p[1], p[2], p[3], col.argb(alpha), width);
            straight_count += 1;
        }
        let edges_elapsed = edges_start.elapsed().as_nanos();

        // Nodes. Paint selected / hovered nodes last so a hand-placed node can never be hidden beneath a sibling.
        let nodes_start = Instant::now();
        let mut detail_count = 0u64;
        let simple_count = 0u64;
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
            let selected = self.selected.as_deref() == Some(n.key.as_str());
            let target_here = self
                .drag
                .as_ref()
                .and_then(|d| d.target.as_deref())
                .map(|t| t == n.key.as_str())
                .unwrap_or(false);
            let target_valid = self.drag.as_ref().map(|d| d.target_valid).unwrap_or(true);
            detail_count += 1;
            match n.kind {
                LayoutKind::Root => {
                    let r = (12.0 * z).clamp(6.0, 22.0);
                    g.shadow(sx, sy + 2.0 * z, sw, sh, Elevation::Slip);
                    g.fill_round_rect_vgradient(
                        sx,
                        sy,
                        sw,
                        sh,
                        r,
                        WARM.seal_hi.opaque(),
                        WARM.seal.opaque(),
                    );
                    // 墨印边沿留一线印泥朱色：只在选中或靠近时加重。
                    g.stroke_round_rect(
                        sx + 1.2,
                        sy + 1.2,
                        sw - 2.4,
                        sh - 2.4,
                        (r - 1.0).max(1.0),
                        WARM.cinnabar.argb(if selected {
                            245
                        } else if hovered {
                            205
                        } else {
                            150
                        }),
                        if selected { 2.0 } else { 1.2 },
                    );
                    if target_here {
                        let col = if target_valid {
                            WARM.cinnabar
                        } else {
                            WARM.rouge
                        };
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
                    if z >= 0.42 {
                        g.draw_display_text(
                            sx + 20.0 * z,
                            sy + 10.0 * z,
                            sw - 32.0 * z,
                            32.0 * z,
                            Display::Root.text(),
                            (20.0 * z).clamp(11.0, 26.0),
                            WARM.inverse,
                            255,
                            0,
                        );
                        let sub = format!("全部软件 · {} 项", self.core.view.total);
                        g.draw_text_aligned(
                            sx + 21.0 * z,
                            sy + 43.0 * z,
                            sw - 34.0 * z,
                            18.0 * z,
                            &sub,
                            (10.5 * z).clamp(7.5, 13.0),
                            WARM.inverse,
                            210,
                            false,
                            0,
                        );
                    } else if z > 0.18 {
                        g.draw_display_text(
                            sx + 11.0 * z,
                            sy,
                            sw - 16.0 * z,
                            sh,
                            Display::Root.text(),
                            (12.0 * z).clamp(8.0, 13.0),
                            WARM.inverse,
                            255,
                            0,
                        );
                    }
                }
                LayoutKind::Folder => {
                    let idx = n.color_idx.min(7);
                    let pigment = WARM.branch(idx);
                    let deep = WARM.branch_deep(idx);
                    let base = if hovered || selected {
                        WARM.paper_hi
                    } else {
                        WARM.paper
                    };
                    let r = (6.0 * z).clamp(3.0, 10.0);
                    if z >= 0.38 {
                        g.shadow(sx, sy + 1.5, sw, sh, Elevation::Slip);
                    } else {
                        g.fill_round_rect(sx, sy + 1.5, sw, sh, r, WARM.shadow.argb(22));
                    }
                    g.fill_round_rect(sx, sy, sw, sh, r, base.opaque());
                    let border_col = if selected {
                        WARM.cinnabar.argb(245)
                    } else if hovered {
                        pigment.argb(230)
                    } else {
                        pigment.blend(WARM.paper, 0.46).argb(238)
                    };
                    g.stroke_round_rect(
                        sx + 0.5,
                        sy + 0.5,
                        sw - 1.0,
                        sh - 1.0,
                        (r - 0.5).max(1.0),
                        border_col,
                        if selected { 1.6 } else { 1.0 },
                    );
                    // 左侧颜料色条：饱和度只落在这一小条上。
                    let bar_w = (3.4 * z).clamp(2.0, 5.0);
                    let inset = (6.0 * z).clamp(3.0, 8.0);
                    g.fill_round_rect(
                        sx + inset,
                        sy + inset,
                        bar_w,
                        (sh - inset * 2.0).max(2.0),
                        bar_w * 0.5,
                        pigment.opaque(),
                    );
                    if target_here {
                        let col = if target_valid {
                            WARM.cinnabar
                        } else {
                            WARM.rouge
                        };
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
                    if z >= 0.42 {
                        let cy = sy + sh * 0.5;
                        let lx = sx + inset + bar_w + (8.0 * z).max(5.0);
                        // 朱丝栏：笺纸底部内侧一道细朱砂线，收住卡片下沿。
                        g.draw_line(
                            lx,
                            sy + sh - (4.0 * z).max(3.0),
                            sx + sw - (10.0 * z).max(6.0),
                            sy + sh - (4.0 * z).max(3.0),
                            WARM.cinnabar.argb(if selected { 190 } else { 96 }),
                            (0.8 * z).clamp(0.7, 1.2),
                        );
                        let name = self.core.folder_name(&n.key).to_string();
                        let fs = (15.0 * z).clamp(8.5, 21.0);
                        let lw = (sw - 62.0 * z - (lx - sx)).max(24.0);
                        self.folder_labels.insert(
                            n.key.clone(),
                            LabelLayout {
                                x: lx,
                                y: sy,
                                w: lw,
                                h: sh,
                                font_px: fs,
                            },
                        );
                        if !editing_this {
                            g.draw_text_aligned(lx, sy, lw, sh, &name, fs, WARM.ink, 255, true, 0);
                        }
                        // 素数字计数，不再用胶囊底。
                        let count = self.core.view.count_of(&n.key);
                        let badge = format!("{count}");
                        let cf = (11.5 * z).clamp(8.0, 16.0);
                        let cw = g.measure_text(&badge, cf, false);
                        let bx = sx + sw - 11.0 * z - cw;
                        g.draw_text_aligned(bx, sy, cw, sh, &badge, cf, deep, 255, false, 2);
                        let has_children = self
                            .core
                            .view
                            .children
                            .get(&n.key)
                            .map(|v| !v.is_empty())
                            .unwrap_or(false)
                            || !self.core.view.items_in(&n.key).is_empty();
                        if has_children {
                            let ax = bx - 11.0 * z;
                            let a = (3.2 * z).clamp(1.8, 4.4);
                            let weight = (1.3 * z).clamp(1.0, 2.0);
                            if n.expanded {
                                g.draw_line(
                                    ax - a,
                                    cy - a * 0.4,
                                    ax,
                                    cy + a * 0.6,
                                    deep.argb(215),
                                    weight,
                                );
                                g.draw_line(
                                    ax,
                                    cy + a * 0.6,
                                    ax + a,
                                    cy - a * 0.4,
                                    deep.argb(215),
                                    weight,
                                );
                            } else {
                                g.draw_line(
                                    ax - a * 0.4,
                                    cy - a,
                                    ax + a * 0.6,
                                    cy,
                                    deep.argb(215),
                                    weight,
                                );
                                g.draw_line(
                                    ax + a * 0.6,
                                    cy,
                                    ax - a * 0.4,
                                    cy + a,
                                    deep.argb(215),
                                    weight,
                                );
                            }
                        }
                    } else if z > 0.18 {
                        // 密集视图：纸笺、色条和名称仍然保留，只是缩小。
                        let name = self.core.folder_name(&n.key);
                        let lx = sx + (inset + bar_w + 5.0).max(8.0 * z);
                        let lw = (sw - (lx - sx) - 8.0 * z).max(24.0);
                        let fs = (10.8 * z).clamp(7.2, 11.0);
                        self.folder_labels.insert(
                            n.key.clone(),
                            LabelLayout {
                                x: lx,
                                y: sy,
                                w: lw,
                                h: sh,
                                font_px: fs,
                            },
                        );
                        if !editing_this {
                            g.draw_text_aligned(lx, sy, lw, sh, name, fs, WARM.ink, 255, true, 0);
                        }
                    }
                }
                LayoutKind::App => {
                    let idx = n.color_idx.min(7);
                    let item_idx = n.item_index.unwrap_or(usize::MAX);
                    let Some(item) = self.core.catalog.items.get(item_idx) else {
                        continue;
                    };
                    let pigment = WARM.branch(idx);
                    let r = (4.0 * z).clamp(2.0, 6.0);
                    let alpha = if item.hidden { 150 } else { 255 };
                    let lifted = hovered || selected;
                    if lifted {
                        g.shadow(sx, sy + 1.0, sw, sh, Elevation::Slip);
                    }
                    let fill = if lifted { WARM.paper_hi } else { WARM.paper };
                    g.fill_round_rect(sx, sy, sw, sh, r, fill.argb(alpha));
                    let border = if selected {
                        WARM.cinnabar.argb(235)
                    } else if hovered {
                        pigment.argb(220)
                    } else {
                        WARM.hairline.argb(245)
                    };
                    g.stroke_round_rect(
                        sx + 0.4,
                        sy + 0.4,
                        sw - 0.8,
                        sh - 0.8,
                        (r - 0.4).max(1.0),
                        border,
                        if selected { 1.5 } else { 1.0 },
                    );
                    // 左侧细颜料条：纸笺本体保持纸白。
                    let inset = (5.0 * z).clamp(2.5, 7.0);
                    let bar_w = (2.8 * z).clamp(1.6, 3.6);
                    let bar_x = sx + (4.0 * z).clamp(2.0, 5.5);
                    g.fill_round_rect(
                        bar_x,
                        sy + inset,
                        bar_w,
                        (sh - inset * 2.0).max(2.0),
                        bar_w * 0.5,
                        if selected {
                            WARM.cinnabar.argb(alpha)
                        } else {
                            pigment.argb(alpha)
                        },
                    );
                    if z >= 0.42 {
                        let cy = sy + sh * 0.5;
                        let tx = bar_x + bar_w + (6.0 * z).max(4.0);
                        let fs = (13.0 * z).clamp(8.6, 19.0);
                        let reserve = if item.kind == ItemKind::Other {
                            46.0 * z
                        } else if !item.notes.is_empty() {
                            22.0 * z
                        } else {
                            10.0 * z
                        };
                        let tw = (sx + sw - reserve - tx).max(24.0);
                        // 乌丝栏：标题下方一线淡墨，像印好的笺格。
                        g.draw_line(
                            tx,
                            sy + sh - (3.6 * z).max(2.2),
                            sx + sw - (8.0 * z).max(4.0),
                            sy + sh - (3.6 * z).max(2.2),
                            WARM.ink.argb(if selected { 70 } else { 36 }),
                            (0.75 * z).clamp(0.6, 1.0),
                        );
                        g.draw_text_aligned(
                            tx,
                            sy - 0.6 * z,
                            tw,
                            sh,
                            &item.name,
                            fs,
                            WARM.ink,
                            if item.hidden { 155 } else { 255 },
                            false,
                            0,
                        );
                        if item.kind == ItemKind::Other {
                            let ts = (10.2 * z).clamp(7.5, 13.0);
                            let tw2 = g.measure_text("仅记录", ts, false);
                            g.draw_text_aligned(
                                sx + sw - 10.0 * z - tw2,
                                sy - 0.6 * z,
                                tw2,
                                sh,
                                "仅记录",
                                ts,
                                WARM.ink_3,
                                255,
                                false,
                                2,
                            );
                        } else if !item.notes.is_empty() {
                            let d = (2.0 * z).max(1.4);
                            g.fill_rect(
                                sx + sw - 12.0 * z,
                                cy - d,
                                d * 2.0,
                                d * 2.0,
                                WARM.cinnabar.argb(alpha),
                            );
                        }
                    } else if z > 0.18 {
                        // 密集总览：保留纸笺、色条与名称，文字只作识别线索。
                        let tx = bar_x + bar_w + (4.0 * z).max(2.5);
                        let fs = (10.0 * z).clamp(6.0, 8.2);
                        g.draw_text_aligned(
                            tx,
                            sy,
                            (sx + sw - tx - 4.0 * z).max(16.0),
                            sh,
                            &item.name,
                            fs,
                            WARM.ink,
                            if item.hidden { 140 } else { 245 },
                            false,
                            0,
                        );
                    }
                }
            }
        }

        // Edit mode: selected cards expose a corner handle for resizing; guides only appear on a match.
        if self.core.settings.canvas_mode == CanvasMode::Edit {
            if let Some(key) = self.selected.as_deref() {
                if let Some(n) = self.core.layout.node(key) {
                    if n.kind != LayoutKind::Root {
                        let hs = if self.resize.is_some() { 15.0 } else { 12.0 };
                        let hx = (n.x + n.w) * z + camx - hs * 0.5;
                        let hy = (n.y + n.h) * z + camy - hs * 0.5;
                        g.fill_round_rect(hx, hy, hs, hs, 4.0, WARM.cinnabar.opaque());
                        g.stroke_round_rect(
                            hx + 0.5,
                            hy + 0.5,
                            hs - 1.0,
                            hs - 1.0,
                            3.5,
                            WARM.paper.opaque(),
                            1.4,
                        );
                        g.draw_line(
                            hx + hs * 0.32,
                            hy + hs * 0.68,
                            hx + hs * 0.68,
                            hy + hs * 0.32,
                            WARM.inverse.argb(230),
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
                            WARM.cinnabar.argb(92),
                            gap,
                        );
                    }
                    if let Some(gy) = d.guide_h {
                        let sy = gy * z + camy;
                        draw_dashed_guide(g, 0.0, sy, w, sy, WARM.cinnabar.argb(92), gap);
                    }
                }
            }
        }

        let nodes_elapsed = nodes_start.elapsed().as_nanos();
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
                WARM.ink_3,
                220,
                false,
                1,
            );
        }
        if let Some(stats) = self.frame_stats.as_mut() {
            stats.edges_ns += edges_elapsed;
            stats.nodes_ns += nodes_elapsed;
            stats.soft_edges += soft_count;
            stats.straight_edges += straight_count;
            stats.detail_nodes += detail_count;
            stats.simple_nodes += simple_count;
        }
    }

    // ------------------------------------------------------------------ toolbar
    fn chrome(r: chrome::Rect) -> (f32, f32, f32, f32) {
        (r.x, r.y, r.w, r.h)
    }

    /// The paper strip along the top of the window. Left to right: the vermilion seal and the
    /// serif name, the two views, the life/edit switch, search; on the right only the actions
    /// that deserve a permanent place. Everything else lives in the More menu.
    fn draw_toolbar(&mut self, w: f32, _h: f32) {
        use woodnote::ui::theme::{display_scale, radius, type_scale, type_scale::BODY};
        let canvas = self.core.settings.view == ViewMode::Canvas;
        let editing = canvas && self.core.settings.canvas_mode == CanvasMode::Edit;
        let searching = self.core.query.is_empty();
        let g = &mut self.gdip;
        g.fill_rect(0.0, 0.0, w, chrome::BAR_H, WARM.paper.opaque());
        g.draw_line(
            0.0,
            chrome::BAR_H - 0.5,
            w,
            chrome::BAR_H - 0.5,
            WARM.hairline.opaque(),
            1.0,
        );

        let labels = chrome::LabelWidths {
            wordmark: g.measure_display_text(Display::Brand.text(), display_scale::MEDIUM),
            tab_outline: g.measure_text("文件夹树", BODY, true),
            tab_canvas: g.measure_text("瀑布树图", BODY, true),
            mode_life: g.measure_text("生命", type_scale::CAPTION, true),
            mode_edit: g.measure_text("编辑", type_scale::CAPTION, true),
            refresh: g.measure_text("刷新", BODY, false),
            create: g.measure_text("新建", BODY, true),
            more: g.measure_text("更多", BODY, false),
        };
        let layout = chrome::toolbar_layout(w, canvas, labels);
        let mut hits = Vec::new();

        // 朱印，后面跟着宋体写的名字。
        let (sx, sy, sw, sh) = Self::chrome(layout.seal);
        g.shadow(sx, sy, sw, sh, Elevation::Slip);
        g.fill_round_rect(sx, sy, sw, sh, radius::CONTROL, WARM.cinnabar.opaque());
        g.draw_display_text(
            sx,
            sy - 1.0,
            sw,
            sh,
            Display::Seal.text(),
            15.0,
            WARM.inverse,
            255,
            1,
        );
        let (wx, wy, ww, wh) = Self::chrome(layout.wordmark);
        g.draw_display_text(
            wx,
            wy,
            ww,
            wh,
            Display::Brand.text(),
            display_scale::MEDIUM,
            WARM.ink,
            255,
            0,
        );

        // 视图切换：选中的是墨字加一道朱砂细线。
        for (i, (action, label)) in [
            (Action::ViewOutline, "文件夹树"),
            (Action::ViewCanvas, "瀑布树图"),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = layout.tabs[i];
            let selected = (i == 0) != canvas;
            let (x, y, rw, rh) = Self::chrome(rect);
            g.draw_text_aligned(
                x + 11.0,
                y,
                rw - 22.0,
                rh,
                label,
                BODY,
                if selected { WARM.ink } else { WARM.ink_3 },
                255,
                selected,
                1,
            );
            if selected {
                let uw = if i == 0 {
                    labels.tab_outline
                } else {
                    labels.tab_canvas
                } + 6.0;
                g.fill_round_rect(
                    x + (rw - uw) * 0.5,
                    y + rh - 3.0,
                    uw,
                    2.0,
                    1.0,
                    WARM.cinnabar.opaque(),
                );
            }
            hits.push(HitRegion {
                x,
                y,
                w: rw,
                h: rh,
                action,
            });
        }

        // 生命 / 编辑：一枚安静的分段开关。
        if let Some(track) = layout.segment {
            let (tx, ty, tw, th) = Self::chrome(track);
            g.fill_round_rect(tx, ty, tw, th, radius::CONTROL, WARM.paper_lo.opaque());
            g.stroke_round_rect(
                tx + 0.5,
                ty + 0.5,
                tw - 1.0,
                th - 1.0,
                5.5,
                WARM.hairline.opaque(),
                1.0,
            );
            let inset = 2.0;
            let half = (tw - inset * 2.0) * 0.5;
            let thumb_x = tx + inset + if editing { half } else { 0.0 };
            g.shadow(thumb_x, ty + inset, half, th - inset * 2.0, Elevation::Slip);
            g.fill_round_rect(
                thumb_x,
                ty + inset,
                half,
                th - inset * 2.0,
                5.0,
                WARM.paper_hi.opaque(),
            );
            g.stroke_round_rect(
                thumb_x + 0.5,
                ty + inset + 0.5,
                half - 1.0,
                th - inset * 2.0 - 1.0,
                4.5,
                WARM.hairline.opaque(),
                1.0,
            );
            for (i, (action, label)) in [(Action::ModeLife, "生命"), (Action::ModeEdit, "编辑")]
                .into_iter()
                .enumerate()
            {
                let hx = tx + inset + i as f32 * half;
                g.draw_text_aligned(
                    hx,
                    ty + inset,
                    half,
                    th - inset * 2.0,
                    label,
                    type_scale::CAPTION,
                    if (i == 1) == editing {
                        WARM.ink
                    } else {
                        WARM.ink_3
                    },
                    255,
                    (i == 1) == editing,
                    1,
                );
                hits.push(HitRegion {
                    x: hx,
                    y: ty,
                    w: half,
                    h: th,
                    action,
                });
            }
        }

        // 搜索：一个凹进去的纸槽。
        let (qx, qy, qw, qh) = Self::chrome(layout.search);
        let focused = unsafe { !self.search_hwnd.0.is_null() && GetFocus() == self.search_hwnd };
        g.fill_round_rect(qx, qy, qw, qh, radius::CONTROL, WARM.paper_lo.opaque());
        g.draw_line(
            qx + 6.0,
            qy + 1.0,
            qx + qw - 6.0,
            qy + 1.0,
            WARM.ink.argb(14),
            1.0,
        );
        g.stroke_round_rect(
            qx + 0.5,
            qy + 0.5,
            qw - 1.0,
            qh - 1.0,
            5.5,
            if focused {
                WARM.cinnabar.opaque()
            } else {
                WARM.hairline.opaque()
            },
            if focused { 1.5 } else { 1.0 },
        );
        let mx = qx + 14.0;
        let my = qy + qh * 0.5 - 0.5;
        g.draw_ellipse(mx - 4.6, my - 4.6, 9.2, 9.2, WARM.ink_3.argb(210), 1.4);
        g.draw_line(
            mx + 2.6,
            my + 2.6,
            mx + 5.6,
            my + 5.6,
            WARM.ink_3.argb(210),
            1.4,
        );
        self.search_rect = (qx, qy, qw, qh);
        if !self.search_hwnd.0.is_null() {
            unsafe {
                let has_text = GetWindowTextLengthW(self.search_hwnd) > 0;
                if has_text || focused {
                    let _ = ShowWindow(self.search_hwnd, SW_SHOW);
                    let ex = (qx + 26.0).round() as i32;
                    let ey = (qy + 4.0).round() as i32;
                    let ew = ((qw - 32.0).round() as i32).max(20);
                    let eh = ((qh - 8.0).round() as i32).max(16);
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
        if searching && !focused {
            g.draw_text_aligned(
                qx + 26.0,
                qy,
                qw - 38.0,
                qh,
                "搜索软件、备注、发布者…",
                type_scale::CAPTION,
                WARM.ink_3,
                255,
                false,
                0,
            );
        }

        // 刷新是幽灵按钮；新建是整条顶栏唯一的墨色实心按钮。
        let (rx, ry, rw, rh) = Self::chrome(layout.refresh);
        let busy = self.scanning;
        g.draw_text_aligned(
            rx,
            ry,
            rw,
            rh,
            if busy { "刷新中…" } else { "刷新" },
            BODY,
            if busy { WARM.ink_4 } else { WARM.ink_2 },
            255,
            false,
            1,
        );
        hits.push(HitRegion {
            x: rx,
            y: ry,
            w: rw,
            h: rh,
            action: Action::Refresh,
        });

        let (cx, cy, cw, ch) = Self::chrome(layout.create);
        g.shadow(cx, cy, cw, ch, Elevation::Slip);
        g.fill_round_rect(cx, cy, cw, ch, radius::CONTROL, WARM.seal.opaque());
        g.draw_text_aligned(cx, cy, cw, ch, "新建", BODY, WARM.inverse, 255, true, 1);
        hits.push(HitRegion {
            x: cx,
            y: cy,
            w: cw,
            h: ch,
            action: Action::NewFolder,
        });

        let (ox, oy, ow, oh) = Self::chrome(layout.more);
        for k in -1..=1 {
            g.fill_ellipse(
                ox + ow * 0.5 + k as f32 * 5.0 - 1.3,
                oy + oh * 0.5 - 1.3,
                2.6,
                2.6,
                WARM.ink_2.argb(235),
            );
        }
        hits.push(HitRegion {
            x: ox,
            y: oy,
            w: ow,
            h: oh,
            action: Action::More,
        });

        let zoomed = unsafe { IsZoomed(self.hwnd).as_bool() };
        for (i, action) in [
            Action::TitleMinimize,
            Action::TitleMaximize,
            Action::TitleClose,
        ]
        .into_iter()
        .enumerate()
        {
            let (x, y, rw, rh) = Self::chrome(layout.window[i]);
            let (cx, cy) = (x + rw * 0.5, y + rh * 0.5);
            let ink = WARM.ink_3.argb(235);
            match action {
                Action::TitleMinimize => {
                    g.draw_line(cx - 5.0, cy + 0.5, cx + 5.0, cy + 0.5, ink, 1.4)
                }
                Action::TitleMaximize => {
                    if zoomed {
                        g.stroke_round_rect(cx - 4.5, cy - 1.5, 8.0, 7.0, 1.5, ink, 1.3);
                        g.draw_line(cx - 2.5, cy - 1.5, cx - 2.5, cy - 4.0, ink, 1.3);
                        g.draw_line(cx - 2.5, cy - 4.0, cx + 4.5, cy - 4.0, ink, 1.3);
                        g.draw_line(cx + 4.5, cy - 4.0, cx + 4.5, cy + 2.0, ink, 1.3);
                    } else {
                        g.stroke_round_rect(cx - 5.0, cy - 5.0, 10.0, 10.0, 1.8, ink, 1.3);
                    }
                }
                _ => {
                    g.draw_line(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5, ink, 1.5);
                    g.draw_line(cx + 4.5, cy - 4.5, cx - 4.5, cy + 4.5, ink, 1.5);
                }
            }
            hits.push(HitRegion {
                x,
                y,
                w: rw,
                h: rh,
                action,
            });
        }
        self.toolbar_hits = hits;
    }

    /// Re-apply the live hover and pressed states on top of the cached toolbar frame.
    /// The canvas control row: a branch switch and a layout selector resting on the desk.
    /// It deliberately has no panel of its own, so the toolbar stays the only chrome on top.
    fn draw_canvas_controls(&mut self, w: f32) {
        use woodnote::ui::theme::{radius, type_scale, type_scale::BODY};
        if !self.canvas_controls_visible() {
            return;
        }
        let _ = w;
        let all_open = self.core.canvas_all_expanded();
        let preset = self.core.settings.canvas_preset;
        let hovered = self.hover_action;
        let g = &mut self.gdip;
        let mut hits = Vec::new();

        let track = chrome::Rect::new(chrome::BAR_PAD, 67.0, 132.0, 28.0);
        g.shadow(track.x, track.y, track.w, track.h, Elevation::Slip);
        g.fill_round_rect(
            track.x,
            track.y,
            track.w,
            track.h,
            radius::CONTROL,
            WARM.paper.opaque(),
        );
        g.stroke_round_rect(
            track.x + 0.5,
            track.y + 0.5,
            track.w - 1.0,
            track.h - 1.0,
            5.5,
            WARM.rule.argb(215),
            1.0,
        );
        let inset = 2.0;
        let half = (track.w - inset * 2.0) * 0.5;
        let thumb_x = track.x + inset + if all_open { half } else { 0.0 };
        g.shadow(
            thumb_x,
            track.y + inset,
            half,
            track.h - inset * 2.0,
            Elevation::Slip,
        );
        g.fill_round_rect(
            thumb_x,
            track.y + inset,
            half,
            track.h - inset * 2.0,
            5.0,
            WARM.paper_hi.opaque(),
        );
        g.stroke_round_rect(
            thumb_x + 0.5,
            track.y + inset + 0.5,
            half - 1.0,
            track.h - inset * 2.0 - 1.0,
            4.5,
            WARM.hairline.opaque(),
            1.0,
        );
        for (i, (action, label)) in [
            (Action::GatherBranches, "合枝"),
            (Action::ExpandBranches, "开枝"),
        ]
        .into_iter()
        .enumerate()
        {
            let hx = track.x + inset + i as f32 * half;
            let lit = (i == 1) == all_open;
            g.draw_text_aligned(
                hx,
                track.y + inset,
                half,
                track.h - inset * 2.0,
                label,
                type_scale::CAPTION,
                if lit { WARM.ink } else { WARM.ink_3 },
                255,
                lit,
                1,
            );
            hits.push(HitRegion {
                x: hx,
                y: track.y,
                w: half,
                h: track.h,
                action,
            });
        }
        self.branch_slider_rect = (track.x, track.y, track.w, track.h);

        let lx = track.x + track.w + 18.0;
        g.draw_text_aligned(
            lx,
            track.y,
            36.0,
            track.h,
            "布局",
            type_scale::CAPTION,
            WARM.ink_3,
            255,
            false,
            0,
        );
        let short = match (preset.direction, preset.style) {
            (CanvasDirection::Center, CanvasStyle::Tidy) => "中心 · 整齐",
            (CanvasDirection::Center, CanvasStyle::Repel) => "中心 · 互斥",
            (CanvasDirection::Left, CanvasStyle::Tidy) => "向左 · 整齐",
            (CanvasDirection::Left, CanvasStyle::Repel) => "向左 · 互斥",
            (CanvasDirection::Right, CanvasStyle::Tidy) => "向右 · 整齐",
            (CanvasDirection::Right, CanvasStyle::Repel) => "向右 · 互斥",
        };
        let text_w = g.measure_text(short, BODY, false);
        let button = chrome::Rect::new(lx + 36.0, track.y, text_w + 34.0, track.h);
        let hot = hovered == Some(Action::ToggleLayoutMenu) || self.layout_menu_open;
        g.fill_round_rect(
            button.x,
            button.y,
            button.w,
            button.h,
            radius::CONTROL,
            if hot {
                WARM.paper_hi.opaque()
            } else {
                WARM.paper.opaque()
            },
        );
        g.stroke_round_rect(
            button.x + 0.5,
            button.y + 0.5,
            button.w - 1.0,
            button.h - 1.0,
            5.5,
            if hot {
                WARM.rule.opaque()
            } else {
                WARM.hairline.opaque()
            },
            1.0,
        );
        g.draw_text_aligned(
            button.x + 12.0,
            button.y,
            button.w - 30.0,
            button.h,
            short,
            BODY,
            WARM.ink_2,
            255,
            false,
            0,
        );
        let ax = button.x + button.w - 15.0;
        let ay = button.y + button.h * 0.5;
        g.draw_line(ax - 4.0, ay - 2.0, ax, ay + 2.0, WARM.ink_3.argb(235), 1.4);
        g.draw_line(ax, ay + 2.0, ax + 4.0, ay - 2.0, WARM.ink_3.argb(235), 1.4);
        self.layout_button_rect = (button.x, button.y, button.w, button.h);
        hits.push(HitRegion {
            x: button.x,
            y: button.y,
            w: button.w,
            h: button.h,
            action: Action::ToggleLayoutMenu,
        });
        self.toolbar_hits.extend(hits);
    }

    /// Re-apply the live hover and pressed states on top of the cached toolbar frame.
    fn draw_hover_overlay(&mut self) {
        use woodnote::ui::theme::radius;
        let pressed = self.pressed_action;
        let Some(action) = self.hover_action.or(pressed) else {
            return;
        };
        let Some(hit) = self.toolbar_hits.iter().rev().find(|h| h.action == action) else {
            return;
        };
        let color = if action == Action::TitleClose && self.hover_action.is_some() {
            WARM.cinnabar.argb(44)
        } else if pressed == Some(action) {
            WARM.ink.argb(34)
        } else {
            WARM.ink.argb(18)
        };
        self.gdip.fill_round_rect(
            hit.x + 1.0,
            hit.y + 1.0,
            (hit.w - 2.0).max(1.0),
            (hit.h - 2.0).max(1.0),
            radius::CONTROL - 1.0,
            color,
        );
    }

    fn draw_local_menu(&mut self) {
        self.local_menu_hits.clear();
        let (ax, ay, aw, ah) = self.local_button_rect;
        if aw <= 0.0 {
            return;
        }
        let actions = [
            (super::Action::ExportLocalGroups, "打开本地分类文件夹"),
            (super::Action::ReadLocalGroups, "读取本地更改"),
        ];
        let menu_w = 190.0;
        let view_w = self.client_w as f32;
        let menu_x = ax.min((view_w - menu_w - 12.0).max(8.0));
        let menu_y = ay + ah + 7.0;
        let pad = 6.0;
        let row_h = 36.0;
        let menu_h = pad * 2.0 + row_h * actions.len() as f32;
        let g = &mut self.gdip;
        g.round_rect(
            menu_x + 2.0,
            menu_y + 8.0,
            menu_w,
            menu_h,
            14.0,
            Some(WARM.shadow.argb(42)),
            None,
        );
        g.round_rect(
            menu_x,
            menu_y,
            menu_w,
            menu_h,
            14.0,
            Some(WARM.paper.opaque()),
            Some((WARM.hairline.argb(235), 1.0)),
        );
        for (i, (action, label)) in actions.into_iter().enumerate() {
            let row = (
                menu_x + pad,
                menu_y + pad + i as f32 * row_h,
                menu_w - pad * 2.0,
                row_h,
            );
            if self.hover_action == Some(action) {
                g.fill_round_rect(
                    row.0,
                    row.1 + 2.0,
                    row.2,
                    row.3 - 4.0,
                    9.0,
                    WARM.paper_lo.argb(215),
                );
            }
            g.draw_text_aligned(
                row.0 + 13.0,
                row.1,
                row.2 - 26.0,
                row.3,
                label,
                12.6,
                WARM.ink_2,
                246,
                false,
                0,
            );
            self.local_menu_hits.push(super::HitRegion {
                x: row.0,
                y: row.1,
                w: row.2,
                h: row.3,
                action,
            });
        }
    }

    fn draw_local_dialog(&mut self, w: f32, h: f32) {
        let (card, cancel, confirm) = self.local_modal_layout();
        let overwrite = self.modal == Some(super::Modal::LocalOverwrite);
        let g = &mut self.gdip;
        g.fill_rect(0.0, 0.0, w, h, WARM.seal.argb(104));
        g.round_rect(
            card.0 + 2.0,
            card.1 + 10.0,
            card.2,
            card.3,
            22.0,
            Some(WARM.shadow.argb(60)),
            None,
        );
        g.round_rect(
            card.0,
            card.1,
            card.2,
            card.3,
            22.0,
            Some(WARM.paper.opaque()),
            Some((WARM.hairline.argb(235), 1.2)),
        );
        g.draw_text_aligned(
            card.0 + 32.0,
            card.1 + 24.0,
            card.2 - 64.0,
            34.0,
            &self.local_notice_title,
            21.0,
            if self.local_notice_error {
                WARM.rouge
            } else {
                WARM.ink
            },
            255,
            true,
            0,
        );
        let max_w = card.2 - 64.0;
        let mut y = card.1 + 74.0;
        for line in self.local_notice_lines.iter().take(8) {
            let mut text = line.clone();
            if g.measure_text(&text, 12.6, false) > max_w {
                while !text.is_empty() && g.measure_text(&format!("{text}…"), 12.6, false) > max_w
                {
                    text.pop();
                }
                text.push('…');
            }
            g.draw_text_aligned(
                card.0 + 32.0,
                y,
                max_w,
                24.0,
                &text,
                12.6,
                WARM.ink_2,
                242,
                false,
                0,
            );
            y += 25.0;
        }
        if overwrite {
            g.fill_round_rect(
                cancel.0,
                cancel.1,
                cancel.2,
                cancel.3,
                10.0,
                WARM.paper_lo.opaque(),
            );
            g.stroke_round_rect(
                cancel.0 + 0.5,
                cancel.1 + 0.5,
                cancel.2 - 1.0,
                cancel.3 - 1.0,
                9.5,
                WARM.hairline.argb(220),
                1.0,
            );
            g.draw_text_aligned(
                cancel.0, cancel.1, cancel.2, cancel.3, "取消", 13.0, WARM.ink_2, 255, false, 1,
            );
        }
        g.fill_round_rect(
            confirm.0,
            confirm.1,
            confirm.2,
            confirm.3,
            10.0,
            WARM.cinnabar.opaque(),
        );
        g.draw_text_aligned(
            confirm.0,
            confirm.1,
            confirm.2,
            confirm.3,
            if overwrite {
                "覆盖并打开"
            } else {
                "知道了"
            },
            13.0,
            WARM.inverse,
            255,
            true,
            1,
        );
    }

    /// The paper menu shared by the More button and every context menu.
    fn draw_popup_menu(&mut self, w: f32, h: f32) {
        use super::menu::{layout_menu, submenu_origin};
        use woodnote::ui::theme::type_scale::BODY;
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let mut measure = |text: &str, bold: bool| self.gdip.measure_text(text, BODY, bold);
        let main = layout_menu(&menu.items, menu.origin, (w, h), &mut measure);
        menu.main = Some(main);
        let submenu = match (menu.sub, menu.main.as_ref()) {
            (Some(i), Some(main)) => {
                let children = &menu.items[i].children;
                let probe = layout_menu(children, (0.0, 0.0), (w, h), &mut measure);
                let size = (probe.panel.w, probe.panel.h);
                let origin = submenu_origin(main.rows[i], main.panel, size, (w, h));
                Some(layout_menu(children, origin, (w, h), &mut measure))
            }
            _ => None,
        };
        menu.submenu = submenu;
        let (hover, open_parent, sub) = (menu.hover, menu.sub, (menu.sub, menu.submenu.clone()));
        let Some(main) = menu.main.clone() else {
            return;
        };
        let items = &menu.items;
        draw_menu_panel(&mut self.gdip, items, &main, hover, open_parent);
        if let (Some(i), Some(geometry)) = sub {
            draw_menu_panel(
                &mut self.gdip,
                &items[i].children,
                &geometry,
                menu.sub_hover,
                None,
            );
        }
    }

    fn draw_layout_menu(&mut self, _w: f32, _h: f32) {
        self.layout_menu_hits.clear();
        let (ax, ay, aw, ah) = self.layout_button_rect;
        if aw <= 0.0 {
            return;
        }
        let current = self.core.settings.canvas_preset;
        let hovered = self.hover_action;
        let dirs = [
            CanvasDirection::Center,
            CanvasDirection::Left,
            CanvasDirection::Right,
        ];
        let menu_w = 164.0;
        let fly_w = 196.0;
        let view_w = self.client_w as f32;
        // Reserve room for both panels as soon as the flyout is open. If there is really not
        // enough width, the flyout stacks underneath instead of overlapping the parent rows.
        let side_requires = menu_w + 8.0 + fly_w;
        let reserved_w = if self.layout_flyout.is_some() && view_w >= side_requires + 20.0 {
            side_requires
        } else {
            menu_w
        };
        let menu_x = ax.min((view_w - reserved_w - 12.0).max(8.0));
        let menu_y = ay + ah + 8.0;
        let pad = 6.0;
        let row_h = 36.0;
        let menu_h = pad * 2.0 + row_h * dirs.len() as f32;
        let mut hits = Vec::new();
        {
            let g = &mut self.gdip;
            g.round_rect(
                menu_x + 2.0,
                menu_y + 8.0,
                menu_w,
                menu_h,
                14.0,
                Some(WARM.shadow.argb(42)),
                None,
            );
            g.round_rect(
                menu_x,
                menu_y,
                menu_w,
                menu_h,
                14.0,
                Some(WARM.paper.opaque()),
                Some((WARM.hairline.argb(235), 1.0)),
            );
            for (i, direction) in dirs.iter().enumerate() {
                let row = (
                    menu_x + pad,
                    menu_y + pad + i as f32 * row_h,
                    menu_w - pad * 2.0,
                    row_h,
                );
                let action = Action::LayoutDirection(*direction);
                let active = current.direction == *direction;
                let hot = hovered == Some(action);
                if active || hot {
                    g.fill_round_rect(
                        row.0,
                        row.1 + 2.0,
                        row.2,
                        row.3 - 4.0,
                        9.0,
                        if active {
                            WARM.cinnabar.argb(25)
                        } else {
                            WARM.paper_lo.argb(215)
                        },
                    );
                }
                g.draw_text_aligned(
                    row.0 + 14.0,
                    row.1,
                    row.2 - 46.0,
                    row.3,
                    direction.label(),
                    12.8,
                    if active { WARM.cinnabar } else { WARM.ink_2 },
                    246,
                    active,
                    0,
                );
                let cxk = row.0 + row.2 - 17.0;
                let cyk = row.1 + row.3 * 0.5;
                g.draw_line(
                    cxk - 4.0,
                    cyk - 2.0,
                    cxk,
                    cyk + 2.0,
                    WARM.ink_3.argb(220),
                    1.4,
                );
                g.draw_line(
                    cxk,
                    cyk + 2.0,
                    cxk + 4.0,
                    cyk - 2.0,
                    WARM.ink_3.argb(220),
                    1.4,
                );
                hits.push(HitRegion {
                    x: row.0,
                    y: row.1,
                    w: row.2,
                    h: row.3,
                    action,
                });
            }
            if let Some(direction) = self.layout_flyout {
                let active_i = dirs.iter().position(|d| *d == direction).unwrap_or(0);
                let style_rows = 2.0;
                let reset_row = 42.0;
                let fly_h = pad * 2.0 + row_h * style_rows + 9.0 + reset_row;
                let side_x = menu_x + menu_w + 8.0;
                let side_by_side = side_x + fly_w <= view_w - 12.0;
                let fly_x = if side_by_side {
                    side_x
                } else {
                    (menu_x + menu_w - fly_w).min((view_w - fly_w - 8.0).max(8.0))
                };
                let aligned_y = (menu_y + pad + active_i as f32 * row_h - pad)
                    .min((self.client_h as f32 - STATUS_H - fly_h - 8.0).max(menu_y));
                let fly_y = if side_by_side {
                    aligned_y
                } else {
                    (menu_y + menu_h + 8.0)
                        .min((self.client_h as f32 - STATUS_H - fly_h - 8.0).max(menu_y))
                };
                g.round_rect(
                    fly_x + 2.0,
                    fly_y + 8.0,
                    fly_w,
                    fly_h,
                    14.0,
                    Some(WARM.shadow.argb(42)),
                    None,
                );
                g.round_rect(
                    fly_x,
                    fly_y,
                    fly_w,
                    fly_h,
                    14.0,
                    Some(WARM.paper.opaque()),
                    Some((WARM.hairline.argb(235), 1.0)),
                );
                for (i, style) in [CanvasStyle::Tidy, CanvasStyle::Repel]
                    .into_iter()
                    .enumerate()
                {
                    let row = (
                        fly_x + pad,
                        fly_y + pad + i as f32 * row_h,
                        fly_w - pad * 2.0,
                        row_h,
                    );
                    let action = Action::LayoutStyle(style);
                    let selected = current.direction == direction && current.style == style;
                    let hot = hovered == Some(action);
                    if selected || hot {
                        g.fill_round_rect(
                            row.0,
                            row.1 + 2.0,
                            row.2,
                            row.3 - 4.0,
                            9.0,
                            if selected {
                                WARM.cinnabar.argb(25)
                            } else {
                                WARM.paper_lo.argb(215)
                            },
                        );
                    }
                    let bx = row.0 + 15.0;
                    let by = row.1 + row.3 * 0.5 - 7.0;
                    g.fill_round_rect(
                        bx,
                        by,
                        14.0,
                        14.0,
                        4.0,
                        if selected {
                            WARM.cinnabar.opaque()
                        } else {
                            WARM.paper.opaque()
                        },
                    );
                    if selected {
                        g.draw_line(
                            bx + 3.0,
                            by + 7.0,
                            bx + 6.0,
                            by + 10.0,
                            WARM.inverse.argb(255),
                            1.7,
                        );
                        g.draw_line(
                            bx + 6.0,
                            by + 10.0,
                            bx + 11.5,
                            by + 4.0,
                            WARM.inverse.argb(255),
                            1.7,
                        );
                    } else {
                        g.stroke_round_rect(
                            bx + 0.5,
                            by + 0.5,
                            13.0,
                            13.0,
                            3.5,
                            WARM.rule.argb(220),
                            1.0,
                        );
                    }
                    g.draw_text_aligned(
                        bx + 25.0,
                        row.1,
                        row.2 - 44.0,
                        row.3,
                        style.label(),
                        12.6,
                        if selected { WARM.cinnabar } else { WARM.ink_2 },
                        246,
                        selected,
                        0,
                    );
                    hits.push(HitRegion {
                        x: row.0,
                        y: row.1,
                        w: row.2,
                        h: row.3,
                        action,
                    });
                }
                let sep_y = fly_y + pad + row_h * style_rows + 4.0;
                g.draw_line(
                    fly_x + 12.0,
                    sep_y,
                    fly_x + fly_w - 12.0,
                    sep_y,
                    WARM.hairline.argb(200),
                    1.0,
                );
                let reset = (fly_x + pad, sep_y + 5.0, fly_w - pad * 2.0, reset_row - 7.0);
                let reset_hot = hovered == Some(Action::ResetCurrentLayout);
                if reset_hot {
                    g.fill_round_rect(
                        reset.0,
                        reset.1,
                        reset.2,
                        reset.3,
                        9.0,
                        WARM.paper_lo.argb(215),
                    );
                }
                g.draw_text_aligned(
                    reset.0 + 14.0,
                    reset.1,
                    reset.2 - 28.0,
                    reset.3,
                    "重置当前布局…",
                    12.4,
                    WARM.ink_2,
                    240,
                    false,
                    0,
                );
                hits.push(HitRegion {
                    x: reset.0,
                    y: reset.1,
                    w: reset.2,
                    h: reset.3,
                    action: Action::ResetCurrentLayout,
                });
            }
        }
        self.layout_menu_hits = hits;
    }

    // ------------------------------------------------------------------ status bar
    /// A paper footer: one line of status on the left in ink, quiet counts on the right.
    fn draw_status(&mut self, w: f32, h: f32) {
        use woodnote::ui::theme::type_scale::CAPTION;
        let g = &mut self.gdip;
        let y0 = h - STATUS_H;
        g.fill_rect(0.0, y0, w, STATUS_H, WARM.paper.opaque());
        g.draw_line(0.0, y0 + 0.5, w, y0 + 0.5, WARM.hairline.opaque(), 1.0);
        let cy = y0 + 1.0;
        let hh = STATUS_H - 2.0;
        let scanning = self.scanning || self.deep_rx.is_some();
        if scanning {
            let mid = y0 + STATUS_H * 0.5;
            g.fill_ellipse(
                chrome::BAR_PAD - 3.0,
                mid - 3.0,
                6.0,
                6.0,
                WARM.cinnabar.opaque(),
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
            CAPTION,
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
            CAPTION,
            WARM.ink_3,
            255,
            false,
            2,
        );
    }

    fn draw_editor_backdrop(&mut self, ed: &super::EditorState) {
        let g = &mut self.gdip;
        let (ex, ey, ew, eh) = ed.rect;
        match &ed.kind {
            EditorKind::RenameFolder(_) => {}
            EditorKind::EditNotes(id) => {
                let w = self.client_w as f32;
                let h = self.client_h as f32;
                g.fill_rect(0.0, 0.0, w, h, WARM.seal.argb(112));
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
                    Some(WARM.paper.opaque()),
                    Some((WARM.hairline.argb(230), 1.0)),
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
                    WARM.ink_3,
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
                    WARM.ink_3,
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
        let bg = if is_search { WARM.paper_lo } else { WARM.paper };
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
