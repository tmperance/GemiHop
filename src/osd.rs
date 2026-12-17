use crate::flyout::{draw_diamond_star, draw_gemini_top_bar, draw_round_box, draw_text_line};
use crate::i18n::Lang;
use crate::tray::WM_APP_TRAY_WHEEL;
use crate::wavelink::{WaveLinkHandle, WlCommand, WM_APP_STATE_UPDATED};
use crate::winutil::{
    apply_dwm_popup_style, clamp_popup_pos, get_tray_icon_rect, rgb, scale_px, to_wide,
    trim_working_set,
};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, DeleteDC,
    DeleteObject, Ellipse, EndPaint, FillRect, GetStockObject, InvalidateRect, SelectObject,
    SetBkMode, SetDCBrushColor, SetDCPenColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DC_BRUSH,
    DC_PEN, DEFAULT_CHARSET, DEFAULT_PITCH, DT_END_ELLIPSIS, DT_LEFT, DT_RIGHT, FF_SWISS,
    FW_MEDIUM, FW_SEMIBOLD, HFONT, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY,
    TRANSPARENT,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos,
    GetWindowLongPtrW, GetWindowRect, IsWindowVisible, KillTimer, LoadCursorW, PostMessageW,
    RegisterClassExW, SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_HAND,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const OSD_CLASS: &str = "GemiHopOsdWnd";
const TIMER_HIDE_OSD: usize = 1;
const VOLUME_PILL_TIMEOUT_MS: u32 = 1300;
const DEFAULT_DEVICE_LIST_TIMEOUT_MS: u32 = 3000;
const HOVER_RECHECK_MS: u32 = 900;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_MOUSEACTIVATE: u32 = 0x0021;
const MA_NOACTIVATE: LRESULT = 3;

#[derive(Clone, PartialEq, Eq)]
pub struct OsdDeviceItem {
    pub device_id: String,
    pub output_id: String,
    pub name: String,
    pub percent: i32,
    pub is_muted: bool,
    pub is_active: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OsdMode {
    Hidden,
    VolumePill,
    DeviceList,
}

struct OsdData {
    mode: OsdMode,
    tray_hwnd: HWND,
    tray_uid: u32,
    wl: WaveLinkHandle,
    lang: Lang,
    title: String,
    percent: i32,
    is_muted: bool,
    items: Vec<OsdDeviceItem>,
    row_rects: Vec<RECT>,
    hovered_row: Option<usize>,
    tracking_leave: bool,
    list_timeout_ms: u32,
    cached_dpi: u32,
    font_title: HFONT,
    font_pct: HFONT,
    font_small: HFONT,
}

impl OsdData {
    unsafe fn create_ui_font(px: i32, weight: u32, family: &[u16]) -> HFONT {
        CreateFontW(
            -px,
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_SWISS) as u32,
            family.as_ptr(),
        )
    }

    unsafe fn ensure_fonts(&mut self, dpi: u32) {
        if self.cached_dpi == dpi
            && !self.font_title.is_null()
            && !self.font_pct.is_null()
            && !self.font_small.is_null()
        {
            return;
        }
        self.clear_fonts();
        let family = to_wide("Malgun Gothic");
        self.font_title = Self::create_ui_font(scale_px(12, dpi), FW_MEDIUM, &family);
        self.font_pct = Self::create_ui_font(scale_px(13, dpi), FW_SEMIBOLD, &family);
        self.font_small = Self::create_ui_font(scale_px(11, dpi), FW_MEDIUM, &family);
        self.cached_dpi = dpi;
    }

    unsafe fn clear_fonts(&mut self) {
        for f in [&mut self.font_title, &mut self.font_pct, &mut self.font_small] {
            if !f.is_null() {
                let _ = DeleteObject(*f as _);
                *f = null_mut();
            }
        }
        self.cached_dpi = 0;
    }
}

#[inline]
fn pt_in_rect(rc: &RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

fn list_metrics(dpi: u32) -> (i32, i32, i32, i32, i32) {
    (
        scale_px(276, dpi),
        scale_px(30, dpi),
        scale_px(30, dpi),
        scale_px(2, dpi),
        scale_px(8, dpi),
    )
}

fn calc_list_height(len: usize, dpi: u32) -> i32 {
    let (_, header_h, row_h, gap, pad_bot) = list_metrics(dpi);
    let n = len as i32;
    header_h + n * row_h + (n - 1).max(0) * gap + pad_bot
}

unsafe fn position_and_show(hwnd: HWND, tray_hwnd: HWND, tray_uid: u32, width: i32, height: i32, dpi: u32) {
    let mut cursor: POINT = zeroed();
    let _ = GetCursorPos(&mut cursor);
    let anchor = get_tray_icon_rect(tray_hwnd, tray_uid);
    let (x, y) = clamp_popup_pos(anchor, cursor, width, height, scale_px(10, dpi));

    let _ = SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        x,
        y,
        width,
        height,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
}

unsafe fn hide_osd_hwnd(hwnd: HWND) {
    let _ = KillTimer(hwnd, TIMER_HIDE_OSD);
    let _ = ShowWindow(hwnd, SW_HIDE);
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OsdData;
    if !ptr.is_null() {
        let data = &mut *ptr;
        data.mode = OsdMode::Hidden;
        data.hovered_row = None;
        data.tracking_leave = false;
        data.items.clear();
        data.items.shrink_to_fit();
        data.row_rects.clear();
        data.row_rects.shrink_to_fit();
        data.clear_fonts();
    }
    trim_working_set();
}

pub struct OsdWindow {
    hwnd: HWND,
}

impl OsdWindow {
    pub fn new(hinstance: HINSTANCE, tray_hwnd: HWND, tray_uid: u32, wl: WaveLinkHandle) -> Self {
        unsafe {
            let class_name = to_wide(OSD_CLASS);
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(osd_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name.as_ptr(),
                to_wide("GemiHop OSD").as_ptr(),
                WS_POPUP,
                0,
                0,
                244,
                58,
                null_mut(),
                null_mut(),
                hinstance,
                null_mut(),
            );

            let state = Box::new(OsdData {
                mode: OsdMode::Hidden,
                tray_hwnd,
                tray_uid,
                wl,
                lang: Lang::En,
                title: String::new(),
                percent: 0,
                is_muted: false,
                items: Vec::new(),
                row_rects: Vec::new(),
                hovered_row: None,
                tracking_leave: false,
                list_timeout_ms: DEFAULT_DEVICE_LIST_TIMEOUT_MS,
                cached_dpi: 0,
                font_title: null_mut(),
                font_pct: null_mut(),
                font_small: null_mut(),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            apply_dwm_popup_style(hwnd);

            Self { hwnd }
        }
    }

    pub fn is_device_list_visible(&self) -> bool {
        unsafe {
            if IsWindowVisible(self.hwnd) == 0 {
                return false;
            }
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *const OsdData;
            !ptr.is_null() && (*ptr).mode == OsdMode::DeviceList
        }
    }

    pub fn show(
        &self,
        tray_hwnd: HWND,
        tray_uid: u32,
        title: &str,
        percent: i32,
        is_muted: bool,
        lang: Lang,
    ) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut OsdData;
            if !ptr.is_null() {
                let data = &mut *ptr;
                data.mode = OsdMode::VolumePill;
                data.tray_hwnd = tray_hwnd;
                data.tray_uid = tray_uid;
                data.lang = lang;
                data.title.clear();
                data.title.push_str(title);
                data.percent = percent.clamp(0, 100);
                data.is_muted = is_muted;
                data.row_rects.clear();
                data.hovered_row = None;
                data.tracking_leave = false;
            }

            let dpi = GetDpiForWindow(self.hwnd).max(96);
            let width = scale_px(244, dpi);
            let height = scale_px(58, dpi);
            position_and_show(self.hwnd, tray_hwnd, tray_uid, width, height, dpi);
            let _ = InvalidateRect(self.hwnd, null(), 0);
            let _ = SetTimer(self.hwnd, TIMER_HIDE_OSD, VOLUME_PILL_TIMEOUT_MS, None);
        }
    }

    pub fn show_device_list(
        &self,
        tray_hwnd: HWND,
        tray_uid: u32,
        items: Vec<OsdDeviceItem>,
        timeout_ms: u32,
        lang: Lang,
    ) {
        if items.is_empty() {
            return;
        }
        unsafe {
            let count = items.len();
            let ms = timeout_ms.max(1000);
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut OsdData;
            if !ptr.is_null() {
                let data = &mut *ptr;
                data.mode = OsdMode::DeviceList;
                data.tray_hwnd = tray_hwnd;
                data.tray_uid = tray_uid;
                data.lang = lang;
                data.list_timeout_ms = ms;
                data.items = items;
                if data.hovered_row.is_some_and(|i| i >= count) {
                    data.hovered_row = None;
                }
            }

            let dpi = GetDpiForWindow(self.hwnd).max(96);
            let (width, _, _, _, _) = list_metrics(dpi);
            let height = calc_list_height(count, dpi);
            position_and_show(self.hwnd, tray_hwnd, tray_uid, width, height, dpi);
            let _ = InvalidateRect(self.hwnd, null(), 0);
            let _ = SetTimer(self.hwnd, TIMER_HIDE_OSD, ms, None);
        }
    }

    pub fn refresh_device_list(&self, items: Vec<OsdDeviceItem>, lang: Lang) {
        if !self.is_device_list_visible() {
            return;
        }
        if items.is_empty() {
            self.hide();
            return;
        }
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut OsdData;
            if ptr.is_null() {
                return;
            }
            let data = &mut *ptr;
            if data.items == items && data.lang == lang {
                return;
            }
            let prev_len = data.items.len();
            let new_len = items.len();
            data.lang = lang;
            data.items = items;
            if data.hovered_row.is_some_and(|i| i >= new_len) {
                data.hovered_row = None;
            }
            if prev_len != new_len {
                let dpi = GetDpiForWindow(self.hwnd).max(96);
                let (width, _, _, _, _) = list_metrics(dpi);
                let height = calc_list_height(new_len, dpi);
                position_and_show(self.hwnd, data.tray_hwnd, data.tray_uid, width, height, dpi);
            }
            let _ = InvalidateRect(self.hwnd, null(), 0);
        }
    }

    pub fn hide(&self) {
        unsafe {
            hide_osd_hwnd(self.hwnd);
        }
    }
}

impl Drop for OsdWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn osd_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => MA_NOACTIVATE,
        WM_SETCURSOR => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const OsdData;
            let hit = (lparam & 0xFFFF) as u32;
            if !ptr.is_null() && (*ptr).mode == OsdMode::DeviceList && hit == HTCLIENT {
                let cursor = if (*ptr).hovered_row.is_some() {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                let _ = SetCursor(LoadCursorW(null_mut(), cursor));
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OsdData;
            if !ptr.is_null() && (*ptr).mode == OsdMode::DeviceList {
                let data = &mut *ptr;
                if !data.tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme) != 0 {
                        data.tracking_leave = true;
                    }
                }
                let x = ((lparam & 0xFFFF) as i16) as i32;
                let y = (((lparam >> 16) & 0xFFFF) as i16) as i32;
                let hit = data.row_rects.iter().position(|rc| pt_in_rect(rc, x, y));
                if hit != data.hovered_row {
                    data.hovered_row = hit;
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OsdData;
            if !ptr.is_null() {
                let data = &mut *ptr;
                data.tracking_leave = false;
                if data.hovered_row.take().is_some() {
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OsdData;
            if !ptr.is_null() && (*ptr).mode == OsdMode::DeviceList {
                let data = &mut *ptr;
                let x = ((lparam & 0xFFFF) as i16) as i32;
                let y = (((lparam >> 16) & 0xFFFF) as i16) as i32;
                if let Some(idx) = data.row_rects.iter().position(|rc| pt_in_rect(rc, x, y)) {
                    if idx < data.items.len() {
                        let (device_id, output_id, already_active) = {
                            let item = &data.items[idx];
                            (
                                item.device_id.clone(),
                                item.output_id.clone(),
                                item.is_active,
                            )
                        };
                        if !already_active {
                            data.wl.send(WlCommand::SwitchOutput {
                                device_id,
                                output_id,
                            });
                            for (i, item) in data.items.iter_mut().enumerate() {
                                item.is_active = i == idx;
                            }
                            if !data.tray_hwnd.is_null() {
                                let _ = PostMessageW(data.tray_hwnd, WM_APP_STATE_UPDATED, 0, 0);
                            }
                            let _ = InvalidateRect(hwnd, null(), 0);
                        }
                        let _ = SetTimer(hwnd, TIMER_HIDE_OSD, data.list_timeout_ms.max(1000), None);
                    }
                }
            }
            0
        }
        WM_RBUTTONUP => {
            hide_osd_hwnd(hwnd);
            0
        }
        WM_MOUSEWHEEL => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const OsdData;
            if !ptr.is_null() && (*ptr).mode == OsdMode::DeviceList && !(*ptr).tray_hwnd.is_null() {
                let raw_delta = ((wparam >> 16) as u16) as i16;
                let _ = PostMessageW((*ptr).tray_hwnd, WM_APP_TRAY_WHEEL, raw_delta as isize as WPARAM, 0);
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_HIDE_OSD {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const OsdData;
                if !ptr.is_null() && (*ptr).mode == OsdMode::DeviceList {
                    let mut rc: RECT = zeroed();
                    let mut pt: POINT = zeroed();
                    if GetWindowRect(hwnd, &mut rc) != 0
                        && GetCursorPos(&mut pt) != 0
                        && pt_in_rect(&rc, pt.x, pt.y)
                    {
                        let _ = SetTimer(hwnd, TIMER_HIDE_OSD, HOVER_RECHECK_MS, None);
                        return 0;
                    }
                }
                hide_osd_hwnd(hwnd);
            }
            0
        }
        WM_PAINT => {
            paint_osd(hwnd);
            0
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_HIDE_OSD);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OsdData;
            if !ptr.is_null() {
                (*ptr).clear_fonts();
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_osd(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = zeroed();
    let _ = GetClientRect(hwnd, &mut rc);
    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);

    let mem_dc = CreateCompatibleDC(hdc);
    let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
    let old_bmp = SelectObject(mem_dc, mem_bmp as _);

    let dc_brush = GetStockObject(DC_BRUSH as i32);
    let null_pen = GetStockObject(NULL_PEN as i32);
    let old_brush = SelectObject(mem_dc, dc_brush);
    let old_pen = SelectObject(mem_dc, null_pen);

    let bg_col = rgb(19, 28, 46);
    let _ = SetDCBrushColor(mem_dc, bg_col);
    let _ = FillRect(mem_dc, &rc, dc_brush as _);

    let dpi = GetDpiForWindow(hwnd).max(96);
    let strip_h = scale_px(2, dpi).max(2);
    draw_gemini_top_bar(mem_dc, w, strip_h);

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OsdData;
    if !ptr.is_null() {
        let data = &mut *ptr;
        data.ensure_fonts(dpi);
        let _ = SetBkMode(mem_dc, TRANSPARENT as i32);
        let s = |d: i32| scale_px(d, dpi);

        match data.mode {
            OsdMode::Hidden => {}
            OsdMode::VolumePill => {
                let pad_x = s(14);
                let pad_top = s(11);
                let pct_width = s(54);
                let rc_pct = RECT {
                    left: w - pad_x - pct_width,
                    top: pad_top,
                    right: w - pad_x,
                    bottom: pad_top + s(22),
                };
                let rc_title = RECT {
                    left: pad_x,
                    top: pad_top,
                    right: rc_pct.left - s(8),
                    bottom: pad_top + s(22),
                };

                let old_font = SelectObject(mem_dc, data.font_title as _);
                draw_text_line(
                    mem_dc,
                    &data.title,
                    rc_title,
                    rgb(238, 244, 255),
                    DT_LEFT | DT_END_ELLIPSIS,
                );

                SelectObject(mem_dc, data.font_pct as _);
                let pct_buf;
                let (pct_text, accent_color): (&str, u32) = if data.is_muted {
                    (data.lang.muted_label(), rgb(242, 95, 110))
                } else {
                    pct_buf = format!("{}%", data.percent);
                    (&pct_buf, rgb(20, 200, 184))
                };
                draw_text_line(mem_dc, pct_text, rc_pct, accent_color, DT_RIGHT);
                SelectObject(mem_dc, old_font);

                let bar_top = h - s(16);
                let bar_h = s(5).max(4);
                let bar_left = pad_x;
                let bar_right = w - pad_x;
                let bar_w = (bar_right - bar_left).max(1);

                draw_round_box(
                    mem_dc,
                    &RECT {
                        left: bar_left,
                        top: bar_top,
                        right: bar_right,
                        bottom: bar_top + bar_h,
                    },
                    bar_h,
                    rgb(38, 56, 84),
                    None,
                );

                let fill_w = if data.is_muted {
                    bar_w
                } else {
                    ((bar_w as f32) * (data.percent as f32 / 100.0)).round() as i32
                };
                if fill_w > 0 {
                    draw_round_box(
                        mem_dc,
                        &RECT {
                            left: bar_left,
                            top: bar_top,
                            right: bar_left + fill_w.max(bar_h),
                            bottom: bar_top + bar_h,
                        },
                        bar_h,
                        accent_color,
                        None,
                    );
                }
            }
            OsdMode::DeviceList => {
                let (_, header_h, row_h, gap, _) = list_metrics(dpi);
                let pad_x = s(12);
                let old_font = SelectObject(mem_dc, data.font_small as _);
                draw_text_line(
                    mem_dc,
                    data.lang.output_devices_title(),
                    RECT {
                        left: pad_x,
                        top: s(8),
                        right: w / 2 + s(20),
                        bottom: s(26),
                    },
                    rgb(168, 188, 216),
                    DT_LEFT,
                );
                if let Some(active_idx) = data.items.iter().position(|d| d.is_active) {
                    draw_text_line(
                        mem_dc,
                        &format!("{} / {}", active_idx + 1, data.items.len()),
                        RECT {
                            left: w / 2,
                            top: s(8),
                            right: w - pad_x,
                            bottom: s(26),
                        },
                        rgb(111, 133, 166),
                        DT_RIGHT,
                    );
                }

                data.row_rects.clear();
                let mut row_y = header_h;
                for (i, item) in data.items.iter().enumerate() {
                    let row_rc = RECT {
                        left: s(8),
                        top: row_y,
                        right: w - s(8),
                        bottom: row_y + row_h,
                    };
                    data.row_rects.push(row_rc);

                    let hovered = data.hovered_row == Some(i);
                    let bg = if item.is_active {
                        Some(if hovered {
                            rgb(33, 66, 91)
                        } else {
                            rgb(26, 53, 73)
                        })
                    } else if hovered {
                        Some(rgb(32, 48, 74))
                    } else {
                        None
                    };
                    if let Some(fill) = bg {
                        draw_round_box(mem_dc, &row_rc, s(7), fill, None);
                    }

                    let r_cx = row_rc.left + s(13);
                    let r_cy = (row_rc.top + row_rc.bottom) / 2;
                    if item.is_active {
                        let pill = RECT {
                            left: row_rc.left + s(2),
                            top: row_rc.top + s(7),
                            right: row_rc.left + s(5),
                            bottom: row_rc.bottom - s(7),
                        };
                        draw_round_box(mem_dc, &pill, s(2), rgb(20, 200, 184), None);
                        draw_diamond_star(mem_dc, r_cx, r_cy, s(6), rgb(20, 200, 184));
                    } else {
                        let r_rad = s(4);
                        let _ = SelectObject(mem_dc, GetStockObject(DC_PEN as i32));
                        let _ = SetDCPenColor(mem_dc, rgb(94, 117, 153));
                        let _ = SelectObject(mem_dc, dc_brush);
                        let _ = SetDCBrushColor(mem_dc, bg_col);
                        let _ = Ellipse(
                            mem_dc,
                            r_cx - r_rad,
                            r_cy - r_rad,
                            r_cx + r_rad,
                            r_cy + r_rad,
                        );
                    }

                    SelectObject(
                        mem_dc,
                        if item.is_active {
                            data.font_pct
                        } else {
                            data.font_title
                        } as _,
                    );
                    draw_text_line(
                        mem_dc,
                        &item.name,
                        RECT {
                            left: row_rc.left + s(25),
                            top: row_rc.top,
                            right: row_rc.right - s(50),
                            bottom: row_rc.bottom,
                        },
                        if item.is_active {
                            rgb(238, 244, 255)
                        } else {
                            rgb(168, 188, 216)
                        },
                        DT_LEFT | DT_END_ELLIPSIS,
                    );

                    SelectObject(mem_dc, data.font_small as _);
                    let pct_buf;
                    let (pct_txt, pct_col): (&str, u32) = if item.is_muted {
                        (data.lang.muted_label(), rgb(242, 95, 110))
                    } else if item.is_active {
                        pct_buf = format!("{}%", item.percent);
                        (&pct_buf, rgb(20, 200, 184))
                    } else {
                        pct_buf = format!("{}%", item.percent);
                        (&pct_buf, rgb(111, 133, 166))
                    };
                    draw_text_line(
                        mem_dc,
                        pct_txt,
                        RECT {
                            left: row_rc.right - s(48),
                            top: row_rc.top,
                            right: row_rc.right - s(8),
                            bottom: row_rc.bottom,
                        },
                        pct_col,
                        DT_RIGHT,
                    );

                    row_y += row_h + gap;
                }
                SelectObject(mem_dc, old_font);
            }
        }
    }

    SelectObject(mem_dc, old_pen);
    SelectObject(mem_dc, old_brush);
    let _ = BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    let _ = DeleteObject(mem_bmp as _);
    let _ = DeleteDC(mem_dc);
    let _ = EndPaint(hwnd, &ps);
}
