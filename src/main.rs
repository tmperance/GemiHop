#![windows_subsystem = "windows"]

mod config;
mod flyout;
mod icon;
mod i18n;
mod mmdevice;
mod osd;
mod tray;
mod wavelink;
mod winutil;

use crate::config::Config;
use crate::tray::{TrayApp, TRAY_WND_CLASS, WM_APP_SHOW_FLYOUT};
use crate::winutil::{enable_dark_menus, to_wide};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::Networking::WinSock::{WSACleanup, WSAStartup, WSADATA};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowW, GetMessageW, PostMessageW, TranslateMessage, MSG,
};

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        enable_dark_menus();

        let mutex_name = to_wide("Local\\GemiHop_SingleInstance_v1");
        let mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let existing = FindWindowW(to_wide(TRAY_WND_CLASS).as_ptr(), null());
            if !existing.is_null() {
                let _ = PostMessageW(existing, WM_APP_SHOW_FLYOUT, 0, 0);
            }
            if !mutex.is_null() {
                let _ = CloseHandle(mutex);
            }
            return;
        }

        let mut wsa: WSADATA = zeroed();
        let _ = WSAStartup(0x0202, &mut wsa);

        let hinstance = GetModuleHandleW(null());
        config::migrate_legacy_state();
        let config = Config::load();
        let app = TrayApp::new(hinstance, config);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }

        app.shutdown();
        let _ = WSACleanup();
        if !mutex.is_null() {
            let _ = CloseHandle(mutex);
        }
        let _ = size_of::<MSG>();
    }
}
