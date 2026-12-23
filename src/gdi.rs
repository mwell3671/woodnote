//! Thin safe-ish wrapper over the flat GDI+ API used by the themed native renderer.
#![allow(dead_code)]
use std::collections::HashMap;
use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, SelectObject,
    HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows::Win32::Graphics::GdiPlus::*;

use softquick::ui::theme::Rgb;

pub struct GdiPlus {
    token: usize,
    pub family: *mut GpFontFamily,
    format_left: *mut GpStringFormat,
    format_center: *mut GpStringFormat,
    format_right: *mut GpStringFormat,
    fonts: HashMap<(u32, u8), *mut GpFont>,
    brushes: HashMap<u32, *mut GpSolidFill>,
    pens: HashMap<(u32, u32), *mut GpPen>,
    pub graphics: *mut GpGraphics,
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
            let name: Vec<u16> = "Microsoft YaHei UI"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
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
            Some(Self {
                token,
                family,
                format_left: f[0],
                format_center: f[1],
                format_right: f[2],
                fonts: HashMap::new(),
                brushes: HashMap::new(),
                pens: HashMap::new(),
                graphics: std::ptr::null_mut(),
            })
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
                    let _ = GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
                    let _ = GdipSetTextContrast(g, 4);
                }
            }
        }
    }

    /// Render into a logical layout coordinate system stretched uniformly to physical pixels.
    /// Reset first because the same GDI+ graphics can survive back-buffer replacements.
    pub fn set_world_scale(&mut self, scale: f32) {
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

    fn font(&mut self, size: f32, bold: bool) -> *mut GpFont {
        // Quantise so inertial zooming never creates an unbounded font cache.
        let size = (size * 2.0).round() / 2.0;
        let key = (size.to_bits(), if bold { 1 } else { 0 });
        if let Some(&f) = self.fonts.get(&key) {
            return f;
        }
        unsafe {
            let mut font: *mut GpFont = std::ptr::null_mut();
            let style = if bold { 1 } else { 0 };
            GdipCreateFont(self.family, size, style, UnitPixel, &mut font);
            self.fonts.insert(key, font);
            font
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
        let mut cur = pts.to_vec();
        for _ in 0..3 {
            let mut next = Vec::with_capacity(cur.len() * 2);
            next.push(cur[0]);
            for w in cur.windows(2) {
                let (a, b) = (w[0], w[1]);
                next.push((a.0 * 0.75 + b.0 * 0.25, a.1 * 0.75 + b.1 * 0.25));
                next.push((a.0 * 0.25 + b.0 * 0.75, a.1 * 0.25 + b.1 * 0.75));
            }
            next.push(*cur.last().unwrap());
            cur = next;
        }
        let pf: Vec<PointF> = cur.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
        let p = self.pen(argb, width);
        unsafe {
            let _ = GdipDrawLines(self.graphics, p, pf.as_ptr(), pf.len() as i32);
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
        if text.is_empty() || w <= 1.0 || h <= 1.0 {
            return;
        }
        let font = self.font(size, bold);
        if font.is_null() {
            return;
        }
        let fmt = match align {
            1 => self.format_center,
            2 => self.format_right,
            _ => self.format_left,
        };
        let b = self.brush(color.argb(alpha));
        let units: Vec<u16> = text.encode_utf16().collect();
        let rect = RectF {
            X: x,
            Y: y,
            Width: w,
            Height: h,
        };
        unsafe {
            let _ = GdipDrawString(
                self.graphics,
                PCWSTR(units.as_ptr()),
                units.len() as i32,
                font,
                &rect,
                fmt,
                b as *const GpBrush,
            );
        }
    }

    pub fn measure_text(&mut self, text: &str, size: f32, bold: bool) -> f32 {
        let font = self.font(size, bold);
        if font.is_null() || text.is_empty() {
            return 0.0;
        }
        let units: Vec<u16> = text.encode_utf16().collect();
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
                PCWSTR(units.as_ptr()),
                units.len() as i32,
                font,
                &rect,
                self.format_left,
                &mut bounds,
                &mut fitted,
                &mut lines,
            );
        }
        bounds.Width
    }
}

impl Drop for GdiPlus {
    fn drop(&mut self) {
        unsafe {
            self.end();
            for (_, f) in self.fonts.drain() {
                let _ = GdipDeleteFont(f);
            }
            for (_, b) in self.brushes.drain() {
                let _ = GdipDeleteBrush(b as *mut GpBrush);
            }
            for (_, p) in self.pens.drain() {
                let _ = GdipDeletePen(p);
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
            if self.token != 0 {
                GdiplusShutdown(self.token);
            }
        }
    }
}

pub fn raw_handle<T>(p: *mut T) -> *mut c_void {
    p as *mut c_void
}
