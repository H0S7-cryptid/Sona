use std::ptr::null_mut;
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{HWND, POINT, SIZE},
        Graphics::{Gdi::*, GdiPlus::*},
        UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA},
    },
};

pub struct Graphics(usize);

impl Graphics {
    pub fn start() -> Option<Self> {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        let mut token = 0;
        (unsafe { GdiplusStartup(&mut token, &input, null_mut()) } == Ok).then(|| Self(token))
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.0) }
    }
}

// A top-down, premultiplied BGRA surface shared by GDI+ and UpdateLayeredWindow.
pub struct Canvas {
    bitmap: HBITMAP,
    bits: *mut std::ffi::c_void,
    image: *mut GpBitmap,
    gfx: *mut GpGraphics,
    pub size: SIZE,
}

impl Canvas {
    pub fn new(width: i32, height: i32, scale: f32) -> Option<Self> {
        let size = SIZE {
            cx: (width as f32 * scale).round() as i32,
            cy: (height as f32 * scale).round() as i32,
        };
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = size.cx;
        info.bmiHeader.biHeight = -size.cy;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        unsafe {
            let bitmap =
                CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                return None;
            }
            let mut canvas = Self {
                bitmap,
                bits,
                image: null_mut(),
                gfx: null_mut(),
                size,
            };
            const PARGB: i32 =
                (11 | (32 << 8) | PixelFormatGDI | PixelFormatAlpha | PixelFormatPAlpha) as i32;
            if GdipCreateBitmapFromScan0(
                size.cx,
                size.cy,
                size.cx * 4,
                PARGB,
                bits.cast(),
                &mut canvas.image,
            ) != Ok
                || GdipGetImageGraphicsContext(canvas.image.cast(), &mut canvas.gfx) != Ok
            {
                return None;
            }
            GdipSetSmoothingMode(canvas.gfx, SmoothingModeAntiAlias8x8);
            GdipSetPixelOffsetMode(canvas.gfx, PixelOffsetModeHalf);
            GdipSetTextRenderingHint(canvas.gfx, TextRenderingHintAntiAliasGridFit);
            GdipScaleWorldTransform(canvas.gfx, scale, scale, MatrixOrderPrepend);
            Some(canvas)
        }
    }

    pub fn data(&self) -> *const std::ffi::c_void {
        unsafe {
            GdipFlush(self.gfx, FlushIntentionSync);
        }
        self.bits.cast_const()
    }

    pub fn present(&self, window: HWND, position: POINT) {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let old = SelectObject(dc, self.bitmap);
            UpdateLayeredWindow(
                window,
                null_mut(),
                &position,
                &self.size,
                dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            );
            SelectObject(dc, old);
            DeleteDC(dc);
        }
    }

    pub fn offset(&self, x: f32, y: f32) {
        unsafe {
            GdipTranslateWorldTransform(self.gfx, x, y, MatrixOrderPrepend);
        }
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: u32) {
        unsafe {
            let mut brush = null_mut();
            GdipCreateSolidFill(color, &mut brush);
            let d = radius * 2.0;
            if d <= 0.0 {
                GdipFillRectangle(self.gfx, brush.cast(), x, y, w, h);
            } else if d == w && d == h {
                GdipFillEllipse(self.gfx, brush.cast(), x, y, w, h);
            } else {
                let path = Self::rounded_path(x, y, w, h, d);
                GdipFillPath(self.gfx, brush.cast(), path);
                GdipDeletePath(path);
            }
            GdipDeleteBrush(brush.cast());
        }
    }

    unsafe fn rounded_path(x: f32, y: f32, w: f32, h: f32, d: f32) -> *mut GpPath {
        let mut path = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        path
    }

    pub fn outline(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: u32) {
        unsafe {
            let path = Self::rounded_path(x, y, w, h, radius * 2.0);
            let mut pen = null_mut();
            GdipCreatePen1(color, 1.8, UnitPixel, &mut pen);
            GdipDrawPath(self.gfx, pen, path);
            GdipDeletePen(pen);
            GdipDeletePath(path);
        }
    }

    // The face is lit from above, with a second, diagonal reflection along its rim.
    pub fn lens(&self, bounds: (f32, f32, f32, f32, f32), colors: [u32; 3]) {
        let (x, y, w, h, r) = bounds;
        unsafe {
            let path = Self::rounded_path(x, y, w, h, r * 2.0);
            let mut brush = null_mut();
            let top = PointF { X: x, Y: y };
            GdipCreateLineBrush(
                &top,
                &PointF { X: x, Y: y + h },
                colors[0],
                colors[2],
                WrapModeTileFlipXY,
                &mut brush,
            );
            GdipSetLinePresetBlend(brush, colors.as_ptr(), [0.0, 0.42, 1.0].as_ptr(), 3);
            GdipFillPath(self.gfx, brush.cast(), path);
            GdipDeleteBrush(brush.cast());

            let rim = [0xb8ffffff, 0x48ffffff, 0x14ffffff, 0x38ffffff, 0x85ffffff];
            GdipCreateLineBrush(
                &top,
                &PointF { X: x + w, Y: y + h },
                rim[0],
                rim[4],
                WrapModeTileFlipXY,
                &mut brush,
            );
            GdipSetLinePresetBlend(brush, rim.as_ptr(), [0.0, 0.2, 0.54, 0.84, 1.0].as_ptr(), 5);
            let mut pen = null_mut();
            GdipCreatePen2(brush.cast(), 0.9, UnitPixel, &mut pen);
            GdipDrawPath(self.gfx, pen, path);
            GdipDeletePen(pen);
            GdipDeleteBrush(brush.cast());
            GdipDeletePath(path);
        }
    }

    pub fn glow(
        &self,
        bounds: (f32, f32, f32, f32, f32),
        center: (f32, f32),
        radius: f32,
        color: u32,
    ) {
        let (x, y, w, h, r) = bounds;
        unsafe {
            let clip = Self::rounded_path(x, y, w, h, r * 2.0);
            GdipSetClipPath(self.gfx, clip, CombineModeReplace);
            let mut circle = null_mut();
            GdipCreatePath(FillModeAlternate, &mut circle);
            GdipAddPathEllipse(
                circle,
                center.0 - radius,
                center.1 - radius,
                radius * 2.0,
                radius * 2.0,
            );
            let mut gradient = null_mut();
            GdipCreatePathGradientFromPath(circle, &mut gradient);
            GdipSetPathGradientCenterColor(gradient, color);
            let edge = color & 0x00ffffff;
            let mut count = 1;
            GdipSetPathGradientSurroundColorsWithCount(gradient, &edge, &mut count);
            GdipFillPath(self.gfx, gradient.cast(), circle);
            GdipResetClip(self.gfx);
            GdipDeleteBrush(gradient.cast());
            GdipDeletePath(circle);
            GdipDeletePath(clip);
        }
    }

    pub fn line(&self, a: (f32, f32), b: (f32, f32), width: f32, color: u32) {
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(color, width, UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapFlat);
            GdipDrawLine(self.gfx, pen, a.0, a.1, b.0, b.1);
            GdipDeletePen(pen);
        }
    }

    pub fn arc(&self, center: (f32, f32), r: f32, angles: (f32, f32), width: f32, color: u32) {
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(color, width, UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapFlat);
            GdipDrawArc(
                self.gfx,
                pen,
                center.0 - r,
                center.1 - r,
                r * 2.0,
                r * 2.0,
                angles.0,
                angles.1,
            );
            GdipDeletePen(pen);
        }
    }

    pub fn moon(&self, x: f32, y: f32, radius: f32, half: bool, color: u32) {
        unsafe {
            let mut brush = null_mut();
            GdipCreateSolidFill(color, &mut brush);
            let d = radius * 2.0;
            if half {
                GdipFillPie(
                    self.gfx,
                    brush.cast(),
                    x - radius,
                    y - radius,
                    d,
                    d,
                    -90.0,
                    180.0,
                );
            } else {
                // Subtract the cutout so the glass stays visible through the crescent.
                let mut cutout = null_mut();
                GdipCreatePath(FillModeAlternate, &mut cutout);
                GdipAddPathEllipse(cutout, x - 3.5, y - 9.5, 12.0, 12.0);
                GdipSetClipPath(self.gfx, cutout, CombineModeExclude);
                GdipFillEllipse(self.gfx, brush.cast(), x - radius, y - radius, d, d);
                GdipResetClip(self.gfx);
                GdipDeletePath(cutout);
            }
            GdipDeleteBrush(brush.cast());
        }
    }

    pub fn text(&self, value: &str, x: f32, y: f32, size: f32, bold: bool, color: u32) {
        self.draw_text(
            value,
            (x - 300.0, y),
            size,
            bold,
            color,
            StringAlignmentCenter,
        );
    }

    pub fn label(&self, value: &str, x: f32, y: f32, size: f32, bold: bool, color: u32) {
        self.draw_text(
            value,
            (x - size / 6.0, y),
            size,
            bold,
            color,
            StringAlignmentNear,
        );
    }

    fn draw_text(
        &self,
        value: &str,
        origin: (f32, f32),
        size: f32,
        bold: bool,
        color: u32,
        align: StringAlignment,
    ) {
        let name = if bold {
            w!("Segoe UI Semibold")
        } else {
            w!("Segoe UI")
        };
        let text: Vec<_> = value.encode_utf16().collect();
        let rect = RectF {
            X: origin.0,
            Y: origin.1 - 32.0,
            Width: 600.0,
            Height: 64.0,
        };
        unsafe {
            let mut family = null_mut();
            let mut font = null_mut();
            let mut format = null_mut();
            let mut brush = null_mut();
            GdipCreateFontFamilyFromName(name, null_mut(), &mut family);
            GdipCreateFont(family, size, FontStyleRegular, UnitPixel, &mut font);
            GdipCreateStringFormat(
                StringFormatFlagsNoWrap | StringFormatFlagsNoClip,
                0,
                &mut format,
            );
            GdipSetStringFormatAlign(format, align);
            GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            GdipCreateSolidFill(color, &mut brush);
            GdipDrawString(
                self.gfx,
                text.as_ptr(),
                text.len() as i32,
                font,
                &rect,
                format,
                brush.cast(),
            );
            GdipDeleteBrush(brush.cast());
            GdipDeleteStringFormat(format);
            GdipDeleteFont(font);
            GdipDeleteFontFamily(family);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if !self.gfx.is_null() {
                GdipDeleteGraphics(self.gfx);
            }
            if !self.image.is_null() {
                GdipDisposeImage(self.image.cast());
            }
            DeleteObject(self.bitmap);
        }
    }
}
