use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};
use std::sync::OnceLock;

const EN_FTL: &str = include_str!("../../common/i18n/locales/en.ftl");

struct ReverseIndex {
    exact: HashMap<String, Option<String>>,
    lower: HashMap<String, Option<String>>,
}

fn insert_unique(map: &mut HashMap<String, Option<String>>, text: String, key: &str) {
    match map.get_mut(&text) {
        None => {
            map.insert(text, Some(key.to_owned()));
        }
        Some(existing) => {
            if existing.as_deref() != Some(key) {
                *existing = None;
            }
        }
    }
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
            insert_unique(&mut exact, val.to_owned(), key);
            insert_unique(&mut lower, val.to_lowercase(), key);
        }
        ReverseIndex { exact, lower }
    })
}

pub fn lookup(source: &str) -> Option<String> {
    let idx = index();
    let key = match idx.exact.get(source) {
        Some(Some(key)) => key,
        Some(None) => return None,
        None => idx.lower.get(&source.to_lowercase())?.as_ref()?,
    };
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
    fn resolves_unique_labels_and_skips_ambiguous_ones() {
        i18n::init("en");
        assert_eq!(lookup("Settings").as_deref(), Some("Settings"));
        assert_eq!(lookup("Unknown"), None);
        assert_eq!(lookup("System Default"), None);
        assert_eq!(lookup("definitely_not_a_real_label_xyz"), None);
    }
}
