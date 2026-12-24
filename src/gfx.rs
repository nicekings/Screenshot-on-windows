//! Vỏ bọc mỏng quanh GDI (ảnh trong bộ nhớ) và GDI+ (nét vẽ khử răng cưa, chữ).
use crate::geom::{Rect, rect};
use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Khởi động GDI+; giữ nguyên tới khi tiến trình kết thúc.
pub fn init() -> bool {
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        ..Default::default()
    };
    let mut token = 0;
    unsafe { GdiplusStartup(&mut token, &input, null_mut()) == 0 }
}

/// Ảnh 32 bit (0x00RRGGBB) nằm trong bộ nhớ, vẽ được bằng cả GDI lẫn thao tác điểm ảnh.
pub struct Frame {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub w: i32,
    pub h: i32,
}

impl Frame {
    pub fn new(w: i32, h: i32) -> Option<Frame> {
        if w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h; // âm: hàng đầu tiên nằm trên cùng
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let dc = CreateCompatibleDC(null_mut());
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp as _);
            Some(Frame {
                dc,
                bmp,
                old,
                bits: bits as *mut u32,
                w,
                h,
            })
        }
    }

    pub fn area(&self) -> Rect {
        rect(0, 0, self.w, self.h)
    }

    pub fn pixels(&self) -> &[u32] {
        unsafe {
            GdiFlush(); // GDI gom lệnh; phải xả trước khi đọc thẳng bộ nhớ
            std::slice::from_raw_parts(self.bits, (self.w * self.h) as usize)
        }
    }

    pub fn pixels_mut(&mut self) -> &mut [u32] {
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
        }
    }

    pub fn copy_from(&self, src: &Frame, r: Rect) {
        let r = r.intersect(self.area());
        if !r.is_empty() {
            unsafe { BitBlt(self.dc, r.l, r.t, r.w(), r.h(), src.dc, r.l, r.t, SRCCOPY) };
        }
    }

    pub fn painter(&self, clip: Rect) -> Painter {
        Painter::new(self.dc, clip)
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp as _);
            DeleteDC(self.dc);
        }
    }
}

pub const fn opaque(rgb: u32) -> u32 {
    0xFF00_0000 | rgb
}

fn pf(x: f32, y: f32) -> PointF {
    PointF { X: x, Y: y }
}

/// Màu trong Painter là ARGB.
pub struct Painter {
    g: *mut GpGraphics,
}

impl Painter {
    fn new(dc: HDC, clip: Rect) -> Painter {
        let mut g = null_mut();
        unsafe {
            GdipCreateFromHDC(dc, &mut g);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
        }
        let p = Painter { g };
        p.clip(clip);
        p
    }

    pub fn clip(&self, r: Rect) {
        let (w, h) = (r.w().max(0), r.h().max(0));
        unsafe { GdipSetClipRectI(self.g, r.l, r.t, w, h, CombineModeReplace) };
    }

    fn with_pen(&self, argb: u32, width: f32, round: bool, f: impl FnOnce(*mut GpPen)) {
        let mut pen = null_mut();
        unsafe {
            GdipCreatePen1(argb, width, UnitPixel, &mut pen);
            if round {
                GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
                GdipSetPenLineJoin(pen, LineJoinRound);
            }
            f(pen);
            GdipDeletePen(pen);
        }
    }

    fn with_brush(&self, argb: u32, f: impl FnOnce(*mut GpBrush)) {
        let mut brush = null_mut();
        unsafe {
            GdipCreateSolidFill(argb, &mut brush);
            f(brush as _);
            GdipDeleteBrush(brush as _);
        }
    }

    pub fn polyline(&self, pts: &[(f32, f32)], argb: u32, width: f32) {
        // GDI+ không vẽ gì khi các điểm trùng nhau; nhích nhẹ để có một chấm tròn.
        let mut v: Vec<PointF> = pts.iter().map(|p| pf(p.0, p.1)).collect();
        if v.iter().all(|p| p.X == v[0].X && p.Y == v[0].Y) {
            let Some(p) = v.first() else { return };
            v = vec![pf(p.X, p.Y), pf(p.X + 0.1, p.Y)];
        }
        self.with_pen(argb, width, true, |pen| unsafe {
            GdipDrawLines(self.g, pen, v.as_ptr(), v.len() as i32);
        });
    }

    pub fn polygon(&self, pts: &[(f32, f32)], argb: u32) {
        let v: Vec<PointF> = pts.iter().map(|p| pf(p.0, p.1)).collect();
        self.with_brush(argb, |b| unsafe {
            GdipFillPolygon(self.g, b, v.as_ptr(), v.len() as i32, FillModeWinding);
        });
    }

    pub fn stroke_rect(&self, x: f32, y: f32, w: f32, h: f32, argb: u32, width: f32) {
        self.with_pen(argb, width, false, |pen| unsafe {
            GdipDrawRectangle(self.g, pen, x, y, w, h);
        });
    }

    pub fn fill_rect(&self, r: Rect, argb: u32) {
        // Tắt khử răng cưa để mép khung nằm đúng lưới điểm ảnh.
        self.with_brush(argb, |b| unsafe {
            GdipSetSmoothingMode(self.g, SmoothingModeNone);
            GdipFillRectangle(
                self.g,
                b,
                r.l as f32,
                r.t as f32,
                r.w() as f32,
                r.h() as f32,
            );
            GdipSetSmoothingMode(self.g, SmoothingModeAntiAlias);
        });
    }

    /// Viền `t` điểm nằm ngay bên ngoài `r`.
    pub fn frame_rect(&self, r: Rect, t: i32, argb: u32) {
        let o = r.inflate(t);
        self.fill_rect(rect(o.l, o.t, o.r, r.t), argb);
        self.fill_rect(rect(o.l, r.b, o.r, o.b), argb);
        self.fill_rect(rect(o.l, r.t, r.l, r.b), argb);
        self.fill_rect(rect(r.r, r.t, o.r, r.b), argb);
    }

    pub fn stroke_ellipse(&self, x: f32, y: f32, w: f32, h: f32, argb: u32, width: f32) {
        self.with_pen(argb, width, false, |pen| unsafe {
            GdipDrawEllipse(self.g, pen, x, y, w, h);
        });
    }

    pub fn disc(&self, cx: f32, cy: f32, r: f32, argb: u32) {
        self.with_brush(argb, |b| unsafe {
            GdipFillEllipse(self.g, b, cx - r, cy - r, 2.0 * r, 2.0 * r);
        });
    }

    /// Vẽ chữ nhiều dòng, góc trên trái tại (x, y).
    pub fn text(&self, s: &str, x: f32, y: f32, px: f32, bold: bool, argb: u32) {
        let font = Font::new(px, bold);
        let line_h = font.line_height();
        self.with_brush(argb, |b| {
            for (i, line) in s.split('\n').enumerate() {
                let u = wide(line);
                let r = RectF {
                    X: x,
                    Y: y + i as f32 * line_h,
                    Width: 0.0,
                    Height: 0.0,
                };
                unsafe { GdipDrawString(self.g, u.as_ptr(), -1, font.font, &r, text_format(), b) };
            }
        });
    }

    /// Bề rộng dòng dài nhất và tổng chiều cao.
    pub fn measure(&self, s: &str, px: f32, bold: bool) -> (f32, f32) {
        let font = Font::new(px, bold);
        let mut width = 0f32;
        for line in s.split('\n') {
            let u = wide(line);
            let (all, mut out) = (RectF::default(), RectF::default());
            unsafe {
                GdipMeasureString(
                    self.g,
                    u.as_ptr(),
                    -1,
                    font.font,
                    &all,
                    text_format(),
                    &mut out,
                    null_mut(),
                    null_mut(),
                );
            }
            width = width.max(out.Width);
        }
        (width, font.line_height() * s.split('\n').count() as f32)
    }

    pub fn text_centered(&self, s: &str, cx: f32, cy: f32, px: f32, bold: bool, argb: u32) {
        let (w, h) = self.measure(s, px, bold);
        self.text(s, cx - w / 2.0, cy - h / 2.0, px, bold, argb);
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        unsafe { GdipDeleteGraphics(self.g) };
    }
}

struct Font {
    font: *mut GpFont,
    px: f32,
}

impl Font {
    fn new(px: f32, bold: bool) -> Font {
        let style = if bold {
            FontStyleBold
        } else {
            FontStyleRegular
        };
        let mut font = null_mut();
        unsafe { GdipCreateFont(font_family(), px, style, UnitPixel, &mut font) };
        Font { font, px }
    }
    fn line_height(&self) -> f32 {
        let mut h = 0.0;
        // Đơn vị của font là pixel nên không cần Graphics để quy đổi.
        unsafe { GdipGetFontHeight(self.font, null(), &mut h) };
        if h > 0.0 { h } else { self.px * 1.33 }
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe { GdipDeleteFont(self.font) };
    }
}

fn font_family() -> *mut GpFontFamily {
    thread_local!(static FAMILY: Cell<*mut GpFontFamily> = const { Cell::new(null_mut()) });
    if FAMILY.get().is_null() {
        let mut f = null_mut();
        unsafe {
            for name in ["Segoe UI", "Tahoma"] {
                if GdipCreateFontFamilyFromName(wide(name).as_ptr(), null_mut(), &mut f) == 0 {
                    break;
                }
                f = null_mut();
            }
            if f.is_null() {
                GdipGetGenericFontFamilySansSerif(&mut f);
            }
        }
        FAMILY.set(f);
    }
    FAMILY.get()
}

fn text_format() -> *mut GpStringFormat {
    thread_local!(static FORMAT: Cell<*mut GpStringFormat> = const { Cell::new(null_mut()) });
    if FORMAT.get().is_null() {
        let (mut generic, mut f) = (null_mut(), null_mut());
        unsafe {
            GdipStringFormatGetGenericTypographic(&mut generic);
            GdipCloneStringFormat(generic, &mut f);
            GdipSetStringFormatFlags(
                f,
                StringFormatFlagsNoFitBlackBox
                    | StringFormatFlagsNoClip
                    | StringFormatFlagsNoWrap
                    | StringFormatFlagsMeasureTrailingSpaces,
            );
        }
        FORMAT.set(f);
    }
    FORMAT.get()
}
