use std::ffi::{CStr, CString, c_char};

// Qt supplies source text for its own standard actions. App labels use Api.t directly.
const ACTIONS: &[(&str, &str)] = &[
    ("all files", "qt_all_files"),
    ("apply", "marketplace_theme_apply"),
    ("back", "go_back"),
    ("cancel", "cancel"),
    ("choose", "choose"),
    ("clear", "clear"),
    ("close", "close"),
    ("copy", "copy"),
    ("cut", "cut"),
    ("delete", "delete"),
    ("maximize", "maximize"),
    ("minimize", "minimize"),
    ("new folder", "new_folder"),
    ("ok", "qt_ok"),
    ("open", "palette_hint_open"),
    ("paste", "paste"),
    ("quit", "quit"),
    ("redo", "redo"),
    ("reset", "theme_reset"),
    ("restore", "restore_window"),
    ("retry", "retry"),
    ("save", "save"),
    ("search", "search"),
    ("select all", "select_all"),
    ("settings", "settings"),
    ("undo", "undo"),
];

fn lookup(source: &str) -> Option<&'static str> {
    let label = source.replace('&', "").to_ascii_lowercase();
    let label = label.trim_end_matches("...").trim_end_matches('…');
    ACTIONS
        .iter()
        .find(|(action, _)| *action == label)
        .map(|(_, key)| *key)
}

#[unsafe(no_mangle)]
pub extern "C" fn kopuz_translate_text(source: *const c_char) -> *mut c_char {
    if source.is_null() {
        return std::ptr::null_mut();
    }
    let Ok(text) = unsafe { CStr::from_ptr(source) }.to_str() else {
        return std::ptr::null_mut();
    };
    let Some(key) = lookup(text) else {
        return std::ptr::null_mut();
    };
    CString::new(i18n::t(key))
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
    fn translates_standard_qt_actions() {
        for &(action, key) in ACTIONS {
            let translated = i18n::t(lookup(action).unwrap());
            assert!(
                !translated.is_empty() && translated != key,
                "{action}: {key}"
            );
        }
        assert_eq!(lookup("&Close"), Some("close"));
        assert_eq!(lookup("Settings"), Some("settings"));
        assert_eq!(lookup("Unknown"), None);
        assert_eq!(lookup("System Default"), None);
        assert_eq!(lookup("definitely_not_a_real_label_xyz"), None);
    }
}
