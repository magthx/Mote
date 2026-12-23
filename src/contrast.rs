//! Keeps widgets readable on any wallpaper: measures how bright the wallpaper is exactly where a
//! widget draws, and switches light colors to a dark shade of the same hue over bright areas.

use windows::core::HSTRING;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Gdi::{GetSysColor, COLOR_DESKTOP};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

/// Above this background luminance dark ink reads better than white.
const BRIGHT: f32 = 0.3;

/// The wallpaper reduced to a small luminance map.
pub struct Backdrop {
    w: u32,
    h: u32,
    luma: Vec<f32>,
}

/// Relative luminance (WCAG) of an sRGB color with components in 0..=1.
pub fn luminance(r: f32, g: f32, b: f32) -> f32 {
    let lin = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

impl Backdrop {
    // ponytail: one wallpaper for all monitors, placed with the default "Fill" style. Use
    // IDesktopWallpaper if per-monitor wallpapers or other styles need to be exact.
    pub fn load() -> Option<Backdrop> {
        let (w, h, px) = wallpaper(192)?;
        let luma = px
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| luminance(p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0))
            .collect();
        Some(Backdrop { w, h, luma })
    }

    /// Luminance behind the pixel (x, y) of a monitor of size mw x mh.
    pub fn at(&self, x: i32, y: i32, mw: i32, mh: i32) -> f32 {
        let (ix, iy) = fill_map((x, y), (mw, mh), (self.w, self.h));
        self.luma[(iy * self.w + ix) as usize]
    }
}

/// Screen pixel to image pixel when the image covers the screen and is cropped around the center.
fn fill_map((x, y): (i32, i32), (mw, mh): (i32, i32), (iw, ih): (u32, u32)) -> (u32, u32) {
    let scale = (mw as f32 / iw as f32).max(mh as f32 / ih as f32);
    let map = |v: i32, screen: i32, image: u32| {
        let crop = (image as f32 * scale - screen as f32) / 2.0;
        (((v as f32 + crop) / scale).max(0.0) as u32).min(image - 1)
    };
    (map(x, mw, iw), map(y, mh, ih))
}

/// The desktop background as (width, height, BGRA pixels), scaled to `width`.
pub fn wallpaper(width: u32) -> Option<(u32, u32, Vec<u8>)> {
    let mut path = [0u16; 520];
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            path.len() as u32,
            Some(path.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    let len = path.iter().position(|&c| c == 0).unwrap_or(0);
    if len == 0 {
        // Solid color background.
        let c = unsafe { GetSysColor(COLOR_DESKTOP) };
        return Some((1, 1, vec![(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]));
    }
    decode(&HSTRING::from_wide(&path[..len]), width).ok()
}

fn decode(path: &HSTRING, width: u32) -> windows::core::Result<(u32, u32, Vec<u8>)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); // repeated calls are harmless
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame =
            f.CreateDecoderFromFilename(path, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut iw, mut ih) = (0, 0);
        frame.GetSize(&mut iw, &mut ih)?;
        let height = (width * ih / iw.max(1)).max(1);
        let scaler = f.CreateBitmapScaler()?;
        scaler.Initialize(&frame, width, height, WICBitmapInterpolationModeFant)?;
        let rgb = f.CreateFormatConverter()?;
        rgb.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut px = vec![0u8; (width * height * 4) as usize];
        rgb.CopyPixels(std::ptr::null(), width * 4, &mut px)?;
        Ok((width, height, px))
    }
}

pub fn is_bright(background: f32) -> bool {
    background > BRIGHT
}

/// A dark shade of a light color (white becomes near-black, mint becomes deep green).
/// Colors that are already dark are left alone.
pub fn darken(c: [f32; 4]) -> [f32; 4] {
    if luminance(c[0], c[1], c[2]) <= BRIGHT {
        return c;
    }
    let min = c[0].min(c[1]).min(c[2]);
    let shade = |v: f32| ((v - min) * 1.2 + min * 0.14).min(1.0);
    [shade(c[0]), shade(c[1]), shade(c[2]), c[3]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_and_darkens() {
        // 2:1 image on a square screen: the sides are cropped, the center stays centered.
        assert_eq!(fill_map((50, 50), (100, 100), (200, 100)), (100, 50));
        assert_eq!(fill_map((0, 0), (100, 100), (200, 100)), (50, 0));
        assert_eq!(fill_map((500, 500), (100, 100), (200, 100)), (199, 99));
        let white = darken([1.0, 1.0, 1.0, 0.5]);
        assert!(white[0] < 0.2 && white[3] == 0.5);
        let mint = darken([0.62, 0.83, 0.67, 1.0]);
        assert!(mint[1] > mint[0] && luminance(mint[0], mint[1], mint[2]) < 0.15);
        assert_eq!(darken([0.1, 0.1, 0.1, 1.0]), [0.1, 0.1, 0.1, 1.0]);
    }
}
