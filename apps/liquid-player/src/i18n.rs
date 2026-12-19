//! Lightweight zero-dependency localization (Simplified Chinese / English)
//! auto-detected from the OS preferred UI language, with `LIQUID_PLAYER_LANG` override.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}

static CURRENT_LANG: AtomicU8 = AtomicU8::new(0); // 0 = Zh, 1 = En

#[inline]
pub fn lang_from_win32_langid(lang_id: u16) -> Lang {
    // Win32 primary language ID occupies the low 10 bits; LANG_CHINESE = 0x04.
    if (lang_id & 0x03FF) == 0x04 {
        Lang::Zh
    } else {
        Lang::En
    }
}

#[cfg(any(not(target_os = "windows"), test))]
#[inline]
pub fn parse_locale_tag(tag: &str) -> Lang {
    let t = tag.trim().to_ascii_lowercase();
    if t.starts_with("zh") {
        Lang::Zh
    } else {
        Lang::En
    }
}

pub fn init_system_language() {
    let detected = if let Ok(override_lang) = std::env::var("LIQUID_PLAYER_LANG") {
        let val = override_lang.trim().to_ascii_lowercase();
        if val.starts_with("zh") {
            Lang::Zh
        } else if val.starts_with("en") {
            Lang::En
        } else {
            detect_os_language()
        }
    } else {
        detect_os_language()
    };

    CURRENT_LANG.store(
        match detected {
            Lang::Zh => 0,
            Lang::En => 1,
        },
        Ordering::Release,
    );
    log::info!("UI language initialized: {:?}", detected);
}

#[cfg(target_os = "windows")]
fn detect_os_language() -> Lang {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    lang_from_win32_langid(lang_id)
}

#[cfg(not(target_os = "windows"))]
fn detect_os_language() -> Lang {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(key) {
            if !val.trim().is_empty() {
                return parse_locale_tag(&val);
            }
        }
    }
    Lang::En
}

#[inline]
pub fn current_lang() -> Lang {
    if CURRENT_LANG.load(Ordering::Acquire) == 1 {
        Lang::En
    } else {
        Lang::Zh
    }
}

#[inline]
pub fn is_en() -> bool {
    current_lang() == Lang::En
}

#[inline]
pub fn tr(zh: &'static str, en: &'static str) -> &'static str {
    if is_en() {
        en
    } else {
        zh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_langid_detection() {
        assert_eq!(lang_from_win32_langid(0x0804), Lang::Zh); // zh-CN
        assert_eq!(lang_from_win32_langid(0x0404), Lang::Zh); // zh-TW
        assert_eq!(lang_from_win32_langid(0x0C04), Lang::Zh); // zh-HK
        assert_eq!(lang_from_win32_langid(0x0409), Lang::En); // en-US
        assert_eq!(lang_from_win32_langid(0x0809), Lang::En); // en-GB
        assert_eq!(lang_from_win32_langid(0x0411), Lang::En); // ja-JP fallback
    }

    #[test]
    fn locale_tag_parsing() {
        assert_eq!(parse_locale_tag("zh_CN.UTF-8"), Lang::Zh);
        assert_eq!(parse_locale_tag("zh-Hant"), Lang::Zh);
        assert_eq!(parse_locale_tag("en_US.UTF-8"), Lang::En);
        assert_eq!(parse_locale_tag("C.UTF-8"), Lang::En);
    }
}
