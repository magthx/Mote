//! Drawing: Direct2D + DirectWrite into a 32-bit premultiplied bitmap that a layered window displays.
//! Software rendering on purpose: no GPU resources, no always-on swap chain, nothing running between draws.

use crate::config::{Align, WKind};
use crate::measure::Month;
use windows::core::{w, Interface, HSTRING};
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, D2D1_ELLIPSE, ID2D1DCRenderTarget, ID2D1Factory, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory5, IDWriteFontCollection, IDWriteFontCollection1, IDWriteTextFormat, IDWriteTextLayout1, DWRITE_MEASURING_MODE_NATURAL, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};

pub struct Gfx {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    /// Fonts shipped inside the exe (SIL OFL, see assets/).
    bundled: Option<IDWriteFontCollection1>,
}

impl Gfx {
    pub fn new() -> windows::core::Result<Gfx> {
        unsafe {
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Gfx {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                bundled: bundled_fonts(&dw).ok(), // older than Windows 10 1703: system fonts only
                dw,
            })
        }
    }

    /// The bundled collection if it has `family`, otherwise None (= system fonts).
    fn collection(&self, family: &HSTRING) -> Option<&IDWriteFontCollection> {
        let found = self.bundled.as_ref().filter(|c| {
            let (mut index, mut exists) = (0, Default::default());
            unsafe { c.FindFamilyName(family, &mut index, &mut exists).is_ok() && exists.as_bool() }
        });
        found.map(|c| &**c)
    }
}

fn bundled_fonts(dw: &IDWriteFactory) -> windows::core::Result<IDWriteFontCollection1> {
    static FONT: &[u8] = include_bytes!("../assets/JuliusSansOne-Regular.ttf");
    unsafe {
        let f: IDWriteFactory5 = dw.cast()?;
        let loader = f.CreateInMemoryFontFileLoader()?;
        f.RegisterFontFileLoader(&loader)?;
        let file = loader.CreateInMemoryFontFileReference(&f, FONT.as_ptr().cast(), FONT.len() as u32, None)?;
        let builder = f.CreateFontSetBuilder()?;
        builder.AddFontFile(&file)?;
        f.CreateFontCollectionFromFontSet(&builder.CreateFontSet()?)
    }
}

/// Everything needed to draw one widget, already scaled to device pixels.
pub struct Spec<'a> {
    pub kind: WKind,
    pub text: &'a str,
    pub ratio: f64,
    pub font: &'a str,
    pub size: f32,
    pub weight: u32,
    pub color: [f32; 4],
    pub align: Align,
    pub spacing: f32,
    pub shadow: bool,
    pub track: [f32; 4],
    pub radius: f32,
    pub accent: [f32; 4],
    pub month: Option<&'a Month>,
}

pub struct Surface {
    pub hdc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    rt: ID2D1DCRenderTarget,
    pub w: i32,
    pub h: i32,
}

impl Surface {
    pub fn new(gfx: &Gfx, w: i32, h: i32) -> windows::core::Result<Surface> {
        unsafe {
            let hdc = CreateCompatibleDC(None);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old = SelectObject(hdc, bmp.into());
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = gfx.d2d.CreateDCRenderTarget(&props)?;
            Ok(Surface { hdc, bmp, old, rt, w, h })
        }
    }

    pub fn draw(&self, gfx: &Gfx, s: &Spec) -> windows::core::Result<()> {
        unsafe {
            let rt = &self.rt;
            rt.BindDC(self.hdc, &RECT { left: 0, top: 0, right: self.w, bottom: self.h })?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            let col = |c: [f32; 4]| D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] };
            let brush = rt.CreateSolidColorBrush(&col(s.color), None)?;
            let (w, h) = (self.w as f32, self.h as f32);

            match s.kind {
                WKind::Bar => {
                    let r = s.radius.min(h / 2.0);
                    let round = |right: f32| D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: 0.0, top: 0.0, right, bottom: h },
                        radiusX: r,
                        radiusY: r,
                    };
                    brush.SetColor(&col(s.track));
                    rt.FillRoundedRectangle(&round(w), &brush);
                    brush.SetColor(&col(s.color));
                    let fill = (w * s.ratio.clamp(0.0, 1.0) as f32).max(0.0);
                    if fill > 0.5 {
                        rt.FillRoundedRectangle(&round(fill), &brush);
                    }
                }
                WKind::Calendar => {
                    let Some(m) = s.month else { return rt.EndDraw(None, None) };
                    // Title takes two rows, then the weekday names and up to six weeks.
                    let (cw, ch) = (w / 7.0, h / 9.0);
                    let format = |family: &str, size: f32| -> windows::core::Result<_> {
                        let family = HSTRING::from(family);
                        let f = gfx.dw.CreateTextFormat(
                            &family,
                            gfx.collection(&family),
                            DWRITE_FONT_WEIGHT(s.weight as i32),
                            DWRITE_FONT_STYLE_NORMAL,
                            DWRITE_FONT_STRETCH_NORMAL,
                            size,
                            w!(""),
                        )?;
                        f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                        Ok(f)
                    };
                    let body = format(s.font, s.size)?;
                    let title = format("Julius Sans One", s.size * 2.4)?;
                    let text = |t: &str, f: &IDWriteTextFormat, left: f32, top: f32, width: f32, height: f32, color: [f32; 4]| {
                        let t: Vec<u16> = t.encode_utf16().collect();
                        let at = |o: f32| D2D_RECT_F { left: left + o, top: top + o, right: left + width + o, bottom: top + height + o };
                        let draw = |r: D2D_RECT_F| rt.DrawText(&t, f, &r, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                        if s.shadow {
                            brush.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.5 * color[3] });
                            draw(at(1.0));
                        }
                        brush.SetColor(&col(color));
                        draw(at(0.0));
                    };
                    let dim = [s.color[0], s.color[1], s.color[2], s.color[3] * 0.65];
                    text(&m.title, &title, 0.0, 0.0, w, ch * 2.0, s.accent);
                    for (i, name) in m.weekdays.iter().enumerate() {
                        text(name, &body, i as f32 * cw, ch * 2.0, cw, ch, dim);
                    }
                    for day in 1..=m.len {
                        let cell = m.offset + day - 1;
                        let (x, y) = ((cell % 7) as f32 * cw, (3 + cell / 7) as f32 * ch);
                        if day == m.today {
                            brush.SetColor(&col(s.accent));
                            let radius = cw.min(ch) / 2.0 - 0.5;
                            let center = Vector2 { x: x + cw / 2.0, y: y + ch / 2.0 };
                            rt.DrawEllipse(&D2D1_ELLIPSE { point: center, radiusX: radius, radiusY: radius }, &brush, (s.size / 10.0).max(1.0), None);
                        }
                        text(&day.to_string(), &body, x, y, cw, ch, s.color);
                    }
                }
                WKind::Text => {
                    let wide: Vec<u16> = s.text.encode_utf16().collect();
                    let family = HSTRING::from(s.font);
                    let fmt = gfx.dw.CreateTextFormat(
                        &family,
                        gfx.collection(&family),
                        DWRITE_FONT_WEIGHT(s.weight as i32),
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        s.size,
                        w!(""),
                    )?;
                    fmt.SetTextAlignment(match s.align {
                        Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                        Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                        Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
                    })?;
                    fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                    fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                    let layout = gfx.dw.CreateTextLayout(&wide, &fmt, w, h)?;
                    if s.spacing != 0.0 {
                        let l1: IDWriteTextLayout1 = layout.cast()?;
                        let all = DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 };
                        // Split the spacing so it never leaves a gap on the aligned edge (keeps text truly centered).
                        let (before, after) = match s.align {
                            Align::Left => (0.0, s.spacing),
                            Align::Center => (s.spacing / 2.0, s.spacing / 2.0),
                            Align::Right => (s.spacing, 0.0),
                        };
                        l1.SetCharacterSpacing(before, after, 0.0, all)?;
                    }
                    if s.shadow {
                        // Soft halo: eight faint copies around the text, biased downwards.
                        // Keeps the text readable on both light and dark wallpapers.
                        brush.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: if s.size > 100.0 { 0.07 } else { 0.16 } * s.color[3] });
                        let d = (s.size / 60.0).clamp(1.0, 1.75);
                        for (dx, dy) in [(-1.0, -0.5), (0.0, -1.0), (1.0, -0.5), (-1.0, 0.5), (1.0, 0.5), (-1.0, 1.5), (0.0, 2.0), (1.0, 1.5)] {
                            rt.DrawTextLayout(
                                Vector2 { x: dx * d, y: dy * d },
                                &layout,
                                &brush,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                            );
                        }
                        brush.SetColor(&col(s.color));
                    }
                    rt.DrawTextLayout(Vector2 { x: 0.0, y: 0.0 }, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
            }
            rt.EndDraw(None, None)
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.hdc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.hdc);
        }
    }
}
