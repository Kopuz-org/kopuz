use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

fn sources() -> BTreeMap<String, String> {
    fs::read_dir("qml")
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "qml"))
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, fs::read_to_string(path).unwrap())
        })
        .collect()
}

#[test]
fn qml_uses_fluent_for_visible_strings() {
    let keys: BTreeSet<_> = i18n::get_ftl_content("en")
        .unwrap()
        .lines()
        .filter_map(|line| line.split_once('=').map(|(key, _)| key.trim_end()))
        .collect();
    let raw = Regex::new(r#"(?x)
        (?-u:\b)(?:qsTr(?:Id)?|qsTranslate)\s*\(
        | (?-u:\b) (?:
            (?:text|title|subtitle|label|placeholder(?:Text)?|tip|tooltip|hint|description|
               footer|detail|actionLabel|emptyTitle|emptyDetail|confirm|Accessible\.(?:name|description)) \s* :
            | Store\.raise\s*\(
        ) \s* ["'] ([\p{L}][^"']*) ["']
    "#).unwrap();
    let call = Regex::new(r"(?-u:\b)(?:(?:Api\.)?t|fact)\s*\(((?:[^,;()]+|\([^()]*\))+)").unwrap();
    let literal = Regex::new(r#"(?:^|[?:])\s*["']([^"']+)["']\s*(\+)?"#).unwrap();
    let mut failures = Vec::new();
    for (name, source) in sources() {
        for found in raw.captures_iter(&source) {
            let before = &source[..found.get(0).unwrap().start()];
            if before
                .rsplit('\n')
                .next()
                .unwrap()
                .trim_start()
                .starts_with("//")
            {
                continue;
            }
            // Literal URI prefixes, configuration snippets and a sort field.
            if matches!(
                (name.as_str(), found.get(1).map(|s| s.as_str())),
                ("Nav.qml", Some("https://"))
                    | ("SettingsAdvanced.qml", Some("https://logs.kopuz.moe"))
                    | ("Commands.qml", Some("kopuz://"))
                    | (
                        "SettingsHyprland.qml",
                        Some("source = " | "local kopuz = dofile(")
                    )
                    | ("TrackTable.qml", Some("TRACK_SORT_TITLE"))
            ) {
                continue;
            }
            let number = before.matches('\n').count() + 1;
            failures.push(format!("{name}:{number}: {}", &found[0]));
        }
        for args in call.captures_iter(&source) {
            for found in literal.captures_iter(&args[1]) {
                let key = &found[1];
                let exists = if found.get(2).is_some() {
                    keys.iter().any(|known| known.starts_with(key))
                } else {
                    keys.contains(key)
                };
                if !exists {
                    failures.push(format!("{name}: missing Fluent key {key}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn switching_locale_changes_labels_on_every_page() {
    let sample = Regex::new(r#"Api\.t\("([\w-]+)"\)"#).unwrap();
    let mut pages = BTreeMap::new();
    i18n::set_locale("en");
    for (name, source) in sources() {
        if (name.ends_with("Page.qml") && name != "ScrollPage.qml")
            || matches!(
                name.as_str(),
                "Commands.qml" | "SettingsIndex.qml" | "Tray.qml" | "Nav.qml" | "Setup.qml"
            )
        {
            let labels: BTreeMap<_, _> = sample
                .captures_iter(&source)
                .map(|label| (label[1].to_owned(), i18n::t(&label[1])))
                .collect();
            pages.insert(name, labels);
        }
    }
    assert!(!pages.is_empty());
    for locale in ["de", "ja", "ar", "hu"] {
        i18n::set_locale(locale);
        for (page, labels) in &pages {
            let changed = labels
                .iter()
                .filter(|(key, english)| {
                    let text = i18n::t(key);
                    !text.is_empty() && text != **key && text != **english
                })
                .count();
            assert!(
                changed >= 2,
                "{page} in {locale}: only {changed} labels changed"
            );
        }
    }
    i18n::set_locale("en");
}

#[test]
fn qt_messages_resolve_in_every_locale() {
    use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};

    let keys: Vec<_> = i18n::get_ftl_content("en")
        .unwrap()
        .lines()
        .filter(|line| line.starts_with("qt_"))
        .map(|line| line.split_once('=').unwrap().0.trim_end())
        .chain([
            "playlist_imported",
            "playlist_imported_partly",
            "playlist_exported",
        ])
        .collect();
    for &(language, _) in i18n::available_languages() {
        let mut bundle = FluentBundle::new(vec![language.parse().unwrap()]);
        let resource = FluentResource::try_new(i18n::get_ftl_content(language).unwrap().to_owned())
            .map_err(|(_, errors)| errors)
            .unwrap();
        bundle.add_resource_overriding(resource);
        bundle.set_use_isolating(false);
        for count in [1, 2, 5] {
            let mut args = FluentArgs::new();
            for name in [
                "name", "code", "label", "value", "path", "method", "color", "size",
            ] {
                args.set(name, "sample");
            }
            for name in [
                "count", "matched", "missing", "days", "hours", "seconds", "radius",
            ] {
                args.set(name, count);
            }
            for key in &keys {
                let message = bundle
                    .get_message(key)
                    .unwrap_or_else(|| panic!("{language}: {key}"));
                let mut errors = Vec::new();
                let text =
                    bundle.format_pattern(message.value().unwrap(), Some(&args), &mut errors);
                assert!(
                    !text.is_empty() && errors.is_empty(),
                    "{language}: {key} {errors:?}"
                );
                if language == "en" && key.starts_with("playlist_") {
                    assert_eq!(text.contains("songs"), count != 1, "{key}: {text}");
                }
            }
        }
    }
}
