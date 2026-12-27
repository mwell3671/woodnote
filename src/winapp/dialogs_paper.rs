use woodnote::ui::display_font::Display;
use woodnote::ui::theme::{Rgb, WARM};

use super::{EditorKind, EditorState, Modal, WinApp};
use crate::gdi::GdiPlus;

const INK: Rgb = WARM.ink;
const PAPER: Rgb = WARM.paper;
const SEAL: Rgb = WARM.seal;
const CINNABAR: Rgb = WARM.cinnabar;

const PANEL_R: f32 = 10.0;
// GDI+ drops display-serif text when its layout rect is shorter than a line.
const DISPLAY_TITLE_H: f32 = 56.0;

fn hard_shadow(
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

fn paper_fill(g: &mut GdiPlus, x: f32, y: f32, w: f32, h: f32, r: f32, sheen: u8) {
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

fn paper_card(g: &mut GdiPlus, x: f32, y: f32, w: f32, h: f32) {
    hard_shadow(g, x, y, w, h, PANEL_R, 6.0, 6.0, SEAL.argb(61));
    paper_fill(g, x, y, w, h, PANEL_R, 132);
    g.stroke_round_rect(
        x + 0.75,
        y + 0.75,
        w - 1.5,
        h - 1.5,
        PANEL_R - 0.75,
        SEAL.opaque(),
        1.5,
    );
}

fn scrim(g: &mut GdiPlus, w: f32, h: f32) {
    g.fill_rect(0.0, 0.0, w, h, WARM.seal.argb(112));
}

fn cancel_button(g: &mut GdiPlus, rect: (f32, f32, f32, f32), label: &str) {
    let (x, y, w, h) = rect;
    hard_shadow(g, x, y, w, h, 6.0, 2.0, 2.0, SEAL.argb(36));
    g.fill_round_rect(x, y, w, h, 6.0, WARM.paper_hi.opaque());
    g.draw_paper_grain(x + 5.0, y + 5.0, w - 10.0, h - 10.0);
    g.stroke_round_rect(
        x + 0.65,
        y + 0.65,
        w - 1.3,
        h - 1.3,
        5.35,
        SEAL.opaque(),
        1.3,
    );
    g.draw_text_aligned(x, y, w, h, label, 13.0, WARM.ink_2, 255, false, 1);
}

fn primary_button(g: &mut GdiPlus, rect: (f32, f32, f32, f32), label: &str) {
    let (x, y, w, h) = rect;
    hard_shadow(g, x, y, w, h, 4.0, 2.0, 2.0, SEAL.argb(61));
    g.fill_round_rect(x, y, w, h, 4.0, INK.opaque());
    g.stroke_round_rect(
        x + 0.65,
        y + 0.65,
        w - 1.3,
        h - 1.3,
        3.45,
        Rgb::new(20, 17, 15).opaque(),
        1.3,
    );
    g.draw_text_aligned(x, y, w, h, label, 13.0, PAPER, 255, true, 1);
}

impl WinApp {
    pub(super) fn draw_modal_overlays_paper(&mut self, w: f32, h: f32) {
        match self.modal {
            Some(Modal::CloseConfirm) => self.draw_close_confirm_paper(w, h),
            Some(Modal::ResetLayout) => self.draw_reset_confirm_paper(w, h),
            Some(Modal::LocalOverwrite) | Some(Modal::LocalResult) => {
                self.draw_local_dialog_paper(w, h)
            }
            Some(Modal::Settings) => self.draw_settings_overlay_paper(w, h),
            Some(Modal::About) => self.draw_about_paper(w, h),
            None => {}
        }
    }

    pub(super) fn draw_about_paper(&mut self, w: f32, h: f32) {
        let (card, close) = self.about_layout();
        let g = &mut self.gdip;
        scrim(g, w, h);
        paper_card(g, card.0, card.1, card.2, card.3);
        let seal_size = 38.0;
        let seal_x = card.0 + 30.0;
        let seal_y = card.1 + 26.0;
        hard_shadow(
            g,
            seal_x,
            seal_y,
            seal_size,
            seal_size,
            6.0,
            2.0,
            2.0,
            SEAL.argb(51),
        );
        g.fill_round_rect(seal_x, seal_y, seal_size, seal_size, 6.0, CINNABAR.opaque());
        g.draw_display_text(
            seal_x,
            seal_y - 0.5,
            seal_size,
            seal_size,
            Display::Seal.text(),
            20.0,
            PAPER,
            255,
            1,
        );
        g.draw_text_aligned(
            seal_x + 54.0,
            card.1 + 22.0,
            card.2 - 110.0,
            44.0,
            "关于木笺",
            22.0,
            INK,
            255,
            true,
            0,
        );
        g.draw_line(
            card.0 + 30.0,
            card.1 + 84.0,
            card.0 + card.2 - 30.0,
            card.1 + 84.0,
            WARM.hairline.opaque(),
            1.0,
        );
        g.draw_text_aligned(
            card.0 + 30.0,
            card.1 + 96.0,
            card.2 - 60.0,
            34.0,
            "木笺 · by mwell3671",
            16.0,
            INK,
            255,
            true,
            0,
        );
        g.draw_text_aligned(
            card.0 + 30.0,
            card.1 + 134.0,
            card.2 - 60.0,
            26.0,
            &format!("当前版本：v{}", env!("CARGO_PKG_VERSION")),
            13.0,
            WARM.ink_2,
            255,
            false,
            0,
        );
        g.draw_text_aligned(
            card.0 + 30.0,
            card.1 + 164.0,
            card.2 - 60.0,
            22.0,
            "MIT License  ·  Copyright (c) 2026 mwell3671",
            11.5,
            WARM.ink_3,
            255,
            false,
            0,
        );
        primary_button(g, close, "知道了");
    }

    fn draw_settings_overlay_paper(&mut self, w: f32, h: f32) {
        let (card, close) = self.settings_layout();
        let auto_on = self.core.settings.auto_update;
        let status = self.update_status.clone();
        let g = &mut self.gdip;
        scrim(g, w, h);
        paper_card(g, card.0, card.1, card.2, card.3);
        g.draw_display_text(
            card.0 + 32.0,
            card.1 + 11.0,
            card.2 - 64.0,
            DISPLAY_TITLE_H,
            Display::Settings.text(),
            22.0,
            INK,
            255,
            0,
        );
        g.draw_text_aligned(
            card.0 + 32.0,
            card.1 + 58.0,
            card.2 - 100.0,
            22.0,
            &format!("木笺 · Woodnote  v{}", env!("CARGO_PKG_VERSION")),
            12.0,
            WARM.ink_3,
            255,
            false,
            0,
        );

        hard_shadow(
            g,
            close.0,
            close.1,
            close.2,
            close.3,
            6.0,
            2.0,
            2.0,
            SEAL.argb(36),
        );
        g.fill_round_rect(
            close.0,
            close.1,
            close.2,
            close.3,
            6.0,
            WARM.paper_hi.opaque(),
        );
        g.draw_paper_grain(close.0 + 5.0, close.1 + 5.0, close.2 - 10.0, close.3 - 10.0);
        g.stroke_round_rect(
            close.0 + 0.65,
            close.1 + 0.65,
            close.2 - 1.3,
            close.3 - 1.3,
            5.35,
            SEAL.opaque(),
            1.3,
        );
        let cx = close.0 + close.2 * 0.5;
        let cy = close.1 + close.3 * 0.5;
        g.draw_line(cx - 5.0, cy - 5.0, cx + 5.0, cy + 5.0, INK.opaque(), 1.6);
        g.draw_line(cx + 5.0, cy - 5.0, cx - 5.0, cy + 5.0, INK.opaque(), 1.6);

        let row = (card.0 + 32.0, card.1 + 102.0, card.2 - 64.0, 48.0);
        hard_shadow(g, row.0, row.1, row.2, row.3, 6.0, 1.5, 1.5, SEAL.argb(24));
        g.fill_round_rect(
            row.0,
            row.1,
            row.2,
            row.3,
            6.0,
            if auto_on {
                WARM.paper_hi.opaque()
            } else {
                WARM.paper_lo.opaque()
            },
        );
        g.draw_paper_grain(row.0 + 5.0, row.1 + 5.0, row.2 - 10.0, row.3 - 10.0);
        g.stroke_round_rect(
            row.0 + 0.65,
            row.1 + 0.65,
            row.2 - 1.3,
            row.3 - 1.3,
            5.35,
            if auto_on {
                CINNABAR.opaque()
            } else {
                WARM.rule.opaque()
            },
            1.3,
        );

        let bx = row.0 + 16.0;
        let by = row.1 + 13.0;
        if auto_on {
            g.fill_round_rect(bx, by, 22.0, 22.0, 4.0, CINNABAR.opaque());
            g.stroke_round_rect(
                bx + 0.65,
                by + 0.65,
                20.7,
                20.7,
                3.35,
                WARM.cinnabar_lo.opaque(),
                1.3,
            );
            g.draw_polyline(
                &[
                    (bx + 5.2, by + 11.4),
                    (bx + 9.6, by + 15.8),
                    (bx + 17.1, by + 7.0),
                ],
                PAPER.opaque(),
                2.0,
            );
        } else {
            g.fill_round_rect(bx, by, 22.0, 22.0, 4.0, PAPER.opaque());
            g.stroke_round_rect(
                bx + 0.7,
                by + 0.7,
                20.6,
                20.6,
                3.3,
                WARM.ink_2.opaque(),
                1.4,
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
            WARM.ink_3
        };
        g.draw_text_aligned(
            card.0 + 36.0,
            card.1 + 164.0,
            card.2 - 72.0,
            24.0,
            &format!("状态：{status}"),
            12.5,
            status_color,
            255,
            false,
            0,
        );
        g.draw_text_aligned(
            card.0 + 36.0,
            card.1 + 204.0,
            card.2 - 72.0,
            22.0,
            "启动后立即检查一次，之后每 5 分钟在后台检查。",
            12.5,
            WARM.ink_2,
            255,
            false,
            0,
        );
        g.draw_text_aligned(
            card.0 + 36.0,
            card.1 + 229.0,
            card.2 - 72.0,
            22.0,
            "先试 GitHub，10 秒连不上再试 Gitee；下载后校验签名。",
            12.5,
            WARM.ink_2,
            255,
            false,
            0,
        );
    }

    fn draw_close_confirm_paper(&mut self, w: f32, h: f32) {
        let (card, cancel, confirm) = self.close_confirm_layout();
        let g = &mut self.gdip;
        scrim(g, w, h);
        paper_card(g, card.0, card.1, card.2, card.3);
        g.draw_display_text(
            card.0 + 32.0,
            card.1 + 15.0,
            card.2 - 64.0,
            DISPLAY_TITLE_H,
            Display::Close.text(),
            23.0,
            INK,
            255,
            0,
        );
        g.draw_text_aligned(
            card.0 + 32.0,
            card.1 + 74.0,
            card.2 - 64.0,
            24.0,
            "备注、改名、布局和卡片大小都会先保存。",
            13.0,
            WARM.ink_2,
            255,
            false,
            0,
        );
        g.draw_text_aligned(
            card.0 + 32.0,
            card.1 + 100.0,
            card.2 - 64.0,
            24.0,
            "确定要退出吗？",
            13.0,
            WARM.ink_2,
            255,
            false,
            0,
        );
        cancel_button(g, cancel, "取消");
        primary_button(g, confirm, "关闭木笺");
    }

    fn draw_reset_confirm_paper(&mut self, w: f32, h: f32) {
        let (card, cancel, confirm) = self.reset_layout_layout();
        let name = self.core.settings.canvas_preset.name();
        let g = &mut self.gdip;
        scrim(g, w, h);
        paper_card(g, card.0, card.1, card.2, card.3);
        g.draw_display_text(
            card.0 + 32.0,
            card.1 + 15.0,
            card.2 - 64.0,
            DISPLAY_TITLE_H,
            Display::ResetLayout.text(),
            23.0,
            INK,
            255,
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
                13.0,
                WARM.ink_2,
                255,
                false,
                0,
            );
        }
        cancel_button(g, cancel, "取消");
        primary_button(g, confirm, "确认重置");
    }

    fn draw_local_dialog_paper(&mut self, w: f32, h: f32) {
        let (card, cancel, confirm) = self.local_modal_layout();
        let overwrite = self.modal == Some(Modal::LocalOverwrite);
        let g = &mut self.gdip;
        scrim(g, w, h);
        paper_card(g, card.0, card.1, card.2, card.3);
        g.draw_text_aligned(
            card.0 + 32.0,
            card.1 + 19.0,
            card.2 - 64.0,
            44.0,
            &self.local_notice_title,
            21.0,
            if self.local_notice_error {
                WARM.rouge
            } else {
                INK
            },
            255,
            true,
            0,
        );
        let max_w = card.2 - 64.0;
        let mut y = card.1 + 74.0;
        for line in self.local_notice_lines.iter().take(8) {
            let mut text = line.clone();
            if g.measure_text(&text, 12.5, false) > max_w {
                while !text.is_empty() && g.measure_text(&format!("{text}…"), 12.5, false) > max_w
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
                12.5,
                WARM.ink_2,
                255,
                false,
                0,
            );
            y += 25.0;
        }
        if overwrite {
            cancel_button(g, cancel, "取消");
        }
        primary_button(
            g,
            confirm,
            if overwrite {
                "覆盖并打开"
            } else {
                "知道了"
            },
        );
    }

    pub(super) fn draw_editor_backdrop_paper(&mut self, ed: &EditorState) {
        let g = &mut self.gdip;
        let (ex, ey, ew, eh) = ed.rect;
        match &ed.kind {
            EditorKind::RenameFolder(_) => {
                let x = ex as f32 - 3.0;
                let y = ey as f32 - 3.0;
                let w = ew as f32 + 6.0;
                let h = eh as f32 + 6.0;
                g.fill_round_rect(x, y, w, h, 6.0, WARM.paper_hi.opaque());
                g.draw_paper_grain(x + 6.0, y + 6.0, w - 12.0, h - 12.0);
                g.stroke_round_rect(
                    x + 0.8,
                    y + 0.8,
                    w - 1.6,
                    h - 1.6,
                    5.2,
                    CINNABAR.opaque(),
                    1.6,
                );
            }
            EditorKind::EditNotes(id) => {
                let w = self.client_w as f32;
                let h = self.client_h as f32;
                scrim(g, w, h);
                let cx = ex as f32 - 26.0;
                let cy = ey as f32 - 78.0;
                let cw = ew as f32 + 52.0;
                let ch = eh as f32 + 142.0;
                paper_card(g, cx, cy, cw, ch);
                g.draw_text_aligned(
                    cx + 26.0,
                    cy + 10.0,
                    cw - 52.0,
                    40.0,
                    "编辑备注",
                    20.0,
                    INK,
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
                    cy + 48.0,
                    cw - 52.0,
                    20.0,
                    &name,
                    12.0,
                    WARM.ink_3,
                    255,
                    false,
                    0,
                );
                g.draw_text_aligned(
                    cx + 26.0,
                    cy + ch - 38.0,
                    cw - 52.0,
                    24.0,
                    "Ctrl+Enter 保存  ·  Esc 取消",
                    12.0,
                    WARM.ink_3,
                    255,
                    false,
                    2,
                );
            }
        }
    }
}
