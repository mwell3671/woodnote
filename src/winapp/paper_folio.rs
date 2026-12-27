//! Paper-folio presentation for one expanded branch. Positions come from the real nodes
//! prepared in `ui::presentation`; Jelly still moves those nodes while dragging.
use super::paper::{
    category_kicker, draw_kicker_text, draw_text_highlighted, hard_shadow, paper_fill,
    rect_visible_in_viewport,
};
use super::WinApp;
use crate::gdi::GdiPlus;
use woodnote::model::ItemKind;
use woodnote::ui::display_font::Display;
use woodnote::ui::layout::LayoutKind;
use woodnote::ui::presentation as pres;
use woodnote::ui::theme::{Rgb, WARM};

pub(super) fn folio_max_scroll(row_count: usize, z: f32) -> f32 {
    (row_count as f32 * pres::FOLIO_ROW_H - (pres::FOLIO_RECT.3 - 96.5)).max(0.0) * z
}

pub(super) fn folio_row_visible_y(
    y: f32,
    h: f32,
    clip_top: f32,
    clip_bottom: f32,
) -> Option<(f32, f32)> {
    let top = y.max(clip_top);
    let bottom = (y + h).min(clip_bottom);
    if bottom > top + 1.0 {
        Some((top, bottom - top))
    } else {
        None
    }
}

fn stamp(g: &mut GdiPlus, x: f32, y: f32, w: f32, h: f32, z: f32, text: &str) {
    hard_shadow(g, x, y, w, h, 3.0 * z, 1.0 * z, 1.0 * z, WARM.seal.argb(56));
    g.fill_round_rect(x, y, w, h, 3.0 * z, WARM.cinnabar.opaque());
    g.stroke_round_rect(
        x + 0.4 * z,
        y + 0.4 * z,
        w - 0.8 * z,
        h - 0.8 * z,
        2.6 * z,
        WARM.cinnabar_lo.argb(220),
        (0.8 * z).max(0.5),
    );
    g.draw_text_aligned(
        x,
        y - 0.3 * z,
        w,
        h,
        text,
        10.0 * z,
        WARM.paper,
        255,
        true,
        1,
    );
}

fn secondary_text(item: &woodnote::model::AppItem) -> String {
    if item.kind == ItemKind::Other {
        "仅安装记录".into()
    } else if !item.notes.is_empty() {
        item.notes.replace(['\n', '\r', '\t'], " ")
    } else if !item.publisher.is_empty() {
        item.publisher.clone()
    } else {
        item.kind.label().into()
    }
}

pub(super) fn draw(app: &mut WinApp, w: f32, h: f32, use_plates: bool) {
    let view_w = w;
    let view_top = super::CANVAS_CLIP_TOP;
    let view_bottom = h - super::chrome::STATUS_H;
    let camx = app.core.camera.x;
    let camy = app.core.camera.y;
    let z = app.core.camera.zoom.clamp(0.5, 1.4);
    let selected = app.selected.clone();
    let hover = app.hover_key.clone();
    let editing = match &app.editor {
        Some(ed) => match &ed.kind {
            super::EditorKind::RenameFolder(id) => Some(id.clone()),
            _ => None,
        },
        None => None,
    };
    let layout = &app.core.layout;
    let root = &layout.nodes[0];
    let columns: Vec<&woodnote::ui::layout::LayoutNode> = layout
        .nodes
        .iter()
        .filter(|n| n.kind == LayoutKind::Folder && n.depth == 1)
        .collect();
    let Some(folio) = columns.iter().copied().find(|n| n.expanded) else {
        return;
    };
    let rails: Vec<&woodnote::ui::layout::LayoutNode> =
        columns.iter().copied().filter(|n| !n.expanded).collect();
    app.node_screen.clear();
    app.folder_labels.clear();
    let g = &mut app.gdip;
    let cur = |key: &str| -> Option<(f32, f32)> {
        if let Some(j) = app.core.jelly.as_ref() {
            j.node_pos(key).map(|p| (p.x, p.y))
        } else {
            layout.node(key).map(|n| (n.x, n.y))
        }
    };
    let scr = |p: (f32, f32)| -> (f32, f32) { (p.0 * z + camx, p.1 * z + camy) };

    // Branches: deep pigments from the ink seal to every rail, a cinnabar trunk to the folio.
    let n_rails = rails.len();
    for (i, rail) in rails.iter().enumerate() {
        let Some((wx, wy)) = cur(&rail.key) else {
            continue;
        };
        let end = (wx, wy + rail.h * 0.5);
        let esy = end.1 * z + camy;
        if esy < view_top - 30.0 || esy > view_bottom + 30.0 {
            continue;
        }
        let start_t = if n_rails <= 1 {
            0.0
        } else {
            i as f32 / (n_rails - 1) as f32
        };
        let start_y = 346.0 + (436.0 - 346.0) * start_t;
        let p0 = scr((518.0, start_y));
        let c1 = scr((466.0, start_y));
        let c2 = scr((454.0, end.1));
        let p3 = scr(end);
        let deep = WARM.branch_deep(rail.color_idx.min(9));
        g.draw_bezier(p0, c1, c2, p3, deep.argb(209), 1.9 * z);
        let r = 3.4 * z;
        g.fill_ellipse(p3.0 - r, p3.1 - r, r * 2.0, r * 2.0, deep.opaque());
    }
    let (fwx, fwy) = cur(&folio.key).unwrap_or((folio.x, folio.y));
    let trunk_y = scr((fwx, fwy + 263.0)).1;
    let right_x = scr((722.0, 0.0)).0;
    let left_x = scr((776.0, 0.0)).0;
    g.draw_bezier(
        (right_x, trunk_y),
        (scr((742.0, 0.0)).0, trunk_y),
        (scr((756.0, 0.0)).0, trunk_y),
        (left_x, trunk_y),
        WARM.cinnabar.opaque(),
        2.6 * z,
    );
    let dr = 3.6 * z;
    let dx = scr((773.0, 0.0)).0;
    g.fill_ellipse(
        dx - dr,
        trunk_y - dr,
        dr * 2.0,
        dr * 2.0,
        WARM.cinnabar.opaque(),
    );

    // Root ink seal, unchanged from the approved overview.
    let (rx, ry) = cur(&root.key).unwrap_or((root.x, root.y));
    let sx = rx * z + camx;
    let sy = ry * z + camy;
    let sw = pres::ROOT_RECT.2 * z;
    let sh = pres::ROOT_RECT.3 * z;
    app.node_screen
        .insert(root.key.clone(), (sx - 2.0, sy - 2.0, sw + 4.0, sh + 4.0));
    let rr = 8.0 * z;
    hard_shadow(g, sx, sy, sw, sh, rr, 6.0 * z, 7.0 * z, WARM.seal.argb(77));
    g.fill_round_rect_vgradient(
        sx,
        sy,
        sw,
        sh,
        rr,
        Rgb::new(58, 48, 41).opaque(),
        Rgb::new(26, 22, 18).opaque(),
    );
    g.stroke_round_rect(
        sx + 0.75 * z,
        sy + 0.75 * z,
        sw - 1.5 * z,
        sh - 1.5 * z,
        rr - 0.75 * z,
        Rgb::new(15, 13, 11).opaque(),
        1.5 * z,
    );
    g.stroke_round_rect(
        sx + 5.0 * z,
        sy + 5.0 * z,
        sw - 10.0 * z,
        sh - 10.0 * z,
        4.0 * z,
        WARM.paper.argb(36),
        z,
    );
    g.draw_display_text(
        sx + 22.0 * z,
        sy + 21.0 * z,
        132.0 * z,
        16.0 * z,
        "WOODNOTE",
        10.0 * z,
        WARM.paper,
        148,
        0,
    );
    g.draw_display_text(
        sx + 15.0 * z,
        sy + 24.5 * z,
        sw - 24.0 * z,
        96.0 * z,
        Display::Root.text(),
        54.0 * z,
        WARM.paper,
        255,
        0,
    );
    let stamp_d = 28.0 * z;
    let stx = sx + sw - 15.0 * z - stamp_d;
    let sty = sy + 15.0 * z;
    g.fill_round_rect(
        stx + 1.2 * z,
        sty + 1.2 * z,
        stamp_d,
        stamp_d,
        3.0 * z,
        Rgb::new(0, 0, 0).argb(77),
    );
    g.fill_round_rect(stx, sty, stamp_d, stamp_d, 3.0 * z, WARM.cinnabar.opaque());
    g.stroke_round_rect(
        stx + 0.8 * z,
        sty + 0.8 * z,
        stamp_d - 1.6 * z,
        stamp_d - 1.6 * z,
        2.4 * z,
        WARM.paper.argb(56),
        0.9 * z,
    );
    g.draw_display_text(
        stx,
        sty - 0.6 * z,
        stamp_d,
        stamp_d,
        Display::Seal.text(),
        15.0 * z,
        WARM.paper,
        255,
        1,
    );
    let meta_y = sy + 106.0 * z;
    let bar_x = sx + 22.0 * z;
    g.fill_round_rect(
        bar_x,
        sy + 118.0 * z,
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
        WARM.paper,
        240,
        0,
    );
    let lw = g.measure_display_text(Display::RootLabel.text(), 15.0 * z);
    let dot_x = label_x + lw + 9.0 * z;
    let dot_w = g.measure_text("·", 12.0 * z, false);
    g.draw_text_aligned(
        dot_x,
        meta_y,
        dot_w + 2.0 * z,
        26.0 * z,
        "·",
        12.0 * z,
        WARM.paper,
        194,
        false,
        0,
    );
    let count_text = format!("{} 项", app.core.view.total);
    g.draw_text_aligned(
        dot_x + dot_w + 9.0 * z,
        meta_y,
        (sw - (dot_x - sx) - dot_w).max(20.0),
        26.0 * z,
        &count_text,
        12.0 * z,
        WARM.paper,
        194,
        false,
        0,
    );

    // Collapsed categories become quiet rail slips on the opposite side.
    for rail in &rails {
        let Some((wx, wy)) = cur(&rail.key) else {
            continue;
        };
        let x = wx * z + camx;
        let y = wy * z + camy;
        let w = rail.w * z;
        let h = rail.h * z;
        if !rect_visible_in_viewport(x, y, w, h, view_w, view_top, view_bottom) {
            continue;
        }
        let idx = rail.color_idx.min(9);
        let pigment = WARM.branch(idx);
        let deep = WARM.branch_deep(idx);
        let r = 5.0 * z;
        if use_plates {
            let scale = g.world_scale();
            let pw = (w * scale).round().max(1.0) as i32;
            let ph = (h * scale).round().max(1.0) as i32;
            let px = (x * scale).round() as i32;
            let py = (y * scale).round() as i32;
            let margin = ((8.0 * z) * scale).ceil() as i32 + 2;
            let r_px = r * scale;
            let sdx = 2.5 * z * scale;
            let sdy = 3.0 * z * scale;
            let shadow = WARM.seal.argb(41);
            let key = super::plates::PlateKey::new(
                pw,
                ph,
                margin,
                r_px,
                shadow,
                sdx,
                sdy,
                WARM.paper.opaque(),
                128,
                4.0,
            );
            app.plate_cache
                .draw(g, key, px, py, move |g, px, py, pw, ph, _, _, _| {
                    g.fill_round_rect(px + sdx, py + sdy, pw, ph, r_px, shadow);
                    paper_fill(g, px, py, pw, ph, r_px, 128);
                });
        } else {
            hard_shadow(g, x, y, w, h, r, 2.5 * z, 3.0 * z, WARM.seal.argb(41));
            paper_fill(g, x, y, w, h, r, 128);
        }
        g.set_round_clip(x, y, w, h, r);
        g.fill_rect(x + w - 7.0 * z, y, 7.5 * z, h, pigment.opaque());
        g.restore_clip();
        g.stroke_round_rect(
            x + 0.7 * z,
            y + 0.7 * z,
            w - 1.4 * z,
            h - 1.4 * z,
            r - 0.7 * z,
            WARM.seal.opaque(),
            1.4 * z,
        );
        let lx = x + 20.0 * z;
        let name = app.core.folder_name(&rail.key).to_string();
        let kicker = category_kicker(&rail.key, &name);
        let right_pad = 26.0 * z;
        let chev_w = 11.0 * z;
        let content_r = x + w - right_pad;
        let chev_x = content_r - chev_w;
        let count_r = chev_x - 6.0 * z;
        let count_w = 62.0 * z;
        let (title_x, title_y, title_w, title_h, title_fs, badge_fs) = if rail.h < 42.0 {
            let kw = if kicker.chars().count() <= 2 {
                26.0 * z
            } else {
                92.0 * z
            };
            let tx = lx + kw;
            (
                tx,
                y,
                (count_r - count_w - tx - 4.0 * z).max(20.0),
                h,
                (14.0 * z).clamp(11.0, 15.0),
                (17.0 * z).clamp(13.0, 19.0),
            )
        } else {
            (
                lx,
                y + 17.0 * z,
                (count_r - count_w - lx).max(24.0),
                29.0 * z,
                16.0 * z,
                21.0 * z,
            )
        };
        let kicker_y = if rail.h < 42.0 { y } else { y + 7.0 * z };
        let kicker_h = if rail.h < 42.0 { h } else { 18.0 * z };
        draw_kicker_text(
            g,
            lx,
            kicker_y,
            w - 96.0 * z,
            kicker_h,
            &kicker,
            8.5 * z,
            deep,
        );
        app.folder_labels.insert(
            rail.key.clone(),
            super::LabelLayout {
                x: title_x,
                y,
                w: title_w,
                h,
                font_px: title_fs,
            },
        );
        if editing.as_deref() != Some(rail.key.as_str()) {
            g.draw_text_aligned(
                title_x, title_y, title_w, title_h, &name, title_fs, WARM.ink, 255, true, 0,
            );
        }
        let badge = format!("{}", app.core.view.count_of(&rail.key));
        g.draw_display_text(
            count_r - count_w,
            y,
            count_w,
            h,
            &badge,
            badge_fs,
            deep,
            255,
            2,
        );
        let cy = y + h * 0.5;
        let cw = chev_w / 12.0;
        let ch_col = WARM.ink_3.argb(230);
        g.draw_polyline(
            &[
                (chev_x + 4.0 * cw, cy - 3.7 * cw),
                (chev_x + 7.7 * cw, cy),
                (chev_x + 4.0 * cw, cy + 3.7 * cw),
            ],
            ch_col,
            (1.6 * z).max(1.0),
        );
        if app.drag.as_ref().and_then(|d| d.target.as_deref()) == Some(rail.key.as_str()) {
            let ok = app.drag.as_ref().is_none_or(|d| d.target_valid);
            let col = if ok { WARM.cinnabar } else { WARM.rouge };
            g.fill_round_rect(x, y, w, h, r, col.argb(26));
            g.draw_dashed_round_rect(
                x - 3.0 * z,
                y - 3.0 * z,
                w + 6.0 * z,
                h + 6.0 * z,
                r + 3.0 * z,
                col.opaque(),
                2.2 * z,
            );
        }
        app.node_screen
            .insert(rail.key.clone(), (x - 3.0, y - 3.0, w + 6.0, h + 6.0));
    }

    // Expanded branch: one large loose paper leaf with cinnabar binding edge.
    let fx = fwx * z + camx;
    let fy = fwy * z + camy;
    let fw = pres::FOLIO_RECT.2 * z;
    let fh = pres::FOLIO_RECT.3 * z;
    let idx = folio.color_idx.min(9);
    let pigment = WARM.branch(idx);
    let deep = WARM.branch_deep(idx);
    let fr = 6.0 * z;
    if use_plates {
        let scale = g.world_scale();
        let pw = (fw * scale).round().max(1.0) as i32;
        let ph = (fh * scale).round().max(1.0) as i32;
        let px = (fx * scale).round() as i32;
        let py = (fy * scale).round() as i32;
        let margin = ((14.0 * z) * scale).ceil() as i32 + 2;
        let r_px = fr * scale;
        let sdx = 5.0 * z * scale;
        let sdy = 6.0 * z * scale;
        let shadow = WARM.cinnabar.argb(64);
        let key = super::plates::PlateKey::new(
            pw,
            ph,
            margin,
            r_px,
            shadow,
            sdx,
            sdy,
            WARM.paper.opaque(),
            140,
            4.0,
        );
        app.plate_cache
            .draw(g, key, px, py, move |g, px, py, pw, ph, _, _, _| {
                g.fill_round_rect(px + sdx, py + sdy, pw, ph, r_px, shadow);
                paper_fill(g, px, py, pw, ph, r_px, 140);
            });
    } else {
        hard_shadow(
            g,
            fx,
            fy,
            fw,
            fh,
            fr,
            5.0 * z,
            6.0 * z,
            WARM.cinnabar.argb(64),
        );
        paper_fill(g, fx, fy, fw, fh, fr, 140);
    }
    g.set_round_clip(fx, fy, fw, fh, fr);
    g.fill_rect(fx, fy, 9.0 * z, fh, pigment.opaque());
    g.restore_clip();
    g.stroke_round_rect(
        fx + 0.9 * z,
        fy + 0.9 * z,
        fw - 1.8 * z,
        fh - 1.8 * z,
        fr - 0.9 * z,
        WARM.cinnabar.opaque(),
        1.8 * z,
    );
    app.node_screen
        .insert(folio.key.clone(), (fx - 2.0, fy - 2.0, fw + 4.0, fh + 4.0));
    let cx = fx + 31.8 * z;
    let content_top = fy + 19.8 * z;
    let content_r = fx + fw - 23.8 * z;
    let title = app.core.folder_name(&folio.key).to_string();
    let kicker = category_kicker(&folio.key, &title);
    draw_kicker_text(
        g,
        cx,
        content_top - 2.0 * z,
        280.0 * z,
        15.0 * z,
        &kicker,
        9.5 * z,
        deep,
    );
    app.folder_labels.insert(
        folio.key.clone(),
        super::LabelLayout {
            x: cx,
            y: content_top + 7.0 * z,
            w: content_r - cx - 86.0 * z,
            h: 46.0 * z,
            font_px: 26.0 * z,
        },
    );
    if editing.as_deref() != Some(folio.key.as_str()) {
        g.draw_text_aligned(
            cx,
            content_top + 7.0 * z,
            content_r - cx - 86.0 * z,
            46.0 * z,
            &title,
            26.0 * z,
            WARM.ink,
            255,
            true,
            0,
        );
    }
    let badge = format!("{}", app.core.view.count_of(&folio.key));
    g.draw_display_text(
        content_r - 92.0 * z,
        content_top - 3.0 * z,
        92.0 * z,
        50.0 * z,
        &badge,
        34.0 * z,
        deep,
        255,
        2,
    );
    let head_line = fy + 74.9 * z;
    g.draw_line(
        cx,
        head_line,
        content_r,
        head_line,
        WARM.seal.opaque(),
        1.6 * z,
    );
    g.draw_line(
        cx,
        head_line,
        cx + 48.0 * z,
        head_line,
        WARM.cinnabar.opaque(),
        1.8 * z,
    );
    stamp(
        g,
        fx + fw - 26.0 * z - 47.0 * z,
        fy - 11.0 * z,
        47.0 * z,
        19.0 * z,
        z,
        "展开中",
    );
    if app.drag.as_ref().and_then(|d| d.target.as_deref()) == Some(folio.key.as_str()) {
        g.draw_dashed_round_rect(
            fx - 3.0 * z,
            fy - 3.0 * z,
            fw + 6.0 * z,
            fh + 6.0 * z,
            fr + 3.0 * z,
            WARM.cinnabar.opaque(),
            2.2 * z,
        );
    }

    // Leaf rows are semantic views of real App nodes. They can be selected, right-clicked,
    // renamed/noted and dragged onto a rail card to change category. The actively dragged
    // card leaves the folio clip and travels as a paper slip over the rest of the canvas.
    let active_drag = app
        .drag
        .as_ref()
        .filter(|d| d.domain == super::DragDomain::Canvas && d.active)
        .map(|d| d.key.clone());
    let apps: Vec<&woodnote::ui::layout::LayoutNode> = layout
        .nodes
        .iter()
        .filter(|n| n.kind == LayoutKind::App)
        .collect();
    let last_y = apps.iter().map(|n| n.y).fold(f32::NEG_INFINITY, f32::max);
    let row_clip_top = fy + 73.0 * z;
    let row_clip_bottom = fy + fh - 16.0 * z;
    g.set_local_clip_rect(
        fx + 2.0 * z,
        row_clip_top,
        fw - 4.0 * z,
        (row_clip_bottom - row_clip_top).max(1.0),
    );
    let mut visible_rows = 0u64;
    let mut dragged_geom = None;
    for n in &apps {
        if n.w <= 0.0 || n.h <= 0.0 {
            continue;
        }
        let Some((wx, wy)) = cur(&n.key) else {
            continue;
        };
        let x = wx * z + camx;
        let raw_y = wy * z + camy;
        let is_dragged = active_drag.as_deref() == Some(n.key.as_str());
        let y = if is_dragged {
            raw_y
        } else {
            raw_y - app.folio_scroll
        };
        let w = n.w * z;
        let h = n.h * z;
        if is_dragged {
            dragged_geom = Some((n, x, raw_y, w, h));
            continue;
        }
        if y + h < row_clip_top || y > row_clip_bottom {
            continue;
        }
        let Some(item) = n.item_index.and_then(|i| app.core.catalog.items.get(i)) else {
            continue;
        };
        let sel = selected.as_deref() == Some(n.key.as_str());
        let hot = hover.as_deref() == Some(n.key.as_str());
        let rc = 3.0 * z;
        if sel {
            g.fill_round_rect(
                x,
                y + 0.5 * z,
                w,
                h - 1.0 * z,
                rc,
                WARM.cinnabar_tint.argb(209),
            );
            g.fill_round_rect(
                x,
                y + 0.5 * z,
                2.5 * z,
                h - 1.0 * z,
                1.0 * z,
                WARM.cinnabar.opaque(),
            );
        } else if hot {
            g.fill_round_rect(x, y + 0.5 * z, w, h - 1.0 * z, rc, WARM.paper_lo.argb(130));
        }
        let dot_c = if sel { WARM.cinnabar } else { pigment };
        let dx = x + if sel { 4.0 } else { 2.0 } * z;
        let dy = y + 16.5 * z;
        g.fill_ellipse(
            dx - 1.0 * z,
            dy - 1.0 * z,
            8.0 * z,
            8.0 * z,
            WARM.seal.argb(38),
        );
        g.fill_ellipse(dx, dy, 6.0 * z, 6.0 * z, dot_c.opaque());
        let tx = x + if sel { 18.0 } else { 16.0 } * z;
        let tw = (x + w - tx - 4.0 * z).max(24.0);
        let alpha = if item.hidden { 150 } else { 255 };
        let highlights = app
            .core
            .view
            .highlight_ranges
            .get(&item.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        draw_text_highlighted(
            g,
            tx,
            y + 6.0 * z,
            tw,
            24.0 * z,
            &item.name,
            13.5 * z,
            WARM.ink,
            alpha,
            true,
            0,
            highlights,
            WARM.cinnabar,
        );
        let note = secondary_text(item);
        if !note.is_empty() {
            g.draw_text_aligned(
                tx,
                y + 24.0 * z,
                tw,
                22.0 * z,
                &note,
                11.5 * z,
                WARM.ink_3,
                alpha,
                false,
                0,
            );
        }
        if (n.y - last_y).abs() > 0.01 {
            let line_y = y + h - 0.5 * z;
            g.draw_line(
                x + 2.0 * z,
                line_y,
                x + w - 4.0 * z,
                line_y,
                if sel {
                    WARM.cinnabar_tint.argb(220)
                } else {
                    WARM.rule.argb(140)
                },
                1.0 * z,
            );
        }
        if let Some((vy, vh)) = folio_row_visible_y(y, h, row_clip_top, row_clip_bottom) {
            app.node_screen.insert(n.key.clone(), (x, vy, w, vh));
        }
        visible_rows += 1;
    }
    g.restore_clip();
    if visible_rows == 0 {
        let msg = if app.core.view.query_active {
            "没有找到匹配的软件"
        } else {
            "此分类暂无软件"
        };
        g.draw_text_aligned(
            fx + 24.0 * z,
            (row_clip_top + row_clip_bottom) * 0.5 - 18.0,
            fw - 48.0 * z,
            36.0,
            msg,
            14.0,
            WARM.ink_3,
            255,
            false,
            1,
        );
    }
    if let Some((n, x, y, w, h)) = dragged_geom {
        if let Some(item) = n.item_index.and_then(|i| app.core.catalog.items.get(i)) {
            super::paper_fan::draw_child_slip(
                g,
                if use_plates {
                    Some(&mut app.plate_cache)
                } else {
                    None
                },
                &super::paper_fan::ChildSlipSpec {
                    x,
                    y,
                    w,
                    h,
                    z,
                    pigment: WARM.branch(n.color_idx.min(9)),
                    selected: true,
                    hovered: false,
                    dimmed: item.hidden,
                    name: &item.name,
                    highlight: &[],
                    is_record_only: item.kind == ItemKind::Other,
                    has_notes: !item.notes.is_empty(),
                },
            );
        }
        app.node_screen.insert(n.key.clone(), (x, y, w, h));
    }
    if let Some(stats) = app.frame_stats.as_mut() {
        stats.simple_nodes += visible_rows;
        stats.detail_nodes += 1 + rails.len() as u64 + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folio_scroll_hit_rects_track_drawn_rows() {
        let fy = 128.0f32;
        let z = 1.0f32;
        let top = fy + 73.0 * z;
        let bottom = fy + pres::FOLIO_RECT.3 * z - 16.0 * z;
        let rows = 26usize;
        let max_s = folio_max_scroll(rows, z);
        assert!(max_s > 200.0);
        for raw_scroll in [0.0f32, 180.0, 500.0, 99999.0] {
            let scroll = raw_scroll.clamp(0.0, max_s);
            let mut rects: Vec<(usize, (f32, f32, f32, f32))> = Vec::new();
            for i in 0..rows {
                let y = (pres::FOLIO_ROW_Y - pres::FOLIO_RECT.1 + fy)
                    + i as f32 * pres::FOLIO_ROW_H
                    - scroll;
                if let Some((vy, vh)) = folio_row_visible_y(y, pres::FOLIO_ROW_H, top, bottom) {
                    rects.push((i, (fy + 30.0, vy, 350.0, vh)));
                }
            }
            assert!(!rects.is_empty());
            for &(row_idx, (rx, ry, rw, rh)) in &rects {
                let hit_y = ry + rh * 0.5;
                let hit_x = rx + rw * 0.5;
                let found = rects
                    .iter()
                    .find(|(_, (bx, by, bw, bh))| {
                        hit_x >= *bx && hit_x <= bx + bw && hit_y >= *by && hit_y <= by + bh
                    })
                    .map(|(i, _)| *i);
                assert_eq!(
                    found,
                    Some(row_idx),
                    "hit rect at scroll {scroll} resolved wrong row"
                );
            }
        }
        assert_eq!(folio_max_scroll(2, z), 0.0);
    }
}
