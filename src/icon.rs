use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetSystemMetrics, HICON, ICONINFO, SM_CXSMICON,
};

const TRAY_16: &[u8] = include_bytes!("../assets/tray_16.bgra");
const TRAY_24: &[u8] = include_bytes!("../assets/tray_24.bgra");
const TRAY_32: &[u8] = include_bytes!("../assets/tray_32.bgra");
const TRAY_48: &[u8] = include_bytes!("../assets/tray_48.bgra");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Connected,
    Muted,
    Disconnected,
}

pub struct IconSet {
    connected: HICON,
    muted: HICON,
    disconnected: HICON,
}

impl IconSet {
    pub fn new() -> Self {
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64);
        Self {
            connected: create_tray_icon(size, IconKind::Connected),
            muted: create_tray_icon(size, IconKind::Muted),
            disconnected: create_tray_icon(size, IconKind::Disconnected),
        }
    }

    pub fn get(&self, kind: IconKind) -> HICON {
        match kind {
            IconKind::Connected => self.connected,
            IconKind::Muted => self.muted,
            IconKind::Disconnected => self.disconnected,
        }
    }
}

impl Drop for IconSet {
    fn drop(&mut self) {
        unsafe {
            if !self.connected.is_null() {
                let _ = DestroyIcon(self.connected);
            }
            if !self.muted.is_null() {
                let _ = DestroyIcon(self.muted);
            }
            if !self.disconnected.is_null() {
                let _ = DestroyIcon(self.disconnected);
            }
        }
    }
}

fn select_or_resample_bgra(target_size: i32) -> Vec<[u8; 4]> {
    let exact = match target_size {
        16 => Some(TRAY_16),
        24 => Some(TRAY_24),
        32 => Some(TRAY_32),
        48 => Some(TRAY_48),
        _ => None,
    };
    if let Some(raw) = exact {
        return raw
            .chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
    }

    let (src_bytes, src_sz) = if target_size < 24 {
        (TRAY_24, 24)
    } else if target_size < 32 {
        (TRAY_32, 32)
    } else {
        (TRAY_48, 48)
    };

    let dst_sz = target_size.max(1);
    let mut out = vec![[0u8; 4]; (dst_sz * dst_sz) as usize];
    let src_at = |x: i32, y: i32| -> [f32; 4] {
        let sx = x.clamp(0, src_sz - 1);
        let sy = y.clamp(0, src_sz - 1);
        let idx = ((sy * src_sz + sx) * 4) as usize;
        [
            src_bytes[idx] as f32,
            src_bytes[idx + 1] as f32,
            src_bytes[idx + 2] as f32,
            src_bytes[idx + 3] as f32,
        ]
    };

    for y in 0..dst_sz {
        let fy = ((y as f32 + 0.5) * (src_sz as f32 / dst_sz as f32)) - 0.5;
        let y0 = fy.floor() as i32;
        let y1 = y0 + 1;
        let wy = (fy - y0 as f32).clamp(0.0, 1.0);

        for x in 0..dst_sz {
            let fx = ((x as f32 + 0.5) * (src_sz as f32 / dst_sz as f32)) - 0.5;
            let x0 = fx.floor() as i32;
            let x1 = x0 + 1;
            let wx = (fx - x0 as f32).clamp(0.0, 1.0);

            let p00 = src_at(x0, y0);
            let p10 = src_at(x1, y0);
            let p01 = src_at(x0, y1);
            let p11 = src_at(x1, y1);

            let mut px = [0u8; 4];
            for c in 0..4 {
                let top = p00[c] * (1.0 - wx) + p10[c] * wx;
                let bot = p01[c] * (1.0 - wx) + p11[c] * wx;
                let val = top * (1.0 - wy) + bot * wy;
                px[c] = val.round().clamp(0.0, 255.0) as u8;
            }
            out[(y * dst_sz + x) as usize] = px;
        }
    }
    out
}

fn dist_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let len_sq = vx * vx + vy * vy;
    let t = if len_sq > 0.0 {
        ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = wx - vx * t;
    let dy = wy - vy * t;
    (dx * dx + dy * dy).sqrt()
}

fn blend_premul_over(dst: &mut [u8; 4], r: u8, g: u8, b: u8, alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let inv = 1.0 - a;
    let out_b = (b as f32) * a + (dst[0] as f32) * inv;
    let out_g = (g as f32) * a + (dst[1] as f32) * inv;
    let out_r = (r as f32) * a + (dst[2] as f32) * inv;
    let out_a = 255.0 * a + (dst[3] as f32) * inv;

    dst[0] = out_b.round().clamp(0.0, 255.0) as u8;
    dst[1] = out_g.round().clamp(0.0, 255.0) as u8;
    dst[2] = out_r.round().clamp(0.0, 255.0) as u8;
    dst[3] = out_a.round().clamp(0.0, 255.0) as u8;
}

fn apply_state_overlay(pixels: &mut [[u8; 4]], size: i32, kind: IconKind) {
    if kind == IconKind::Connected {
        return;
    }
    let sz = size as f32;
    let aa = 1.0 / sz;

    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) as usize;
            let p = &mut pixels[idx];
            match kind {
                IconKind::Connected => {}
                IconKind::Muted => {
                    p[0] = ((p[0] as u16 * 65) / 100) as u8;
                    p[1] = ((p[1] as u16 * 65) / 100) as u8;
                    p[2] = ((p[2] as u16 * 65) / 100) as u8;

                    let px = (x as f32 + 0.5) / sz;
                    let py = (y as f32 + 0.5) / sz;
                    let d = dist_segment(px, py, 0.16, 0.84, 0.84, 0.16);
                    let halo_cov = (0.5 - (d - 0.105) / aa).clamp(0.0, 1.0);
                    if halo_cov > 0.0 {
                        blend_premul_over(p, 20, 20, 26, halo_cov * 0.92);
                    }
                    let slash_cov = (0.5 - (d - 0.062) / aa).clamp(0.0, 1.0);
                    if slash_cov > 0.0 {
                        blend_premul_over(p, 242, 92, 105, slash_cov);
                    }
                }
                IconKind::Disconnected => {
                    let luma = ((p[2] as u32 * 30 + p[1] as u32 * 59 + p[0] as u32 * 11) / 100)
                        as u8;
                    let dim = ((luma as u16 * 58) / 100) as u8;
                    p[0] = dim;
                    p[1] = dim;
                    p[2] = dim;

                    let px = (x as f32 + 0.5) / sz;
                    let py = (y as f32 + 0.5) / sz;
                    let badge_d = (px - 0.77).hypot(py - 0.77) - 0.19;
                    let badge_cov = (0.5 - badge_d / aa).clamp(0.0, 1.0);
                    if badge_cov > 0.0 {
                        blend_premul_over(p, 42, 42, 52, badge_cov);
                    }
                    let dx1 = dist_segment(px, py, 0.69, 0.69, 0.85, 0.85) - 0.036;
                    let dx2 = dist_segment(px, py, 0.69, 0.85, 0.85, 0.69) - 0.036;
                    let x_cov = (0.5 - dx1.min(dx2) / aa).clamp(0.0, 1.0);
                    if x_cov > 0.0 {
                        blend_premul_over(p, 242, 92, 105, x_cov);
                    }
                }
            }
        }
    }
}

fn create_tray_icon(size: i32, kind: IconKind) -> HICON {
    unsafe {
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut std::ffi::c_void = null_mut();
        let hbm_color: HBITMAP = CreateDIBSection(
            null_mut(),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            null_mut(),
            0,
        );
        if hbm_color.is_null() || bits.is_null() {
            return null_mut();
        }

        let mut src = select_or_resample_bgra(size);
        apply_state_overlay(&mut src, size, kind);

        let pixel_count = (size * size) as usize;
        let dst_pixels = std::slice::from_raw_parts_mut(bits as *mut [u8; 4], pixel_count);
        dst_pixels.copy_from_slice(&src);

        let mask_bytes = (((size + 15) / 16) * 2 * size) as usize;
        let mask_zeros = vec![0u8; mask_bytes];
        let hbm_mask = CreateBitmap(size, size, 1, 1, mask_zeros.as_ptr() as *const _);

        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hicon = CreateIconIndirect(&ii);

        let _ = DeleteObject(hbm_color as _);
        if !hbm_mask.is_null() {
            let _ = DeleteObject(hbm_mask as _);
        }

        hicon
    }
}

pub unsafe fn create_emblem_bmp_on_bg(target_size: i32, bg_rgb: (u8, u8, u8)) -> HBITMAP {
    let sz = target_size.clamp(8, 64);
    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = sz;
    bmi.bmiHeader.biHeight = -sz;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    let mut bits: *mut std::ffi::c_void = null_mut();
    let hbm = CreateDIBSection(null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if hbm.is_null() || bits.is_null() {
        return null_mut();
    }

    let src = select_or_resample_bgra(sz);
    let dst = std::slice::from_raw_parts_mut(bits as *mut [u8; 4], (sz * sz) as usize);
    let (br, bg, bb) = bg_rgb;
    for (d, s) in dst.iter_mut().zip(src.iter()) {
        let a = s[3] as u16;
        let inv = 255 - a;
        d[0] = (s[0] as u16 + (bb as u16 * inv + 127) / 255).min(255) as u8;
        d[1] = (s[1] as u16 + (bg as u16 * inv + 127) / 255).min(255) as u8;
        d[2] = (s[2] as u16 + (br as u16 * inv + 127) / 255).min(255) as u8;
        d[3] = 255;
    }

    hbm
}
