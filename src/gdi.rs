//! Thin safe-ish wrapper over the flat GDI+ API used by the themed native renderer.
#![allow(dead_code)]
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, SelectObject,
    HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows::Win32::Graphics::GdiPlus::*;

use woodnote::ui::display_font;
use woodnote::ui::theme::{self, Rgb, FONT_DISPLAY, FONT_UI};

/// Shadow softness levels. Each maps to a pre-rendered nine-slice sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    /// A paper slip resting on the desk.
    Slip,
    /// A floating panel or menu.
    Panel,
    /// A modal dialog.
    Dialog,
}

impl Elevation {
    /// Blur radius, peak opacity and downward lift, in logical pixels.
    fn params(self) -> (f32, f32, f32) {
        match self {
            Elevation::Slip => (6.0, 0.16, 1.5),
            Elevation::Panel => (10.0, 0.20, 3.0),
            Elevation::Dialog => (22.0, 0.30, 8.0),
        }
    }
}

pub struct GdiPlus {
    token: usize,
    pub family: *mut GpFontFamily,
    display_family: *mut GpFontFamily,
    font_collection: *mut GpFontCollection,
    format_left: *mut GpStringFormat,
    format_center: *mut GpStringFormat,
    format_right: *mut GpStringFormat,
    fonts: HashMap<(u32, u8, u8), *mut GpFont>,
    brushes: HashMap<u32, *mut GpSolidFill>,
    pens: HashMap<(u32, u32), *mut GpPen>,
    dashed_pens: HashMap<(u32, u32, u8), *mut GpPen>,
    pub graphics: *mut GpGraphics,
    text_buf: Vec<u16>,
    soft_a: Vec<(f32, f32)>,
    soft_b: Vec<(f32, f32)>,
    point_buf: Vec<PointF>,
    bg_image: *mut GpImage,
    bg_w: u32,
    bg_h: u32,
    scale: f32,
    grain: Option<GrainTile>,
    paper_grain: Option<GrainTile>,
    /// Active viewport clip (e.g. canvas area below the toolbar). Local shape clips like card
    /// spines restore to this clip instead of clearing the viewport boundary.
    base_clip: Option<(f32, f32, f32, f32)>,
}

struct GrainTile {
    brush: *mut GpTexture,
}

const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

pub struct PlateSprite {
    pub w: i32,
    pub h: i32,
    bitmap: *mut GpBitmap,
    _pixels: Vec<u8>,
}

impl Drop for PlateSprite {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_null() {
                let _ = GdipDisposeImage(self.bitmap as *mut GpImage);
                self.bitmap = std::ptr::null_mut();
            }
        }
    }
}

pub struct BackBuffer {
    pub dc: HDC,
    pub bmp: HBITMAP,
    old: HGDIOBJ,
    pub w: i32,
    pub h: i32,
}

impl BackBuffer {
    pub fn new(w: i32, h: i32) -> Option<Self> {
        let w = w.max(1);
        let h = h.max(1);
        unsafe {
            let screen = windows::Win32::Graphics::Gdi::GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let bmp = CreateCompatibleBitmap(screen, w, h);
            windows::Win32::Graphics::Gdi::ReleaseDC(None, screen);
            let old = SelectObject(dc, HGDIOBJ(bmp.0));
            Some(Self { dc, bmp, old, w, h })
        }
    }

    pub fn resize(&mut self, w: i32, h: i32) -> bool {
        let w = w.max(1);
        let h = h.max(1);
        if w == self.w && h == self.h {
            return false;
        }
        unsafe {
            let screen = windows::Win32::Graphics::Gdi::GetDC(None);
            let new_bmp = CreateCompatibleBitmap(screen, w, h);
            windows::Win32::Graphics::Gdi::ReleaseDC(None, screen);
            // Unselect the old bitmap (restore DC's original default), dispose it, then select new.
            let _ = SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            let previous = SelectObject(self.dc, HGDIOBJ(new_bmp.0));
            self.bmp = new_bmp;
            self.old = previous;
            self.w = w;
            self.h = h;
        }
        true
    }

    pub fn present(&self, target: HDC) {
        unsafe {
            let _ = BitBlt(target, 0, 0, self.w, self.h, Some(self.dc), 0, 0, SRCCOPY);
        }
    }
}

impl Drop for BackBuffer {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

fn load_image_file(path: &Path) -> Result<(*mut GpImage, u32, u32), String> {
    let p = path.to_string_lossy();
    let wide: Vec<u16> = p.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut image: *mut GpImage = std::ptr::null_mut();
        let status = GdipLoadImageFromFile(PCWSTR(wide.as_ptr()), &mut image);
        if status.0 != 0 || image.is_null() {
            return Err("这个文件无法作为图片读取".into());
        }
        let mut w = 0u32;
        let mut h = 0u32;
        if GdipGetImageWidth(image, &mut w).0 != 0
            || GdipGetImageHeight(image, &mut h).0 != 0
            || w == 0
            || h == 0
        {
            let _ = GdipDisposeImage(image);
            return Err("图片尺寸无效".into());
        }
        std::result::Result::Ok((image, w, h))
    }
}

impl GdiPlus {
    pub fn new() -> Option<Self> {
        unsafe {
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                DebugEventCallback: 0,
                SuppressBackgroundThread: false.into(),
                SuppressExternalCodecs: false.into(),
            };
            let mut token = 0usize;
            let mut output: GdiplusStartupOutput = std::mem::zeroed();
            let status = GdiplusStartup(&mut token, &input, &mut output);
            if status.0 != 0 {
                return None;
            }
            let mut family: *mut GpFontFamily = std::ptr::null_mut();
            let name: Vec<u16> = FONT_UI.encode_utf16().chain(std::iter::once(0)).collect();
            let s = GdipCreateFontFamilyFromName(
                PCWSTR(name.as_ptr()),
                std::ptr::null_mut(),
                &mut family,
            );
            if s.0 != 0 || family.is_null() {
                let name2: Vec<u16> = "Microsoft YaHei"
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                GdipCreateFontFamilyFromName(
                    PCWSTR(name2.as_ptr()),
                    std::ptr::null_mut(),
                    &mut family,
                );
            }
            if family.is_null() {
                GdipCreateFontFamilyFromName(
                    PCWSTR(std::ptr::null()),
                    std::ptr::null_mut(),
                    &mut family,
                );
            }
            // The brand serif exists only as an embedded subset, so it is loaded from memory
            // into a private collection instead of relying on fonts installed on the machine.
            let mut collection: *mut GpFontCollection = std::ptr::null_mut();
            let mut display_family: *mut GpFontFamily = std::ptr::null_mut();
            if GdipNewPrivateFontCollection(&mut collection).0 == 0
                && GdipPrivateAddMemoryFont(
                    collection,
                    display_font::FONT_DATA.as_ptr() as *const c_void,
                    display_font::FONT_DATA.len() as i32,
                )
                .0 == 0
            {
                let display: Vec<u16> = FONT_DISPLAY
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                GdipCreateFontFamilyFromName(
                    PCWSTR(display.as_ptr()),
                    collection,
                    &mut display_family,
                );
            }
            let display_family = if display_family.is_null() {
                family
            } else {
                display_family
            };
            let flags = StringFormatFlagsNoWrap.0
                | StringFormatFlagsLineLimit.0
                | StringFormatFlagsNoClip.0;
            let mut f: [*mut GpStringFormat; 3] = [std::ptr::null_mut(); 3];
            for (i, align) in [
                StringAlignmentNear,
                StringAlignmentCenter,
                StringAlignmentFar,
            ]
            .into_iter()
            .enumerate()
            {
                GdipCreateStringFormat(0, 0, &mut f[i]);
                GdipSetStringFormatFlags(f[i], flags);
                GdipSetStringFormatTrimming(f[i], StringTrimmingEllipsisCharacter);
                GdipSetStringFormatAlign(f[i], align);
                GdipSetStringFormatLineAlign(f[i], StringAlignmentCenter);
            }
            let mut state = Self {
                token,
                family,
                display_family,
                font_collection: collection,
                format_left: f[0],
                format_center: f[1],
                format_right: f[2],
                fonts: HashMap::new(),
                brushes: HashMap::new(),
                pens: HashMap::new(),
                dashed_pens: HashMap::new(),
                graphics: std::ptr::null_mut(),
                text_buf: Vec::with_capacity(128),
                soft_a: Vec::with_capacity(64),
                soft_b: Vec::with_capacity(128),
                point_buf: Vec::with_capacity(128),
                bg_image: std::ptr::null_mut(),
                bg_w: 0,
                bg_h: 0,
                scale: 1.0,
                grain: None,
                paper_grain: None,
                base_clip: None,
            };
            state.build_grain_tile();
            state.build_paper_grain();
            Some(state)
        }
    }

    /// Signed distance from a point to a rounded rectangle centred in a `size`×`size` field.
    fn rounded_distance(x: f32, y: f32, size: f32, inset: f32, radius: f32) -> f32 {
        let half = size * 0.5 - inset;
        let qx = (x - size * 0.5).abs() - (half - radius);
        let qy = (y - size * 0.5).abs() - (half - radius);
        let outside = qx.max(0.0).hypot(qy.max(0.0));
        let inside = qx.max(qy).min(0.0);
        outside + inside - radius
    }

    /// A seamless, faint straight-grain tile for the desk. The value only depends on smooth
    /// periodic waves, so neighbouring tiles join without a visible seam.
    fn build_grain_tile(&mut self) {
        const W: i32 = 512;
        const H: i32 = 256;
        let mut pixels = vec![0u8; (W * H * 4) as usize];
        let dark = theme::WARM.desk_grain;
        for py in 0..H {
            let v = py as f32 / H as f32;
            let fy = std::f32::consts::TAU * v;
            // 疏朗的长波做木理，细波只做纤维；频率低、幅度小，像一张打磨过的浅木案。
            let row = 0.52 * (11.0 * fy + 0.4).sin()
                + 0.30 * (29.0 * fy + 1.7).sin()
                + 0.18 * (67.0 * fy + 0.9).sin();
            for px in 0..W {
                let u = px as f32 / W as f32;
                let fx = std::f32::consts::TAU * u;
                let wobble = (fx + 0.3).sin() * 0.62 + (2.0 * fx + 2.1).sin() * 0.38;
                let streak = (3.0 * fx + 1.1).sin() * 0.08;
                let g = row + wobble * 0.16 + streak;
                let dark_a = ((g - 0.60) * 110.0).clamp(0.0, 9.0);
                let light_a = ((-g - 0.68) * 110.0).clamp(0.0, 6.0);
                let i = ((py * W + px) * 4) as usize;
                let (r, gch, b, a) = if dark_a >= light_a {
                    (dark.0, dark.1, dark.2, dark_a)
                } else {
                    (255, 250, 240, light_a)
                };
                pixels[i..i + 4].copy_from_slice(&[b, gch, r, a as u8]);
            }
        }
        unsafe {
            let mut bitmap: *mut GpBitmap = std::ptr::null_mut();
            if GdipCreateBitmapFromScan0(
                W,
                H,
                W * 4,
                PIXEL_FORMAT_32BPP_ARGB,
                Some(pixels.as_ptr()),
                &mut bitmap,
            )
            .0 != 0
            {
                return;
            }
            let mut brush: *mut GpTexture = std::ptr::null_mut();
            if GdipCreateTexture(bitmap as *mut GpImage, WrapModeTile, &mut brush).0 != 0 {
                let _ = GdipDisposeImage(bitmap as *mut GpImage);
                return;
            }
            // The brush keeps its own reference; the source bitmap can go.
            let _ = GdipDisposeImage(bitmap as *mut GpImage);
            self.grain = Some(GrainTile { brush });
        }
    }

    fn hash_pixel(x: u32, y: u32, seed: u32) -> f32 {
        let mut h = x
            .wrapping_mul(0x9E37_79B1)
            .wrapping_add(y.wrapping_mul(0x85EB_CA77))
            .wrapping_add(seed.wrapping_mul(0xC2B2_AE3D));
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        h = h.wrapping_mul(0x297A_2D39);
        h ^= h >> 15;
        (h & 0x00FF_FFFF) as f32 / 16_777_215.0
    }

    /// A fine, low-contrast paper tooth embedded as a process-local texture brush. The mock's
    /// SVG grain is a dark transparent fractal noise; a 220px tile keeps it light and seamless
    /// enough for top bars, slips and menus without shipping an extra runtime file.
    fn build_paper_grain(&mut self) {
        const W: u32 = 220;
        const H: u32 = 220;
        let mut pixels = vec![0u8; (W * H * 4) as usize];
        for py in 0..H {
            for px in 0..W {
                // A periodic 3×3 weighted neighbourhood softens the tooth the way the
                // mock's fractalNoise tile is softly interpolated instead of raw salt noise.
                let sample = |dx: i32, dy: i32| {
                    let x = (px as i32 + dx).rem_euclid(W as i32) as u32;
                    let y = (py as i32 + dy).rem_euclid(H as i32) as u32;
                    Self::hash_pixel(x, y, 7)
                };
                let tooth_value = sample(0, 0) * 0.20
                    + (sample(-1, 0) + sample(1, 0) + sample(0, -1) + sample(0, 1)) * 0.10
                    + (sample(-1, -1) + sample(1, -1) + sample(-1, 1) + sample(1, 1)) * 0.05;
                let tooth = ((tooth_value - 0.30).clamp(0.0, 1.0) * 32.0).round() as u8;
                let i = ((py * W + px) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&[20, 31, 41, tooth]);
            }
        }
        unsafe {
            let mut bitmap: *mut GpBitmap = std::ptr::null_mut();
            if GdipCreateBitmapFromScan0(
                W as i32,
                H as i32,
                W as i32 * 4,
                PIXEL_FORMAT_32BPP_ARGB,
                Some(pixels.as_ptr()),
                &mut bitmap,
            )
            .0 != 0
            {
                return;
            }
            let mut brush: *mut GpTexture = std::ptr::null_mut();
            if GdipCreateTexture(bitmap as *mut GpImage, WrapModeTile, &mut brush).0 != 0 {
                let _ = GdipDisposeImage(bitmap as *mut GpImage);
                return;
            }
            let _ = GdipDisposeImage(bitmap as *mut GpImage);
            self.paper_grain = Some(GrainTile { brush });
        }
    }

    /// Tile the desk with the faint grain texture.
    pub fn draw_grain(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let Some(grain) = self.grain.as_ref() else {
            return;
        };
        unsafe {
            let _ = GdipFillRectangle(self.graphics, grain.brush as *mut GpBrush, x, y, w, h);
        }
    }

    /// Render a text-free decoration plate into a transparent physical-pixel bitmap.
    /// `origin_x`/`origin_y` are the physical coordinates where sprite pixel (0, 0) belongs;
    /// the closure draws in those global physical coordinates so gradients and grain keep
    /// the same phase as an uncached draw.
    pub fn render_plate(
        &mut self,
        w: i32,
        h: i32,
        origin_x: f32,
        origin_y: f32,
        draw: impl FnOnce(&mut Self),
    ) -> Option<PlateSprite> {
        let w = w.max(1);
        let h = h.max(1);
        unsafe {
            let pixels = vec![0u8; (w * h * 4) as usize];
            let mut bitmap: *mut GpBitmap = std::ptr::null_mut();
            if GdipCreateBitmapFromScan0(
                w,
                h,
                w * 4,
                PIXEL_FORMAT_32BPP_ARGB,
                Some(pixels.as_ptr()),
                &mut bitmap,
            )
            .0 != 0
                || bitmap.is_null()
            {
                return None;
            }
            let mut sprite_g: *mut GpGraphics = std::ptr::null_mut();
            if GdipGetImageGraphicsContext(bitmap as *mut GpImage, &mut sprite_g).0 != 0
                || sprite_g.is_null()
            {
                let _ = GdipDisposeImage(bitmap as *mut GpImage);
                return None;
            }
            let _ = GdipGraphicsClear(sprite_g, 0x0000_0000);
            let _ = GdipSetSmoothingMode(sprite_g, SmoothingModeAntiAlias);
            let _ = GdipSetPixelOffsetMode(sprite_g, PixelOffsetModeHighQuality);
            let _ = GdipResetWorldTransform(sprite_g);
            let _ = GdipTranslateWorldTransform(sprite_g, -origin_x, -origin_y, MatrixOrderPrepend);

            let prev_graphics = self.graphics;
            let prev_scale = self.scale;
            let prev_clip = self.base_clip;
            self.graphics = sprite_g;
            self.scale = 1.0;
            self.base_clip = None;
            draw(self);
            let _ = GdipFlush(sprite_g, FlushIntentionFlush);

            let _ = GdipDeleteGraphics(sprite_g);
            self.graphics = prev_graphics;
            self.scale = prev_scale;
            self.base_clip = prev_clip;
            self.set_world_scale(prev_scale);
            self.restore_clip();

            Some(PlateSprite {
                w,
                h,
                bitmap,
                _pixels: pixels,
            })
        }
    }

    /// Blit a decoration plate at its native pixel size on integer physical coordinates.
    pub fn draw_plate(&mut self, plate: &PlateSprite, dst_x: i32, dst_y: i32) {
        if self.graphics.is_null() {
            return;
        }
        let entered = self.enter_device_space();
        unsafe {
            let _ = GdipSetPixelOffsetMode(self.graphics, PixelOffsetModeHalf);
            let _ = GdipSetInterpolationMode(self.graphics, InterpolationModeNearestNeighbor);
            let _ = GdipDrawImageI(self.graphics, plate.bitmap as *mut GpImage, dst_x, dst_y);
            let _ = GdipSetInterpolationMode(self.graphics, InterpolationModeInvalid);
            let _ = GdipSetPixelOffsetMode(self.graphics, PixelOffsetModeHighQuality);
        }
        self.leave_device_space(entered);
    }

    /// Tile paper surfaces with the fine tooth of the mock's grain.svg.
    pub fn draw_paper_grain(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let Some(grain) = self.paper_grain.as_ref() else {
            return;
        };
        unsafe {
            let _ = GdipFillRectangle(self.graphics, grain.brush as *mut GpBrush, x, y, w, h);
        }
    }

    pub fn draw_arc(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        start: f32,
        sweep: f32,
        argb: u32,
        width: f32,
    ) {
        let p = self.pen(argb, width);
        unsafe {
            let _ = GdipDrawArc(
                self.graphics,
                p,
                cx - radius,
                cy - radius,
                radius * 2.0,
                radius * 2.0,
                start,
                sweep,
            );
        }
    }

    /// Soft shadow under a rounded rectangle. A path gradient stays flat under the card and
    /// fades out over `blur` pixels, so one fill replaces a stack of hard-edged rectangles.
    pub fn shadow(&mut self, x: f32, y: f32, w: f32, h: f32, level: Elevation) {
        let (blur, alpha, lift) = level.params();
        if w < 4.0 || h < 4.0 {
            return;
        }
        let color = theme::WARM.shadow;
        unsafe {
            let path = self.round_path(
                x - blur,
                y - blur + lift,
                w + 2.0 * blur,
                h + 2.0 * blur,
                theme::radius::FOLDER + blur,
            );
            if path.is_null() {
                return;
            }
            let mut brush: *mut GpPathGradient = std::ptr::null_mut();
            if GdipCreatePathGradientFromPath(path, &mut brush).0 == 0 && !brush.is_null() {
                let clear = color.argb(0);
                GdipSetPathGradientCenterColor(brush, color.argb((alpha * 255.0) as u8));
                GdipSetPathGradientSurroundColorsWithCount(brush, &clear, &mut 1);
                GdipSetPathGradientFocusScales(brush, w / (w + 2.0 * blur), h / (h + 2.0 * blur));
                let _ = GdipFillPath(self.graphics, brush as *mut GpBrush, path);
                let _ = GdipDeleteBrush(brush as *mut GpBrush);
            }
            let _ = GdipDeletePath(path);
        }
    }

    pub fn begin(&mut self, hdc: HDC) {
        unsafe {
            if self.graphics.is_null() {
                let mut g: *mut GpGraphics = std::ptr::null_mut();
                if GdipCreateFromHDC(hdc, &mut g).0 == 0 {
                    self.graphics = g;
                    let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                    let _ = GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
                    let _ = GdipSetTextRenderingHint(g, TextRenderingHintClearTypeGridFit);
                }
            }
        }
    }

    /// Render into a logical layout coordinate system stretched uniformly to physical pixels.
    /// Reset first because the same GDI+ graphics can survive back-buffer replacements.
    pub fn world_scale(&self) -> f32 {
        self.scale
    }

    pub fn set_world_scale(&mut self, scale: f32) {
        self.scale = scale;
        if self.graphics.is_null() {
            return;
        }
        unsafe {
            let _ = GdipResetWorldTransform(self.graphics);
            if (scale - 1.0).abs() > 0.0001 {
                let _ = GdipScaleWorldTransform(self.graphics, scale, scale, MatrixOrderPrepend);
            }
        }
    }

    pub fn end(&mut self) {
        unsafe {
            if !self.graphics.is_null() {
                let _ = GdipDeleteGraphics(self.graphics);
                self.graphics = std::ptr::null_mut();
            }
        }
    }

    fn font(&mut self, size: f32, bold: bool, display: bool) -> *mut GpFont {
        // Quantise so inertial zooming never creates an unbounded font cache.
        let size = (size * 2.0).round() / 2.0;
        let key = (
            size.to_bits(),
            if bold { 1 } else { 0 },
            if display { 1 } else { 0 },
        );
        if let Some(&f) = self.fonts.get(&key) {
            return f;
        }
        unsafe {
            let mut font: *mut GpFont = std::ptr::null_mut();
            let style = if bold { 1 } else { 0 };
            let family = if display {
                self.display_family
            } else {
                self.family
            };
            GdipCreateFont(family, size, style, UnitPixel, &mut font);
            self.fonts.insert(key, font);
            font
        }
    }

    /// Drop the world transform so glyphs are hinted and rendered at real device pixels.
    fn enter_device_space(&mut self) -> bool {
        if (self.scale - 1.0).abs() <= 0.0001 || self.graphics.is_null() {
            return false;
        }
        unsafe {
            let _ = GdipResetWorldTransform(self.graphics);
        }
        true
    }

    fn leave_device_space(&mut self, entered: bool) {
        if !entered || self.graphics.is_null() {
            return;
        }
        unsafe {
            let _ =
                GdipScaleWorldTransform(self.graphics, self.scale, self.scale, MatrixOrderPrepend);
        }
    }

    fn brush(&mut self, argb: u32) -> *mut GpSolidFill {
        if let Some(&b) = self.brushes.get(&argb) {
            return b;
        }
        unsafe {
            let mut b: *mut GpSolidFill = std::ptr::null_mut();
            GdipCreateSolidFill(argb, &mut b);
            self.brushes.insert(argb, b);
            b
        }
    }

    fn pen(&mut self, argb: u32, width: f32) -> *mut GpPen {
        // Quantise animated widths to quarter pixels to bound the cache.
        let width = (width * 4.0).round() / 4.0;
        let key = (argb, width.to_bits());
        if let Some(&p) = self.pens.get(&key) {
            return p;
        }
        unsafe {
            let mut p: *mut GpPen = std::ptr::null_mut();
            GdipCreatePen1(argb, width, UnitPixel, &mut p);
            let _ = GdipSetPenStartCap(p, LineCapRound);
            let _ = GdipSetPenEndCap(p, LineCapRound);
            let _ = GdipSetPenLineJoin(p, LineJoinRound);
            self.pens.insert(key, p);
            p
        }
    }

    pub fn set_clip_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.base_clip = Some((x, y, w, h));
        if self.graphics.is_null() {
            return;
        }
        unsafe {
            let _ = GdipSetClipRect(self.graphics, x, y, w, h, CombineModeReplace);
        }
    }

    pub fn reset_clip(&mut self) {
        self.base_clip = None;
        if self.graphics.is_null() {
            return;
        }
        unsafe {
            let _ = GdipResetClip(self.graphics);
        }
    }

    /// Restore the active viewport clip after a local rounded-rect clip, without letting
    /// drawing escape above the canvas top edge or into the toolbar.
    pub fn restore_clip(&mut self) {
        if self.graphics.is_null() {
            return;
        }
        unsafe {
            if let Some((x, y, w, h)) = self.base_clip {
                let _ = GdipSetClipRect(self.graphics, x, y, w, h, CombineModeReplace);
            } else {
                let _ = GdipResetClip(self.graphics);
            }
        }
    }

    pub fn set_round_clip(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        if self.graphics.is_null() {
            return;
        }
        unsafe {
            let path = self.round_path(x, y, w, h, r);
            if !path.is_null() {
                let _ = GdipSetClipPath(self.graphics, path, CombineModeIntersect);
                let _ = GdipDeletePath(path);
            }
        }
    }

    /// Local clip inside a card (e.g. folio row list); never replaces the viewport `base_clip`.
    pub fn set_local_clip_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if self.graphics.is_null() {
            return;
        }
        unsafe {
            let _ = GdipSetClipRect(self.graphics, x, y, w, h, CombineModeIntersect);
        }
    }

    pub fn clear(&mut self, c: Rgb) {
        unsafe {
            let _ = GdipGraphicsClear(self.graphics, c.opaque());
        }
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, argb: u32) {
        let b = self.brush(argb);
        unsafe {
            let _ = GdipFillRectangle(self.graphics, b as *mut GpBrush, x, y, w, h);
        }
    }

    pub fn fill_ellipse(&mut self, x: f32, y: f32, w: f32, h: f32, argb: u32) {
        let b = self.brush(argb);
        unsafe {
            let _ = GdipFillEllipse(self.graphics, b as *mut GpBrush, x, y, w, h);
        }
    }

    pub fn draw_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, argb: u32, width: f32) {
        let p = self.pen(argb, width);
        unsafe {
            let _ = GdipDrawLine(self.graphics, p, x1, y1, x2, y2);
        }
    }

    pub fn draw_ellipse(&mut self, x: f32, y: f32, w: f32, h: f32, argb: u32, width: f32) {
        let p = self.pen(argb, width);
        unsafe {
            let _ = GdipDrawEllipse(self.graphics, p, x, y, w, h);
        }
    }

    pub fn fill_round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, argb: u32) {
        let b = self.brush(argb);
        unsafe {
            let path = self.round_path(x, y, w, h, r);
            if !path.is_null() {
                let _ = GdipFillPath(self.graphics, b as *mut GpBrush, path);
                let _ = GdipDeletePath(path);
            }
        }
    }

    pub fn fill_round_rect_vgradient(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        top: u32,
        bottom: u32,
    ) {
        unsafe {
            let path = self.round_path(x, y, w, h, r);
            if path.is_null() {
                return;
            }
            let mut brush: *mut GpLineGradient = std::ptr::null_mut();
            let rect = RectF {
                X: x,
                Y: y,
                Width: w,
                Height: h.max(1.0),
            };
            if GdipCreateLineBrushFromRect(
                &rect,
                top,
                bottom,
                LinearGradientModeVertical,
                WrapModeTile,
                &mut brush,
            )
            .0 == 0
            {
                let _ = GdipFillPath(self.graphics, brush as *mut GpBrush, path);
                let _ = GdipDeleteBrush(brush as *mut GpBrush);
            }
            let _ = GdipDeletePath(path);
        }
    }

    pub fn stroke_round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        argb: u32,
        width: f32,
    ) {
        let p = self.pen(argb, width);
        unsafe {
            let path = self.round_path(x, y, w, h, r);
            if !path.is_null() {
                let _ = GdipDrawPath(self.graphics, p, path);
                let _ = GdipDeletePath(path);
            }
        }
    }

    pub fn round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        fill: Option<u32>,
        stroke: Option<(u32, f32)>,
    ) {
        unsafe {
            let path = self.round_path(x, y, w, h, r);
            if path.is_null() {
                return;
            }
            if let Some(argb) = fill {
                let b = self.brush(argb);
                let _ = GdipFillPath(self.graphics, b as *mut GpBrush, path);
            }
            if let Some((argb, width)) = stroke {
                let p = self.pen(argb, width);
                let _ = GdipDrawPath(self.graphics, p, path);
            }
            let _ = GdipDeletePath(path);
        }
    }

    unsafe fn round_path(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
        unsafe {
            let mut path: *mut GpPath = std::ptr::null_mut();
            if GdipCreatePath(FillModeWinding, &mut path).0 != 0 {
                return std::ptr::null_mut();
            }
            let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
            if r <= 0.01 {
                let _ = GdipAddPathRectangle(path, x, y, w, h);
                return path;
            }
            let d = r * 2.0;
            let _ = GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
            let _ = GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
            let _ = GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
            let _ = GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
            let _ = GdipClosePathFigure(path);
            path
        }
    }

    pub fn draw_bezier(
        &mut self,
        p0: (f32, f32),
        c1: (f32, f32),
        c2: (f32, f32),
        p3: (f32, f32),
        argb: u32,
        width: f32,
    ) {
        let pen = self.pen(argb, width);
        unsafe {
            let _ = GdipDrawBezier(
                self.graphics,
                pen,
                p0.0,
                p0.1,
                c1.0,
                c1.1,
                c2.0,
                c2.1,
                p3.0,
                p3.1,
            );
        }
    }

    /// Draw a soft chain through moving spring particles. Chaikin corner-cutting keeps the
    /// curve inside the convex hull of the particles, so fast drags can never make the
    /// interpolation overshoot into loops; only the physical particles bend the line.
    pub fn draw_soft_chain(&mut self, pts: &[(f32, f32)], argb: u32, width: f32) {
        if pts.len() < 2 {
            return;
        }
        self.soft_a.clear();
        self.soft_a.extend_from_slice(pts);
        for _ in 0..3 {
            self.soft_b.clear();
            self.soft_b.push(self.soft_a[0]);
            for w in self.soft_a.windows(2) {
                let (a, b) = (w[0], w[1]);
                self.soft_b
                    .push((a.0 * 0.75 + b.0 * 0.25, a.1 * 0.75 + b.1 * 0.25));
                self.soft_b
                    .push((a.0 * 0.25 + b.0 * 0.75, a.1 * 0.25 + b.1 * 0.75));
            }
            self.soft_b.push(*self.soft_a.last().unwrap());
            std::mem::swap(&mut self.soft_a, &mut self.soft_b);
        }
        self.point_buf.clear();
        self.point_buf
            .extend(self.soft_a.iter().map(|&(x, y)| PointF { X: x, Y: y }));
        let p = self.pen(argb, width);
        unsafe {
            let _ = GdipDrawLines(
                self.graphics,
                p,
                self.point_buf.as_ptr(),
                self.point_buf.len() as i32,
            );
        }
    }

    /// Orthogonal branch wiring with small rounded elbows. Straight runs stay exactly axis
    /// aligned; only a few pixels around each bend are rounded so bus lines never look like
    /// the old free-form splines.
    pub fn draw_orthogonal(&mut self, pts: &[(f32, f32)], argb: u32, width: f32) {
        if pts.len() < 2 {
            return;
        }
        let mut rounded: Vec<(f32, f32)> = Vec::with_capacity(pts.len() * 4);
        rounded.push(pts[0]);
        for i in 1..pts.len() - 1 {
            let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
            let d1 = (a.0 - b.0).hypot(a.1 - b.1);
            let d2 = (c.0 - b.0).hypot(c.1 - b.1);
            let r = 3.0f32.min(d1 * 0.4).min(d2 * 0.4);
            if d1 < 0.01 || d2 < 0.01 || r < 0.2 {
                rounded.push(b);
                continue;
            }
            let p1 = (b.0 + (a.0 - b.0) / d1 * r, b.1 + (a.1 - b.1) / d1 * r);
            let p2 = (b.0 + (c.0 - b.0) / d2 * r, b.1 + (c.1 - b.1) / d2 * r);
            rounded.push(p1);
            for k in 1..=4 {
                let t = k as f32 / 4.0;
                let u = 1.0 - t;
                rounded.push((
                    u * u * p1.0 + 2.0 * u * t * b.0 + t * t * p2.0,
                    u * u * p1.1 + 2.0 * u * t * b.1 + t * t * p2.1,
                ));
            }
        }
        rounded.push(*pts.last().unwrap());
        self.point_buf.clear();
        self.point_buf
            .extend(rounded.iter().map(|&(x, y)| PointF { X: x, Y: y }));
        let p = self.pen(argb, width);
        unsafe {
            let _ = GdipSetPenStartCap(p, LineCapRound);
            let _ = GdipSetPenEndCap(p, LineCapRound);
            let _ = GdipSetPenLineJoin(p, LineJoinRound);
            let _ = GdipDrawLines(
                self.graphics,
                p,
                self.point_buf.as_ptr(),
                self.point_buf.len() as i32,
            );
        }
    }

    pub fn draw_curve(&mut self, pts: &[(f32, f32)], argb: u32, width: f32, tension: f32) {
        if pts.len() < 2 {
            return;
        }
        let pf: Vec<PointF> = pts.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
        let p = self.pen(argb, width);
        unsafe {
            let _ = GdipDrawCurve2(self.graphics, p, pf.as_ptr(), pf.len() as i32, tension);
        }
    }

    pub fn fill_polygon(&mut self, pts: &[(f32, f32)], argb: u32) {
        if pts.len() < 3 {
            return;
        }
        let pf: Vec<PointF> = pts.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
        let b = self.brush(argb);
        unsafe {
            let _ = GdipFillPolygon(
                self.graphics,
                b as *mut GpBrush,
                pf.as_ptr(),
                pf.len() as i32,
                FillModeWinding,
            );
        }
    }

    fn dashed_pen(&mut self, argb: u32, width: f32, dash: DashStyle) -> *mut GpPen {
        let width = (width * 4.0).round() / 4.0;
        let key = (argb, width.to_bits(), dash.0 as u8);
        if let Some(&p) = self.dashed_pens.get(&key) {
            return p;
        }
        unsafe {
            let mut p: *mut GpPen = std::ptr::null_mut();
            GdipCreatePen1(argb, width, UnitPixel, &mut p);
            let _ = GdipSetPenStartCap(p, LineCapRound);
            let _ = GdipSetPenEndCap(p, LineCapRound);
            let _ = GdipSetPenLineJoin(p, LineJoinRound);
            let _ = GdipSetPenDashStyle(p, dash);
            self.dashed_pens.insert(key, p);
            p
        }
    }

    pub fn draw_dashed_round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        argb: u32,
        width: f32,
    ) {
        let p = self.dashed_pen(argb, width, DashStyleDash);
        unsafe {
            let path = self.round_path(x, y, w, h, r);
            if !path.is_null() {
                let _ = GdipDrawPath(self.graphics, p, path);
                let _ = GdipDeletePath(path);
            }
        }
    }

    pub fn draw_dashed_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, argb: u32, width: f32) {
        let p = self.dashed_pen(argb, width, DashStyleDash);
        unsafe {
            let _ = GdipDrawLine(self.graphics, p, x1, y1, x2, y2);
        }
    }

    /// A plain polyline with rounded joins, for routed connectors.
    pub fn draw_polyline(&mut self, pts: &[(f32, f32)], argb: u32, width: f32) {
        if pts.len() < 2 {
            return;
        }
        self.point_buf.clear();
        self.point_buf
            .extend(pts.iter().map(|&(x, y)| PointF { X: x, Y: y }));
        let p = self.pen(argb, width);
        unsafe {
            let _ = GdipDrawLines(
                self.graphics,
                p,
                self.point_buf.as_ptr(),
                self.point_buf.len() as i32,
            );
        }
    }

    pub fn draw_text_aligned(
        &mut self,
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
    ) {
        self.text(x, y, w, h, text, size, color, alpha, bold, align, false);
    }

    /// Draw one of the fixed serif strings from the embedded display subset.
    pub fn draw_display_text(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        text: &str,
        size: f32,
        color: Rgb,
        alpha: u8,
        align: i32,
    ) {
        self.text(x, y, w, h, text, size, color, alpha, false, align, true);
    }

    fn text(
        &mut self,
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
        display: bool,
    ) {
        if text.is_empty() || w <= 1.0 || h <= 1.0 {
            return;
        }
        // Text is always laid out in device pixels: the glyph size follows the window scale
        // instead of being stretched by the world transform, which keeps stems crisp.
        let s = self.scale;
        let entered = self.enter_device_space();
        let font = self.font(size * s, bold, display);
        if font.is_null() {
            self.leave_device_space(entered);
            return;
        }
        let fmt = match align {
            1 => self.format_center,
            2 => self.format_right,
            _ => self.format_left,
        };
        let b = self.brush(color.argb(alpha));
        self.text_buf.clear();
        self.text_buf.extend(text.encode_utf16());
        let rect = RectF {
            X: x * s,
            Y: y * s,
            Width: w * s,
            Height: h * s,
        };
        unsafe {
            let _ = GdipDrawString(
                self.graphics,
                PCWSTR(self.text_buf.as_ptr()),
                self.text_buf.len() as i32,
                font,
                &rect,
                fmt,
                b as *const GpBrush,
            );
        }
        self.leave_device_space(entered);
    }

    pub fn measure_text(&mut self, text: &str, size: f32, bold: bool) -> f32 {
        self.measure(text, size, bold, false)
    }

    pub fn measure_display_text(&mut self, text: &str, size: f32) -> f32 {
        self.measure(text, size, false, true)
    }

    fn measure(&mut self, text: &str, size: f32, bold: bool, display: bool) -> f32 {
        let s = self.scale;
        let font = self.font(size * s, bold, display);
        if font.is_null() || text.is_empty() {
            return 0.0;
        }
        let entered = self.enter_device_space();
        self.text_buf.clear();
        self.text_buf.extend(text.encode_utf16());
        let rect = RectF {
            X: 0.0,
            Y: 0.0,
            Width: 4096.0,
            Height: 200.0,
        };
        let mut bounds: RectF = unsafe { std::mem::zeroed() };
        let mut fitted = 0i32;
        let mut lines = 0i32;
        unsafe {
            let _ = GdipMeasureString(
                self.graphics,
                PCWSTR(self.text_buf.as_ptr()),
                self.text_buf.len() as i32,
                font,
                &rect,
                self.format_left,
                &mut bounds,
                &mut fitted,
                &mut lines,
            );
        }
        self.leave_device_space(entered);
        bounds.Width / s
    }

    /// Whether GDI+ resolved the embedded serif family (falls back to the UI face otherwise).
    pub fn has_display_family(&self) -> bool {
        !self.display_family.is_null() && !std::ptr::eq(self.display_family, self.family)
    }

    pub fn validate_image_file(path: &Path) -> Result<(), String> {
        let (image, _, _) = load_image_file(path)?;
        unsafe {
            let _ = GdipDisposeImage(image);
        }
        std::result::Result::Ok(())
    }

    pub fn load_background(&mut self, path: &Path) -> Result<(), String> {
        let (image, w, h) = load_image_file(path)?;
        unsafe {
            if !self.bg_image.is_null() {
                let _ = GdipDisposeImage(self.bg_image);
            }
        }
        self.bg_image = image;
        self.bg_w = w;
        self.bg_h = h;
        std::result::Result::Ok(())
    }

    pub fn clear_background(&mut self) {
        unsafe {
            if !self.bg_image.is_null() {
                let _ = GdipDisposeImage(self.bg_image);
            }
        }
        self.bg_image = std::ptr::null_mut();
        self.bg_w = 0;
        self.bg_h = 0;
    }

    pub fn has_background(&self) -> bool {
        !self.bg_image.is_null()
    }

    /// Draw the image with aspect-preserving cover crop into the viewport rectangle.
    pub fn draw_background(&self, x: f32, y: f32, w: f32, h: f32) {
        if self.bg_image.is_null() || self.graphics.is_null() || w <= 0.0 || h <= 0.0 {
            return;
        }
        let iw = self.bg_w as f32;
        let ih = self.bg_h as f32;
        let img_ar = iw / ih;
        let dst_ar = w / h;
        let (sx, sy, sw, sh) = if img_ar > dst_ar {
            let sw = ih * dst_ar;
            ((iw - sw) * 0.5, 0.0, sw, ih)
        } else {
            let sh = iw / dst_ar;
            (0.0, (ih - sh) * 0.5, iw, sh)
        };
        unsafe {
            let _ = GdipDrawImageRectRect(
                self.graphics,
                self.bg_image,
                x,
                y,
                w,
                h,
                sx,
                sy,
                sw,
                sh,
                UnitPixel,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
            );
        }
    }
}

impl Drop for GdiPlus {
    fn drop(&mut self) {
        unsafe {
            self.end();
            if !self.bg_image.is_null() {
                let _ = GdipDisposeImage(self.bg_image);
                self.bg_image = std::ptr::null_mut();
            }
            for (_, f) in self.fonts.drain() {
                let _ = GdipDeleteFont(f);
            }
            for (_, b) in self.brushes.drain() {
                let _ = GdipDeleteBrush(b as *mut GpBrush);
            }
            for (_, p) in self.pens.drain() {
                let _ = GdipDeletePen(p);
            }
            for (_, p) in self.dashed_pens.drain() {
                let _ = GdipDeletePen(p);
            }
            if let Some(grain) = self.grain.take() {
                let _ = GdipDeleteBrush(grain.brush as *mut GpBrush);
            }
            if let Some(grain) = self.paper_grain.take() {
                let _ = GdipDeleteBrush(grain.brush as *mut GpBrush);
            }
            if !self.format_left.is_null() {
                let _ = GdipDeleteStringFormat(self.format_left);
            }
            if !self.format_center.is_null() {
                let _ = GdipDeleteStringFormat(self.format_center);
            }
            if !self.format_right.is_null() {
                let _ = GdipDeleteStringFormat(self.format_right);
            }
            if !self.family.is_null() {
                let _ = GdipDeleteFontFamily(self.family);
            }
            if !self.display_family.is_null() && !std::ptr::eq(self.display_family, self.family) {
                let _ = GdipDeleteFontFamily(self.display_family);
            }
            if !self.font_collection.is_null() {
                let _ = GdipDeletePrivateFontCollection(&mut self.font_collection);
            }
            if self.token != 0 {
                GdiplusShutdown(self.token);
            }
        }
    }
}

pub fn raw_handle<T>(p: *mut T) -> *mut c_void {
    p as *mut c_void
}

#[cfg(test)]
mod tests {
    use super::*;
    use theme::{type_scale, WARM};
    use windows::Win32::Graphics::Gdi::GetPixel;

    fn pixel(hdc: HDC, x: i32, y: i32) -> (i32, i32, i32) {
        let c = unsafe { GetPixel(hdc, x, y) }.0;
        (
            (c & 0xff) as i32,
            ((c >> 8) & 0xff) as i32,
            ((c >> 16) & 0xff) as i32,
        )
    }

    fn spread(p: (i32, i32, i32)) -> i32 {
        let [r, g, b] = [p.0, p.1, p.2];
        [r, g, b].iter().max().unwrap() - [r, g, b].iter().min().unwrap()
    }

    #[test]
    fn embedded_serif_is_available_to_gdi_plus() {
        let g = GdiPlus::new().expect("GDI+ starts");
        assert!(
            g.has_display_family(),
            "the embedded serif family was not resolved"
        );
    }

    #[test]
    fn text_is_drawn_with_subpixel_stems() {
        let mut g = GdiPlus::new().unwrap();
        let back = BackBuffer::new(320, 160).unwrap();
        g.begin(back.dc);
        g.clear(WARM.paper);
        g.draw_text_aligned(
            8.0,
            8.0,
            300.0,
            40.0,
            "木笺 文件夹 Woodnote 128",
            type_scale::BODY,
            WARM.ink,
            255,
            false,
            0,
        );
        let (mut fringes, mut inked) = (0usize, 0usize);
        for y in 8..48 {
            for x in 8..308 {
                let p = pixel(back.dc, x, y);
                if spread(p) > 48 {
                    fringes += 1;
                }
                if p.0 < 128 {
                    inked += 1;
                }
            }
        }
        g.end();
        assert!(inked > 200, "no text was drawn: {inked}");
        assert!(
            fringes > 20,
            "text is not rendered with subpixel stems: {fringes}"
        );
    }

    #[test]
    fn display_serif_draws_other_glyphs_than_the_ui_face() {
        let mut g = GdiPlus::new().unwrap();
        let back = BackBuffer::new(200, 120).unwrap();
        g.begin(back.dc);
        g.clear(WARM.paper);
        g.draw_text_aligned(
            10.0, 10.0, 160.0, 44.0, "木笺", 22.0, WARM.ink, 255, false, 0,
        );
        g.draw_display_text(10.0, 64.0, 160.0, 44.0, "木笺", 22.0, WARM.ink, 255, 0);
        let ink = |top: i32| -> i32 {
            (64..112)
                .map(|y| {
                    (10..170)
                        .map(|x| 255 - pixel(back.dc, x, y + top - 64).0)
                        .sum::<i32>()
                })
                .sum()
        };
        let (ui, serif) = (ink(10), ink(64));
        g.end();
        assert!(
            ui > 2000 && serif > 2000,
            "nothing drawn: ui={ui} serif={serif}"
        );
        let difference = (ui - serif).abs() as f32 / ui.max(serif) as f32;
        assert!(
            difference > 0.03,
            "display text looks identical to the UI face: {difference:.3}"
        );
    }

    #[test]
    fn grain_and_soft_shadow_stay_subtle() {
        let mut g = GdiPlus::new().unwrap();
        let back = BackBuffer::new(320, 200).unwrap();
        g.begin(back.dc);
        g.clear(WARM.paper);
        g.draw_grain(0.0, 0.0, 320.0, 200.0);
        let paper = WARM.paper;
        let (mut changed, mut strongest) = (0usize, 0i32);
        for y in 0..200 {
            for x in 0..320 {
                let p = pixel(back.dc, x, y);
                let delta = (p.0 - paper.0 as i32)
                    .abs()
                    .max((p.1 - paper.1 as i32).abs());
                if delta >= 1 {
                    changed += 1;
                }
                strongest = strongest.max(delta);
            }
        }
        assert!(changed > 2000, "the desk grain is invisible: {changed}");
        assert!(strongest <= 40, "the desk grain is too strong: {strongest}");

        g.shadow(100.0, 60.0, 120.0, 60.0, Elevation::Slip);
        let under = pixel(back.dc, 160, 125);
        let far = pixel(back.dc, 20, 20);
        g.end();
        assert!(
            (paper.0 as i32 - under.0) >= 3,
            "no shadow below the card: {under:?}"
        );
        assert!(
            (paper.0 as i32 - far.0).abs() <= 40,
            "shadow leaks far from the card: {far:?}"
        );
    }
}
