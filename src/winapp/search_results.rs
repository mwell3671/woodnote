//! Unified transient canvas search page: one paper leaf listing every visible match.
//! It never reads or mutates persistent folding/manual layouts or the camera spring.
use super::paper::{draw_text_highlighted, hard_shadow, paper_fill};
use super::WinApp;
use woodnote::model::ItemKind;
use woodnote::ui::search_results as geo;
use woodnote::ui::theme::WARM;

pub(super) fn draw(app: &mut WinApp, w: f32, h: f32) {
    let sheet = geo::sheet(w, h);
    app.node_screen.clear();
    app.folder_labels.clear();

    let selected = app.selected.clone();
    let hover = app.hover_key.clone();
    let total = app.core.view.total;
    let row_count = app.core.view.ranked_items.len();
    let scroll_limit = geo::max_scroll(row_count, sheet.rows_height());
    let scroll = app.search_scroll.clamp(0.0, scroll_limit);

    let g = &mut app.gdip;
    let (sx, sy, sw, sh) = (sheet.x, sheet.y, sheet.w, sheet.h);
    hard_shadow(g, sx, sy, sw, sh, 6.0, 5.0, 6.0, WARM.seal.argb(61));
    paper_fill(g, sx, sy, sw, sh, 6.0, 140);
    g.set_round_clip(sx, sy, sw, sh, 6.0);
    g.fill_rect(sx, sy, 9.0, sh, WARM.cinnabar.opaque());
    g.restore_clip();
    g.stroke_round_rect(
        sx + 0.9,
        sy + 0.9,
        sw - 1.8,
        sh - 1.8,
        5.1,
        WARM.cinnabar.opaque(),
        1.8,
    );

    let cx = sx + 32.0;
    let right = sx + sw - 24.0;
    g.draw_text_aligned(
        cx,
        sy + 13.0,
        (right - cx - 160.0).max(120.0),
        16.0,
        "WOODNOTE / SEARCH RESULTS",
        9.5,
        WARM.cinnabar,
        225,
        true,
        0,
    );
    g.draw_text_aligned(
        cx,
        sy + 29.0,
        (right - cx - 160.0).max(120.0),
        40.0,
        "搜索结果",
        26.0,
        WARM.ink,
        255,
        true,
        0,
    );
    let count_label = format!("{total} 项");
    g.draw_text_aligned(
        right - 180.0,
        sy + 25.0,
        180.0,
        42.0,
        &count_label,
        25.0,
        WARM.cinnabar,
        255,
        true,
        2,
    );
    let head_line = sy + geo::HEADER_H - 17.0;
    g.draw_line(cx, head_line, right, head_line, WARM.seal.opaque(), 1.6);
    g.draw_line(
        cx,
        head_line,
        cx + 48.0,
        head_line,
        WARM.cinnabar.opaque(),
        1.8,
    );

    let rows_top = sheet.rows_top;
    let rows_bottom = sheet.rows_bottom;
    if total == 0 || row_count == 0 {
        let mid = (rows_top + rows_bottom) * 0.5;
        g.draw_text_aligned(
            cx,
            mid - 32.0,
            right - cx,
            34.0,
            "没有找到匹配的软件",
            18.0,
            WARM.ink,
            255,
            true,
            1,
        );
        g.draw_text_aligned(
            cx,
            mid + 10.0,
            right - cx,
            24.0,
            "试试更短的关键词，或按 Esc 清空搜索",
            12.0,
            WARM.ink_3,
            255,
            false,
            1,
        );
        return;
    }

    g.set_local_clip_rect(
        sx + 2.0,
        rows_top,
        sw - 4.0,
        (rows_bottom - rows_top).max(1.0),
    );
    for (rank, &index) in app.core.view.ranked_items.iter().enumerate() {
        let Some(item) = app.core.active_catalog().items.get(index) else {
            continue;
        };
        let (rx, ry, rw, rh) = sheet.row_rect(rank, scroll);
        if ry + rh <= rows_top || ry >= rows_bottom {
            continue;
        }
        let sel = selected.as_deref() == Some(item.id.as_str());
        let hot = hover.as_deref() == Some(item.id.as_str());
        let color_idx = app.core.item_category_color(item).min(9);
        let pigment = WARM.branch(color_idx);
        if sel {
            g.fill_round_rect(
                rx,
                ry + 1.0,
                rw,
                rh - 2.0,
                3.0,
                WARM.cinnabar_tint.argb(232),
            );
            g.fill_round_rect(
                rx,
                ry + 1.0,
                3.0,
                rh - 2.0,
                1.2,
                WARM.cinnabar.opaque(),
            );
        } else if hot {
            g.fill_round_rect(rx, ry + 1.0, rw, rh - 2.0, 3.0, WARM.paper_lo.argb(175));
        }
        let dx = rx + 20.0;
        let dy = ry + rh * 0.5;
        g.fill_ellipse(dx - 4.5, dy - 4.5, 9.0, 9.0, WARM.seal.argb(42));
        g.fill_ellipse(
            dx - 3.0,
            dy - 3.0,
            6.0,
            6.0,
            if sel {
                WARM.cinnabar.opaque()
            } else {
                pigment.opaque()
            },
        );

        let tx = rx + 38.0;
        let tw = (rw - 38.0 - 18.0).max(80.0);
        let text_alpha = if item.hidden { 150 } else { 255 };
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
            ry + 5.0,
            tw,
            24.0,
            &item.name,
            14.5,
            WARM.ink,
            text_alpha,
            true,
            0,
            highlights,
            WARM.cinnabar,
        );
        let category = app.core.item_category_label(item);
        let detail = if item.kind == ItemKind::Other {
            "仅安装记录".to_string()
        } else if !item.notes.is_empty() {
            item.notes.replace(['\n', '\r', '\t'], " ")
        } else {
            item.publisher.clone()
        };
        let sub = if detail.is_empty() || detail == category {
            category
        } else {
            format!("{category} · {detail}")
        };
        g.draw_text_aligned(
            tx,
            ry + 27.0,
            tw,
            19.0,
            &sub,
            11.2,
            WARM.ink_3,
            if item.hidden { 150 } else { 238 },
            false,
            0,
        );
        g.draw_line(
            tx,
            ry + rh - 0.5,
            rx + rw - 8.0,
            ry + rh - 0.5,
            WARM.hairline.argb(185),
            1.0,
        );
        app.node_screen.insert(item.id.clone(), (rx, ry, rw, rh));
    }
    g.restore_clip();

    let max_s = geo::max_scroll(row_count, sheet.rows_height());
    if max_s > 0.0 {
        let track_x = sx + sw - 12.0;
        let track_y = rows_top + 4.0;
        let track_h = (rows_bottom - rows_top - 8.0).max(20.0);
        g.fill_round_rect(
            track_x,
            track_y,
            4.0,
            track_h,
            2.0,
            WARM.rule.argb(135),
        );
        let visible_h = sheet.rows_height();
        let total_h = row_count as f32 * geo::ROW_H;
        let thumb_h = (track_h * visible_h / total_h).clamp(28.0, track_h);
        let thumb_y = track_y + (track_h - thumb_h) * (scroll / max_s).clamp(0.0, 1.0);
        g.fill_round_rect(track_x, thumb_y, 4.0, thumb_h, 2.0, WARM.ink_3.argb(178));
    }
}
