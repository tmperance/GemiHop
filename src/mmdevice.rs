use crate::winutil::{from_wide, to_wide};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
};

const FRIENDLY_NAME_PROP: &str = "{a45c254e-df1c-4efd-8020-67d146a850e0},2";

pub fn extract_device_guid(mmdevice_id: &str) -> Option<&str> {
    let idx = mmdevice_id.rfind(".{")?;
    let guid = &mmdevice_id[idx + 1..];
    if guid.starts_with('{') && guid.ends_with('}') {
        Some(guid)
    } else {
        None
    }
}

pub fn lookup_windows_friendly_name(mmdevice_id: &str) -> Option<String> {
    let guid = extract_device_guid(mmdevice_id)?;
    let path = format!(
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\MMDevices\\Audio\\Render\\{}\\Properties",
        guid
    );
    unsafe {
        let subkey = to_wide(&path);
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return None;
        }

        let prop_name = to_wide(FRIENDLY_NAME_PROP);
        let mut buf = [0u16; 256];
        let mut byte_len = (buf.len() * 2) as u32;
        let mut reg_type = 0u32;
        let status = RegQueryValueExW(
            hkey,
            prop_name.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            buf.as_mut_ptr() as *mut u8,
            &mut byte_len,
        );
        RegCloseKey(hkey);

        if status != ERROR_SUCCESS || reg_type != REG_SZ {
            return None;
        }
        let name = from_wide(&buf).trim().to_string();
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }
}

pub fn format_display_name(
    _mmdevice_id: &str,
    wavelink_name: &str,
    windows_friendly: Option<&str>,
) -> String {
    let short_wl = wavelink_name.strip_prefix("Elgato ").unwrap_or(wavelink_name);
    if let Some(friendly) = windows_friendly {
        let friendly = friendly.trim();
        if !friendly.is_empty() {
            let wl_lower = wavelink_name.to_ascii_lowercase();
            let fr_lower = friendly.to_ascii_lowercase();
            if !wl_lower.contains(&fr_lower) {
                return format!("{} ({})", friendly, short_wl);
            }
        }
    }
    short_wl.to_string()
}

pub fn resolve_display_name(mmdevice_id: &str, wavelink_name: &str) -> String {
    let friendly = lookup_windows_friendly_name(mmdevice_id);
    format_display_name(mmdevice_id, wavelink_name, friendly.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_guid_and_formats_names() {
        let id = "{0.0.0.00000000}.{34231ce4-afbc-4e55-8ce9-faf7696833c3}";
        assert_eq!(
            extract_device_guid(id),
            Some("{34231ce4-afbc-4e55-8ce9-faf7696833c3}")
        );
        assert_eq!(
            format_display_name(id, "Elgato Wave XLR MK.2", Some("Nimbus")),
            "Nimbus (Wave XLR MK.2)"
        );
        assert_eq!(
            format_display_name(
                "{0.0.0.00000000}.{de857ef1-2dca-4e75-a943-f6cbaa1f975c}",
                "Speakers (Creative BT-W5)",
                Some("Speakers")
            ),
            "Speakers (Creative BT-W5)"
        );
        assert_eq!(
            format_display_name(
                "{0.0.0.00000000}.{fa1e46e3-d291-4776-9de7-ae2a3fad5bb0}",
                "Razer (Razer USB Sound Card)",
                Some("Razer")
            ),
            "Razer (Razer USB Sound Card)"
        );
    }
}
