use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};
use std::sync::OnceLock;

const EN_FTL: &str = include_str!("../../common/i18n/locales/en.ftl");

struct ReverseIndex {
    exact: HashMap<String, String>,
    lower: HashMap<String, String>,
}

fn index() -> &'static ReverseIndex {
    static INDEX: OnceLock<ReverseIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut lower = HashMap::new();
        for line in EN_FTL.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let Some((raw_key, raw_val)) = trimmed.split_once('=') else {
                continue;
            };
            let key = raw_key.trim();
            let val = raw_val.trim();
            if key.is_empty()
                || val.is_empty()
                || key.contains(' ')
                || val.contains('{')
                || val.contains('}')
            {
                continue;
            }
            exact
                .entry(val.to_owned())
                .or_insert_with(|| key.to_owned());
            lower
                .entry(val.to_lowercase())
                .or_insert_with(|| key.to_owned());
        }
        ReverseIndex { exact, lower }
    })
}

pub fn lookup(source: &str) -> Option<String> {
    let idx = index();
    let key = idx
        .exact
        .get(source)
        .or_else(|| idx.lower.get(&source.to_lowercase()))?;
    let translated = i18n::t(key);
    if translated.is_empty() || translated == *key {
        None
    } else {
        Some(translated)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn kopuz_translate_text(source: *const c_char) -> *mut c_char {
    if source.is_null() {
        return std::ptr::null_mut();
    }
    let Ok(text) = unsafe { CStr::from_ptr(source) }.to_str() else {
        return std::ptr::null_mut();
    };
    let Some(translated) = lookup(text) else {
        return std::ptr::null_mut();
    };
    CString::new(translated)
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn kopuz_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_known_english_labels() {
        i18n::init("en");
        assert_eq!(lookup("Play").as_deref(), Some("Play"));
        assert_eq!(lookup("Settings").as_deref(), Some("Settings"));
        assert_eq!(lookup("definitely_not_a_real_label_xyz"), None);
    }
}
