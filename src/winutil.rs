use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows_sys::Win32::System::Threading::GetCurrentProcess;
use windows_sys::Win32::UI::Shell::{Shell_NotifyIconGetRect, NOTIFYICONIDENTIFIER};

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

#[inline]
pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    ((b as u32) << 16) | ((g as u32) << 8) | (r as u32)
}

#[inline]
pub fn scale_px(dip: i32, dpi: u32) -> i32 {
    (dip * dpi as i32 + 48) / 96
}

pub fn apply_dwm_popup_style(hwnd: HWND) {
    unsafe {
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &corner as *const _ as *const c_void,
            size_of::<i32>() as u32,
        );

        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark as *const _ as *const c_void,
            size_of::<i32>() as u32,
        );

        let border = rgb(39, 59, 91);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &border as *const _ as *const c_void,
            size_of::<u32>() as u32,
        );
    }
}

pub fn enable_dark_menus() {
    unsafe {
        let dll = to_wide("uxtheme.dll");
        let module = LoadLibraryW(dll.as_ptr());
        if module.is_null() {
            return;
        }

        // Ordinal 135: SetPreferredAppMode(AllowDark = 1)
        if let Some(proc_135) = GetProcAddress(module, 135usize as *const u8) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(proc_135);
            let _ = set_mode(1);
        }

        // Ordinal 136: FlushMenuThemes()
        if let Some(proc_136) = GetProcAddress(module, 136usize as *const u8) {
            let flush_themes: unsafe extern "system" fn() = std::mem::transmute(proc_136);
            flush_themes();
        }
    }
}

pub fn trim_working_set() {
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

pub fn get_tray_icon_rect(hwnd: HWND, uid: u32) -> Option<RECT> {
    unsafe {
        let nii = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: hwnd,
            uID: uid,
            guidItem: zeroed(),
        };
        let mut rc: RECT = zeroed();
        let hr = Shell_NotifyIconGetRect(&nii, &mut rc);
        if hr == 0 && rc.right > rc.left && rc.bottom > rc.top {
            Some(rc)
        } else {
            None
        }
    }
}

pub fn clamp_popup_pos(
    anchor_rect: Option<RECT>,
    cursor: POINT,
    width: i32,
    height: i32,
    margin: i32,
) -> (i32, i32) {
    unsafe {
        let monitor = if let Some(rc) = anchor_rect {
            MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
        };

        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut mi) == 0 {
            return (cursor.x - width, cursor.y - height - margin);
        }

        let work = mi.rcWork;
        let (mut x, mut y) = if let Some(rc) = anchor_rect {
            let cx = (rc.left + rc.right) / 2;
            let x = cx - width / 2;
            let y = if rc.top - height - margin >= work.top {
                rc.top - height - margin
            } else {
                rc.bottom + margin
            };
            (x, y)
        } else {
            (work.right - width - margin, work.bottom - height - margin)
        };

        if x + width > work.right - margin {
            x = work.right - width - margin;
        }
        if x < work.left + margin {
            x = work.left + margin;
        }
        if y + height > work.bottom - margin {
            y = work.bottom - height - margin;
        }
        if y < work.top + margin {
            y = work.top + margin;
        }

        (x, y)
    }
}
