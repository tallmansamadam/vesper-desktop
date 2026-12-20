//! Screen colour sampling for screen-sync. Each platform squeezes the whole
//! screen down to a small grid, and the dominant vivid (hue, sat, val) of that
//! is returned, exactly like effects.py sample_screen.
//!
//! * Windows: GDI, with the few functions needed declared directly.
//! * Linux on Wayland: `grim`, the screenshot tool for wlroots desktops, which
//!   includes Raspberry Pi OS. Wayland lets no app read the screen directly.
//! * Linux on X11: the root window, read through x11rb.

use crate::color::rgb_to_hsv;

#[cfg(windows)]
pub const UNAVAILABLE: &str = "Couldn't read the screen.";
#[cfg(not(windows))]
pub const UNAVAILABLE: &str = "Couldn't read the screen. On Raspberry Pi OS: sudo apt install grim";

/// Dominant (hue, sat, val) of the screen, each 0..1, or None if the screen
/// can't be read here.
pub fn sample_screen() -> Option<(f32, f32, f32)> {
    let buf = imp::grab()?;

    // Weighted circular mean over hue; weight favours saturated pixels.
    let (mut xs, mut ys, mut ss, mut vs, mut ws) = (0f64, 0f64, 0f64, 0f64, 0f64);
    for px in buf.chunks_exact(4) {
        let (b, g, r) = (px[0], px[1], px[2]);
        let (h, s, v) = rgb_to_hsv(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
        let w = (s * v + 0.02) as f64;
        let a = 2.0 * std::f64::consts::PI * h as f64;
        xs += a.cos() * w;
        ys += a.sin() * w;
        ss += s as f64 * w;
        vs += v as f64 * w;
        ws += w;
    }
    if ws <= 0.0 {
        return Some((0.0, 0.0, 0.0));
    }
    let hue = (ys.atan2(xs) / (2.0 * std::f64::consts::PI)).rem_euclid(1.0);
    Some((hue as f32, (ss / ws) as f32, (vs / ws) as f32))
}
#[cfg(windows)]
#[allow(non_snake_case, clippy::too_many_arguments)]
mod imp {
    type Handle = usize;

    #[repr(C)]
    struct BitmapInfoHeader {
        biSize: u32,
        biWidth: i32,
        biHeight: i32,
        biPlanes: u16,
        biBitCount: u16,
        biCompression: u32,
        biSizeImage: u32,
        biXPelsPerMeter: i32,
        biYPelsPerMeter: i32,
        biClrUsed: u32,
        biClrImportant: u32,
    }

    #[repr(C)]
    struct BitmapInfo {
        header: BitmapInfoHeader,
        colors: [u32; 3],
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetDC(hwnd: Handle) -> Handle;
        fn ReleaseDC(hwnd: Handle, hdc: Handle) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: Handle) -> Handle;
        fn CreateCompatibleBitmap(hdc: Handle, w: i32, h: i32) -> Handle;
        fn SelectObject(hdc: Handle, obj: Handle) -> Handle;
        fn DeleteObject(obj: Handle) -> i32;
        fn DeleteDC(hdc: Handle) -> i32;
        fn SetStretchBltMode(hdc: Handle, mode: i32) -> i32;
        fn StretchBlt(
            dst: Handle, x: i32, y: i32, w: i32, h: i32,
            src: Handle, sx: i32, sy: i32, sw: i32, sh: i32,
            rop: u32,
        ) -> i32;
        fn GetDIBits(
            hdc: Handle, bmp: Handle, start: u32, lines: u32,
            bits: *mut u8, info: *mut BitmapInfo, usage: u32,
        ) -> i32;
    }

    const HALFTONE: i32 = 4;
    const SRCCOPY: u32 = 0x00CC0020;
    const DIB_RGB_COLORS: u32 = 0;
    const SM_XVIRTUALSCREEN: i32 = 76;
    const SM_YVIRTUALSCREEN: i32 = 77;
    const SM_CXVIRTUALSCREEN: i32 = 78;
    const SM_CYVIRTUALSCREEN: i32 = 79;

    const W: i32 = 48;
    const H: i32 = 27;

    /// The virtual screen squeezed to W x H, as BGRA bytes.
    pub fn grab() -> Option<Vec<u8>> {
        let mut buf = vec![0u8; (W * H * 4) as usize];
        unsafe {
            let sdc = GetDC(0);
            if sdc == 0 {
                return None;
            }
            let mdc = CreateCompatibleDC(sdc);
            let bmp = CreateCompatibleBitmap(sdc, W, H);
            let old = SelectObject(mdc, bmp);
            SetStretchBltMode(mdc, HALFTONE);
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
            StretchBlt(mdc, 0, 0, W, H, sdc, vx, vy, vw, vh, SRCCOPY);
            let mut info = BitmapInfo {
                header: BitmapInfoHeader {
                    biSize: std::mem::size_of::<BitmapInfoHeader>() as u32,
                    biWidth: W,
                    biHeight: -H, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: 0, // BI_RGB
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                colors: [0; 3],
            };
            let got = GetDIBits(
                mdc, bmp, 0, H as u32, buf.as_mut_ptr(), &mut info, DIB_RGB_COLORS,
            );
            SelectObject(mdc, old);
            DeleteObject(bmp);
            DeleteDC(mdc);
            ReleaseDC(0, sdc);
            if got == 0 {
                return None;
            }
        }
        Some(buf.to_vec())
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::cell::RefCell;
    use std::process::{Command, Stdio};

    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};
    use x11rb::rust_connection::RustConnection;

    const W: usize = 48;
    const H: usize = 27;

    /// The screen as W x H BGRA-ordered bytes (any grid size works).
    pub fn grab() -> Option<Vec<u8>> {
        // Wayland first: XWayland also answers, but only ever with black.
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            return grim();
        }
        thread_local! {
            static CONN: RefCell<Option<(RustConnection, usize)>> = const { RefCell::new(None) };
        }
        CONN.with(|c| {
            let mut c = c.borrow_mut();
            if c.is_none() {
                *c = x11rb::connect(None).ok();
            }
            let got = c.as_ref().and_then(|(conn, screen)| x11(conn, *screen));
            if got.is_none() {
                *c = None; // reconnect next time
            }
            got
        })
    }

    fn grim() -> Option<Vec<u8>> {
        let out = Command::new("grim")
            .args(["-s", "0.1", "-t", "ppm", "-"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        ppm_to_bgra(&out.stdout)
    }

    /// Decode a binary PPM (P6, 8-bit), the simplest format grim writes.
    pub fn ppm_to_bgra(d: &[u8]) -> Option<Vec<u8>> {
        let mut pos = 0;
        let mut field = || {
            while d.get(pos)?.is_ascii_whitespace() {
                pos += 1;
            }
            let start = pos;
            while !d.get(pos)?.is_ascii_whitespace() {
                pos += 1;
            }
            std::str::from_utf8(&d[start..pos]).ok()
        };
        if field()? != "P6" {
            return None;
        }
        let w: usize = field()?.parse().ok()?;
        let h: usize = field()?.parse().ok()?;
        if field()? != "255" {
            return None;
        }
        let px = d.get(pos + 1..pos + 1 + w.checked_mul(h)?.checked_mul(3)?)?;
        Some(px.chunks_exact(3).flat_map(|p| [p[2], p[1], p[0], 255]).collect())
    }

    /// One-pixel-high strips across the screen, averaged into cells: 27 small
    /// reads rather than the whole framebuffer several times a second.
    fn x11(conn: &RustConnection, screen: usize) -> Option<Vec<u8>> {
        let s = conn.setup().roots.get(screen)?;
        let (w, h) = (s.width_in_pixels as usize, s.height_in_pixels as usize);
        if w < W || h < H {
            return None;
        }
        let rows: Vec<_> = (0..H)
            .map(|r| {
                let y = (r * h + h / 2) / H;
                conn.get_image(ImageFormat::Z_PIXMAP, s.root, 0, y as i16, w as u16, 1, !0)
            })
            .collect();
        let mut out = Vec::with_capacity(W * H * 4);
        for row in rows {
            let img = row.ok()?.reply().ok()?;
            if img.data.len() < w * 4 {
                return None; // a 16-bit screen; not worth a second path
            }
            for c in 0..W {
                let (a, b) = (c * w / W, (c + 1) * w / W);
                let mut sum = [0u32; 3];
                for px in img.data[a * 4..b * 4].chunks_exact(4) {
                    for (s, v) in sum.iter_mut().zip(px) {
                        *s += *v as u32;
                    }
                }
                let n = (b - a) as u32;
                out.extend([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, 255]);
            }
        }
        Some(out)
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn decodes_ppm_and_rejects_rubbish() {
            let ok = super::ppm_to_bgra(b"P6\n2 1\n255\n\x01\x02\x03\x0a\x0b\x0c").unwrap();
            assert_eq!(ok, [3, 2, 1, 255, 12, 11, 10, 255]);
            assert!(super::ppm_to_bgra(b"P6\n2 1\n255\n\x01").is_none());
            assert!(super::ppm_to_bgra(b"").is_none());
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn grab() -> Option<Vec<u8>> {
        None
    }
}
