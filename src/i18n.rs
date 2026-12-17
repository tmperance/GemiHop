use crate::config::LanguageMode;
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ko,
    En,
}

#[inline]
pub fn lang_from_win_langid(lang_id: u16) -> Lang {
    if (lang_id & 0x03FF) == 0x12 {
        Lang::Ko
    } else {
        Lang::En
    }
}

pub fn detect_system_lang() -> Lang {
    unsafe { lang_from_win_langid(GetUserDefaultUILanguage()) }
}

pub fn resolve_lang(mode: LanguageMode) -> Lang {
    match mode {
        LanguageMode::Auto => detect_system_lang(),
        LanguageMode::Ko => Lang::Ko,
        LanguageMode::En => Lang::En,
    }
}

impl Lang {
    #[inline]
    fn pick(self, ko: &'static str, en: &'static str) -> &'static str {
        match self {
            Lang::Ko => ko,
            Lang::En => en,
        }
    }

    pub fn open_wave_link(self) -> &'static str {
        self.pick("Wave Link 열기", "Open Wave Link")
    }

    pub fn wheel_step_label(self) -> &'static str {
        self.pick("볼륨 휠 단위", "Wheel step")
    }

    pub fn list_timeout_label(self) -> &'static str {
        self.pick("목록창 유지 시간", "List timeout")
    }

    pub fn sec_suffix(self) -> &'static str {
        self.pick("초", "s")
    }

    pub fn language_label(self) -> &'static str {
        self.pick("언어", "Language")
    }

    pub fn lang_auto_label(self) -> &'static str {
        self.pick("자동", "Auto")
    }

    pub fn hotkeys_label(self) -> &'static str {
        self.pick("전역 단축키", "Global hotkeys")
    }

    pub fn hotkeys_hint(self) -> &'static str {
        self.pick(
            "Ctrl+Alt+PgUp/PgDn(볼륨) · End(음소거) · Home(전환)",
            "Ctrl+Alt+PgUp/PgDn(Vol) · End(Mute) · Home(Cycle)",
        )
    }

    pub fn autostart_label(self) -> &'static str {
        self.pick("Windows 시작 시 자동 실행", "Start with Windows")
    }

    pub fn hidden_devices_summary(self, count: usize) -> String {
        match self {
            Lang::Ko => format!("숨겨진 출력 장치 ({}개)", count),
            Lang::En => format!("Hidden outputs ({})", count),
        }
    }

    pub fn show_all_btn(self) -> &'static str {
        self.pick("모두 표시", "Show all")
    }

    pub fn waiting_wave_link(self) -> &'static str {
        self.pick("Wave Link 실행 및 연결 대기 중...", "Waiting for Wave Link...")
    }

    pub fn reconnect_btn(self) -> &'static str {
        self.pick("지금 재연결", "Reconnect")
    }

    pub fn output_devices_title(self) -> &'static str {
        self.pick("출력 장치", "Output Devices")
    }

    pub fn restore_hidden_small(self, count: usize) -> String {
        match self {
            Lang::Ko => format!("숨김 {}개 복원", count),
            Lang::En => format!("Restore ({})", count),
        }
    }

    pub fn devices_hint(self) -> &'static str {
        self.pick("클릭 전환 · 우클릭 숨김", "Click switch · R-click hide")
    }

    pub fn menu_hide_device(self) -> &'static str {
        self.pick("이 장치 숨기기", "Hide this device")
    }

    pub fn menu_show_all_devices(self) -> &'static str {
        self.pick("숨긴 장치 모두 표시", "Show all hidden devices")
    }

    pub fn muted_label(self) -> &'static str {
        self.pick("음소거", "Muted")
    }

    pub fn no_channels_in_mix(self) -> &'static str {
        self.pick("이 믹스에 할당된 채널이 없습니다", "No channels in this mix")
    }

    pub fn tooltip_disconnected(self) -> &'static str {
        self.pick(
            "GemiHop · Wave Link 연결 대기 중...",
            "GemiHop · Waiting for Wave Link...",
        )
    }

    pub fn tooltip_muted(self, name: &str) -> String {
        match self {
            Lang::Ko => format!("GemiHop · {} (음소거)", name),
            Lang::En => format!("GemiHop · {} (Muted)", name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_and_overrides_language() {
        assert_eq!(lang_from_win_langid(0x0412), Lang::Ko);
        assert_eq!(lang_from_win_langid(0x0409), Lang::En);
        assert_eq!(lang_from_win_langid(0x0411), Lang::En);
        assert_eq!(resolve_lang(LanguageMode::Ko), Lang::Ko);
        assert_eq!(resolve_lang(LanguageMode::En), Lang::En);
    }
}
