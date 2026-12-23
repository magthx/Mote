//! Drawing: Direct2D + DirectWrite into a 32-bit premultiplied bitmap that a layered window displays.
//! Software rendering on purpose: no GPU resources, no always-on swap chain, nothing running between draws.

use crate::config::{self, Align, WKind, WidgetCfg};
use crate::contrast::{self, luminance};
use crate::measure::{Engine, Month};
use windows::core::{w, Interface, HSTRING};
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Foundation::{E_INVALIDARG, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory5, IDWriteFontCollection, IDWriteFontCollection1,
    IDWriteTextFormat, IDWriteTextLayout1, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_RANGE,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};

pub struct Gfx {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    /// Fonts shipped inside the exe (Poppins, OFL).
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
    static FONTS: [&[u8]; 5] = [
        include_bytes!("../assets/Poppins-Thin.ttf"),
        include_bytes!("../assets/GreatVibes-Regular.ttf"),
        include_bytes!("../assets/Poppins-Light.ttf"),
        include_bytes!("../assets/Poppins-Regular.ttf"),
        include_bytes!("../assets/Poppins-SemiBold.ttf"),
    ];
    unsafe {
        let f: IDWriteFactory5 = dw.cast()?;
        let loader = f.CreateInMemoryFontFileLoader()?;
        f.RegisterFontFileLoader(&loader)?;
        let builder = f.CreateFontSetBuilder()?;
        for font in FONTS {
            builder.AddFontFile(&loader.CreateInMemoryFontFileReference(
                &f,
                font.as_ptr().cast(),
                font.len() as u32,
                None,
            )?)?;
        }
        f.CreateFontCollectionFromFontSet(&builder.CreateFontSet()?)
    }
}

/// What a widget currently shows.
pub struct Content {
    text: String,
    ratio: f64,
    month: Option<Month>,
}

impl Content {
    pub fn new(c: &WidgetCfg, engine: &Engine) -> Content {
        let text = match c.kind {
            WKind::Text if c.uppercase => engine.render(&c.text).to_uppercase(),
            WKind::Text => engine.render(&c.text),
            _ => String::new(),
        };
        let bar = c.source.as_deref().filter(|_| c.kind == WKind::Bar);
        Content {
            text,
            ratio: bar.and_then(|s| engine.get(s)).map_or(0.0, |v| v.ratio),
            month: (c.kind == WKind::Calendar).then(|| engine.month()),
        }
    }

    /// Changes whenever the widget needs drawing again.
    pub fn key(&self) -> String {
        let month = self.month.as_ref().map_or((0, ""), |m| (m.today, m.title.as_str()));
        format!("{}\u{1}{:.3}\u{1}{}{}", self.text, self.ratio, month.0, month.1)
    }
}

/// Everything needed to draw one widget, already scaled to device pixels.
struct Spec<'a> {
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
    pub background: Option<[f32; 4]>,
    pub radius: f32,
    pub accent: [f32; 4],
    pub month: Option<&'a Month>,
}

fn halo(ink: [f32; 4], alpha: f32) -> [f32; 4] {
    let v = if luminance(ink[0], ink[1], ink[2]) < 0.2 { 1.0 } else { 0.0 };
    [v, v, v, alpha * ink[3]]
}

/// Largest widget side in pixels: keeps w * h * 4 well inside `i32`.
pub const MAX_SIDE: i32 = 8192;

pub struct Surface {
    pub hdc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    rt: ID2D1DCRenderTarget,
    pub w: i32,
    pub h: i32,
    bits: *const u8,
}

impl Surface {
    pub fn new(gfx: &Gfx, w: i32, h: i32) -> windows::core::Result<Surface> {
        if !(1..=MAX_SIDE).contains(&w) || !(1..=MAX_SIDE).contains(&h) {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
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
            // Everything that can fail comes before the objects that would need freeing.
            let rt = gfx.d2d.CreateDCRenderTarget(&props)?;
            let hdc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bmp = match CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bmp) => bmp,
                Err(e) => {
                    let _ = DeleteDC(hdc);
                    return Err(e);
                }
            };
            let old = SelectObject(hdc, bmp.into());
            Ok(Surface { hdc, bmp, old, rt, w, h, bits: bits.cast() })
        }
    }

    /// Average of `background(x, y)` weighted by how much was drawn on each pixel.
    fn behind(&self, background: &dyn Fn(i32, i32) -> f32) -> f32 {
        let px = self.pixels();
        let (mut sum, mut total) = (0.0, 0.0);
        for y in (0..self.h).step_by(3) {
            for x in (0..self.w).step_by(3) {
                let alpha = px[((y * self.w + x) * 4 + 3) as usize] as f32;
                if alpha > 0.0 {
                    sum += alpha * background(x, y);
                    total += alpha;
                }
            }
        }
        if total > 0.0 {
            sum / total
        } else {
            0.0
        }
    }

    /// Layered windows only receive the mouse where alpha > 0: give empty pixels alpha 1.
    pub fn make_grabbable(&mut self) {
        // SAFETY: same buffer as `pixels`, borrowed mutably through `&mut self`.
        let px = unsafe { std::slice::from_raw_parts_mut(self.bits.cast_mut(), (self.w * self.h * 4) as usize) };
        for p in px.as_chunks_mut::<4>().0 {
            p[3] = p[3].max(1);
        }
    }

    /// Premultiplied BGRA pixels, top row first.
    pub fn pixels(&self) -> &[u8] {
        // SAFETY: the DIB section is w * h 32-bit pixels and lives as long as the surface.
        unsafe { std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize) }
    }

    /// Draws a widget at `scale`. `behind` gives the wallpaper luminance under a pixel.
    pub fn paint(
        &self,
        gfx: &Gfx,
        c: &WidgetCfg,
        scale: f32,
        content: &Content,
        behind: Option<&dyn Fn(i32, i32) -> f32>,
    ) -> windows::core::Result<()> {
        let mut spec = Spec {
            kind: c.kind,
            text: &content.text,
            ratio: content.ratio,
            font: &c.font,
            size: c.size * scale,
            weight: c.weight,
            color: config::color(&c.color),
            align: c.align,
            spacing: c.spacing * scale,
            shadow: c.shadow,
            track: config::color(&c.track),
            background: (!c.background.is_empty()).then(|| config::color(&c.background)),
            radius: c.radius * scale,
            accent: config::color(&c.accent),
            month: content.month.as_ref(),
        };
        self.draw(gfx, &spec)?;
        // A panel already provides the contrast.
        if behind.filter(|_| c.background.is_empty()).is_some_and(|b| contrast::is_bright(self.behind(b))) {
            spec.color = contrast::darken(spec.color);
            spec.accent = contrast::darken(spec.accent);
            spec.track = contrast::darken(spec.track);
            self.draw(gfx, &spec)?;
        }
        Ok(())
    }

    fn draw(&self, gfx: &Gfx, s: &Spec) -> windows::core::Result<()> {
        unsafe {
            let rt = &self.rt;
            rt.BindDC(self.hdc, &RECT { left: 0, top: 0, right: self.w, bottom: self.h })?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            let col = |c: [f32; 4]| D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] };
            let brush = rt.CreateSolidColorBrush(&col(s.color), None)?;
            let (w, h) = (self.w as f32, self.h as f32);

            if let Some(bg) = s.background {
                brush.SetColor(&col(bg));
                let rect = D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h };
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: s.radius, radiusY: s.radius }, &brush);
                brush.SetColor(&col(s.color));
            }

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
                    let title = format("Poppins", s.size * 2.4)?;
                    let text = |t: &str,
                                f: &IDWriteTextFormat,
                                left: f32,
                                top: f32,
                                width: f32,
                                height: f32,
                                color: [f32; 4]| {
                        let t: Vec<u16> = t.encode_utf16().collect();
                        let at = |o: f32| D2D_RECT_F {
                            left: left + o,
                            top: top + o,
                            right: left + width + o,
                            bottom: top + height + o,
                        };
                        let draw = |r: D2D_RECT_F| {
                            rt.DrawText(&t, f, &r, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL)
                        };
                        if s.shadow {
                            brush.SetColor(&col(halo(color, 0.5)));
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
                            rt.DrawEllipse(
                                &D2D1_ELLIPSE { point: center, radiusX: radius, radiusY: radius },
                                &brush,
                                (s.size / 10.0).max(1.0),
                                None,
                            );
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
                        brush.SetColor(&col(halo(s.color, if s.size > 100.0 { 0.04 } else { 0.08 })));
                        let d = (s.size / 60.0).clamp(1.0, 1.75);
                        for (dx, dy) in [
                            (-1.0, -0.5),
                            (0.0, -1.0),
                            (1.0, -0.5),
                            (-1.0, 0.5),
                            (1.0, 0.5),
                            (-1.0, 1.5),
                            (0.0, 2.0),
                            (1.0, 1.5),
                        ] {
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
