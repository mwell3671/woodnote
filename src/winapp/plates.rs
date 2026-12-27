//! Physical-pixel decoration plates for motion frames. Plates contain only shadow,
//! paper fill/gradient and paper tooth; spines, borders, selection marks and text stay live.
use std::collections::HashMap;
use std::rc::Rc;

use crate::gdi::{GdiPlus, PlateSprite};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlateKey {
    pub pw: i32,
    pub ph: i32,
    pub margin: i32,
    pub r_q: i32,
    pub shadow_argb: u32,
    pub sdx_q: i32,
    pub sdy_q: i32,
    pub fill_argb: u32,
    pub sheen_alpha: u32,
    pub grain_inset_q: i32,
}

impl PlateKey {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        pw: i32,
        ph: i32,
        margin: i32,
        r_px: f32,
        shadow_argb: u32,
        shadow_dx_px: f32,
        shadow_dy_px: f32,
        fill_argb: u32,
        sheen_alpha: u8,
        grain_inset_px: f32,
    ) -> Self {
        Self {
            pw,
            ph,
            margin,
            r_q: (r_px * 16.0).round() as i32,
            shadow_argb,
            sdx_q: (shadow_dx_px * 16.0).round() as i32,
            sdy_q: (shadow_dy_px * 16.0).round() as i32,
            fill_argb,
            sheen_alpha: sheen_alpha as u32,
            grain_inset_q: (grain_inset_px * 16.0).round() as i32,
        }
    }
}

pub struct PlateCache {
    entries: HashMap<PlateKey, (u64, Rc<PlateSprite>)>,
    frame: u64,
    pub hits: u64,
    pub misses: u64,
}

impl Default for PlateCache {
    fn default() -> Self {
        Self::new()
    }
}

impl PlateCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            frame: 0,
            hits: 0,
            misses: 0,
        }
    }

    pub fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        if self.entries.len() > 384 {
            let current = self.frame;
            self.entries
                .retain(|_, (last, _)| current.wrapping_sub(*last) < 30);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        gdip: &mut GdiPlus,
        key: PlateKey,
        phys_x: i32,
        phys_y: i32,
        draw: impl FnOnce(&mut GdiPlus, f32, f32, f32, f32, f32, f32, f32),
    ) {
        if let Some((last, sprite)) = self.entries.get_mut(&key) {
            *last = self.frame;
            self.hits += 1;
            let sprite = Rc::clone(sprite);
            gdip.draw_plate(&sprite, phys_x - key.margin, phys_y - key.margin);
            return;
        }
        self.misses += 1;
        let w = key.pw + key.margin * 2;
        let h = key.ph + key.margin * 2;
        let origin_x = (phys_x - key.margin) as f32;
        let origin_y = (phys_y - key.margin) as f32;
        let px = phys_x as f32;
        let py = phys_y as f32;
        let pw = key.pw as f32;
        let ph = key.ph as f32;
        let Some(sprite) = gdip.render_plate(w, h, origin_x, origin_y, |g| {
            draw(
                g,
                px,
                py,
                pw,
                ph,
                origin_x,
                origin_y,
                key.grain_inset_q as f32 / 16.0,
            );
        }) else {
            return;
        };
        gdip.draw_plate(&sprite, phys_x - key.margin, phys_y - key.margin);
        self.entries.insert(key, (self.frame, Rc::new(sprite)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gdi::BackBuffer;
    use windows::Win32::Graphics::Gdi::{
        GetDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use woodnote::ui::theme::{Rgb, WARM};

    fn snapshot(back: &BackBuffer) -> Vec<u32> {
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: back.w,
                biHeight: -back.h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut out = vec![0u32; (back.w * back.h) as usize];
        unsafe {
            GetDIBits(
                back.dc,
                back.bmp,
                0,
                back.h as u32,
                Some(out.as_mut_ptr() as *mut _),
                &mut info,
                DIB_RGB_COLORS,
            );
        }
        out
    }

    fn draw_live_overlay(g: &mut GdiPlus, x: f32, y: f32, w: f32, h: f32, r: f32, spine: Rgb) {
        g.set_round_clip(x, y, w, h, r);
        g.fill_rect(x, y, 8.0, h, spine.opaque());
        g.restore_clip();
        g.stroke_round_rect(
            x + 0.75,
            y + 0.75,
            w - 1.5,
            h - 1.5,
            r - 0.5,
            WARM.seal.opaque(),
            1.5,
        );
        g.draw_text_aligned(
            x + 22.0,
            y + 6.0,
            w - 40.0,
            26.0,
            "开发与数据 Dev",
            15.0,
            WARM.ink,
            255,
            true,
            0,
        );
        g.draw_text_aligned(
            x + 22.0,
            y + 34.0,
            w - 40.0,
            24.0,
            "Application Verifier (X64)",
            13.0,
            WARM.ink_2,
            255,
            false,
            0,
        );
    }

    fn draw_uncached_decor(g: &mut GdiPlus, x: f32, y: f32, w: f32, h: f32, r: f32) {
        g.fill_round_rect(x + 3.0, y + 4.0, w, h, r, WARM.seal.argb(43));
        g.fill_round_rect(x, y, w, h, r, WARM.paper.opaque());
        g.fill_round_rect_vgradient(x, y, w, h, r, WARM.paper_hi.argb(132), WARM.paper.argb(0));
        let inset = (r * 0.8).max(2.0);
        g.draw_paper_grain(x + inset, y + inset, w - inset * 2.0, h - inset * 2.0);
    }

    #[test]
    fn cached_and_uncached_static_frames_match_size_and_live_text_pixels() {
        let mut gdip = GdiPlus::new().expect("GDI+");
        let direct = BackBuffer::new(480, 220).expect("direct buffer");
        let cached = BackBuffer::new(480, 220).expect("cached buffer");
        assert_eq!((direct.w, direct.h), (cached.w, cached.h));

        for back in [&direct, &cached] {
            gdip.end();
            gdip.begin(back.dc);
            gdip.set_world_scale(1.0);
            gdip.reset_clip();
            gdip.fill_rect(
                0.0,
                0.0,
                back.w as f32,
                back.h as f32,
                WARM.desk_top.opaque(),
            );
            gdip.fill_rect(0.0, 90.0, back.w as f32, 6.0, WARM.branch(2).argb(140));
        }

        gdip.end();
        gdip.begin(direct.dc);
        gdip.set_world_scale(1.0);
        draw_uncached_decor(&mut gdip, 40.0, 30.0, 320.0, 128.0, 6.0);
        draw_live_overlay(&mut gdip, 40.0, 30.0, 320.0, 128.0, 6.0, WARM.branch(1));

        gdip.end();
        gdip.begin(cached.dc);
        gdip.set_world_scale(1.0);
        let mut cache = PlateCache::new();
        let key = PlateKey::new(
            320,
            128,
            12,
            6.0,
            WARM.seal.argb(43),
            3.0,
            4.0,
            WARM.paper.opaque(),
            132,
            4.8,
        );
        cache.draw(&mut gdip, key, 40, 30, |g, x, y, w, h, _, _, _| {
            g.fill_round_rect(x + 3.0, y + 4.0, w, h, 6.0, WARM.seal.argb(43));
            g.fill_round_rect(x, y, w, h, 6.0, WARM.paper.opaque());
            g.fill_round_rect_vgradient(
                x,
                y,
                w,
                h,
                6.0,
                WARM.paper_hi.argb(132),
                WARM.paper.argb(0),
            );
            g.draw_paper_grain(x + 4.8, y + 4.8, w - 9.6, h - 9.6);
        });
        draw_live_overlay(&mut gdip, 40.0, 30.0, 320.0, 128.0, 6.0, WARM.branch(1));
        gdip.end();

        assert_eq!((cache.hits, cache.misses), (0, 1));

        let a = snapshot(&direct);
        let b = snapshot(&cached);
        assert_eq!(a.len(), b.len());
        let diff_count = a.iter().zip(b.iter()).filter(|(pa, pb)| pa != pb).count();
        assert!(
            diff_count * 1000 <= a.len(),
            "too many pixels differ between cached and uncached frames: {diff_count}/{}",
            a.len()
        );

        let scratch = BackBuffer::new(480, 220).expect("scratch buffer");
        gdip.begin(scratch.dc);
        gdip.set_world_scale(1.0);
        cache.draw(&mut gdip, key, 40, 30, |_, _, _, _, _, _, _, _| {
            unreachable!("cache hit must not redraw plate")
        });
        assert_eq!((cache.hits, cache.misses), (1, 1));
        gdip.end();
    }

    #[test]
    fn category_kicker_matches_real_folder_identity() {
        use super::super::paper::category_kicker;
        assert_eq!(
            category_kicker("cat01", "办公与学习"),
            "01 / OFFICE & STUDY"
        );
        assert_eq!(category_kicker("inbox", "待分类"), "10 / UNFILED");
        assert_eq!(category_kicker("initial:A", "A"), "A");
        assert_eq!(category_kicker("initial:#", "#"), "#");
        assert_eq!(category_kicker("custom-99", "我的装机工具"), "我的装机工具");
        assert_eq!(
            category_kicker("installed_only", "仅安装记录"),
            "仅安装记录"
        );
        assert_eq!(category_kicker("pending_review", "待确认"), "待确认");
    }

    #[test]
    fn about_dialog_is_centred_horizontally_and_slightly_lower() {
        for (w, h) in [(1240.0, 760.0), (1400.0, 820.0), (800.0, 520.0)] {
            let (card, close) = super::super::about_dialog_rect(w, h);
            assert!((card.0 + card.2 * 0.5 - w * 0.5).abs() < 0.01);
            assert!(card.1 > (h - card.3) * 0.5);
            assert!(card.0 >= 0.0 && card.1 >= 0.0);
            assert!(card.0 + card.2 <= w && card.1 + card.3 <= h);
            assert!(close.0 >= card.0 && close.1 >= card.1);
            assert!(close.0 + close.2 <= card.0 + card.2);
            assert!(close.1 + close.3 <= card.1 + card.3);
        }
    }

    #[test]
    fn root_seal_tier_matches_card_size_for_overview_and_fan() {
        use super::super::paper::uses_large_root_seal;
        assert!(uses_large_root_seal(204.0, 182.0));
        assert!(!uses_large_root_seal(184.0, 72.0));
        assert!(!uses_large_root_seal(160.0, 110.0));
    }

    #[test]
    fn dense_viewport_culling_respects_toolbar_and_status_bounds() {
        use super::super::paper::rect_visible_in_viewport;
        assert!(rect_visible_in_viewport(
            10.0, 100.0, 100.0, 30.0, 1240.0, 56.0, 728.0
        ));
        assert!(!rect_visible_in_viewport(
            10.0, 10.0, 100.0, 40.0, 1240.0, 56.0, 728.0
        ));
        assert!(!rect_visible_in_viewport(
            10.0, 730.0, 100.0, 30.0, 1240.0, 56.0, 728.0
        ));
        assert!(rect_visible_in_viewport(
            10.0, 720.0, 100.0, 30.0, 1240.0, 56.0, 728.0
        ));
        assert!(!rect_visible_in_viewport(
            1300.0, 100.0, 100.0, 30.0, 1240.0, 56.0, 728.0
        ));
    }
    #[test]
    fn compact_branch_root_serif_title_and_meta_render_in_separate_bands() {
        use windows::Win32::Graphics::Gdi::GetPixel;
        use woodnote::ui::display_font::Display;
        let gd = GdiPlus::new().expect("GDI+");
        let mut gd = gd;
        let back = BackBuffer::new(220, 110).expect("buffer");
        gd.begin(back.dc);
        gd.set_world_scale(1.0);
        gd.reset_clip();
        gd.fill_rect(0.0, 0.0, 220.0, 110.0, WARM.seal.opaque());
        let z = 1.0f32;
        let (sx, sy) = (20.0f32, 12.0f32);
        gd.draw_display_text(
            sx + 11.0 * z,
            sy + 13.0 * z,
            166.0 * z,
            40.0 * z,
            Display::Root.text(),
            20.0 * z,
            WARM.paper,
            255,
            0,
        );
        gd.draw_display_text(
            sx + 12.0 * z + 24.0 * z,
            sy + 48.0 * z,
            100.0 * z,
            20.0 * z,
            Display::RootLabel.text(),
            11.0 * z,
            WARM.paper,
            240,
            0,
        );
        gd.end();
        let count_bright = |y0: i32, y1: i32| -> usize {
            let mut n = 0;
            for y in y0..y1 {
                for x in 30..170 {
                    let c = unsafe { GetPixel(back.dc, x, y) }.0;
                    if (c & 0xff) > 170 {
                        n += 1;
                    }
                }
            }
            n
        };
        assert!(
            count_bright(30, 54) > 40,
            "compact root serif title missing or dropped"
        );
        assert!(count_bright(60, 78) > 20, "compact root meta label missing");
        gd.end();
    }
}
