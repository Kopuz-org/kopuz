//! Internationalization engine for Kopuz: loads Fluent (.ftl) locale files,
//! provides a global `t()` macro for translatable UI strings.

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use std::sync::{OnceLock, RwLock};
use unic_langid::LanguageIdentifier;

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

pub use self::AVAILABLE_LANGUAGES as LANGUAGES;

struct I18nState {
    lang: String,
    bundle: FluentBundle<FluentResource>,
    fallback: Option<FluentBundle<FluentResource>>,
}

impl I18nState {
    fn new(lang: &str) -> Self {
        let resolved = resolve_language(lang);
        let bundle = make_bundle(&resolved)
            .or_else(|| make_bundle("en"))
            .expect("English locale must exist");
        let fallback = if resolved != "en" {
            make_bundle("en")
        } else {
            None
        };
        I18nState {
            lang: lang.to_string(),
            bundle,
            fallback,
        }
    }

    fn translate(&self, key: &str, args: Option<&FluentArgs<'_>>) -> String {
        if let Some(result) = format_message(&self.bundle, key, args) {
            return result;
        }
        if let Some(fb) = &self.fallback
            && let Some(result) = format_message(fb, key, args)
        {
            return result;
        }
        key.to_string()
    }
}

fn format_message(
    bundle: &FluentBundle<FluentResource>,
    key: &str,
    args: Option<&FluentArgs<'_>>,
) -> Option<String> {
    let msg = bundle.get_message(key)?;
    let pattern = msg.value()?;
    let mut errors = vec![];
    Some(
        bundle
            .format_pattern(pattern, args, &mut errors)
            .to_string(),
    )
}

fn make_bundle(lang: &str) -> Option<FluentBundle<FluentResource>> {
    let content = get_ftl_content(lang)?;
    let lang_id: LanguageIdentifier = lang.parse().ok()?;
    let mut bundle = FluentBundle::new_concurrent(vec![lang_id]);
    let resource = match FluentResource::try_new(content.to_string()) {
        Ok(r) => r,
        Err((r, _)) => r,
    };
    let _ = bundle.add_resource(resource);
    Some(bundle)
}

static I18N: OnceLock<RwLock<I18nState>> = OnceLock::new();

fn state() -> &'static RwLock<I18nState> {
    I18N.get_or_init(|| RwLock::new(I18nState::new("en")))
}

pub fn init(lang: &str) {
    if I18N.set(RwLock::new(I18nState::new(lang))).is_err() {
        set_locale(lang);
    }
}

/// Switch to `lang`; the bundles are only rebuilt when it differs from the current one.
pub fn set_locale(lang: &str) {
    let mut w = state().write().unwrap_or_else(|e| e.into_inner());
    if w.lang != lang {
        *w = I18nState::new(lang);
    }
}

pub fn t(key: &str) -> String {
    state()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .translate(key, None)
}

/// Formats `key` with named arguments; pass a count as a number (`n.into()`) so its plural variants select.
pub fn t_with(key: &str, args: &[(&str, FluentValue<'_>)]) -> String {
    let mut fluent_args = FluentArgs::new();
    for (name, value) in args {
        fluent_args.set(*name, value.clone());
    }
    state()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .translate(key, Some(&fluent_args))
}

pub fn available_languages() -> &'static [(&'static str, &'static str)] {
    AVAILABLE_LANGUAGES
}

pub fn is_rtl() -> bool {
    t("is_rtl") == "true"
}

/// The session locale, using POSIX variables first and the Windows user locale as a fallback.
pub fn session_locale() -> Option<String> {
    let posix = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.trim().is_empty());
    session_locale_with_windows(posix, windows_locale)
}

fn session_locale_with_windows(
    posix: Option<String>,
    windows: impl FnOnce() -> Option<String>,
) -> Option<String> {
    posix.or_else(windows)
}

#[cfg(windows)]
fn windows_locale() -> Option<String> {
    utils::collation::system_locale()
}

#[cfg(not(windows))]
fn windows_locale() -> Option<String> {
    None
}

/// The Kopuz language a POSIX or BCP 47 locale such as `pt_BR.UTF-8` names, among those `available`.
pub fn language_for(locale: &str, available: &[&str]) -> Option<String> {
    let bare = locale.split(['.', '@']).next()?.trim();
    if bare.is_empty() || bare == "C" || bare == "POSIX" {
        return None;
    }
    let mut parts = bare.split(['_', '-']);
    let language = parts.next()?.to_ascii_lowercase();
    let region = parts.next().map(str::to_ascii_uppercase);
    // Greek ships as `gr`, which is a country code, not a language one.
    let language = match language.as_str() {
        "el" => "gr".to_string(),
        _ => language,
    };
    let find = |code: &str| {
        available
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(code))
            .map(|found| found.to_string())
    };
    if let Some(region) = &region
        && let Some(found) = find(&format!("{language}-{region}"))
    {
        return Some(found);
    }
    if let Some(found) = find(&language) {
        return Some(found);
    }
    // A bare language with only regional builds, such as `pt` or `vi`, takes the first of them.
    available
        .iter()
        .find(|candidate| {
            candidate
                .split('-')
                .next()
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(&language))
                && region.is_none()
        })
        .map(|found| found.to_string())
}

/// Replace the "auto" language with the system locale or fall back to English
fn resolve_language(saved: &str) -> String {
    if saved != "auto" {
        return saved.to_string();
    }

    resolve_system_language(session_locale())
}

fn resolve_system_language(locale: Option<String>) -> String {
    let codes: Vec<&str> = available_languages()
        .iter()
        .map(|(code, _)| *code)
        .collect();

    locale
        .and_then(|locale| language_for(&locale, &codes))
        .unwrap_or_else(|| "en".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: String) -> String {
        text.replace(['\u{2068}', '\u{2069}'], "")
    }

    const LANGUAGES: &[&str] = &[
        "en", "de", "tr", "pt-BR", "pt-PT", "zh-CN", "vi-VN", "gr", "tok",
    ];

    #[test]
    fn a_count_selects_the_plural_variant() {
        let count = |n: usize| plain(t_with("track_count", &[("count", n.into())]));
        assert_eq!(count(1), "1 track");
        assert_eq!(count(2), "2 tracks");
    }

    #[test]
    fn two_counts_in_one_line_each_pick_their_own_plural() {
        let summary = |tracks: usize, albums: usize| {
            plain(t_with(
                "onboarding_ready_summary",
                &[("tracks", tracks.into()), ("albums", albums.into())],
            ))
        };
        assert_eq!(summary(1, 1), "1 track, 1 album");
        assert_eq!(summary(240, 18), "240 tracks, 18 albums");
    }

    #[test]
    fn a_string_argument_is_passed_as_text() {
        let text = plain(t_with("artist_load_failed", &[("error", "gone".into())]));
        assert_eq!(text, "Couldn't load this artist: gone");
    }

    #[test]
    fn a_count_follows_the_locale_plural_rules() {
        let ru = I18nState::new("ru");
        let format = |key: &str, count: usize| {
            let mut args = FluentArgs::new();
            args.set("count", FluentValue::from(count));
            plain(ru.translate(key, Some(&args)))
        };
        assert_eq!(format("showcase_song_count", 1), "1 песня");
        assert_eq!(format("showcase_song_count", 3), "3 песни");
        assert_eq!(format("showcase_song_count", 5), "5 песен");
        assert_eq!(format("track_count", 21), "21 трек");
        assert_eq!(format("track_count", 22), "22 трека");
        assert_eq!(format("track_count", 25), "25 треков");
        assert_eq!(format("playlist_folder_count", 5), "5 плейлистов");
    }

    #[test]
    fn every_locale_parses_without_errors() {
        for (code, _) in AVAILABLE_LANGUAGES {
            let content = get_ftl_content(code).expect("locale content");
            if let Err((_, errors)) = FluentResource::try_new(content.to_string()) {
                panic!("{code}: {errors:?}");
            }
        }
    }

    #[test]
    fn a_locale_names_its_language() {
        assert_eq!(language_for("tr_TR.UTF-8", LANGUAGES), Some("tr".into()));
        assert_eq!(language_for("de_DE@euro", LANGUAGES), Some("de".into()));
        assert_eq!(language_for("en_US.UTF-8", LANGUAGES), Some("en".into()));
    }

    #[test]
    fn a_region_picks_its_own_build() {
        assert_eq!(language_for("pt_PT.UTF-8", LANGUAGES), Some("pt-PT".into()));
        assert_eq!(language_for("pt_BR", LANGUAGES), Some("pt-BR".into()));
        assert_eq!(language_for("zh_CN.UTF-8", LANGUAGES), Some("zh-CN".into()));
        assert_eq!(language_for("vi", LANGUAGES), Some("vi-VN".into()));
    }

    #[test]
    fn greek_maps_to_the_code_kopuz_ships_it_under() {
        assert_eq!(language_for("el_GR.UTF-8", LANGUAGES), Some("gr".into()));
    }

    #[test]
    fn nothing_matches_the_c_locale_or_an_unshipped_language() {
        assert_eq!(language_for("C", LANGUAGES), None);
        assert_eq!(language_for("POSIX", LANGUAGES), None);
        assert_eq!(language_for("C.UTF-8", LANGUAGES), None);
        assert_eq!(language_for("", LANGUAGES), None);
        assert_eq!(language_for("fi_FI.UTF-8", LANGUAGES), None);
        assert_eq!(language_for("zh_TW.UTF-8", LANGUAGES), None);
    }

    #[test]
    fn a_windows_locale_is_used_when_no_posix_locale_is_set() {
        let german = session_locale_with_windows(None, || Some("de-DE".to_string()));
        assert_eq!(resolve_system_language(german), "de");

        let unsupported = session_locale_with_windows(None, || Some("fi-FI".to_string()));
        assert_eq!(resolve_system_language(unsupported), "en");
    }

    #[test]
    fn an_explicit_language_is_never_replaced() {
        assert_eq!(resolve_language("en"), "en");
        assert_eq!(resolve_language("fr"), "fr");
    }
}
