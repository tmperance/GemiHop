use crate::config::Config;
use crate::flyout::FlyoutWindow;
use crate::icon::{IconKind, IconSet};
use crate::i18n::{resolve_lang, Lang};
use crate::osd::{OsdDeviceItem, OsdWindow};
use crate::wavelink::{
    spawn_client, OutputDevice, WaveLinkHandle, WaveLinkState, WlCommand, WM_APP_STATE_UPDATED,
};
use crate::winutil::{get_tray_icon_rect, to_wide, trim_working_set};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::atomic::{AtomicI32, AtomicIsize, Ordering};
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_END, VK_HOME,
    VK_NEXT, VK_PRIOR,
};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos,
    GetWindowLongPtrW, KillTimer, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetTimer, SetWindowLongPtrW, SetWindowsHookExW, UnhookWindowsHookEx,
    GWLP_USERDATA, HC_ACTION, HHOOK, MSLLHOOKSTRUCT, SW_SHOWNORMAL, WH_MOUSE_LL, WM_APP,
    WM_CONTEXTMENU, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
};

pub const TRAY_WND_CLASS: &str = "GemiHopHiddenWnd";
pub const WM_APP_SHOW_FLYOUT: u32 = WM_APP + 2;
pub const WM_APP_EXIT: u32 = WM_APP + 3;
pub const WM_APP_SYNC_HOTKEYS: u32 = WM_APP + 4;

const WM_APP_TRAY_CALLBACK: u32 = WM_APP + 10;
pub(crate) const WM_APP_TRAY_WHEEL: u32 = WM_APP + 11;
const NIN_KEYSELECT: u32 = 0x0401;

const TRAY_UID: u32 = 1;
const TIMER_HOOK_LEAVE: usize = 100;

const HOTKEY_VOL_UP: i32 = 1;
const HOTKEY_VOL_DOWN: i32 = 2;
const HOTKEY_MUTE: i32 = 3;
const HOTKEY_CYCLE: i32 = 4;

// Hover-only low-level mouse wheel hook globals (disarmed whenever cursor leaves tray icon)
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);
static HOOK_TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_LEFT: AtomicI32 = AtomicI32::new(0);
static HOOK_TOP: AtomicI32 = AtomicI32::new(0);
static HOOK_RIGHT: AtomicI32 = AtomicI32::new(0);
static HOOK_BOTTOM: AtomicI32 = AtomicI32::new(0);

unsafe extern "system" fn low_level_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 && wparam as u32 == WM_MOUSEWHEEL {
        let msll = &*(lparam as *const MSLLHOOKSTRUCT);
        let l = HOOK_LEFT.load(Ordering::Relaxed);
        let t = HOOK_TOP.load(Ordering::Relaxed);
        let r = HOOK_RIGHT.load(Ordering::Relaxed);
        let b = HOOK_BOTTOM.load(Ordering::Relaxed);
        if msll.pt.x >= l && msll.pt.x < r && msll.pt.y >= t && msll.pt.y < b {
            let raw_delta = ((msll.mouseData >> 16) as u16) as i16;
            let hwnd = HOOK_TRAY_HWND.load(Ordering::Relaxed) as HWND;
            if !hwnd.is_null() {
                let _ = PostMessageW(hwnd, WM_APP_TRAY_WHEEL, raw_delta as isize as WPARAM, 0);
            }
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}

unsafe fn arm_hover_hook(hwnd: HWND) {
    if HOOK_HANDLE.load(Ordering::Relaxed) != 0 {
        return;
    }
    let Some(rc) = get_tray_icon_rect(hwnd, TRAY_UID) else {
        return;
    };
    let pad = 2;
    let l = rc.left - pad;
    let t = rc.top - pad;
    let r = rc.right + pad;
    let b = rc.bottom + pad;

    let mut pt: POINT = zeroed();
    if GetCursorPos(&mut pt) == 0 || pt.x < l || pt.x >= r || pt.y < t || pt.y >= b {
        return;
    }

    HOOK_LEFT.store(l, Ordering::Relaxed);
    HOOK_TOP.store(t, Ordering::Relaxed);
    HOOK_RIGHT.store(r, Ordering::Relaxed);
    HOOK_BOTTOM.store(b, Ordering::Relaxed);
    HOOK_TRAY_HWND.store(hwnd as isize, Ordering::Relaxed);

    if HOOK_HANDLE.load(Ordering::Relaxed) == 0 {
        let hmod = GetModuleHandleW(null());
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), hmod, 0);
        if !hook.is_null() {
            HOOK_HANDLE.store(hook as isize, Ordering::SeqCst);
            let _ = SetTimer(hwnd, TIMER_HOOK_LEAVE, 150, None);
        }
    }
}

unsafe fn disarm_hover_hook(hwnd: HWND) {
    let _ = KillTimer(hwnd, TIMER_HOOK_LEAVE);
    let h = HOOK_HANDLE.swap(0, Ordering::SeqCst);
    if h != 0 {
        let _ = UnhookWindowsHookEx(h as HHOOK);
    }
}

pub struct TrayApp {
    hwnd: HWND,
    wl: WaveLinkHandle,
    ws_join: Option<JoinHandle<()>>,
}

struct TrayCtx {
    hwnd: HWND,
    taskbar_created_msg: u32,
    icons: IconSet,
    last_icon_kind: Option<IconKind>,
    last_tooltip: String,
    wl: WaveLinkHandle,
    config: Rc<RefCell<Config>>,
    flyout: Rc<FlyoutWindow>,
    osd: OsdWindow,
    last_cycle_tick: u64,
    last_toggle_tick: u64,
    suppress_rclick_open: bool,
    rdown_close_tick: u64,
    trimmed_after_connect: bool,
}

impl TrayApp {
    pub fn new(hinstance: HINSTANCE, config: Config) -> Self {
        unsafe {
            let class_name = to_wide(TRAY_WND_CLASS);
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(tray_wnd_proc),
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
                0,
                class_name.as_ptr(),
                to_wide("GemiHop").as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinstance,
                null_mut(),
            );

            let (wl, ws_join) = spawn_client(hwnd);
            let config_rc = Rc::new(RefCell::new(config));
            let icons = IconSet::new();
            let osd = OsdWindow::new(hinstance, hwnd, TRAY_UID, wl.clone());

            let hwnd_for_cb = hwnd as usize;
            let on_tray_sync = Rc::new(move || {
                let _ = PostMessageW(hwnd_for_cb as HWND, WM_APP_STATE_UPDATED, 0, 0);
            });
            let on_open_wl = Rc::new(|| {
                open_wave_link_app();
            });

            let flyout = Rc::new(FlyoutWindow::new(
                hinstance,
                hwnd,
                TRAY_UID,
                wl.clone(),
                Rc::clone(&config_rc),
                on_tray_sync,
                on_open_wl,
            ));

            let taskbar_created_msg = RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr());

            let ctx = Box::new(TrayCtx {
                hwnd,
                taskbar_created_msg,
                icons,
                last_icon_kind: None,
                last_tooltip: String::new(),
                wl: wl.clone(),
                config: Rc::clone(&config_rc),
                flyout,
                osd,
                last_cycle_tick: 0,
                last_toggle_tick: 0,
                suppress_rclick_open: false,
                rdown_close_tick: 0,
                trimmed_after_connect: false,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(ctx) as isize);

            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TrayCtx;
            add_tray_icon(&mut *ptr);
            sync_hotkeys(hwnd, config_rc.borrow().hotkeys_enabled);
            trim_working_set();

            Self {
                hwnd,
                wl,
                ws_join: Some(ws_join),
            }
        }
    }

    pub fn shutdown(mut self) {
        unsafe {
            disarm_hover_hook(self.hwnd);
            sync_hotkeys(self.hwnd, false);
            remove_tray_icon(self.hwnd);
            if !self.hwnd.is_null() {
                let _ = DestroyWindow(self.hwnd);
                self.hwnd = null_mut();
            }
        }
        if let Some(join) = self.ws_join.take() {
            self.wl.stop(join);
        }
    }
}

fn open_wave_link_app() {
    unsafe {
        let verb = to_wide("open");
        let target = to_wide("shell:AppsFolder\\Elgato.WaveLink_g54w8ztgkx496!App");
        let _ = ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

unsafe fn sync_hotkeys(hwnd: HWND, enabled: bool) {
    for id in [HOTKEY_VOL_UP, HOTKEY_VOL_DOWN, HOTKEY_MUTE, HOTKEY_CYCLE] {
        let _ = UnregisterHotKey(hwnd, id);
    }
    if enabled {
        let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        let _ = RegisterHotKey(hwnd, HOTKEY_VOL_UP, mods, VK_PRIOR as u32);
        let _ = RegisterHotKey(hwnd, HOTKEY_VOL_DOWN, mods, VK_NEXT as u32);
        let _ = RegisterHotKey(hwnd, HOTKEY_MUTE, mods, VK_END as u32);
        let _ = RegisterHotKey(hwnd, HOTKEY_CYCLE, mods, VK_HOME as u32);
    }
}

fn current_lang(ctx: &TrayCtx) -> Lang {
    resolve_lang(ctx.config.borrow().language)
}

fn tray_add_flags() -> u32 {
    NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP
}

fn tray_modify_flags(icon_changed: bool) -> u32 {
    (if icon_changed { NIF_ICON } else { 0 }) | NIF_TIP | NIF_SHOWTIP
}

fn format_tray_visual(
    connected: bool,
    active: Option<(&str, f32, bool)>,
    lang: Lang,
) -> (IconKind, String) {
    if !connected {
        return (
            IconKind::Disconnected,
            lang.tooltip_disconnected().to_string(),
        );
    }
    if let Some((name, level, is_muted)) = active {
        let pct = (level * 100.0).round().clamp(0.0, 100.0) as i32;
        if is_muted {
            (IconKind::Muted, lang.tooltip_muted(name))
        } else {
            (IconKind::Connected, format!("{} ({}%)", name, pct))
        }
    } else {
        (IconKind::Connected, "GemiHop".to_string())
    }
}

fn compute_tray_visual(ctx: &TrayCtx) -> (IconKind, String) {
    let lang = current_lang(ctx);
    let (connected, active) = ctx.wl.active_output_summary();
    let active_ref = active
        .as_ref()
        .map(|(name, level, is_muted)| (name.as_str(), *level, *is_muted));
    format_tray_visual(connected, active_ref, lang)
}

fn fill_tip(buf: &mut [u16; 128], text: &str) {
    buf.fill(0);
    for (dst, ch) in buf.iter_mut().take(127).zip(text.encode_utf16()) {
        *dst = ch;
    }
}

unsafe fn add_tray_icon(ctx: &mut TrayCtx) {
    let (kind, tip) = compute_tray_visual(ctx);
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = ctx.hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = tray_add_flags();
    nid.uCallbackMessage = WM_APP_TRAY_CALLBACK;
    nid.hIcon = ctx.icons.get(kind);
    fill_tip(&mut nid.szTip, &tip);
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);

    let mut ver_nid: NOTIFYICONDATAW = zeroed();
    ver_nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    ver_nid.hWnd = ctx.hwnd;
    ver_nid.uID = TRAY_UID;
    ver_nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    let _ = Shell_NotifyIconW(NIM_SETVERSION, &ver_nid);

    nid.uFlags = NIF_TIP | NIF_SHOWTIP;
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);

    ctx.last_icon_kind = Some(kind);
    ctx.last_tooltip = tip;
}

unsafe fn update_tray_icon(ctx: &mut TrayCtx) {
    let (kind, tip) = compute_tray_visual(ctx);
    let icon_changed = ctx.last_icon_kind != Some(kind);
    let tip_changed = ctx.last_tooltip != tip;
    if !icon_changed && !tip_changed {
        return;
    }

    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = ctx.hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = tray_modify_flags(icon_changed);
    nid.hIcon = ctx.icons.get(kind);
    fill_tip(&mut nid.szTip, &tip);
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);

    ctx.last_icon_kind = Some(kind);
    ctx.last_tooltip = tip;
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

fn device_display_name(dev: &OutputDevice) -> &str {
    if dev.display_name.is_empty() {
        &dev.name
    } else {
        &dev.display_name
    }
}

fn visible_devices<'a>(st: &'a WaveLinkState, cfg: &Config) -> Vec<&'a OutputDevice> {
    let visible: Vec<_> = st
        .output_devices
        .iter()
        .filter(|d| !cfg.is_hidden(&d.id) && !d.outputs.is_empty())
        .collect();
    if visible.is_empty() {
        st.output_devices
            .iter()
            .filter(|d| !d.outputs.is_empty())
            .collect()
    } else {
        visible
    }
}

fn next_cycle_index(ids: &[&str], active_id: Option<&str>) -> Option<usize> {
    if ids.is_empty() {
        return None;
    }
    Some(
        active_id
            .and_then(|id| ids.iter().position(|&cand| cand == id))
            .map(|i| (i + 1) % ids.len())
            .unwrap_or(0),
    )
}

fn build_osd_device_list_from(st: &WaveLinkState, cfg: &Config) -> Vec<OsdDeviceItem> {
    let list = visible_devices(st, cfg);
    let active_ids = st.active_output().map(|(d, o)| (d.id.as_str(), o.id.as_str()));
    list.into_iter()
        .filter_map(|dev| {
            let is_active = active_ids.is_some_and(|(did, _)| did == dev.id);
            let out = if is_active {
                let target_oid = active_ids.map(|(_, oid)| oid).unwrap_or("");
                dev.outputs
                    .iter()
                    .find(|o| target_oid.is_empty() || o.id == target_oid)
                    .or_else(|| dev.outputs.first())?
            } else {
                dev.outputs.first()?
            };
            Some(OsdDeviceItem {
                device_id: dev.id.clone(),
                output_id: out.id.clone(),
                name: device_display_name(dev).to_string(),
                percent: (out.level * 100.0).round().clamp(0.0, 100.0) as i32,
                is_muted: out.is_muted,
                is_active,
            })
        })
        .collect()
}

fn build_osd_device_list(ctx: &TrayCtx) -> Vec<OsdDeviceItem> {
    let cfg = ctx.config.borrow();
    ctx.wl.with_state(|st| build_osd_device_list_from(st, &cfg))
}

fn list_timeout_ms(ctx: &TrayCtx) -> u32 {
    ctx.config.borrow().list_timeout_ms()
}

unsafe fn sync_after_active_change(ctx: &mut TrayCtx, name: &str, pct: i32, is_muted: bool) {
    update_tray_icon(ctx);
    ctx.flyout.refresh_if_visible();
    if !ctx.flyout.is_visible() {
        let lang = current_lang(ctx);
        if ctx.osd.is_device_list_visible() {
            let items = build_osd_device_list(ctx);
            let timeout_ms = list_timeout_ms(ctx);
            ctx.osd
                .show_device_list(ctx.hwnd, TRAY_UID, items, timeout_ms, lang);
        } else {
            ctx.osd.show(ctx.hwnd, TRAY_UID, name, pct, is_muted, lang);
        }
    }
}

unsafe fn adjust_active_volume(ctx: &mut TrayCtx, delta_notches: i32) {
    let step = ctx.config.borrow().wheel_step as i32;
    let target = ctx.wl.with_state(|st| {
        if !st.connected {
            return None;
        }
        let (dev, out) = st.active_output()?;
        let cur_pct = (out.level * 100.0).round() as i32;
        let next_pct = (cur_pct + delta_notches * step).clamp(0, 100);
        Some((
            dev.id.clone(),
            out.id.clone(),
            device_display_name(dev).to_string(),
            next_pct,
            next_pct as f32 / 100.0,
            out.is_muted,
        ))
    });
    let Some((device_id, output_id, name, next_pct, lvl, is_muted)) = target else {
        return;
    };

    ctx.wl.send(WlCommand::SetOutputVolume {
        device_id,
        output_id,
        level: lvl,
    });
    sync_after_active_change(ctx, &name, next_pct, is_muted);
}

unsafe fn toggle_active_mute(ctx: &mut TrayCtx) {
    let target = ctx.wl.with_state(|st| {
        if !st.connected {
            return None;
        }
        let (dev, out) = st.active_output()?;
        Some((
            dev.id.clone(),
            out.id.clone(),
            device_display_name(dev).to_string(),
            (out.level * 100.0).round().clamp(0.0, 100.0) as i32,
            !out.is_muted,
        ))
    });
    let Some((device_id, output_id, name, pct, next_muted)) = target else {
        return;
    };

    ctx.wl.send(WlCommand::SetOutputMute {
        device_id,
        output_id,
        is_muted: next_muted,
    });
    sync_after_active_change(ctx, &name, pct, next_muted);
}

unsafe fn cycle_active_output(ctx: &mut TrayCtx) {
    enum CycleLookup {
        Disconnected,
        Target(String, String),
        None,
    }
    let lookup = {
        let cfg = ctx.config.borrow();
        ctx.wl.with_state(|st| {
            if !st.connected {
                return CycleLookup::Disconnected;
            }
            let list = visible_devices(st, &cfg);
            let ids: Vec<&str> = list.iter().map(|d| d.id.as_str()).collect();
            let cur_id = st.active_output().map(|(d, _)| d.id.as_str());
            match next_cycle_index(&ids, cur_id) {
                Some(idx) => {
                    let dev = list[idx];
                    CycleLookup::Target(dev.id.clone(), dev.outputs[0].id.clone())
                }
                None => CycleLookup::None,
            }
        })
    };
    let (device_id, output_id) = match lookup {
        CycleLookup::Disconnected => {
            ctx.osd.hide();
            ctx.flyout.show();
            return;
        }
        CycleLookup::None => return,
        CycleLookup::Target(d, o) => (d, o),
    };

    ctx.wl.send(WlCommand::SwitchOutput {
        device_id,
        output_id,
    });
    update_tray_icon(ctx);
    ctx.flyout.refresh_if_visible();
    if !ctx.flyout.is_visible() {
        let items = build_osd_device_list(ctx);
        let timeout_ms = list_timeout_ms(ctx);
        let lang = current_lang(ctx);
        ctx.osd
            .show_device_list(ctx.hwnd, TRAY_UID, items, timeout_ms, lang);
    }
}

unsafe fn handle_tray_left_click(ctx: &mut TrayCtx) {
    if ctx.flyout.is_visible() {
        ctx.flyout.hide();
    }
    if ctx.osd.is_device_list_visible() {
        cycle_active_output(ctx);
    } else {
        let res = {
            let cfg = ctx.config.borrow();
            ctx.wl.with_state(|st| {
                if !st.connected {
                    None
                } else {
                    Some(build_osd_device_list_from(st, &cfg))
                }
            })
        };
        let Some(items) = res else {
            ctx.osd.hide();
            ctx.flyout.show();
            return;
        };
        if items.is_empty() {
            ctx.flyout.show();
        } else {
            let timeout_ms = list_timeout_ms(ctx);
            let lang = current_lang(ctx);
            ctx.osd
                .show_device_list(ctx.hwnd, TRAY_UID, items, timeout_ms, lang);
        }
    }
}

fn should_suppress_rclick_open(
    suppress_flag: bool,
    rdown_tick: u64,
    last_toggle_tick: u64,
    last_hide_tick: u64,
    now: u64,
) -> bool {
    (suppress_flag && now.saturating_sub(rdown_tick) < 3000)
        || now.saturating_sub(last_toggle_tick) < 250
        || now.saturating_sub(last_hide_tick) < 350
}

unsafe fn toggle_flyout(ctx: &mut TrayCtx) {
    let now = GetTickCount64();
    if ctx.suppress_rclick_open && now.saturating_sub(ctx.rdown_close_tick) < 3000 {
        ctx.suppress_rclick_open = false;
        ctx.last_toggle_tick = now;
        disarm_hover_hook(ctx.hwnd);
        ctx.osd.hide();
        if ctx.flyout.is_visible() {
            ctx.flyout.hide();
        }
        return;
    }
    ctx.suppress_rclick_open = false;
    if should_suppress_rclick_open(
        false,
        0,
        ctx.last_toggle_tick,
        ctx.flyout.last_hide_tick(),
        now,
    ) {
        return;
    }
    ctx.last_toggle_tick = now;
    disarm_hover_hook(ctx.hwnd);
    ctx.osd.hide();
    if ctx.flyout.is_visible() {
        ctx.flyout.hide();
    } else {
        ctx.flyout.show();
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TrayCtx;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ctx = &mut *ptr;

    if msg == ctx.taskbar_created_msg && ctx.taskbar_created_msg != 0 {
        add_tray_icon(ctx);
        return 0;
    }

    match msg {
        WM_APP_STATE_UPDATED => {
            update_tray_icon(ctx);
            ctx.flyout.refresh_if_visible();
            if ctx.osd.is_device_list_visible() {
                let items = build_osd_device_list(ctx);
                let lang = current_lang(ctx);
                ctx.osd.refresh_device_list(items, lang);
            }
            if !ctx.trimmed_after_connect
                && !ctx.flyout.is_visible()
                && ctx.last_icon_kind != Some(IconKind::Disconnected)
            {
                ctx.trimmed_after_connect = true;
                trim_working_set();
            }
            0
        }
        WM_APP_SHOW_FLYOUT => {
            disarm_hover_hook(hwnd);
            ctx.osd.hide();
            ctx.flyout.show();
            0
        }
        WM_APP_EXIT => {
            PostQuitMessage(0);
            0
        }
        WM_APP_SYNC_HOTKEYS => {
            sync_hotkeys(hwnd, ctx.config.borrow().hotkeys_enabled);
            0
        }
        WM_APP_TRAY_WHEEL => {
            let raw_delta = (wparam as isize) as i16;
            let notches = if raw_delta > 0 {
                (raw_delta / 120).max(1) as i32
            } else if raw_delta < 0 {
                -(((-raw_delta) / 120).max(1) as i32)
            } else {
                0
            };
            if notches != 0 {
                adjust_active_volume(ctx, notches);
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_HOOK_LEAVE {
                let l = HOOK_LEFT.load(Ordering::Relaxed);
                let t = HOOK_TOP.load(Ordering::Relaxed);
                let r = HOOK_RIGHT.load(Ordering::Relaxed);
                let b = HOOK_BOTTOM.load(Ordering::Relaxed);
                let mut pt: POINT = zeroed();
                if GetCursorPos(&mut pt) == 0 || pt.x < l || pt.x >= r || pt.y < t || pt.y >= b {
                    disarm_hover_hook(hwnd);
                }
            }
            0
        }
        WM_HOTKEY => {
            match wparam as i32 {
                HOTKEY_VOL_UP => adjust_active_volume(ctx, 1),
                HOTKEY_VOL_DOWN => adjust_active_volume(ctx, -1),
                HOTKEY_MUTE => toggle_active_mute(ctx),
                HOTKEY_CYCLE => cycle_active_output(ctx),
                _ => {}
            }
            0
        }
        WM_APP_TRAY_CALLBACK => {
            let event = (lparam as u32) & 0xFFFF;
            match event {
                WM_MOUSEMOVE => {
                    arm_hover_hook(hwnd);
                }
                WM_LBUTTONUP | NIN_SELECT | NIN_KEYSELECT => {
                    let now = GetTickCount64();
                    if now.saturating_sub(ctx.last_cycle_tick) >= 120 {
                        ctx.last_cycle_tick = now;
                        handle_tray_left_click(ctx);
                    }
                }
                WM_MBUTTONUP => {
                    disarm_hover_hook(hwnd);
                    toggle_active_mute(ctx);
                }
                WM_RBUTTONDOWN => {
                    let now = GetTickCount64();
                    if ctx.flyout.is_visible()
                        || now.saturating_sub(ctx.flyout.last_hide_tick()) < 250
                    {
                        if ctx.flyout.is_visible() {
                            ctx.flyout.hide();
                        }
                        ctx.suppress_rclick_open = true;
                        ctx.rdown_close_tick = now;
                    } else {
                        ctx.suppress_rclick_open = false;
                    }
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    toggle_flyout(ctx);
                }
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            disarm_hover_hook(hwnd);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        format_tray_visual, next_cycle_index, should_suppress_rclick_open, tray_add_flags,
        tray_modify_flags, IconKind, Lang, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP,
    };

    #[test]
    fn cycles_output_indices_cleanly() {
        assert_eq!(next_cycle_index(&[], Some("a")), None);
        assert_eq!(next_cycle_index(&["a", "b", "c"], Some("a")), Some(1));
        assert_eq!(next_cycle_index(&["a", "b", "c"], Some("b")), Some(2));
        assert_eq!(next_cycle_index(&["a", "b", "c"], Some("c")), Some(0));
        assert_eq!(next_cycle_index(&["a", "b", "c"], Some("missing")), Some(0));
        assert_eq!(next_cycle_index(&["a", "b", "c"], None), Some(0));
    }

    #[test]
    fn suppresses_rclick_reopen_after_hide() {
        // Closed on RBUTTONDOWN while flyout was visible: suppress quick or 500ms-held RBUTTONUP
        assert!(should_suppress_rclick_open(true, 1000, 0, 1000, 1050));
        assert!(should_suppress_rclick_open(true, 1000, 0, 1000, 1500));
        // Duplicate WM_CONTEXTMENU 1ms after toggle
        assert!(should_suppress_rclick_open(false, 0, 2000, 0, 2001));
        // Recent WA_INACTIVE hide
        assert!(should_suppress_rclick_open(false, 0, 0, 3000, 3300));
        // After >3s, normal reopen succeeds
        assert!(!should_suppress_rclick_open(true, 1000, 0, 1000, 4200));
    }

    #[test]
    fn tray_flags_always_enable_showtip_and_format_tooltip() {
        let add = tray_add_flags();
        assert_eq!(add, NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP);

        let mod_with_icon = tray_modify_flags(true);
        assert_eq!(mod_with_icon, NIF_ICON | NIF_TIP | NIF_SHOWTIP);

        let mod_tip_only = tray_modify_flags(false);
        assert_eq!(mod_tip_only, NIF_TIP | NIF_SHOWTIP);
        assert_eq!(mod_tip_only & NIF_ICON, 0);

        assert_eq!(
            format_tray_visual(false, None, Lang::Ko),
            (
                IconKind::Disconnected,
                "Wave Link 연결 대기 중...".to_string()
            )
        );
        assert_eq!(
            format_tray_visual(true, Some(("Speakers (BT)", 0.42, false)), Lang::En),
            (IconKind::Connected, "Speakers (BT) (42%)".to_string())
        );
        assert_eq!(
            format_tray_visual(true, Some(("Headphones", 0.35, true)), Lang::Ko),
            (IconKind::Muted, "Headphones (음소거)".to_string())
        );
        assert_eq!(
            format_tray_visual(true, Some(("Headphones", 0.35, true)), Lang::En),
            (IconKind::Muted, "Headphones (Muted)".to_string())
        );
        assert_eq!(
            format_tray_visual(true, None, Lang::En),
            (IconKind::Connected, "GemiHop".to_string())
        );
    }
}
