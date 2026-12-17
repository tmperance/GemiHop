use crate::winutil::{from_wide, to_wide};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};

const RUN_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "GemiHop";
const LEGACY_RUN_VALUE_NAME: &str = "WaveLinkTray";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum LanguageMode {
    #[default]
    Auto,
    Ko,
    En,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    pub wheel_step: u8,
    pub list_timeout_sec: u8,
    pub language: LanguageMode,
    pub hidden_devices: Vec<String>,
    pub hotkeys_enabled: bool,
    pub selected_mix_id: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            wheel_step: 4,
            list_timeout_sec: 3,
            language: LanguageMode::Auto,
            hidden_devices: Vec::new(),
            hotkeys_enabled: false,
            selected_mix_id: None,
        }
    }
}

impl Config {
    pub fn sanitized(mut self) -> Self {
        if self.wheel_step == 0 || self.wheel_step > 25 {
            self.wheel_step = 4;
        }
        if self.list_timeout_sec == 0 || self.list_timeout_sec > 30 {
            self.list_timeout_sec = 3;
        }
        self
    }

    pub fn list_timeout_ms(&self) -> u32 {
        (self.list_timeout_sec as u32).clamp(1, 30) * 1000
    }

    pub fn config_path() -> Option<PathBuf> {
        let appdata = std::env::var_os("APPDATA")?;
        Some(PathBuf::from(appdata).join("GemiHop").join("config.json"))
    }

    fn legacy_config_path() -> Option<PathBuf> {
        let appdata = std::env::var_os("APPDATA")?;
        Some(PathBuf::from(appdata).join("WaveLinkTray").join("config.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(content) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str::<Config>(&content)
            .unwrap_or_default()
            .sanitized()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.clone().sanitized()) {
            let _ = fs::write(path, json);
        }
    }

    pub fn is_hidden(&self, device_id: &str) -> bool {
        self.hidden_devices.iter().any(|id| id == device_id)
    }

    pub fn hide_device(&mut self, device_id: &str) {
        if !self.is_hidden(device_id) {
            self.hidden_devices.push(device_id.to_string());
            self.save();
        }
    }

    pub fn show_all_devices(&mut self) {
        if !self.hidden_devices.is_empty() {
            self.hidden_devices.clear();
            self.save();
        }
    }
}

unsafe fn has_run_value(hkey: HKEY, name: &str) -> bool {
    let value_name = to_wide(name);
    let mut buf = [0u16; 512];
    let mut byte_len = (buf.len() * 2) as u32;
    let mut reg_type = 0u32;
    let status = RegQueryValueExW(
        hkey,
        value_name.as_ptr(),
        std::ptr::null(),
        &mut reg_type,
        buf.as_mut_ptr() as *mut u8,
        &mut byte_len,
    );
    if status != ERROR_SUCCESS || reg_type != REG_SZ {
        return false;
    }
    let chars = ((byte_len as usize) / 2).min(buf.len());
    !from_wide(&buf[..chars]).trim().is_empty()
}

pub fn migrate_legacy_state() {
    if let (Some(new_path), Some(old_path)) = (Config::config_path(), Config::legacy_config_path()) {
        if !new_path.exists() && old_path.exists() {
            if let Some(parent) = new_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if fs::copy(&old_path, &new_path).is_ok() {
                let _ = fs::remove_file(&old_path);
                if let Some(old_dir) = old_path.parent() {
                    let _ = fs::remove_dir(old_dir);
                }
            }
        }
    }

    unsafe {
        let subkey = to_wide(RUN_KEY_PATH);
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_READ | KEY_WRITE,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return;
        }
        let has_legacy = has_run_value(hkey, LEGACY_RUN_VALUE_NAME);
        let has_new = has_run_value(hkey, RUN_VALUE_NAME);
        RegCloseKey(hkey);

        if has_legacy {
            let new_ready = if has_new { true } else { set_autostart(true) };
            if new_ready {
                let mut hkey_w: HKEY = std::ptr::null_mut();
                if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey_w)
                    == ERROR_SUCCESS
                {
                    let legacy_name = to_wide(LEGACY_RUN_VALUE_NAME);
                    let _ = RegDeleteValueW(hkey_w, legacy_name.as_ptr());
                    RegCloseKey(hkey_w);
                }
            }
        }
    }
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let subkey = to_wide(RUN_KEY_PATH);
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey)
            != ERROR_SUCCESS
        {
            return false;
        }
        let ok = has_run_value(hkey, RUN_VALUE_NAME);
        RegCloseKey(hkey);
        ok
    }
}

pub fn set_autostart(enabled: bool) -> bool {
    unsafe {
        let subkey = to_wide(RUN_KEY_PATH);
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey)
            != ERROR_SUCCESS
        {
            return false;
        }

        let value_name = to_wide(RUN_VALUE_NAME);
        let legacy_name = to_wide(LEGACY_RUN_VALUE_NAME);
        let ok = if enabled {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\"", exe.display());
                let wide = to_wide(&cmd);
                let byte_len = (wide.len() * 2) as u32;
                RegSetValueExW(
                    hkey,
                    value_name.as_ptr(),
                    0,
                    REG_SZ,
                    wide.as_ptr() as *const u8,
                    byte_len,
                ) == ERROR_SUCCESS
            } else {
                false
            }
        } else {
            let st_new = RegDeleteValueW(hkey, value_name.as_ptr());
            let st_old = RegDeleteValueW(hkey, legacy_name.as_ptr());
            (st_new == ERROR_SUCCESS || st_new == 2) && (st_old == ERROR_SUCCESS || st_old == 2)
        };

        RegCloseKey(hkey);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_and_sanitize() {
        let cfg = Config {
            wheel_step: 5,
            list_timeout_sec: 1,
            language: LanguageMode::En,
            hidden_devices: vec!["dev-1".to_string()],
            hotkeys_enabled: true,
            selected_mix_id: Some("PCM_IN_01_V_00_SD1".to_string()),
        };
        assert_eq!(cfg.list_timeout_ms(), 1000);
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: Config = serde_json::from_str::<Config>(&json).unwrap().sanitized();
        assert_eq!(parsed, cfg);

        let zero = Config {
            wheel_step: 0,
            list_timeout_sec: 0,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(zero.wheel_step, 4);
        assert_eq!(zero.list_timeout_sec, 3);
        assert_eq!(zero.list_timeout_ms(), 3000);

        let over = Config {
            list_timeout_sec: 99,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(over.list_timeout_sec, 3);

        let legacy: Config = serde_json::from_str::<Config>(r#"{"wheel_step":2}"#)
            .unwrap()
            .sanitized();
        assert_eq!(legacy.wheel_step, 2);
        assert_eq!(legacy.list_timeout_sec, 3);
        assert_eq!(legacy.language, LanguageMode::Auto);

        if let Some(p) = Config::config_path() {
            assert_eq!(p.file_name().and_then(|s| s.to_str()), Some("config.json"));
            assert_eq!(
                p.parent()
                    .and_then(|d| d.file_name())
                    .and_then(|s| s.to_str()),
                Some("GemiHop")
            );
        }
    }
}
