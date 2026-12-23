//! Responsive magnification shared by Win32 window sizing and unit tests.

pub const BASE_CLIENT_W: f32 = 1240.0;
pub const BASE_CLIENT_H: f32 = 760.0;
pub const MIN_UI_SCALE: f32 = 1.0;
pub const MAX_UI_SCALE: f32 = 2.0;

/// Magnification for a physical client area. A normal/smaller window stays at 1.0 logical
/// pixels per physical pixel; maximizing/fullscreen scales the whole interface uniformly.
pub fn responsive_scale(pixel_w: i32, pixel_h: i32) -> f32 {
    let pw = pixel_w.max(1) as f32;
    let ph = pixel_h.max(1) as f32;
    ((pw / BASE_CLIENT_W).min(ph / BASE_CLIENT_H)).clamp(MIN_UI_SCALE, MAX_UI_SCALE)
}

pub fn logical_size(pixel_w: i32, pixel_h: i32, scale: f32) -> (i32, i32) {
    let s = scale.max(0.1);
    (
        ((pixel_w.max(1) as f32) / s).round().max(1.0) as i32,
        ((pixel_h.max(1) as f32) / s).round().max(1.0) as i32,
    )
}

pub fn physical_rect(rect: (i32, i32, i32, i32), scale: f32) -> (i32, i32, i32, i32) {
    (
        (rect.0 as f32 * scale).round() as i32,
        (rect.1 as f32 * scale).round() as i32,
        (rect.2 as f32 * scale).round() as i32,
        (rect.3 as f32 * scale).round() as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_grows_on_large_windows_but_keeps_small_windows_compact() {
        assert_eq!(responsive_scale(1218, 704), 1.0);
        assert_eq!(responsive_scale(900, 600), 1.0);
        let full_hd = responsive_scale(1920, 1010);
        assert!(
            (full_hd - 1010.0 / 760.0).abs() < 0.01,
            "height limits, got {full_hd}"
        );
        assert!(full_hd > 1.3);
        assert!((responsive_scale(2560, 1334) - 1334.0 / 760.0).abs() < 0.01);
        assert_eq!(responsive_scale(8000, 5000), MAX_UI_SCALE);
    }

    #[test]
    fn logical_viewport_stays_near_design_size_and_rect_roundtrip_is_consistent() {
        let s = responsive_scale(2560, 1334);
        let (lw, lh) = logical_size(2560, 1334, s);
        assert!((lw as f32 - 1450.0).abs() < 12.0, "lw={lw}");
        assert!((lh as f32 - 760.0).abs() < 1.0, "lh={lh}");
        let r = (91, 47, 240, 36);
        let p = physical_rect(r, s);
        assert!((p.0 as f32 / s - r.0 as f32).abs() < 1.0);
        assert!((p.2 as f32 / s - r.2 as f32).abs() < 1.0);
    }
}
