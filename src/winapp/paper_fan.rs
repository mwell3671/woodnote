use crate::gdi::GdiPlus;
use woodnote::ui::theme::{Rgb, WARM};

pub(super) struct ChildSlipSpec<'a> {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub z: f32,
    pub pigment: Rgb,
    pub selected: bool,
    pub hovered: bool,
    pub dimmed: bool,
    pub name: &'a str,
    pub highlight: &'a [(usize, usize)],
    pub is_record_only: bool,
    pub has_notes: bool,
}

pub(super) fn draw_child_slip(
    g: &mut GdiPlus,
    plates: Option<&mut super::plates::PlateCache>,
    s: &ChildSlipSpec<'_>,
) {
    if !s.x.is_finite()
        || !s.y.is_finite()
        || !s.w.is_finite()
        || !s.h.is_finite()
        || s.w <= 2.0
        || s.h <= 2.0
    {
        return;
    }

    let zoom = if s.z.is_finite() && s.z > 0.0 {
        s.z
    } else {
        1.0
    };
    let dz = zoom.clamp(0.6, 1.8);
    let (x, y, w, h) = (s.x, s.y, s.w, s.h);
    let r = (4.0 * dz).clamp(2.0, 6.0).min(w * 0.5).min(h * 0.5);

    let fill_alpha = if s.dimmed { 150 } else { 255 };
    let text_alpha = if s.dimmed { 156 } else { 255 };
    let detail_alpha = if s.dimmed { 180 } else { 255 };

    let fill = if s.selected || s.hovered {
        WARM.paper_hi
    } else {
        WARM.paper
    };

    let (shadow_argb, shadow_dx, shadow_dy) = if s.selected {
        (WARM.cinnabar.argb(71), 1.5 * dz, 2.0 * dz)
    } else if s.hovered {
        (WARM.seal.argb(52), 1.65 * dz, 2.15 * dz)
    } else {
        (WARM.seal.argb(41), 1.5 * dz, 2.0 * dz)
    };
    let shadow_dx = shadow_dx.clamp(0.8, 3.2);
    let shadow_dy = shadow_dy.clamp(1.0, 4.2);
    let sheen_alpha = if s.dimmed {
        54
    } else if s.selected {
        96
    } else if s.hovered {
        108
    } else {
        90
    };
    let grain_inset = 2.0_f32.min(w * 0.2).min(h * 0.2).max(0.25);
    if let Some(cache) = plates {
        let scale = g.world_scale();
        let pw = (w * scale).round().max(1.0) as i32;
        let ph = (h * scale).round().max(1.0) as i32;
        let px = (x * scale).round() as i32;
        let py = (y * scale).round() as i32;
        let margin = ((8.0 * dz) * scale).ceil() as i32 + 2;
        let r_px = r * scale;
        let sdx = shadow_dx * scale;
        let sdy = shadow_dy * scale;
        let inset_px = grain_inset * scale;
        let fill_argb = fill.argb(fill_alpha);
        let key = super::plates::PlateKey::new(
            pw,
            ph,
            margin,
            r_px,
            shadow_argb,
            sdx,
            sdy,
            fill_argb,
            sheen_alpha,
            inset_px,
        );
        cache.draw(g, key, px, py, move |g, px, py, pw, ph, _, _, _| {
            g.fill_round_rect(px + sdx, py + sdy, pw, ph, r_px, shadow_argb);
            g.fill_round_rect(px, py, pw, ph, r_px, fill_argb);
            g.fill_round_rect_vgradient(
                px,
                py,
                pw,
                ph,
                r_px,
                WARM.paper_hi.argb(sheen_alpha),
                fill.argb(0),
            );
            g.draw_paper_grain(
                px + inset_px,
                py + inset_px,
                (pw - inset_px * 2.0).max(1.0),
                (ph - inset_px * 2.0).max(1.0),
            );
        });
    } else {
        g.fill_round_rect(x + shadow_dx, y + shadow_dy, w, h, r, shadow_argb);
        g.fill_round_rect(x, y, w, h, r, fill.argb(fill_alpha));
        g.fill_round_rect_vgradient(x, y, w, h, r, WARM.paper_hi.argb(sheen_alpha), fill.argb(0));
        g.draw_paper_grain(
            x + grain_inset,
            y + grain_inset,
            (w - grain_inset * 2.0).max(1.0),
            (h - grain_inset * 2.0).max(1.0),
        );
    }

    let spine_w = (4.0 * dz).clamp(2.0, 5.0);
    let spine_color = if s.selected { WARM.cinnabar } else { s.pigment };
    g.set_round_clip(x, y, w, h, r);
    g.fill_rect(x, y, spine_w, h, spine_color.argb(detail_alpha));
    g.restore_clip();

    let (border_color, border_w) = if s.selected {
        (WARM.cinnabar, (1.7 * dz).max(1.0))
    } else if s.hovered {
        (s.pigment, (1.25 * dz).max(0.9))
    } else {
        (WARM.seal, (1.1 * dz).max(0.9))
    };
    let border_alpha = if s.dimmed && !s.selected { 205 } else { 255 };
    let half_border = border_w * 0.5;
    g.stroke_round_rect(
        x + half_border,
        y + half_border,
        (w - border_w).max(1.0),
        (h - border_w).max(1.0),
        (r - half_border).max(0.8),
        border_color.argb(border_alpha),
        border_w,
    );

    let font_size = (13.0 * zoom).clamp(8.2, 19.0);
    let tag_size = (10.2 * zoom).clamp(7.5, 13.0);
    let text_center_y = y + h * 0.5 - 0.4 * dz;
    let text_h = h.max(font_size * 1.45);
    let text_y = text_center_y - text_h * 0.5;

    let gap = (6.0 * dz).max(4.0);
    let tx = x + spine_w + (7.0 * dz).max(4.0) + 1.0;
    let tag_right_pad = (10.0 * dz).max(5.0);
    let dot_d = (2.0 * dz).max(1.25);
    let dot_right_pad = (12.0 * dz).max(6.0);
    let tag_width = if s.is_record_only {
        g.measure_text("仅记录", tag_size, false)
    } else {
        0.0
    };

    let reserve = if s.is_record_only {
        tag_width + tag_right_pad + gap
    } else if s.has_notes {
        dot_right_pad + dot_d * 0.5 + gap
    } else {
        (10.0 * dz).max(5.0)
    };

    let name_w = x + w - reserve - tx;
    if name_w > 1.0 && !s.name.is_empty() {
        super::paper::draw_text_highlighted(
            g,
            tx,
            text_y,
            name_w,
            text_h,
            s.name,
            font_size,
            WARM.ink,
            text_alpha,
            false,
            0,
            s.highlight,
            WARM.cinnabar,
        );
    }

    if s.is_record_only {
        let tag_x = x + w - tag_right_pad - tag_width;
        if tag_width > 1.0 && tag_x > x + spine_w + 1.0 {
            let tag_alpha = if s.dimmed { 190 } else { 255 };
            g.draw_text_aligned(
                tag_x,
                text_y,
                tag_width + 1.5,
                text_h,
                "仅记录",
                tag_size,
                WARM.ink_3,
                tag_alpha,
                false,
                2,
            );
        }
    } else if s.has_notes {
        let dot_cx = x + w - dot_right_pad;
        let dot_cy = y + h * 0.57;
        if dot_cx - dot_d * 0.5 > x + spine_w + 1.0 {
            g.fill_ellipse(
                dot_cx - dot_d * 0.5,
                dot_cy - dot_d * 0.5,
                dot_d,
                dot_d,
                WARM.cinnabar.argb(detail_alpha),
            );
        }
    }
}
