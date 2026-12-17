use crate::config::{is_autostart_enabled, set_autostart, Config, LanguageMode};
use crate::icon::create_emblem_bmp_on_bg;
use crate::i18n::{resolve_lang, Lang};
use crate::tray::{WM_APP_EXIT, WM_APP_SYNC_HOTKEYS};
use crate::wavelink::{WaveLinkHandle, WaveLinkState, WlCommand};
use crate::winutil::{
    apply_dwm_popup_style, clamp_popup_pos, get_tray_icon_rect, rgb, scale_px, to_wide,
    trim_working_set,
};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection,
    CreateFontW, CreatePen, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect,
    GetMonitorInfoW, GetStockObject, GetTextExtentPoint32W, IntersectClipRect, InvalidateRect,
    LineTo, MonitorFromPoint, MonitorFromRect, MoveToEx, Polygon, RestoreDC, RoundRect, SaveDC,
    ScreenToClient, SelectObject, SetBkMode, SetDCBrushColor, SetDCPenColor, SetTextColor,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DC_BRUSH,
    DC_PEN, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_BOLD, FW_MEDIUM, FW_NORMAL,
    FW_SEMIBOLD, HBITMAP, HDC, HFONT, HPEN, MONITORINFO, MONITOR_DEFAULTTONEAREST, NULL_PEN,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_DOWN,
    VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetClientRect, GetCursorPos, GetWindowLongPtrW, IsWindowVisible, LoadCursorW, PostMessageW,
    RegisterClassExW, SetCursor, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TrackPopupMenuEx, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HWND_TOPMOST, HTCLIENT, IDC_ARROW,
    IDC_HAND, IDC_IBEAM, MF_GRAYED, MF_STRING, SWP_SHOWWINDOW, SW_HIDE, TPM_LEFTALIGN,
    TPM_RETURNCMD, TPM_TOPALIGN, WA_INACTIVE, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const FLYOUT_CLASS: &str = "GemiHopFlyoutWnd";
const WM_MOUSELEAVE: u32 = 0x02A3;

const CMD_HIDE_DEVICE: u32 = 1;
const CMD_SHOW_ALL_DEVICES: u32 = 2;

// JamminE Midnight Navy Palette
const COL_BG: u32 = rgb(17, 24, 39);           // #111827
const COL_CARD: u32 = rgb(24, 35, 56);         // #182338
const COL_CARD_BORDER: u32 = rgb(38, 57, 89);  // #263959
const COL_SET_CARD: u32 = rgb(22, 36, 58);     // #16243A
const COL_SET_BORDER: u32 = rgb(42, 78, 102);  // #2A4E66
const COL_BTN: u32 = rgb(30, 44, 69);          // #1E2C45
const COL_BTN_HOVER: u32 = rgb(37, 55, 87);    // #253757
const COL_BTN_BORDER: u32 = rgb(50, 74, 114);  // #324A72
const COL_ACTIVE_ROW: u32 = rgb(26, 53, 73);   // #1A3549
const COL_ACTIVE_HOVER: u32 = rgb(33, 66, 91); // #21425B
const COL_ROW_HOVER: u32 = rgb(32, 48, 74);    // #20304A
const COL_TEAL: u32 = rgb(20, 200, 184);       // #14C8B8
const COL_TEAL_BG: u32 = rgb(21, 60, 74);      // #153C4A
const COL_TEAL_BG_HOVER: u32 = rgb(28, 78, 94);
const COL_MUTED: u32 = rgb(242, 95, 110);      // #F25F6E
const COL_MUTED_TRACK: u32 = rgb(146, 62, 74);
const COL_TRACK: u32 = rgb(38, 56, 84);        // #263854
const COL_TEXT: u32 = rgb(238, 244, 255);      // #EEF4FF
const COL_TEXT_SUB: u32 = rgb(168, 188, 216);  // #A8BCD8
const COL_TEXT_HINT: u32 = rgb(111, 133, 166); // #6F85A6

pub type TrayNotifyFn = Rc<dyn Fn()>;
pub type OpenWaveLinkFn = Rc<dyn Fn()>;

#[derive(Debug, Clone, PartialEq, Eq)]
enum HoverTarget {
    None,
    OpenWaveLink,
    Reconnect,
    RestoreHidden,
    DeviceRow(usize),
    MasterMute,
    MasterSlider,
    MixTab(usize),
    ChannelMute(usize),
    ChannelSlider(usize),
    WheelStep(u8),
    WheelStepInput,
    ListTimeout(u8),
    ListTimeoutInput,
    LanguageOption(LanguageMode),
    ToggleHotkeys,
    ToggleAutostart,
    SettingsToggle,
    CloseBtn,
    ReconnectFooter,
    ExitBtn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputField {
    None,
    WheelStep,
    ListTimeout,
}

fn parse_clamped_u8(buf: &str, min: u8, max: u8) -> Option<u8> {
    let trimmed = buf.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = trimmed.parse::<u16>().ok()?;
    Some(parsed.clamp(min as u16, max as u16) as u8)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DragTarget {
    None,
    Master { device_id: String, output_id: String },
    Channel { channel_id: String, mix_id: String },
}

const fn empty_rect() -> RECT {
    RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }
}

struct ChannelHit {
    row_rect: RECT,
    mute_rect: RECT,
    slider_rect: RECT,
    channel_id: String,
    name: String,
    level: f32,
    is_muted: bool,
}

struct DeviceHit {
    rect: RECT,
    device_id: String,
    output_id: String,
    display_name: String,
    level: f32,
    is_muted: bool,
    is_active: bool,
}

struct MixTabHit {
    rect: RECT,
    id: String,
    name: String,
    is_selected: bool,
}

struct FlyoutLayout {
    width: i32,
    height: i32,
    dpi: u32,
    connected: bool,
    settings_toggle_btn: RECT,
    close_btn: RECT,
    open_wl_btn: RECT,
    reconnect_btn: RECT,
    devices_card: RECT,
    restore_hidden_btn: RECT,
    hidden_count: usize,
    device_rows: Vec<DeviceHit>,
    master_row: RECT,
    master_mute_btn: RECT,
    master_slider: RECT,
    master_level: f32,
    master_muted: bool,
    master_device_id: String,
    master_output_id: String,
    channels_card: RECT,
    mix_tabs: Vec<MixTabHit>,
    selected_mix_id: String,
    selected_mix_name: String,
    channel_viewport: RECT,
    channel_rows: Vec<ChannelHit>,
    max_scroll: i32,
    settings_card: RECT,
    wheel_step_btns: [(RECT, u8); 3],
    wheel_step_input: RECT,
    wheel_step_active: u8,
    list_timeout_btns: [(RECT, u8); 3],
    list_timeout_input: RECT,
    list_timeout_active: u8,
    language_btns: [(RECT, LanguageMode); 3],
    language_mode: LanguageMode,
    lang: Lang,
    hotkeys_switch: RECT,
    hotkeys_enabled: bool,
    autostart_switch: RECT,
    autostart_enabled: bool,
    settings_restore_btn: RECT,
    reconnect_footer_btn: RECT,
    exit_btn: RECT,
}

impl Default for FlyoutLayout {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            dpi: 96,
            connected: false,
            settings_toggle_btn: empty_rect(),
            close_btn: empty_rect(),
            open_wl_btn: empty_rect(),
            reconnect_btn: empty_rect(),
            devices_card: empty_rect(),
            restore_hidden_btn: empty_rect(),
            hidden_count: 0,
            device_rows: Vec::new(),
            master_row: empty_rect(),
            master_mute_btn: empty_rect(),
            master_slider: empty_rect(),
            master_level: 0.0,
            master_muted: false,
            master_device_id: String::new(),
            master_output_id: String::new(),
            channels_card: empty_rect(),
            mix_tabs: Vec::new(),
            selected_mix_id: String::new(),
            selected_mix_name: String::new(),
            channel_viewport: empty_rect(),
            channel_rows: Vec::new(),
            max_scroll: 0,
            settings_card: empty_rect(),
            wheel_step_btns: [(empty_rect(), 2), (empty_rect(), 4), (empty_rect(), 5)],
            wheel_step_input: empty_rect(),
            wheel_step_active: 4,
            list_timeout_btns: [
                (empty_rect(), 1),
                (empty_rect(), 3),
                (empty_rect(), 5),
            ],
            list_timeout_input: empty_rect(),
            list_timeout_active: 3,
            language_btns: [
                (empty_rect(), LanguageMode::Auto),
                (empty_rect(), LanguageMode::Ko),
                (empty_rect(), LanguageMode::En),
            ],
            language_mode: LanguageMode::Auto,
            lang: Lang::En,
            hotkeys_switch: empty_rect(),
            hotkeys_enabled: false,
            autostart_switch: empty_rect(),
            autostart_enabled: false,
            settings_restore_btn: empty_rect(),
            reconnect_footer_btn: empty_rect(),
            exit_btn: empty_rect(),
        }
    }
}

struct PaintCache {
    dpi: u32,
    font_title: HFONT,
    font_sec: HFONT,
    font_body: HFONT,
    font_body_semi: HFONT,
    font_small: HFONT,
    font_tiny: HFONT,
    emblem_sz: i32,
    emblem_bmp: HBITMAP,
    glyph_sz: i32,
    cog_idle: HBITMAP,
    cog_hover: HBITMAP,
    cog_active: HBITMAP,
    refresh_idle: HBITMAP,
    refresh_hover: HBITMAP,
    power_idle: HBITMAP,
    power_hover: HBITMAP,
    close_idle: HBITMAP,
    close_hover: HBITMAP,
    back_bmp: HBITMAP,
    back_w: i32,
    back_h: i32,
    pen_speaker_text: HPEN,
    pen_speaker_muted: HPEN,
}

impl Default for PaintCache {
    fn default() -> Self {
        Self {
            dpi: 0,
            font_title: null_mut(),
            font_sec: null_mut(),
            font_body: null_mut(),
            font_body_semi: null_mut(),
            font_small: null_mut(),
            font_tiny: null_mut(),
            emblem_sz: 0,
            emblem_bmp: null_mut(),
            glyph_sz: 0,
            cog_idle: null_mut(),
            cog_hover: null_mut(),
            cog_active: null_mut(),
            refresh_idle: null_mut(),
            refresh_hover: null_mut(),
            power_idle: null_mut(),
            power_hover: null_mut(),
            close_idle: null_mut(),
            close_hover: null_mut(),
            back_bmp: null_mut(),
            back_w: 0,
            back_h: 0,
            pen_speaker_text: null_mut(),
            pen_speaker_muted: null_mut(),
        }
    }
}

impl PaintCache {
    unsafe fn ensure(&mut self, dpi: u32) {
        if self.dpi == dpi && !self.font_title.is_null() {
            return;
        }
        self.clear();
        self.dpi = dpi;
        self.font_title = make_font(dpi, 13, FW_BOLD);
        self.font_sec = make_font(dpi, 10, FW_SEMIBOLD);
        self.font_body = make_font(dpi, 12, FW_NORMAL);
        self.font_body_semi = make_font(dpi, 12, FW_SEMIBOLD);
        self.font_small = make_font(dpi, 11, FW_MEDIUM);
        self.font_tiny = make_font(dpi, 9, FW_NORMAL);

        self.emblem_sz = scale_px(24, dpi);
        self.emblem_bmp = create_emblem_bmp_on_bg(self.emblem_sz, (17, 24, 39));

        self.glyph_sz = scale_px(20, dpi).max(16);
        self.cog_idle = create_cogwheel_bmp(self.glyph_sz, (30, 44, 69), (168, 188, 216));
        self.cog_hover = create_cogwheel_bmp(self.glyph_sz, (37, 55, 87), (238, 244, 255));
        self.cog_active = create_cogwheel_bmp(self.glyph_sz, (21, 60, 74), (20, 200, 184));
        self.refresh_idle = create_refresh_bmp(self.glyph_sz, (30, 44, 69), (168, 188, 216));
        self.refresh_hover = create_refresh_bmp(self.glyph_sz, (37, 55, 87), (238, 244, 255));
        self.power_idle = create_power_bmp(self.glyph_sz, (30, 44, 69), (218, 168, 178));
        self.power_hover = create_power_bmp(self.glyph_sz, (76, 34, 48), (255, 196, 202));
        self.close_idle = create_close_bmp(self.glyph_sz, (30, 44, 69), (168, 188, 216));
        self.close_hover = create_close_bmp(self.glyph_sz, (37, 55, 87), (238, 244, 255));

        let stroke_w = scale_px(1, dpi).max(1);
        if stroke_w > 1 {
            self.pen_speaker_text = CreatePen(PS_SOLID as i32, stroke_w, COL_TEXT);
            self.pen_speaker_muted = CreatePen(PS_SOLID as i32, stroke_w, COL_MUTED);
        }
    }

    unsafe fn ensure_backbuffer(&mut self, hdc: HDC, w: i32, h: i32) -> HBITMAP {
        if self.back_w == w && self.back_h == h && !self.back_bmp.is_null() {
            return self.back_bmp;
        }
        if !self.back_bmp.is_null() {
            let _ = DeleteObject(self.back_bmp as _);
        }
        self.back_bmp = CreateCompatibleBitmap(hdc, w, h);
        self.back_w = w;
        self.back_h = h;
        self.back_bmp
    }

    unsafe fn clear(&mut self) {
        for obj in [
            self.font_title as *mut std::ffi::c_void,
            self.font_sec as _,
            self.font_body as _,
            self.font_body_semi as _,
            self.font_small as _,
            self.font_tiny as _,
            self.emblem_bmp as _,
            self.cog_idle as _,
            self.cog_hover as _,
            self.cog_active as _,
            self.refresh_idle as _,
            self.refresh_hover as _,
            self.power_idle as _,
            self.power_hover as _,
            self.close_idle as _,
            self.close_hover as _,
            self.back_bmp as _,
            self.pen_speaker_text as _,
            self.pen_speaker_muted as _,
        ] {
            if !obj.is_null() {
                let _ = DeleteObject(obj);
            }
        }
        self.dpi = 0;
        self.font_title = null_mut();
        self.font_sec = null_mut();
        self.font_body = null_mut();
        self.font_body_semi = null_mut();
        self.font_small = null_mut();
        self.font_tiny = null_mut();
        self.emblem_sz = 0;
        self.emblem_bmp = null_mut();
        self.glyph_sz = 0;
        self.cog_idle = null_mut();
        self.cog_hover = null_mut();
        self.cog_active = null_mut();
        self.refresh_idle = null_mut();
        self.refresh_hover = null_mut();
        self.power_idle = null_mut();
        self.power_hover = null_mut();
        self.close_idle = null_mut();
        self.close_hover = null_mut();
        self.back_bmp = null_mut();
        self.back_w = 0;
        self.back_h = 0;
        self.pen_speaker_text = null_mut();
        self.pen_speaker_muted = null_mut();
    }
}

impl Drop for PaintCache {
    fn drop(&mut self) {
        unsafe {
            self.clear();
        }
    }
}

struct FlyoutCtx {
    hwnd: HWND,
    tray_hwnd: HWND,
    tray_uid: u32,
    wl: WaveLinkHandle,
    config: Rc<RefCell<Config>>,
    on_tray_sync: TrayNotifyFn,
    on_open_wl: OpenWaveLinkFn,
    layout: FlyoutLayout,
    cache: PaintCache,
    hover: HoverTarget,
    drag: DragTarget,
    editing: InputField,
    input_buf: String,
    input_replace: bool,
    scroll_offset: i32,
    settings_open: bool,
    last_hide_tick: u64,
    last_rpc_tick: u64,
    suppress_deactivate: bool,
    tracking_leave: bool,
}

pub struct FlyoutWindow {
    hwnd: HWND,
}

impl FlyoutWindow {
    pub fn new(
        hinstance: HINSTANCE,
        tray_hwnd: HWND,
        tray_uid: u32,
        wl: WaveLinkHandle,
        config: Rc<RefCell<Config>>,
        on_tray_sync: TrayNotifyFn,
        on_open_wl: OpenWaveLinkFn,
    ) -> Self {
        unsafe {
            let class_name = to_wide(FLYOUT_CLASS);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(flyout_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class_name.as_ptr(),
                to_wide("GemiHop").as_ptr(),
                WS_POPUP,
                0,
                0,
                368,
                440,
                null_mut(),
                null_mut(),
                hinstance,
                null_mut(),
            );

            let ctx = Box::new(FlyoutCtx {
                hwnd,
                tray_hwnd,
                tray_uid,
                wl,
                config,
                on_tray_sync,
                on_open_wl,
                layout: FlyoutLayout::default(),
                cache: PaintCache::default(),
                hover: HoverTarget::None,
                drag: DragTarget::None,
                editing: InputField::None,
                input_buf: String::new(),
                input_replace: false,
                scroll_offset: 0,
                settings_open: false,
                last_hide_tick: 0,
                last_rpc_tick: 0,
                suppress_deactivate: false,
                tracking_leave: false,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(ctx) as isize);
            apply_dwm_popup_style(hwnd);

            Self { hwnd }
        }
    }

    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) != 0 }
    }

    pub fn last_hide_tick(&self) -> u64 {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *const FlyoutCtx;
            if ptr.is_null() {
                0
            } else {
                (*ptr).last_hide_tick
            }
        }
    }

    pub fn show(&self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut FlyoutCtx;
            if ptr.is_null() {
                return;
            }
            let ctx = &mut *ptr;
            ctx.scroll_offset = 0;
            ctx.settings_open = false;
            ctx.editing = InputField::None;
            ctx.input_buf.clear();
            ctx.input_replace = false;
            ctx.hover = HoverTarget::None;
            ctx.drag = DragTarget::None;
            reposition_flyout(ctx, true);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = InvalidateRect(self.hwnd, null(), 0);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut FlyoutCtx;
            if !ptr.is_null() {
                let ctx = &mut *ptr;
                let _ = commit_input_edit(ctx);
                hide_flyout_ctx(ctx);
            } else {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                trim_working_set();
            }
        }
    }

    pub fn refresh_if_visible(&self) {
        unsafe {
            if IsWindowVisible(self.hwnd) == 0 {
                return;
            }
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut FlyoutCtx;
            if ptr.is_null() {
                return;
            }
            let ctx = &mut *ptr;
            if ctx.drag == DragTarget::None {
                reposition_flyout(ctx, false);
            }
            let _ = InvalidateRect(self.hwnd, null(), 0);
        }
    }
}

impl Drop for FlyoutWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn mix_accent_palette(name: &str) -> (u32, u32) {
    let lower = name.to_ascii_lowercase();
    if lower.contains("stream") {
        (rgb(255, 148, 82), rgb(61, 41, 48)) // Twintail warm coral-gold
    } else if lower.contains("chat") {
        (rgb(52, 211, 153), rgb(22, 58, 59)) // Mint teal
    } else if lower.contains("personal") {
        (rgb(77, 163, 255), rgb(24, 50, 84)) // Gemini sky blue
    } else {
        (COL_TEAL, COL_TEAL_BG)
    }
}

fn max_flyout_height(tray_hwnd: HWND, tray_uid: u32) -> i32 {
    unsafe {
        let mut cursor: POINT = zeroed();
        let _ = GetCursorPos(&mut cursor);
        let anchor = get_tray_icon_rect(tray_hwnd, tray_uid);
        let monitor = if let Some(rc) = anchor {
            MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
        };
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut mi) != 0 {
            let work_h = mi.rcWork.bottom - mi.rcWork.top;
            (work_h * 78 / 100).max(360)
        } else {
            680
        }
    }
}

fn layout_presets_with_input(
    presets: [u8; 3],
    sy: i32,
    row_h: i32,
    right_edge: i32,
    dpi: u32,
) -> ([(RECT, u8); 3], RECT) {
    let s = |dip: i32| scale_px(dip, dpi);
    let pill_w = s(36);
    let pill_h = s(22);
    let pill_gap = s(5);
    let input_gap = s(8);
    let input_w = s(52);
    let top = sy + (row_h - pill_h) / 2;
    let total_w = pill_w * 3 + pill_gap * 2 + input_gap + input_w;
    let mut px = right_edge - total_w;
    let mut btns = [(empty_rect(), 0); 3];
    for (idx, val) in presets.into_iter().enumerate() {
        btns[idx] = (
            RECT {
                left: px,
                top,
                right: px + pill_w,
                bottom: top + pill_h,
            },
            val,
        );
        px += pill_w + pill_gap;
    }
    let input_rc = RECT {
        left: right_edge - input_w,
        top,
        right: right_edge,
        bottom: top + pill_h,
    };
    (btns, input_rc)
}

fn layout_settings_card(
    layout: &mut FlyoutLayout,
    y: &mut i32,
    outer: i32,
    card_pad: i32,
    card_inner_w: i32,
    width: i32,
    cfg: &Config,
    dpi: u32,
) {
    let s = |dip: i32| scale_px(dip, dpi);
    let card_top = *y;
    let mut sy = card_top + card_pad;
    let right_edge = outer + card_pad + card_inner_w;

    layout.wheel_step_active = cfg.wheel_step;
    layout.list_timeout_active = cfg.list_timeout_sec;
    layout.language_mode = cfg.language;
    layout.lang = resolve_lang(cfg.language);
    layout.hotkeys_enabled = cfg.hotkeys_enabled;
    layout.autostart_enabled = is_autostart_enabled();

    let row_h = s(28);
    // Row 1: Wheel step (3 presets: 2%, 4%, 5% + custom input 1-25%)
    let (ws_btns, ws_input) = layout_presets_with_input([2, 4, 5], sy, row_h, right_edge, dpi);
    layout.wheel_step_btns = ws_btns;
    layout.wheel_step_input = ws_input;
    sy += row_h + s(4);

    // Row 2: Device list timeout (3 presets: 1s, 3s, 5s + custom input 1-30s)
    let (lt_btns, lt_input) = layout_presets_with_input([1, 3, 5], sy, row_h, right_edge, dpi);
    layout.list_timeout_btns = lt_btns;
    layout.list_timeout_input = lt_input;
    sy += row_h + s(4);

    // Row 3: Language (Auto / 한국어 / English), aligned to 178 DIP width
    let pill_h = s(22);
    let lang_top = sy + (row_h - pill_h) / 2;
    let lang_widths = [s(52), s(54), s(60)];
    let lang_gap = s(6);
    let total_lang_w = lang_widths[0] + lang_widths[1] + lang_widths[2] + lang_gap * 2;
    let mut lx = right_edge - total_lang_w;
    for (idx, (mode, w)) in [
        (LanguageMode::Auto, lang_widths[0]),
        (LanguageMode::Ko, lang_widths[1]),
        (LanguageMode::En, lang_widths[2]),
    ]
    .into_iter()
    .enumerate()
    {
        layout.language_btns[idx] = (
            RECT {
                left: lx,
                top: lang_top,
                right: lx + w,
                bottom: lang_top + pill_h,
            },
            mode,
        );
        lx += w + lang_gap;
    }
    sy += row_h + s(4);

    // Row 4: Global hotkeys toggle
    let r2_h = s(34);
    let sw_w = s(38);
    let sw_h = s(20);
    layout.hotkeys_switch = RECT {
        left: right_edge - sw_w,
        top: sy + (r2_h - sw_h) / 2,
        right: right_edge,
        bottom: sy + (r2_h + sw_h) / 2,
    };
    sy += r2_h + s(4);

    // Row 3: Windows Autostart toggle
    let r3_h = s(28);
    layout.autostart_switch = RECT {
        left: right_edge - sw_w,
        top: sy + (r3_h - sw_h) / 2,
        right: right_edge,
        bottom: sy + (r3_h + sw_h) / 2,
    };
    sy += r3_h;

    // Row 4: Restore hidden devices (if any)
    if !cfg.hidden_devices.is_empty() {
        sy += s(4);
        let r4_h = s(26);
        let rb_w = s(96);
        let rb_h = s(22);
        layout.settings_restore_btn = RECT {
            left: right_edge - rb_w,
            top: sy + (r4_h - rb_h) / 2,
            right: right_edge,
            bottom: sy + (r4_h + rb_h) / 2,
        };
        sy += r4_h;
    }

    sy += card_pad;
    layout.settings_card = RECT {
        left: outer,
        top: card_top,
        right: width - outer,
        bottom: sy,
    };
    *y = sy + s(8);
}

fn layout_footer(layout: &mut FlyoutLayout, y: &mut i32, outer: i32, width: i32, dpi: u32) {
    let s = |dip: i32| scale_px(dip, dpi);
    let sz = s(28);
    let gap = s(6);
    layout.exit_btn = RECT {
        left: width - outer - sz,
        top: *y,
        right: width - outer,
        bottom: *y + sz,
    };
    layout.reconnect_footer_btn = RECT {
        left: layout.exit_btn.left - gap - sz,
        top: *y,
        right: layout.exit_btn.left - gap,
        bottom: *y + sz,
    };
    *y += sz;
}

fn compute_layout(ctx: &mut FlyoutCtx, state: &WaveLinkState, dpi: u32) {
    let cfg = ctx.config.borrow();
    let s = |dip: i32| scale_px(dip, dpi);

    let width = s(368);
    let outer = s(12);
    let card_pad = s(10);
    let inner_w = width - outer * 2;
    let card_inner_w = inner_w - card_pad * 2;

    let mut layout = FlyoutLayout {
        width,
        dpi,
        connected: state.connected,
        hidden_count: cfg.hidden_devices.len(),
        language_mode: cfg.language,
        lang: resolve_lang(cfg.language),
        ..Default::default()
    };

    let mut y = outer + s(2);

    // Header row: [Emblem] GemiHop (dot)        [Cogwheel] [Open Wave Link] [Close]
    let header_h = s(32);
    let btn_w = s(104);
    let btn_h = s(28);
    let btn_top = y + (header_h - btn_h) / 2;
    let close_sz = s(28);
    layout.close_btn = RECT {
        left: width - outer - close_sz,
        top: btn_top,
        right: width - outer,
        bottom: btn_top + close_sz,
    };
    layout.open_wl_btn = RECT {
        left: layout.close_btn.left - s(6) - btn_w,
        top: btn_top,
        right: layout.close_btn.left - s(6),
        bottom: btn_top + btn_h,
    };
    let cog_sz = s(28);
    layout.settings_toggle_btn = RECT {
        left: layout.open_wl_btn.left - s(6) - cog_sz,
        top: btn_top,
        right: layout.open_wl_btn.left - s(6),
        bottom: btn_top + cog_sz,
    };
    y += header_h + s(8);

    // Collapsible Settings Card expands directly below header
    if ctx.settings_open {
        layout_settings_card(
            &mut layout,
            &mut y,
            outer,
            card_pad,
            card_inner_w,
            width,
            &cfg,
            dpi,
        );
    }

    let footer_reserve = s(28) + outer;

    if !state.connected {
        let card_h = s(96);
        layout.devices_card = RECT {
            left: outer,
            top: y,
            right: width - outer,
            bottom: y + card_h,
        };
        let rbtn_w = s(108);
        let rbtn_h = s(28);
        layout.reconnect_btn = RECT {
            left: (width - rbtn_w) / 2,
            top: y + s(52),
            right: (width + rbtn_w) / 2,
            bottom: y + s(52) + rbtn_h,
        };
        y += card_h + s(8);
        layout_footer(&mut layout, &mut y, outer, width, dpi);
        layout.height = y + outer;
        ctx.layout = layout;
        return;
    }

    // Output devices card
    let card_top = y;
    let mut cy = card_top + card_pad;
    if !cfg.hidden_devices.is_empty() {
        let rb_w = s(98);
        layout.restore_hidden_btn = RECT {
            left: outer + card_pad + card_inner_w - rb_w,
            top: cy - s(1),
            right: outer + card_pad + card_inner_w,
            bottom: cy + s(18),
        };
    }
    cy += s(22);

    let visible_devices: Vec<_> = state
        .output_devices
        .iter()
        .filter(|d| !cfg.is_hidden(&d.id))
        .collect();
    let devices_to_show = if visible_devices.is_empty() {
        state.output_devices.iter().collect::<Vec<_>>()
    } else {
        visible_devices
    };

    let active_ids = state
        .active_output()
        .map(|(d, o)| (d.id.as_str(), o.id.as_str()));

    let row_h = s(30);
    for dev in &devices_to_show {
        let Some(out) = dev.outputs.first() else {
            continue;
        };
        let is_active = active_ids
            .map(|(ad, ao)| ad == dev.id && (ao.is_empty() || ao == out.id))
            .unwrap_or(false);
        layout.device_rows.push(DeviceHit {
            rect: RECT {
                left: outer + card_pad,
                top: cy,
                right: outer + card_pad + card_inner_w,
                bottom: cy + row_h,
            },
            device_id: dev.id.clone(),
            output_id: out.id.clone(),
            display_name: if dev.display_name.is_empty() {
                dev.name.clone()
            } else {
                dev.display_name.clone()
            },
            level: out.level,
            is_muted: out.is_muted,
            is_active,
        });
        cy += row_h + s(2);
    }

    if let Some((adev, aout)) = state.active_output() {
        cy += s(6);
        let master_h = s(30);
        let mute_sz = s(24);
        let pct_w = s(40);
        layout.master_row = RECT {
            left: outer + card_pad,
            top: cy,
            right: outer + card_pad + card_inner_w,
            bottom: cy + master_h,
        };
        layout.master_mute_btn = RECT {
            left: outer + card_pad,
            top: cy + (master_h - mute_sz) / 2,
            right: outer + card_pad + mute_sz,
            bottom: cy + (master_h + mute_sz) / 2,
        };
        layout.master_slider = RECT {
            left: layout.master_mute_btn.right + s(8),
            top: cy,
            right: outer + card_pad + card_inner_w - pct_w - s(4),
            bottom: cy + master_h,
        };
        layout.master_level = aout.level;
        layout.master_muted = aout.is_muted;
        layout.master_device_id = adev.id.clone();
        layout.master_output_id = aout.id.clone();
        cy += master_h;
    }

    cy += card_pad;
    layout.devices_card = RECT {
        left: outer,
        top: card_top,
        right: width - outer,
        bottom: cy,
    };
    y = cy + s(8);

    // Channels mixer card
    if let Some(selected_mix) = state.active_mix_id(cfg.selected_mix_id.as_deref()) {
        layout.selected_mix_id = selected_mix.clone();
        layout.selected_mix_name = state
            .mixes
            .iter()
            .find(|m| m.id == selected_mix)
            .map(|m| m.name.clone())
            .unwrap_or_default();

        let ch_card_top = y;
        let mut my = ch_card_top + card_pad;

        let tab_h = s(26);
        if !state.mixes.is_empty() {
            let gap = s(6);
            let count = state.mixes.len() as i32;
            let tab_w = ((card_inner_w - gap * (count - 1)) / count).max(s(60));
            let mut tx = outer + card_pad;
            for (idx, mix) in state.mixes.iter().enumerate() {
                let right = if idx + 1 == state.mixes.len() {
                    outer + card_pad + card_inner_w
                } else {
                    tx + tab_w
                };
                layout.mix_tabs.push(MixTabHit {
                    rect: RECT {
                        left: tx,
                        top: my,
                        right,
                        bottom: my + tab_h,
                    },
                    id: mix.id.clone(),
                    name: mix.name.clone(),
                    is_selected: mix.id == selected_mix,
                });
                tx = right + gap;
            }
            my += tab_h + s(10);
        }

        let channels_in_mix: Vec<_> = state
            .channels
            .iter()
            .filter_map(|ch| {
                ch.mixes
                    .iter()
                    .find(|m| m.id == selected_mix)
                    .map(|cm| (ch, cm))
            })
            .collect();

        let ch_row_h = s(31);
        let ch_gap = s(2);
        let total_ch_h = if channels_in_mix.is_empty() {
            s(32)
        } else {
            (channels_in_mix.len() as i32) * (ch_row_h + ch_gap) - ch_gap
        };

        let max_h = max_flyout_height(ctx.tray_hwnd, ctx.tray_uid);
        let avail_vp = (max_h - my - card_pad - s(8) - footer_reserve).max(s(100));
        let vp_h = total_ch_h.min(avail_vp);
        layout.max_scroll = (total_ch_h - vp_h).max(0);
        ctx.scroll_offset = ctx.scroll_offset.clamp(0, layout.max_scroll);

        layout.channel_viewport = RECT {
            left: outer + card_pad,
            top: my,
            right: outer + card_pad + card_inner_w,
            bottom: my + vp_h,
        };

        let scrollbar_reserve = if layout.max_scroll > 0 { s(8) } else { 0 };
        let mute_sz = s(22);
        let name_w = s(106);
        let pct_w = s(38);

        let mut ry = my - ctx.scroll_offset;
        for (ch, cm) in channels_in_mix {
            let r_left = outer + card_pad;
            let r_right = outer + card_pad + card_inner_w - scrollbar_reserve;
            let row_rect = RECT {
                left: r_left,
                top: ry,
                right: r_right,
                bottom: ry + ch_row_h,
            };
            let mute_rect = RECT {
                left: r_left,
                top: ry + (ch_row_h - mute_sz) / 2,
                right: r_left + mute_sz,
                bottom: ry + (ch_row_h + mute_sz) / 2,
            };
            let slider_left = mute_rect.right + s(6) + name_w + s(6);
            let slider_right = r_right - pct_w - s(4);
            let slider_rect = RECT {
                left: slider_left,
                top: ry,
                right: slider_right.max(slider_left + s(40)),
                bottom: ry + ch_row_h,
            };
            layout.channel_rows.push(ChannelHit {
                row_rect,
                mute_rect,
                slider_rect,
                channel_id: ch.id.clone(),
                name: ch.name.clone(),
                level: cm.level,
                is_muted: cm.is_muted,
            });
            ry += ch_row_h + ch_gap;
        }

        let ch_card_bottom = my + vp_h + card_pad;
        layout.channels_card = RECT {
            left: outer,
            top: ch_card_top,
            right: width - outer,
            bottom: ch_card_bottom,
        };
        y = ch_card_bottom + s(8);
    }

    layout_footer(&mut layout, &mut y, outer, width, dpi);

    layout.height = y + outer;
    ctx.layout = layout;
}

unsafe fn reposition_flyout(ctx: &mut FlyoutCtx, show_now: bool) {
    let dpi = GetDpiForWindow(ctx.hwnd).max(96);
    let wl = ctx.wl.clone();
    wl.with_state(|state| compute_layout(ctx, state, dpi));

    let mut cursor: POINT = zeroed();
    let _ = GetCursorPos(&mut cursor);
    let anchor = get_tray_icon_rect(ctx.tray_hwnd, ctx.tray_uid);
    let (x, y) = clamp_popup_pos(
        anchor,
        cursor,
        ctx.layout.width,
        ctx.layout.height,
        scale_px(10, dpi),
    );

    let flags = if show_now { SWP_SHOWWINDOW } else { 0 };
    let _ = SetWindowPos(
        ctx.hwnd,
        HWND_TOPMOST,
        x,
        y,
        ctx.layout.width,
        ctx.layout.height,
        flags,
    );
}

fn pt_in_rect(rc: &RECT, pt: POINT) -> bool {
    pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom
}

fn slider_ratio(rc: &RECT, x: i32, pad: i32) -> f32 {
    let left = rc.left + pad;
    let right = rc.right - pad;
    let span = (right - left).max(1);
    let ratio = ((x - left) as f32) / (span as f32);
    let pct = (ratio.clamp(0.0, 1.0) * 100.0).round();
    pct / 100.0
}

fn hit_test(ctx: &FlyoutCtx, pt: POINT) -> HoverTarget {
    let l = &ctx.layout;
    if pt_in_rect(&l.settings_toggle_btn, pt) {
        return HoverTarget::SettingsToggle;
    }
    if pt_in_rect(&l.close_btn, pt) {
        return HoverTarget::CloseBtn;
    }
    if pt_in_rect(&l.open_wl_btn, pt) {
        return HoverTarget::OpenWaveLink;
    }
    if pt_in_rect(&l.reconnect_footer_btn, pt) {
        return HoverTarget::ReconnectFooter;
    }
    if pt_in_rect(&l.exit_btn, pt) {
        return HoverTarget::ExitBtn;
    }
    if ctx.settings_open {
        for (rc, step) in &l.wheel_step_btns {
            if pt_in_rect(rc, pt) {
                return HoverTarget::WheelStep(*step);
            }
        }
        if pt_in_rect(&l.wheel_step_input, pt) {
            return HoverTarget::WheelStepInput;
        }
        for (rc, sec) in &l.list_timeout_btns {
            if pt_in_rect(rc, pt) {
                return HoverTarget::ListTimeout(*sec);
            }
        }
        if pt_in_rect(&l.list_timeout_input, pt) {
            return HoverTarget::ListTimeoutInput;
        }
        for (rc, mode) in &l.language_btns {
            if pt_in_rect(rc, pt) {
                return HoverTarget::LanguageOption(*mode);
            }
        }
        if pt_in_rect(&l.hotkeys_switch, pt) {
            return HoverTarget::ToggleHotkeys;
        }
        if pt_in_rect(&l.autostart_switch, pt) {
            return HoverTarget::ToggleAutostart;
        }
        if l.hidden_count > 0 && pt_in_rect(&l.settings_restore_btn, pt) {
            return HoverTarget::RestoreHidden;
        }
    }
    if !l.connected {
        if pt_in_rect(&l.reconnect_btn, pt) {
            return HoverTarget::Reconnect;
        }
        return HoverTarget::None;
    }
    if l.hidden_count > 0 && pt_in_rect(&l.restore_hidden_btn, pt) {
        return HoverTarget::RestoreHidden;
    }
    for (i, d) in l.device_rows.iter().enumerate() {
        if pt_in_rect(&d.rect, pt) {
            return HoverTarget::DeviceRow(i);
        }
    }
    if pt_in_rect(&l.master_mute_btn, pt) {
        return HoverTarget::MasterMute;
    }
    if pt_in_rect(&l.master_slider, pt) {
        return HoverTarget::MasterSlider;
    }
    for (i, t) in l.mix_tabs.iter().enumerate() {
        if pt_in_rect(&t.rect, pt) {
            return HoverTarget::MixTab(i);
        }
    }
    if pt_in_rect(&l.channel_viewport, pt) {
        for (i, ch) in l.channel_rows.iter().enumerate() {
            if pt_in_rect(&ch.mute_rect, pt) {
                return HoverTarget::ChannelMute(i);
            }
            if pt_in_rect(&ch.slider_rect, pt) {
                return HoverTarget::ChannelSlider(i);
            }
        }
    }
    HoverTarget::None
}

fn commit_input_edit(ctx: &mut FlyoutCtx) -> bool {
    let field = ctx.editing;
    if field == InputField::None {
        return false;
    }
    let buf = std::mem::take(&mut ctx.input_buf);
    ctx.editing = InputField::None;
    ctx.input_replace = false;
    match field {
        InputField::None => false,
        InputField::WheelStep => {
            if let Some(v) = parse_clamped_u8(&buf, 1, 25) {
                let mut c = ctx.config.borrow_mut();
                c.wheel_step = v;
                c.save();
                ctx.layout.wheel_step_active = v;
                return true;
            }
            false
        }
        InputField::ListTimeout => {
            if let Some(v) = parse_clamped_u8(&buf, 1, 30) {
                let mut c = ctx.config.borrow_mut();
                c.list_timeout_sec = v;
                c.save();
                ctx.layout.list_timeout_active = v;
                return true;
            }
            false
        }
    }
}

fn start_input_edit(ctx: &mut FlyoutCtx, field: InputField) {
    if ctx.editing != InputField::None && ctx.editing != field {
        let _ = commit_input_edit(ctx);
    }
    let current = match field {
        InputField::None => return,
        InputField::WheelStep => ctx.layout.wheel_step_active,
        InputField::ListTimeout => ctx.layout.list_timeout_active,
    };
    ctx.editing = field;
    ctx.input_buf = current.to_string();
    ctx.input_replace = true;
}

unsafe fn hide_flyout_ctx(ctx: &mut FlyoutCtx) {
    ctx.drag = DragTarget::None;
    ctx.hover = HoverTarget::None;
    ctx.settings_open = false;
    ctx.editing = InputField::None;
    ctx.input_buf.clear();
    ctx.input_replace = false;
    ctx.last_hide_tick = GetTickCount64();
    ctx.cache.clear();
    let _ = ShowWindow(ctx.hwnd, SW_HIDE);
    trim_working_set();
}

unsafe extern "system" fn flyout_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut FlyoutCtx;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ctx = &mut *ptr;

    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            if (lparam as u32 & 0xFFFF) == HTCLIENT {
                let cursor_id = match ctx.hover {
                    HoverTarget::WheelStepInput | HoverTarget::ListTimeoutInput => IDC_IBEAM,
                    HoverTarget::None if ctx.drag == DragTarget::None => IDC_ARROW,
                    _ => IDC_HAND,
                };
                SetCursor(LoadCursorW(null_mut(), cursor_id));
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            paint_flyout(ctx);
            0
        }
        WM_ACTIVATE => {
            if (wparam as u32 & 0xFFFF) == WA_INACTIVE && !ctx.suppress_deactivate {
                let _ = commit_input_edit(ctx);
                hide_flyout_ctx(ctx);
            }
            0
        }
        WM_CHAR => {
            if ctx.editing != InputField::None {
                if let Some(ch) = char::from_u32(wparam as u32) {
                    if ch.is_ascii_digit() {
                        if ctx.input_replace {
                            ctx.input_buf.clear();
                            ctx.input_replace = false;
                        }
                        if ctx.input_buf.len() < 2 {
                            ctx.input_buf.push(ch);
                            let _ = InvalidateRect(hwnd, null(), 0);
                        }
                    }
                }
            }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            if ctx.editing != InputField::None {
                match vk {
                    VK_RETURN => {
                        let _ = commit_input_edit(ctx);
                        let _ = InvalidateRect(hwnd, null(), 0);
                        return 0;
                    }
                    VK_BACK => {
                        if ctx.input_replace {
                            ctx.input_buf.clear();
                            ctx.input_replace = false;
                        } else {
                            ctx.input_buf.pop();
                        }
                        let _ = InvalidateRect(hwnd, null(), 0);
                        return 0;
                    }
                    VK_UP | VK_DOWN => {
                        let delta: i32 = if vk == VK_UP { 1 } else { -1 };
                        let (min, max, fallback) = match ctx.editing {
                            InputField::WheelStep => (1u8, 25u8, ctx.layout.wheel_step_active),
                            InputField::ListTimeout => (1u8, 30u8, ctx.layout.list_timeout_active),
                            InputField::None => (1, 1, 1),
                        };
                        let base = parse_clamped_u8(&ctx.input_buf, min, max).unwrap_or(fallback);
                        let next = (base as i32 + delta).clamp(min as i32, max as i32) as u8;
                        ctx.input_buf = next.to_string();
                        ctx.input_replace = false;
                        let _ = InvalidateRect(hwnd, null(), 0);
                        return 0;
                    }
                    VK_ESCAPE => {
                        ctx.editing = InputField::None;
                        ctx.input_buf.clear();
                        ctx.input_replace = false;
                        let _ = InvalidateRect(hwnd, null(), 0);
                        return 0;
                    }
                    _ => {}
                }
            } else if vk == VK_ESCAPE {
                hide_flyout_ctx(ctx);
            }
            0
        }
        WM_MOUSEMOVE => {
            let pt = POINT {
                x: (lparam as i32 & 0xFFFF) as i16 as i32,
                y: ((lparam as i32 >> 16) & 0xFFFF) as i16 as i32,
            };
            if !ctx.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme) != 0 {
                    ctx.tracking_leave = true;
                }
            }

            let pad = scale_px(6, ctx.layout.dpi.max(96));
            match ctx.drag.clone() {
                DragTarget::Master {
                    device_id,
                    output_id,
                } => {
                    let lvl = slider_ratio(&ctx.layout.master_slider, pt.x, pad);
                    if (lvl - ctx.layout.master_level).abs() < 1e-4 {
                        return 0;
                    }
                    ctx.layout.master_level = lvl;
                    let now = GetTickCount64();
                    if now.saturating_sub(ctx.last_rpc_tick) >= 24 {
                        ctx.last_rpc_tick = now;
                        ctx.wl.send(WlCommand::SetOutputVolume {
                            device_id,
                            output_id,
                            level: lvl,
                        });
                        (ctx.on_tray_sync)();
                    } else if let Ok(mut st) = ctx.wl.state.lock() {
                        if let Some(d) = st.output_devices.iter_mut().find(|d| d.id == device_id) {
                            if let Some(o) = d.outputs.iter_mut().find(|o| o.id == output_id) {
                                o.level = lvl;
                            }
                        }
                    }
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                DragTarget::Channel { channel_id, mix_id } => {
                    if let Some(ch) = ctx
                        .layout
                        .channel_rows
                        .iter_mut()
                        .find(|c| c.channel_id == channel_id)
                    {
                        let lvl = slider_ratio(&ch.slider_rect, pt.x, pad);
                        if (lvl - ch.level).abs() < 1e-4 {
                            return 0;
                        }
                        ch.level = lvl;
                        let now = GetTickCount64();
                        if now.saturating_sub(ctx.last_rpc_tick) >= 24 {
                            ctx.last_rpc_tick = now;
                            ctx.wl.send(WlCommand::SetChannelMixVolume {
                                channel_id,
                                mix_id,
                                level: lvl,
                            });
                        } else if let Ok(mut st) = ctx.wl.state.lock() {
                            if let Some(c) = st.channels.iter_mut().find(|c| c.id == channel_id) {
                                if let Some(m) = c.mixes.iter_mut().find(|m| m.id == mix_id) {
                                    m.level = lvl;
                                }
                            }
                        }
                        let _ = InvalidateRect(hwnd, null(), 0);
                    }
                }
                DragTarget::None => {
                    let new_hover = hit_test(ctx, pt);
                    if new_hover != ctx.hover {
                        ctx.hover = new_hover;
                        let _ = InvalidateRect(hwnd, null(), 0);
                    }
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            ctx.tracking_leave = false;
            if ctx.drag == DragTarget::None && ctx.hover != HoverTarget::None {
                ctx.hover = HoverTarget::None;
                let _ = InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let pt = POINT {
                x: (lparam as i32 & 0xFFFF) as i16 as i32,
                y: ((lparam as i32 >> 16) & 0xFFFF) as i16 as i32,
            };
            let target = hit_test(ctx, pt);
            let editing_same = matches!(
                (&target, ctx.editing),
                (HoverTarget::WheelStepInput, InputField::WheelStep)
                    | (HoverTarget::ListTimeoutInput, InputField::ListTimeout)
            );
            if !editing_same && ctx.editing != InputField::None {
                let _ = commit_input_edit(ctx);
                let _ = InvalidateRect(hwnd, null(), 0);
            }
            let pad = scale_px(6, ctx.layout.dpi.max(96));
            match target {
                HoverTarget::OpenWaveLink => {
                    let _ = commit_input_edit(ctx);
                    (ctx.on_open_wl)();
                    hide_flyout_ctx(ctx);
                }
                HoverTarget::CloseBtn => {
                    let _ = commit_input_edit(ctx);
                    hide_flyout_ctx(ctx);
                }
                HoverTarget::Reconnect | HoverTarget::ReconnectFooter => {
                    ctx.wl.send(WlCommand::Reconnect);
                }
                HoverTarget::SettingsToggle => {
                    if ctx.settings_open {
                        let _ = commit_input_edit(ctx);
                    }
                    ctx.settings_open = !ctx.settings_open;
                    reposition_flyout(ctx, false);
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                HoverTarget::ExitBtn => {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    let _ = PostMessageW(ctx.tray_hwnd, WM_APP_EXIT, 0, 0);
                }
                HoverTarget::RestoreHidden => {
                    ctx.config.borrow_mut().show_all_devices();
                    reposition_flyout(ctx, false);
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                HoverTarget::WheelStep(step) => {
                    {
                        let mut c = ctx.config.borrow_mut();
                        c.wheel_step = step;
                        c.save();
                    }
                    ctx.layout.wheel_step_active = step;
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                HoverTarget::WheelStepInput => {
                    start_input_edit(ctx, InputField::WheelStep);
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                HoverTarget::ListTimeout(sec) => {
                    {
                        let mut c = ctx.config.borrow_mut();
                        c.list_timeout_sec = sec;
                        c.save();
                    }
                    ctx.layout.list_timeout_active = sec;
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                HoverTarget::ListTimeoutInput => {
                    start_input_edit(ctx, InputField::ListTimeout);
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                HoverTarget::LanguageOption(mode) => {
                    {
                        let mut c = ctx.config.borrow_mut();
                        c.language = mode;
                        c.save();
                    }
                    ctx.layout.language_mode = mode;
                    ctx.layout.lang = resolve_lang(mode);
                    (ctx.on_tray_sync)();
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                HoverTarget::ToggleHotkeys => {
                    let enabled = {
                        let mut c = ctx.config.borrow_mut();
                        c.hotkeys_enabled = !c.hotkeys_enabled;
                        c.save();
                        c.hotkeys_enabled
                    };
                    ctx.layout.hotkeys_enabled = enabled;
                    let _ = PostMessageW(ctx.tray_hwnd, WM_APP_SYNC_HOTKEYS, 0, 0);
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                HoverTarget::ToggleAutostart => {
                    let cur = is_autostart_enabled();
                    if set_autostart(!cur) {
                        ctx.layout.autostart_enabled = !cur;
                    }
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                HoverTarget::DeviceRow(idx) => {
                    if let Some(d) = ctx.layout.device_rows.get(idx) {
                        if !d.is_active {
                            ctx.wl.send(WlCommand::SwitchOutput {
                                device_id: d.device_id.clone(),
                                output_id: d.output_id.clone(),
                            });
                            let wl = ctx.wl.clone();
                            wl.with_state(|st| compute_layout(ctx, st, ctx.layout.dpi));
                            (ctx.on_tray_sync)();
                            let _ = InvalidateRect(hwnd, null(), 0);
                        }
                    }
                }
                HoverTarget::MasterMute => {
                    if !ctx.layout.master_device_id.is_empty() {
                        let next_muted = !ctx.layout.master_muted;
                        ctx.layout.master_muted = next_muted;
                        ctx.wl.send(WlCommand::SetOutputMute {
                            device_id: ctx.layout.master_device_id.clone(),
                            output_id: ctx.layout.master_output_id.clone(),
                            is_muted: next_muted,
                        });
                        (ctx.on_tray_sync)();
                        let _ = InvalidateRect(hwnd, null(), 0);
                    }
                }
                HoverTarget::MasterSlider => {
                    if !ctx.layout.master_device_id.is_empty() {
                        let lvl = slider_ratio(&ctx.layout.master_slider, pt.x, pad);
                        ctx.layout.master_level = lvl;
                        ctx.last_rpc_tick = GetTickCount64();
                        ctx.wl.send(WlCommand::SetOutputVolume {
                            device_id: ctx.layout.master_device_id.clone(),
                            output_id: ctx.layout.master_output_id.clone(),
                            level: lvl,
                        });
                        ctx.drag = DragTarget::Master {
                            device_id: ctx.layout.master_device_id.clone(),
                            output_id: ctx.layout.master_output_id.clone(),
                        };
                        SetCapture(hwnd);
                        (ctx.on_tray_sync)();
                        let _ = InvalidateRect(hwnd, null(), 0);
                    }
                }
                HoverTarget::MixTab(idx) => {
                    if let Some(tab) = ctx.layout.mix_tabs.get(idx) {
                        {
                            let mut cfg = ctx.config.borrow_mut();
                            cfg.selected_mix_id = Some(tab.id.clone());
                            cfg.save();
                        }
                        ctx.scroll_offset = 0;
                        reposition_flyout(ctx, false);
                        let _ = InvalidateRect(hwnd, null(), 0);
                    }
                }
                HoverTarget::ChannelMute(idx) => {
                    let mix_id = ctx.layout.selected_mix_id.clone();
                    if let Some(ch) = ctx.layout.channel_rows.get_mut(idx) {
                        let next_muted = !ch.is_muted;
                        ch.is_muted = next_muted;
                        ctx.wl.send(WlCommand::SetChannelMixMute {
                            channel_id: ch.channel_id.clone(),
                            mix_id,
                            is_muted: next_muted,
                        });
                        let _ = InvalidateRect(hwnd, null(), 0);
                    }
                }
                HoverTarget::ChannelSlider(idx) => {
                    let mix_id = ctx.layout.selected_mix_id.clone();
                    if let Some(ch) = ctx.layout.channel_rows.get_mut(idx) {
                        let lvl = slider_ratio(&ch.slider_rect, pt.x, pad);
                        ch.level = lvl;
                        ctx.last_rpc_tick = GetTickCount64();
                        ctx.wl.send(WlCommand::SetChannelMixVolume {
                            channel_id: ch.channel_id.clone(),
                            mix_id: mix_id.clone(),
                            level: lvl,
                        });
                        ctx.drag = DragTarget::Channel {
                            channel_id: ch.channel_id.clone(),
                            mix_id,
                        };
                        SetCapture(hwnd);
                        let _ = InvalidateRect(hwnd, null(), 0);
                    }
                }
                HoverTarget::None => {}
            }
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if ctx.drag != DragTarget::None {
                let drag = std::mem::replace(&mut ctx.drag, DragTarget::None);
                match drag {
                    DragTarget::Master {
                        device_id,
                        output_id,
                    } => {
                        ctx.wl.send(WlCommand::SetOutputVolume {
                            device_id,
                            output_id,
                            level: ctx.layout.master_level,
                        });
                        (ctx.on_tray_sync)();
                    }
                    DragTarget::Channel { channel_id, mix_id } => {
                        if let Some(ch) = ctx
                            .layout
                            .channel_rows
                            .iter()
                            .find(|c| c.channel_id == channel_id)
                        {
                            ctx.wl.send(WlCommand::SetChannelMixVolume {
                                channel_id,
                                mix_id,
                                level: ch.level,
                            });
                        }
                    }
                    DragTarget::None => {}
                }
                if msg == WM_LBUTTONUP {
                    let _ = ReleaseCapture();
                }
            }
            0
        }
        WM_RBUTTONUP => {
            let pt = POINT {
                x: (lparam as i32 & 0xFFFF) as i16 as i32,
                y: ((lparam as i32 >> 16) & 0xFFFF) as i16 as i32,
            };
            let clicked_dev = ctx
                .layout
                .device_rows
                .iter()
                .find(|d| pt_in_rect(&d.rect, pt))
                .map(|d| d.device_id.clone());

            let has_hidden = !ctx.config.borrow().hidden_devices.is_empty();
            if clicked_dev.is_some() || has_hidden {
                let mut screen_pt = POINT { x: 0, y: 0 };
                let _ = GetCursorPos(&mut screen_pt);

                let menu = CreatePopupMenu();
                if clicked_dev.is_some() {
                    let can_hide = ctx.layout.device_rows.len() > 1;
                    let flags = MF_STRING | if can_hide { 0 } else { MF_GRAYED };
                    let _ = AppendMenuW(
                        menu,
                        flags,
                        CMD_HIDE_DEVICE as usize,
                        to_wide(ctx.layout.lang.menu_hide_device()).as_ptr(),
                    );
                }
                if has_hidden {
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING,
                        CMD_SHOW_ALL_DEVICES as usize,
                        to_wide(ctx.layout.lang.menu_show_all_devices()).as_ptr(),
                    );
                }

                ctx.suppress_deactivate = true;
                let cmd = TrackPopupMenuEx(
                    menu,
                    TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD,
                    screen_pt.x,
                    screen_pt.y,
                    hwnd,
                    null(),
                ) as u32;
                let _ = DestroyMenu(menu);
                let _ = SetForegroundWindow(hwnd);
                ctx.suppress_deactivate = false;

                if cmd == CMD_HIDE_DEVICE {
                    if let Some(dev_id) = clicked_dev {
                        ctx.config.borrow_mut().hide_device(&dev_id);
                        reposition_flyout(ctx, false);
                        let _ = InvalidateRect(hwnd, null(), 0);
                    }
                } else if cmd == CMD_SHOW_ALL_DEVICES {
                    ctx.config.borrow_mut().show_all_devices();
                    reposition_flyout(ctx, false);
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            let raw_delta = ((wparam as u32 >> 16) as u16) as i16;
            let notches = if raw_delta > 0 {
                (raw_delta / 120).max(1) as i32
            } else if raw_delta < 0 {
                -(((-raw_delta) / 120).max(1) as i32)
            } else {
                0
            };
            if notches == 0 {
                return 0;
            }

            let mut pt = POINT {
                x: (lparam as i32 & 0xFFFF) as i16 as i32,
                y: ((lparam as i32 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut pt);

            if ctx.settings_open {
                if pt_in_rect(&ctx.layout.wheel_step_input, pt) {
                    let next = (ctx.layout.wheel_step_active as i32 + notches).clamp(1, 25) as u8;
                    {
                        let mut c = ctx.config.borrow_mut();
                        c.wheel_step = next;
                        c.save();
                    }
                    ctx.layout.wheel_step_active = next;
                    if ctx.editing == InputField::WheelStep {
                        ctx.input_buf = next.to_string();
                        ctx.input_replace = false;
                    }
                    let _ = InvalidateRect(hwnd, null(), 0);
                    return 0;
                }
                if pt_in_rect(&ctx.layout.list_timeout_input, pt) {
                    let next =
                        (ctx.layout.list_timeout_active as i32 + notches).clamp(1, 30) as u8;
                    {
                        let mut c = ctx.config.borrow_mut();
                        c.list_timeout_sec = next;
                        c.save();
                    }
                    ctx.layout.list_timeout_active = next;
                    if ctx.editing == InputField::ListTimeout {
                        ctx.input_buf = next.to_string();
                        ctx.input_replace = false;
                    }
                    let _ = InvalidateRect(hwnd, null(), 0);
                    return 0;
                }
            }

            if !ctx.layout.connected {
                return 0;
            }

            let step = ctx.config.borrow().wheel_step as i32;
            let delta_pct = notches * step;

            if pt_in_rect(&ctx.layout.master_row, pt) {
                let cur = (ctx.layout.master_level * 100.0).round() as i32;
                let next = (cur + delta_pct).clamp(0, 100);
                let lvl = next as f32 / 100.0;
                ctx.layout.master_level = lvl;
                ctx.wl.send(WlCommand::SetOutputVolume {
                    device_id: ctx.layout.master_device_id.clone(),
                    output_id: ctx.layout.master_output_id.clone(),
                    level: lvl,
                });
                (ctx.on_tray_sync)();
                let _ = InvalidateRect(hwnd, null(), 0);
                return 0;
            }

            if pt_in_rect(&ctx.layout.channel_viewport, pt) {
                let sb_zone = ctx.layout.max_scroll > 0
                    && pt.x >= ctx.layout.channel_viewport.right - scale_px(12, ctx.layout.dpi);
                if sb_zone {
                    let s_step = scale_px(28, ctx.layout.dpi);
                    ctx.scroll_offset =
                        (ctx.scroll_offset - notches * s_step).clamp(0, ctx.layout.max_scroll);
                    let wl = ctx.wl.clone();
                    wl.with_state(|st| compute_layout(ctx, st, ctx.layout.dpi));
                    let _ = InvalidateRect(hwnd, null(), 0);
                    return 0;
                }

                let mix_id = ctx.layout.selected_mix_id.clone();
                if let Some(ch) = ctx
                    .layout
                    .channel_rows
                    .iter_mut()
                    .find(|c| pt_in_rect(&c.row_rect, pt))
                {
                    let cur = (ch.level * 100.0).round() as i32;
                    let next = (cur + delta_pct).clamp(0, 100);
                    let lvl = next as f32 / 100.0;
                    ch.level = lvl;
                    ctx.wl.send(WlCommand::SetChannelMixVolume {
                        channel_id: ch.channel_id.clone(),
                        mix_id,
                        level: lvl,
                    });
                    let _ = InvalidateRect(hwnd, null(), 0);
                } else if ctx.layout.max_scroll > 0 {
                    let s_step = scale_px(28, ctx.layout.dpi);
                    ctx.scroll_offset =
                        (ctx.scroll_offset - notches * s_step).clamp(0, ctx.layout.max_scroll);
                    let wl = ctx.wl.clone();
                    wl.with_state(|st| compute_layout(ctx, st, ctx.layout.dpi));
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_DESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn make_font(dpi: u32, dip: i32, weight: u32) -> HFONT {
    CreateFontW(
        -scale_px(dip, dpi),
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
        to_wide("Malgun Gothic").as_ptr(),
    )
}

pub(crate) unsafe fn draw_round_box(
    hdc: HDC,
    rc: &RECT,
    radius: i32,
    fill_color: u32,
    border_color: Option<u32>,
) {
    let _ = SelectObject(hdc, GetStockObject(DC_BRUSH as i32));
    let _ = SetDCBrushColor(hdc, fill_color);
    if let Some(bc) = border_color {
        let _ = SelectObject(hdc, GetStockObject(DC_PEN as i32));
        let _ = SetDCPenColor(hdc, bc);
    } else {
        let _ = SelectObject(hdc, GetStockObject(NULL_PEN as i32));
    }
    let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius, radius);
}

fn sdf_arc(px: f32, py: f32, cx: f32, cy: f32, r: f32, t: f32, deg_start: f32, deg_end: f32) -> f32 {
    let dx = px - cx;
    let dy = py - cy;
    let mut ang = dy.atan2(dx).to_degrees();
    if ang < 0.0 {
        ang += 360.0;
    }
    let span = (deg_end - deg_start).rem_euclid(360.0);
    let rel = (ang - deg_start).rem_euclid(360.0);
    if rel <= span {
        return (dx.hypot(dy) - r).abs() - t;
    }
    let a1 = deg_start.to_radians();
    let a2 = deg_end.to_radians();
    let d1 = (px - (cx + r * a1.cos())).hypot(py - (cy + r * a1.sin())) - t;
    let d2 = (px - (cx + r * a2.cos())).hypot(py - (cy + r * a2.sin())) - t;
    d1.min(d2)
}

fn sdf_capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let ex = bx - ax;
    let ey = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let len2 = ex * ex + ey * ey;
    let h = if len2 > 0.0 {
        ((wx * ex + wy * ey) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (wx - ex * h).hypot(wy - ey * h) - r
}

fn sdf_tri(px: f32, py: f32, pts: [(f32, f32); 3]) -> f32 {
    let edge_d = |ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let ex = bx - ax;
        let ey = by - ay;
        let wx = px - ax;
        let wy = py - ay;
        let len2 = ex * ex + ey * ey;
        let h = if len2 > 0.0 {
            ((wx * ex + wy * ey) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (wx - ex * h).hypot(wy - ey * h)
    };
    let cross = |ax: f32, ay: f32, bx: f32, by: f32| -> f32 { ax * by - ay * bx };
    let [(x0, y0), (x1, y1), (x2, y2)] = pts;
    let d = edge_d(x0, y0, x1, y1)
        .min(edge_d(x1, y1, x2, y2))
        .min(edge_d(x2, y2, x0, y0));
    let c0 = cross(x1 - x0, y1 - y0, px - x0, py - y0);
    let c1 = cross(x2 - x1, y2 - y1, px - x1, py - y1);
    let c2 = cross(x0 - x2, y0 - y2, px - x2, py - y2);
    let inside = (c0 >= 0.0 && c1 >= 0.0 && c2 >= 0.0) || (c0 <= 0.0 && c1 <= 0.0 && c2 <= 0.0);
    if inside {
        -d
    } else {
        d
    }
}

unsafe fn create_sdf_bmp<F: Fn(f32, f32) -> f32>(
    sz: i32,
    bg_rgb: (u8, u8, u8),
    fg_rgb: (u8, u8, u8),
    sdf: F,
) -> HBITMAP {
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

    let pixels = std::slice::from_raw_parts_mut(bits as *mut [u8; 4], (sz * sz) as usize);
    let sz_f = sz as f32;
    let aa = 1.0 / sz_f;
    for y in 0..sz {
        for x in 0..sz {
            let u = (x as f32 + 0.5) / sz_f;
            let v = (y as f32 + 0.5) / sz_f;
            let cov = (0.5 - sdf(u, v) / aa).clamp(0.0, 1.0);
            let cr = (bg_rgb.0 as f32 * (1.0 - cov) + fg_rgb.0 as f32 * cov).round() as u8;
            let cg = (bg_rgb.1 as f32 * (1.0 - cov) + fg_rgb.1 as f32 * cov).round() as u8;
            let cb = (bg_rgb.2 as f32 * (1.0 - cov) + fg_rgb.2 as f32 * cov).round() as u8;
            pixels[(y * sz + x) as usize] = [cb, cg, cr, 255];
        }
    }

    hbm
}

unsafe fn create_cogwheel_bmp(sz: i32, bg_rgb: (u8, u8, u8), fg_rgb: (u8, u8, u8)) -> HBITMAP {
    create_sdf_bmp(sz, bg_rgb, fg_rgb, |u, v| {
        let dx = u - 0.50;
        let dy = v - 0.50;
        let dist = dx.hypot(dy);
        let ang = dy.atan2(dx);
        let sector = std::f32::consts::FRAC_PI_4;
        let folded = (ang + sector * 0.5).rem_euclid(sector) - sector * 0.5;
        let rx = dist * folded.cos();
        let ry = (dist * folded.sin()).abs();
        let bx = (rx - 0.31).abs() - 0.068;
        let by = ry - 0.050;
        let tooth = bx.max(0.0).hypot(by.max(0.0)) + bx.max(by).min(0.0) - 0.014;
        let outer_disk = dist - 0.27;
        let gear_body = outer_disk.min(tooth);
        let inner_bore = 0.13 - dist;
        gear_body.max(inner_bore)
    })
}

unsafe fn create_refresh_bmp(sz: i32, bg_rgb: (u8, u8, u8), fg_rgb: (u8, u8, u8)) -> HBITMAP {
    let cx = 0.47f32;
    let cy = 0.50f32;
    let r = 0.30f32;
    let t = 0.055f32;
    let deg_start = 52.0f32;
    let deg_end = 322.0f32;
    let er = deg_end.to_radians();
    let (nx, ny) = (er.cos(), er.sin());
    let (ux, uy) = (-ny, nx);
    let (bx, by) = (cx + r * nx, cy + r * ny);
    let tri = [
        (bx + ux * 0.16 + nx * 0.02, by + uy * 0.16 + ny * 0.02),
        (bx - ux * 0.09 + nx * 0.21, by - uy * 0.09 + ny * 0.21),
        (bx - ux * 0.09 - nx * 0.18, by - uy * 0.09 - ny * 0.18),
    ];

    create_sdf_bmp(sz, bg_rgb, fg_rgb, |u, v| {
        sdf_arc(u, v, cx, cy, r, t, deg_start, deg_end).min(sdf_tri(u, v, tri))
    })
}

unsafe fn create_power_bmp(sz: i32, bg_rgb: (u8, u8, u8), fg_rgb: (u8, u8, u8)) -> HBITMAP {
    create_sdf_bmp(sz, bg_rgb, fg_rgb, |u, v| {
        let arc = sdf_arc(u, v, 0.50, 0.52, 0.30, 0.056, -42.0, 222.0);
        let stem = sdf_capsule(u, v, 0.50, 0.14, 0.50, 0.44, 0.056);
        arc.min(stem)
    })
}

unsafe fn create_close_bmp(sz: i32, bg_rgb: (u8, u8, u8), fg_rgb: (u8, u8, u8)) -> HBITMAP {
    create_sdf_bmp(sz, bg_rgb, fg_rgb, |u, v| {
        let a = sdf_capsule(u, v, 0.27, 0.27, 0.73, 0.73, 0.056);
        let b = sdf_capsule(u, v, 0.73, 0.27, 0.27, 0.73, 0.056);
        a.min(b)
    })
}

unsafe fn blit_centered_bmp(hdc: HDC, tmp_dc: HDC, rc: &RECT, bmp: HBITMAP, sz: i32) {
    if bmp.is_null() {
        return;
    }
    let ox = rc.left + ((rc.right - rc.left) - sz) / 2;
    let oy = rc.top + ((rc.bottom - rc.top) - sz) / 2;
    let old = SelectObject(tmp_dc, bmp as _);
    let _ = BitBlt(hdc, ox, oy, sz, sz, tmp_dc, 0, 0, SRCCOPY);
    SelectObject(tmp_dc, old);
}

pub(crate) unsafe fn draw_gemini_top_bar(hdc: HDC, w: i32, strip_h: i32) {
    let dc_brush = GetStockObject(DC_BRUSH as i32);
    let _ = SelectObject(hdc, dc_brush);
    let seg_colors = [
        rgb(66, 133, 244),
        rgb(234, 67, 53),
        rgb(251, 188, 5),
        rgb(52, 168, 83),
    ];
    for (idx, col) in seg_colors.iter().enumerate() {
        let seg_rc = RECT {
            left: (w * idx as i32) / 4,
            top: 0,
            right: if idx == 3 {
                w
            } else {
                (w * (idx as i32 + 1)) / 4
            },
            bottom: strip_h,
        };
        let _ = SetDCBrushColor(hdc, *col);
        let _ = FillRect(hdc, &seg_rc, dc_brush as _);
    }
}

pub(crate) unsafe fn draw_diamond_star(hdc: HDC, cx: i32, cy: i32, r: i32, color: u32) {
    let inner = (r * 35 / 100).max(1);
    let pts = [
        POINT { x: cx, y: cy - r },
        POINT {
            x: cx + inner,
            y: cy - inner,
        },
        POINT { x: cx + r, y: cy },
        POINT {
            x: cx + inner,
            y: cy + inner,
        },
        POINT { x: cx, y: cy + r },
        POINT {
            x: cx - inner,
            y: cy + inner,
        },
        POINT { x: cx - r, y: cy },
        POINT {
            x: cx - inner,
            y: cy - inner,
        },
    ];
    let _ = SelectObject(hdc, GetStockObject(NULL_PEN as i32));
    let _ = SelectObject(hdc, GetStockObject(DC_BRUSH as i32));
    let _ = SetDCBrushColor(hdc, color);
    let _ = Polygon(hdc, pts.as_ptr(), pts.len() as i32);
}

unsafe fn draw_toggle_switch(
    hdc: HDC,
    rc: &RECT,
    on: bool,
    hovered: bool,
    dpi: u32,
) {
    let s = |d: i32| scale_px(d, dpi);
    let h = rc.bottom - rc.top;
    let fill = if on {
        if hovered {
            rgb(44, 218, 202)
        } else {
            COL_TEAL
        }
    } else if hovered {
        rgb(52, 74, 108)
    } else {
        rgb(38, 56, 84)
    };
    let border = if on { None } else { Some(rgb(72, 100, 142)) };
    draw_round_box(hdc, rc, h, fill, border);

    let pad = s(3);
    let knob_d = (h - pad * 2).max(s(10));
    let kx = if on {
        rc.right - pad - knob_d
    } else {
        rc.left + pad
    };
    let ky = rc.top + pad;

    let _ = SelectObject(hdc, GetStockObject(NULL_PEN as i32));
    let _ = SelectObject(hdc, GetStockObject(DC_BRUSH as i32));
    let _ = SetDCBrushColor(hdc, if on { COL_TEXT } else { COL_TEXT_SUB });
    let _ = Ellipse(hdc, kx, ky, kx + knob_d, ky + knob_d);
}

unsafe fn draw_speaker_glyph(
    hdc: HDC,
    rc: &RECT,
    muted: bool,
    hovered: bool,
    cached_pen: HPEN,
    dpi: u32,
) {
    let s = |d: i32| scale_px(d, dpi);
    if hovered {
        draw_round_box(hdc, rc, s(6), COL_BTN_HOVER, None);
    }

    let cx = (rc.left + rc.right) / 2;
    let cy = (rc.top + rc.bottom) / 2;
    let color = if muted { COL_MUTED } else { COL_TEXT };

    let _ = SelectObject(hdc, GetStockObject(NULL_PEN as i32));
    let _ = SelectObject(hdc, GetStockObject(DC_BRUSH as i32));
    let _ = SetDCBrushColor(hdc, color);

    let pts = [
        POINT {
            x: cx - s(6),
            y: cy - s(2),
        },
        POINT {
            x: cx - s(3),
            y: cy - s(2),
        },
        POINT {
            x: cx + s(1),
            y: cy - s(5),
        },
        POINT {
            x: cx + s(1),
            y: cy + s(5),
        },
        POINT {
            x: cx - s(3),
            y: cy + s(2),
        },
        POINT {
            x: cx - s(6),
            y: cy + s(2),
        },
    ];
    let _ = Polygon(hdc, pts.as_ptr(), pts.len() as i32);

    if !cached_pen.is_null() {
        let _ = SelectObject(hdc, cached_pen as _);
    } else {
        let _ = SelectObject(hdc, GetStockObject(DC_PEN as i32));
        let _ = SetDCPenColor(hdc, color);
    }

    if muted {
        let _ = MoveToEx(hdc, cx + s(3), cy - s(3), null_mut());
        let _ = LineTo(hdc, cx + s(7), cy + s(3));
        let _ = MoveToEx(hdc, cx + s(7), cy - s(3), null_mut());
        let _ = LineTo(hdc, cx + s(3), cy + s(3));
    } else {
        let _ = MoveToEx(hdc, cx + s(3), cy - s(2), null_mut());
        let _ = LineTo(hdc, cx + s(4), cy);
        let _ = LineTo(hdc, cx + s(3), cy + s(3));
        let _ = MoveToEx(hdc, cx + s(6), cy - s(4), null_mut());
        let _ = LineTo(hdc, cx + s(7), cy);
        let _ = LineTo(hdc, cx + s(6), cy + s(5));
    }
}

unsafe fn draw_slider(
    hdc: HDC,
    rc: &RECT,
    level: f32,
    muted: bool,
    hovered: bool,
    accent_color: u32,
    dpi: u32,
) {
    let s = |d: i32| scale_px(d, dpi);
    let pad = s(6);
    let left = rc.left + pad;
    let right = rc.right - pad;
    let span = (right - left).max(1);
    let cy = (rc.top + rc.bottom) / 2;
    let track_h = s(4).max(3);

    let track_rc = RECT {
        left,
        top: cy - track_h / 2,
        right,
        bottom: cy + track_h / 2 + (track_h % 2),
    };
    draw_round_box(hdc, &track_rc, track_h, COL_TRACK, None);

    let ratio = level.clamp(0.0, 1.0);
    let thumb_x = left + ((span as f32) * ratio).round() as i32;
    let accent = if muted { COL_MUTED_TRACK } else { accent_color };

    if thumb_x > left {
        let fill_rc = RECT {
            left,
            top: track_rc.top,
            right: thumb_x.max(left + track_h),
            bottom: track_rc.bottom,
        };
        draw_round_box(hdc, &fill_rc, track_h, accent, None);
    }

    let r = if hovered { s(6) } else { s(5) };
    let _ = SelectObject(hdc, GetStockObject(DC_PEN as i32));
    let _ = SetDCPenColor(hdc, COL_BG);
    let _ = SelectObject(hdc, GetStockObject(DC_BRUSH as i32));
    let _ = SetDCBrushColor(hdc, if muted { COL_MUTED } else { COL_TEXT });
    let _ = Ellipse(hdc, thumb_x - r, cy - r, thumb_x + r, cy + r);

    let inner_r = s(2).max(1);
    let _ = SetDCBrushColor(hdc, accent);
    let _ = Ellipse(
        hdc,
        thumb_x - inner_r,
        cy - inner_r,
        thumb_x + inner_r,
        cy + inner_r,
    );
}

struct NumSettingRow<'a> {
    label: &'a str,
    pills: &'a [(RECT, u8); 3],
    input_rc: RECT,
    active: u8,
    hover_preset: Option<u8>,
    hover_input: bool,
    editing_this: bool,
    input_buf: &'a str,
    input_replace: bool,
    suffix: &'a str,
}

unsafe fn draw_setting_pills_with_input(
    mem_dc: HDC,
    font_body: HFONT,
    font_small: HFONT,
    left_x: i32,
    row: &NumSettingRow<'_>,
    dpi: u32,
) {
    let s = |d: i32| scale_px(d, dpi);
    let r_top = row.pills[0].0.top - s(3);
    let r_bot = row.pills[0].0.bottom + s(3);
    SelectObject(mem_dc, font_body as _);
    draw_text_line(
        mem_dc,
        row.label,
        RECT {
            left: left_x,
            top: r_top,
            right: row.pills[0].0.left - s(8),
            bottom: r_bot,
        },
        COL_TEXT,
        DT_LEFT,
    );
    SelectObject(mem_dc, font_small as _);
    let mut is_preset = false;
    for (pill_rc, val) in row.pills {
        let selected = row.active == *val;
        if selected {
            is_preset = true;
        }
        let hovered = row.hover_preset == Some(*val);
        let (bg, border, txt_col) = if selected {
            (COL_TEAL_BG, Some(COL_TEAL), COL_TEXT)
        } else if hovered {
            (COL_BTN_HOVER, Some(COL_BTN_BORDER), COL_TEXT)
        } else {
            (COL_BTN, None, COL_TEXT_SUB)
        };
        draw_round_box(mem_dc, pill_rc, s(6), bg, border);
        draw_text_line(
            mem_dc,
            &format!("{}{}", val, row.suffix),
            *pill_rc,
            txt_col,
            DT_CENTER,
        );
    }

    let (bg, border, txt_col, txt) = if row.editing_this {
        let display = format!("{}|{}", row.input_buf, row.suffix);
        if row.input_replace {
            (COL_TEAL_BG, Some(COL_TEAL), COL_TEXT, display)
        } else {
            (rgb(12, 20, 34), Some(COL_TEAL), COL_TEXT, display)
        }
    } else if !is_preset {
        (
            COL_TEAL_BG,
            Some(COL_TEAL),
            COL_TEXT,
            format!("{}{}", row.active, row.suffix),
        )
    } else {
        (
            rgb(15, 24, 40),
            Some(if row.hover_input {
                rgb(70, 102, 148)
            } else {
                COL_BTN_BORDER
            }),
            COL_TEXT_SUB,
            format!("{}{}", row.active, row.suffix),
        )
    };
    draw_round_box(mem_dc, &row.input_rc, s(6), bg, border);
    draw_text_line(mem_dc, &txt, row.input_rc, txt_col, DT_CENTER);
}

pub(crate) unsafe fn draw_text_line(
    hdc: HDC,
    text: &str,
    mut rc: RECT,
    color: u32,
    flags: u32,
) {
    let _ = SetTextColor(hdc, color);
    let mut wide = to_wide(text);
    if wide.len() > 1 {
        let _ = DrawTextW(
            hdc,
            wide.as_mut_ptr(),
            (wide.len() - 1) as i32,
            &mut rc,
            flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
        );
    }
}

unsafe fn paint_flyout(ctx: &mut FlyoutCtx) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(ctx.hwnd, &mut ps);
    let mut rc: RECT = zeroed();
    let _ = GetClientRect(ctx.hwnd, &mut rc);
    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);

    let dpi = ctx.layout.dpi.max(96);
    ctx.cache.ensure(dpi);
    let s = |d: i32| scale_px(d, dpi);

    let mem_dc = CreateCompatibleDC(hdc);
    let mem_bmp = ctx.cache.ensure_backbuffer(hdc, w, h);
    let old_bmp = SelectObject(mem_dc, mem_bmp as _);
    let tmp_dc = CreateCompatibleDC(hdc);

    let dc_brush = GetStockObject(DC_BRUSH as i32);
    let null_pen = GetStockObject(NULL_PEN as i32);
    let old_brush = SelectObject(mem_dc, dc_brush);
    let old_pen = SelectObject(mem_dc, null_pen);

    let _ = SetDCBrushColor(mem_dc, COL_BG);
    let _ = FillRect(mem_dc, &rc, dc_brush as _);

    // Top 2px Gemini 4-color skirt-hem accent strip
    let strip_h = s(2).max(2);
    draw_gemini_top_bar(mem_dc, w, strip_h);

    let font_title = ctx.cache.font_title;
    let font_sec = ctx.cache.font_sec;
    let font_body = ctx.cache.font_body;
    let font_body_semi = ctx.cache.font_body_semi;
    let font_small = ctx.cache.font_small;
    let font_tiny = ctx.cache.font_tiny;

    let _ = SetBkMode(mem_dc, TRANSPARENT as i32);

    let l = &ctx.layout;
    // Header: Musical note emblem + "GemiHop" + live dot + [Cogwheel] [Wave Link 열기]
    let header_top = s(14);
    let header_bot = s(46);
    if !ctx.cache.emblem_bmp.is_null() {
        let old_eb = SelectObject(tmp_dc, ctx.cache.emblem_bmp as _);
        let _ = BitBlt(
            mem_dc,
            s(12),
            header_top + s(4),
            ctx.cache.emblem_sz,
            ctx.cache.emblem_sz,
            tmp_dc,
            0,
            0,
            SRCCOPY,
        );
        SelectObject(tmp_dc, old_eb);
    }

    let old_font = SelectObject(mem_dc, font_title as _);
    let title_text = "GemiHop";
    let title_w = to_wide(title_text);
    let mut title_sz: SIZE = zeroed();
    if title_w.len() > 1 {
        let _ = GetTextExtentPoint32W(
            mem_dc,
            title_w.as_ptr(),
            (title_w.len() - 1) as i32,
            &mut title_sz,
        );
    }
    let title_left = s(42);
    let title_right = (title_left + title_sz.cx + s(4)).min(l.settings_toggle_btn.left - s(16));
    draw_text_line(
        mem_dc,
        title_text,
        RECT {
            left: title_left,
            top: header_top,
            right: title_right,
            bottom: header_bot,
        },
        COL_TEXT,
        DT_LEFT | DT_END_ELLIPSIS,
    );

    let dot_r = s(4);
    let dot_cx = (title_left + title_sz.cx + s(10)).min(l.settings_toggle_btn.left - s(8));
    let dot_cy = (header_top + header_bot) / 2;
    let dot_color = if l.connected {
        rgb(52, 211, 153)
    } else {
        COL_MUTED
    };
    let _ = SelectObject(mem_dc, null_pen);
    let _ = SelectObject(mem_dc, dc_brush);
    let _ = SetDCBrushColor(mem_dc, dot_color);
    let _ = Ellipse(
        mem_dc,
        dot_cx - dot_r,
        dot_cy - dot_r,
        dot_cx + dot_r,
        dot_cy + dot_r,
    );

    let cog_hover = ctx.hover == HoverTarget::SettingsToggle;
    let (cog_bg, cog_brd, cog_bmp) = if ctx.settings_open {
        (COL_TEAL_BG, Some(COL_TEAL), ctx.cache.cog_active)
    } else if cog_hover {
        (COL_BTN_HOVER, Some(rgb(70, 102, 148)), ctx.cache.cog_hover)
    } else {
        (COL_BTN, Some(COL_BTN_BORDER), ctx.cache.cog_idle)
    };
    draw_round_box(mem_dc, &l.settings_toggle_btn, s(7), cog_bg, cog_brd);
    blit_centered_bmp(mem_dc, tmp_dc, &l.settings_toggle_btn, cog_bmp, ctx.cache.glyph_sz);

    let open_hover = ctx.hover == HoverTarget::OpenWaveLink;
    draw_round_box(
        mem_dc,
        &l.open_wl_btn,
        s(7),
        if open_hover { COL_BTN_HOVER } else { COL_BTN },
        Some(COL_BTN_BORDER),
    );
    SelectObject(mem_dc, font_small as _);
    draw_text_line(
        mem_dc,
        l.lang.open_wave_link(),
        l.open_wl_btn,
        COL_TEXT,
        DT_CENTER,
    );

    let close_hover = ctx.hover == HoverTarget::CloseBtn;
    draw_round_box(
        mem_dc,
        &l.close_btn,
        s(7),
        if close_hover { COL_BTN_HOVER } else { COL_BTN },
        Some(if close_hover {
            rgb(70, 102, 148)
        } else {
            COL_BTN_BORDER
        }),
    );
    blit_centered_bmp(
        mem_dc,
        tmp_dc,
        &l.close_btn,
        if close_hover {
            ctx.cache.close_hover
        } else {
            ctx.cache.close_idle
        },
        ctx.cache.glyph_sz,
    );

    // Collapsible integrated Settings card directly below header
    if ctx.settings_open && l.settings_card.bottom > l.settings_card.top {
        draw_round_box(
            mem_dc,
            &l.settings_card,
            s(10),
            COL_SET_CARD,
            Some(COL_SET_BORDER),
        );
        let left_x = l.settings_card.left + s(10);

        // Row 1: Wheel step (3 presets + custom numeric input)
        let hover_step = match ctx.hover {
            HoverTarget::WheelStep(v) => Some(v),
            _ => None,
        };
        draw_setting_pills_with_input(
            mem_dc,
            font_body,
            font_small,
            left_x,
            &NumSettingRow {
                label: l.lang.wheel_step_label(),
                pills: &l.wheel_step_btns,
                input_rc: l.wheel_step_input,
                active: l.wheel_step_active,
                hover_preset: hover_step,
                hover_input: ctx.hover == HoverTarget::WheelStepInput,
                editing_this: ctx.editing == InputField::WheelStep,
                input_buf: &ctx.input_buf,
                input_replace: ctx.input_replace,
                suffix: "%",
            },
            dpi,
        );

        // Row 2: Device list timeout (3 presets + custom numeric input)
        let hover_timeout = match ctx.hover {
            HoverTarget::ListTimeout(v) => Some(v),
            _ => None,
        };
        draw_setting_pills_with_input(
            mem_dc,
            font_body,
            font_small,
            left_x,
            &NumSettingRow {
                label: l.lang.list_timeout_label(),
                pills: &l.list_timeout_btns,
                input_rc: l.list_timeout_input,
                active: l.list_timeout_active,
                hover_preset: hover_timeout,
                hover_input: ctx.hover == HoverTarget::ListTimeoutInput,
                editing_this: ctx.editing == InputField::ListTimeout,
                input_buf: &ctx.input_buf,
                input_replace: ctx.input_replace,
                suffix: l.lang.sec_suffix(),
            },
            dpi,
        );

        // Row 3: Language (Auto / 한국어 / English)
        let r_lang_top = l.language_btns[0].0.top - s(3);
        let r_lang_bot = l.language_btns[0].0.bottom + s(3);
        SelectObject(mem_dc, font_body as _);
        draw_text_line(
            mem_dc,
            l.lang.language_label(),
            RECT {
                left: left_x,
                top: r_lang_top,
                right: l.language_btns[0].0.left - s(8),
                bottom: r_lang_bot,
            },
            COL_TEXT,
            DT_LEFT,
        );
        SelectObject(mem_dc, font_small as _);
        for (pill_rc, mode) in &l.language_btns {
            let selected = l.language_mode == *mode;
            let hovered = ctx.hover == HoverTarget::LanguageOption(*mode);
            let (bg, border, txt_col) = if selected {
                (COL_TEAL_BG, Some(COL_TEAL), COL_TEXT)
            } else if hovered {
                (COL_BTN_HOVER, Some(COL_BTN_BORDER), COL_TEXT)
            } else {
                (COL_BTN, None, COL_TEXT_SUB)
            };
            let lbl = match mode {
                LanguageMode::Auto => l.lang.lang_auto_label(),
                LanguageMode::Ko => "한국어",
                LanguageMode::En => "English",
            };
            draw_round_box(mem_dc, pill_rc, s(6), bg, border);
            draw_text_line(mem_dc, lbl, *pill_rc, txt_col, DT_CENTER);
        }

        // Row 4: Global hotkeys
        let r2_top = l.hotkeys_switch.top - s(7);
        SelectObject(mem_dc, font_body as _);
        draw_text_line(
            mem_dc,
            l.lang.hotkeys_label(),
            RECT {
                left: left_x,
                top: r2_top,
                right: l.hotkeys_switch.left - s(8),
                bottom: r2_top + s(19),
            },
            COL_TEXT,
            DT_LEFT,
        );
        SelectObject(mem_dc, font_tiny as _);
        draw_text_line(
            mem_dc,
            l.lang.hotkeys_hint(),
            RECT {
                left: left_x,
                top: r2_top + s(18),
                right: l.hotkeys_switch.left - s(6),
                bottom: r2_top + s(34),
            },
            COL_TEXT_HINT,
            DT_LEFT | DT_END_ELLIPSIS,
        );
        draw_toggle_switch(
            mem_dc,
            &l.hotkeys_switch,
            l.hotkeys_enabled,
            ctx.hover == HoverTarget::ToggleHotkeys,
            dpi,
        );

        // Row 5: Autostart
        SelectObject(mem_dc, font_body as _);
        draw_text_line(
            mem_dc,
            l.lang.autostart_label(),
            RECT {
                left: left_x,
                top: l.autostart_switch.top - s(4),
                right: l.autostart_switch.left - s(8),
                bottom: l.autostart_switch.bottom + s(4),
            },
            COL_TEXT,
            DT_LEFT,
        );
        draw_toggle_switch(
            mem_dc,
            &l.autostart_switch,
            l.autostart_enabled,
            ctx.hover == HoverTarget::ToggleAutostart,
            dpi,
        );

        // Row 6: Hidden devices restore (if any)
        if l.hidden_count > 0 {
            SelectObject(mem_dc, font_body as _);
            draw_text_line(
                mem_dc,
                &l.lang.hidden_devices_summary(l.hidden_count),
                RECT {
                    left: left_x,
                    top: l.settings_restore_btn.top - s(2),
                    right: l.settings_restore_btn.left - s(8),
                    bottom: l.settings_restore_btn.bottom + s(2),
                },
                COL_TEXT_SUB,
                DT_LEFT,
            );
            let rh = ctx.hover == HoverTarget::RestoreHidden;
            draw_round_box(
                mem_dc,
                &l.settings_restore_btn,
                s(6),
                if rh { COL_TEAL_BG_HOVER } else { COL_TEAL_BG },
                Some(COL_TEAL),
            );
            SelectObject(mem_dc, font_small as _);
            draw_text_line(
                mem_dc,
                l.lang.show_all_btn(),
                l.settings_restore_btn,
                COL_TEXT,
                DT_CENTER,
            );
        }
    }

    if !l.connected {
        draw_round_box(
            mem_dc,
            &l.devices_card,
            s(10),
            COL_CARD,
            Some(COL_CARD_BORDER),
        );
        SelectObject(mem_dc, font_body as _);
        draw_text_line(
            mem_dc,
            l.lang.waiting_wave_link(),
            RECT {
                left: l.devices_card.left + s(12),
                top: l.devices_card.top + s(12),
                right: l.devices_card.right - s(12),
                bottom: l.devices_card.top + s(42),
            },
            COL_TEXT_SUB,
            DT_CENTER,
        );
        let rec_hover = ctx.hover == HoverTarget::Reconnect;
        draw_round_box(
            mem_dc,
            &l.reconnect_btn,
            s(8),
            if rec_hover { COL_TEAL_BG_HOVER } else { COL_TEAL_BG },
            Some(COL_TEAL),
        );
        SelectObject(mem_dc, font_small as _);
        draw_text_line(
            mem_dc,
            l.lang.reconnect_btn(),
            l.reconnect_btn,
            COL_TEXT,
            DT_CENTER,
        );
    } else {
        // Output devices card
        draw_round_box(
            mem_dc,
            &l.devices_card,
            s(10),
            COL_CARD,
            Some(COL_CARD_BORDER),
        );
        SelectObject(mem_dc, font_sec as _);
        draw_text_line(
            mem_dc,
            l.lang.output_devices_title(),
            RECT {
                left: l.devices_card.left + s(10),
                top: l.devices_card.top + s(8),
                right: l.devices_card.left + s(140),
                bottom: l.devices_card.top + s(26),
            },
            COL_TEXT_SUB,
            DT_LEFT,
        );
        if l.hidden_count > 0 {
            let rh = ctx.hover == HoverTarget::RestoreHidden;
            draw_round_box(
                mem_dc,
                &l.restore_hidden_btn,
                s(6),
                if rh { COL_TEAL_BG_HOVER } else { COL_TEAL_BG },
                Some(COL_TEAL),
            );
            SelectObject(mem_dc, font_tiny as _);
            draw_text_line(
                mem_dc,
                &l.lang.restore_hidden_small(l.hidden_count),
                l.restore_hidden_btn,
                COL_TEXT,
                DT_CENTER,
            );
        } else {
            draw_text_line(
                mem_dc,
                l.lang.devices_hint(),
                RECT {
                    left: l.devices_card.right - s(170),
                    top: l.devices_card.top + s(8),
                    right: l.devices_card.right - s(10),
                    bottom: l.devices_card.top + s(26),
                },
                COL_TEXT_HINT,
                DT_RIGHT,
            );
        }

        for (i, d) in l.device_rows.iter().enumerate() {
            let hovered = ctx.hover == HoverTarget::DeviceRow(i);
            let bg = if d.is_active {
                Some(if hovered {
                    COL_ACTIVE_HOVER
                } else {
                    COL_ACTIVE_ROW
                })
            } else if hovered {
                Some(COL_ROW_HOVER)
            } else {
                None
            };
            if let Some(fill) = bg {
                draw_round_box(mem_dc, &d.rect, s(7), fill, None);
            }

            let r_cy = (d.rect.top + d.rect.bottom) / 2;
            let r_cx = d.rect.left + s(13);
            if d.is_active {
                let pill = RECT {
                    left: d.rect.left + s(2),
                    top: d.rect.top + s(7),
                    right: d.rect.left + s(5),
                    bottom: d.rect.bottom - s(7),
                };
                draw_round_box(mem_dc, &pill, s(2), COL_TEAL, None);
                draw_diamond_star(mem_dc, r_cx, r_cy, s(6), COL_TEAL);
            } else {
                let r_rad = s(4);
                let _ = SelectObject(mem_dc, GetStockObject(DC_PEN as i32));
                let _ = SetDCPenColor(mem_dc, rgb(94, 117, 153));
                let _ = SelectObject(mem_dc, dc_brush);
                let _ = SetDCBrushColor(mem_dc, COL_CARD);
                let _ = Ellipse(
                    mem_dc,
                    r_cx - r_rad,
                    r_cy - r_rad,
                    r_cx + r_rad,
                    r_cy + r_rad,
                );
            }

            let pct = (d.level * 100.0).round().clamp(0.0, 100.0) as i32;
            let pct_buf;
            let pct_txt: &str = if d.is_muted {
                l.lang.muted_label()
            } else {
                pct_buf = format!("{}%", pct);
                &pct_buf
            };
            SelectObject(
                mem_dc,
                if d.is_active {
                    font_body_semi
                } else {
                    font_body
                } as _,
            );
            draw_text_line(
                mem_dc,
                &d.display_name,
                RECT {
                    left: d.rect.left + s(25),
                    top: d.rect.top,
                    right: d.rect.right - s(46),
                    bottom: d.rect.bottom,
                },
                if d.is_active { COL_TEXT } else { COL_TEXT_SUB },
                DT_LEFT | DT_END_ELLIPSIS,
            );
            SelectObject(mem_dc, font_small as _);
            draw_text_line(
                mem_dc,
                pct_txt,
                RECT {
                    left: d.rect.right - s(46),
                    top: d.rect.top,
                    right: d.rect.right - s(8),
                    bottom: d.rect.bottom,
                },
                if d.is_muted {
                    COL_MUTED
                } else if d.is_active {
                    COL_TEAL
                } else {
                    COL_TEXT_HINT
                },
                DT_RIGHT,
            );
        }

        if !l.master_device_id.is_empty() {
            draw_speaker_glyph(
                mem_dc,
                &l.master_mute_btn,
                l.master_muted,
                ctx.hover == HoverTarget::MasterMute,
                if l.master_muted {
                    ctx.cache.pen_speaker_muted
                } else {
                    ctx.cache.pen_speaker_text
                },
                dpi,
            );
            let master_hover = ctx.hover == HoverTarget::MasterSlider
                || matches!(ctx.drag, DragTarget::Master { .. });
            draw_slider(
                mem_dc,
                &l.master_slider,
                l.master_level,
                l.master_muted,
                master_hover,
                COL_TEAL,
                dpi,
            );
            let mpct = (l.master_level * 100.0).round().clamp(0.0, 100.0) as i32;
            SelectObject(mem_dc, font_small as _);
            draw_text_line(
                mem_dc,
                &format!("{}%", mpct),
                RECT {
                    left: l.master_slider.right + s(4),
                    top: l.master_row.top,
                    right: l.master_row.right - s(2),
                    bottom: l.master_row.bottom,
                },
                if l.master_muted { COL_MUTED } else { COL_TEXT },
                DT_RIGHT,
            );
        }

        // Channels mixer card
        if l.channels_card.bottom > l.channels_card.top {
            draw_round_box(
                mem_dc,
                &l.channels_card,
                s(10),
                COL_CARD,
                Some(COL_CARD_BORDER),
            );

            let (mix_accent, _) = mix_accent_palette(&l.selected_mix_name);

            for (i, tab) in l.mix_tabs.iter().enumerate() {
                let hovered = ctx.hover == HoverTarget::MixTab(i);
                let (tab_accent, tab_bg) = mix_accent_palette(&tab.name);
                let (bg, border, text_col) = if tab.is_selected {
                    (tab_bg, Some(tab_accent), COL_TEXT)
                } else if hovered {
                    (COL_BTN_HOVER, Some(COL_BTN_BORDER), COL_TEXT)
                } else {
                    (COL_BTN, None, COL_TEXT_SUB)
                };
                draw_round_box(mem_dc, &tab.rect, s(7), bg, border);
                SelectObject(
                    mem_dc,
                    if tab.is_selected {
                        font_body_semi
                    } else {
                        font_small
                    } as _,
                );
                draw_text_line(mem_dc, &tab.name, tab.rect, text_col, DT_CENTER | DT_END_ELLIPSIS);
            }

            let saved_dc = SaveDC(mem_dc);
            let _ = IntersectClipRect(
                mem_dc,
                l.channel_viewport.left,
                l.channel_viewport.top,
                l.channel_viewport.right,
                l.channel_viewport.bottom,
            );

            if l.channel_rows.is_empty() {
                SelectObject(mem_dc, font_small as _);
                draw_text_line(
                    mem_dc,
                    l.lang.no_channels_in_mix(),
                    l.channel_viewport,
                    COL_TEXT_HINT,
                    DT_CENTER,
                );
            } else {
                for (i, ch) in l.channel_rows.iter().enumerate() {
                    if ch.row_rect.bottom < l.channel_viewport.top
                        || ch.row_rect.top > l.channel_viewport.bottom
                    {
                        continue;
                    }
                    draw_speaker_glyph(
                        mem_dc,
                        &ch.mute_rect,
                        ch.is_muted,
                        ctx.hover == HoverTarget::ChannelMute(i),
                        if ch.is_muted {
                            ctx.cache.pen_speaker_muted
                        } else {
                            ctx.cache.pen_speaker_text
                        },
                        dpi,
                    );
                    SelectObject(mem_dc, font_body as _);
                    draw_text_line(
                        mem_dc,
                        &ch.name,
                        RECT {
                            left: ch.mute_rect.right + s(6),
                            top: ch.row_rect.top,
                            right: ch.slider_rect.left - s(6),
                            bottom: ch.row_rect.bottom,
                        },
                        if ch.is_muted { COL_TEXT_HINT } else { COL_TEXT },
                        DT_LEFT | DT_END_ELLIPSIS,
                    );

                    let ch_hover = ctx.hover == HoverTarget::ChannelSlider(i)
                        || matches!(
                            &ctx.drag,
                            DragTarget::Channel { channel_id, .. } if *channel_id == ch.channel_id
                        );
                    draw_slider(
                        mem_dc,
                        &ch.slider_rect,
                        ch.level,
                        ch.is_muted,
                        ch_hover,
                        mix_accent,
                        dpi,
                    );

                    let cpct = (ch.level * 100.0).round().clamp(0.0, 100.0) as i32;
                    SelectObject(mem_dc, font_small as _);
                    draw_text_line(
                        mem_dc,
                        &format!("{}%", cpct),
                        RECT {
                            left: ch.slider_rect.right + s(4),
                            top: ch.row_rect.top,
                            right: ch.row_rect.right - s(2),
                            bottom: ch.row_rect.bottom,
                        },
                        if ch.is_muted { COL_MUTED } else { COL_TEXT_SUB },
                        DT_RIGHT,
                    );
                }
            }

            if l.max_scroll > 0 {
                let vp_h = (l.channel_viewport.bottom - l.channel_viewport.top).max(1);
                let total_h = vp_h + l.max_scroll;
                let thumb_h = ((vp_h * vp_h) / total_h).max(s(20));
                let thumb_y = l.channel_viewport.top
                    + ((vp_h - thumb_h) as f32 * (ctx.scroll_offset as f32 / l.max_scroll as f32))
                        .round() as i32;
                let sb_rc = RECT {
                    left: l.channel_viewport.right - s(4),
                    top: thumb_y,
                    right: l.channel_viewport.right,
                    bottom: thumb_y + thumb_h,
                };
                draw_round_box(mem_dc, &sb_rc, s(2), rgb(74, 96, 130), None);
            }

            let _ = RestoreDC(mem_dc, saved_dc);
        }
    }

    // Compact footer: version on left + [Refresh] [Power] icon buttons on right
    SelectObject(mem_dc, font_tiny as _);
    draw_text_line(
        mem_dc,
        concat!("v", env!("CARGO_PKG_VERSION")),
        RECT {
            left: s(14),
            top: l.exit_btn.top,
            right: l.reconnect_footer_btn.left - s(8),
            bottom: l.exit_btn.bottom,
        },
        COL_TEXT_HINT,
        DT_LEFT,
    );

    let rec_hover = ctx.hover == HoverTarget::ReconnectFooter;
    draw_round_box(
        mem_dc,
        &l.reconnect_footer_btn,
        s(7),
        if rec_hover { COL_BTN_HOVER } else { COL_BTN },
        Some(if rec_hover {
            rgb(70, 102, 148)
        } else {
            COL_BTN_BORDER
        }),
    );
    blit_centered_bmp(
        mem_dc,
        tmp_dc,
        &l.reconnect_footer_btn,
        if rec_hover {
            ctx.cache.refresh_hover
        } else {
            ctx.cache.refresh_idle
        },
        ctx.cache.glyph_sz,
    );

    let exit_hover = ctx.hover == HoverTarget::ExitBtn;
    draw_round_box(
        mem_dc,
        &l.exit_btn,
        s(7),
        if exit_hover { rgb(76, 34, 48) } else { COL_BTN },
        Some(if exit_hover { COL_MUTED } else { COL_BTN_BORDER }),
    );
    blit_centered_bmp(
        mem_dc,
        tmp_dc,
        &l.exit_btn,
        if exit_hover {
            ctx.cache.power_hover
        } else {
            ctx.cache.power_idle
        },
        ctx.cache.glyph_sz,
    );

    SelectObject(mem_dc, old_font);
    SelectObject(mem_dc, old_pen);
    SelectObject(mem_dc, old_brush);
    let _ = DeleteDC(tmp_dc);

    let _ = BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    let _ = DeleteDC(mem_dc);
    let _ = EndPaint(ctx.hwnd, &ps);
}

#[cfg(test)]
mod tests {
    use super::parse_clamped_u8;

    #[test]
    fn parses_and_clamps_custom_numeric_inputs() {
        assert_eq!(parse_clamped_u8("", 1, 25), None);
        assert_eq!(parse_clamped_u8("  ", 1, 30), None);
        assert_eq!(parse_clamped_u8("0", 1, 25), Some(1));
        assert_eq!(parse_clamped_u8("12", 1, 25), Some(12));
        assert_eq!(parse_clamped_u8("99", 1, 25), Some(25));
        assert_eq!(parse_clamped_u8("15", 1, 30), Some(15));
        assert_eq!(parse_clamped_u8("85", 1, 30), Some(30));
    }
}
