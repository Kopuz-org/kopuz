//! External scrobbling rules: threshold percentage, 4-minute cap, and per-source exclusion.

use components::format::{t, t_with};
use components::settings::{SettingRow, choice, section, toggle_row};
use config::{IntegrationsEdit, SettingsEdit};
use gpui_kit::{App, IntoElement, ParentElement as _, SharedString};
use store::{ConfigModel, SourcesModel};

const THRESHOLD_PRESETS: [u8; 7] = [50, 60, 70, 75, 80, 90, 100];

fn threshold_options(current: u8) -> Vec<u8> {
    let mut values = THRESHOLD_PRESETS.to_vec();
    if !values.contains(&current) {
        values.push(current);
        values.sort_unstable();
    }
    values
}

fn is_skipped(skip_providers: &[String], source_id: &str, service_id: &str) -> bool {
    skip_providers.iter().any(|entry| {
        let trimmed = entry.trim();
        trimmed.eq_ignore_ascii_case(source_id) || trimmed.eq_ignore_ascii_case(service_id)
    })
}

fn updated_skip_list(
    current: &[String],
    source_id: &str,
    service_id: &str,
    sibling_source_ids: &[String],
    skip: bool,
) -> Vec<String> {
    let had_service_slug = current
        .iter()
        .any(|entry| entry.trim().eq_ignore_ascii_case(service_id));
    let mut next: Vec<String> = current
        .iter()
        .filter(|entry| {
            let trimmed = entry.trim();
            !trimmed.eq_ignore_ascii_case(source_id) && !trimmed.eq_ignore_ascii_case(service_id)
        })
        .cloned()
        .collect();
    if !skip && had_service_slug {
        for sibling in sibling_source_ids {
            if !sibling.eq_ignore_ascii_case(source_id)
                && !next
                    .iter()
                    .any(|entry| entry.trim().eq_ignore_ascii_case(sibling))
            {
                next.push(sibling.clone());
            }
        }
    }
    if skip {
        next.push(source_id.to_string());
    }
    next
}

/// Scrobble threshold, 4-minute rule, and per-source skip toggles.
pub fn settings(cx: &App) -> impl IntoElement {
    let integrations = ConfigModel::global(cx)
        .read(cx)
        .config()
        .integrations
        .clone();
    let sources = SourcesModel::global(cx).read(cx).sources().to_vec();
    // The daemon holds a value written by hand to this range, so that is the one in effect.
    let threshold = integrations.scrobble_threshold_percent.clamp(
        config::MIN_SCROBBLE_THRESHOLD_PERCENT,
        config::MAX_SCROBBLE_THRESHOLD_PERCENT,
    );
    let four_minute_rule = integrations.scrobble_four_minute_rule;
    let skip_providers = integrations.scrobble_skip_providers;

    let options: Vec<(u8, SharedString)> = threshold_options(threshold)
        .into_iter()
        .map(|percent| (percent, SharedString::from(format!("{percent}%"))))
        .collect();

    let threshold_row = SettingRow::new(t("scrobble_threshold"))
        .description(t("scrobble_threshold_help"))
        .bind("scrobble_threshold_percent", cx)
        .setting(choice(
            "scrobble-threshold",
            &threshold,
            options,
            ConfigModel::writer(|percent| {
                SettingsEdit::Integrations(IntegrationsEdit::ScrobbleThresholdPercent(percent))
            }),
        ))
        .shown(cx);

    let four_minute_row = toggle_row(
        "scrobble-four-minute-rule",
        t("scrobble_four_minute_rule"),
        four_minute_rule,
        ConfigModel::writer(|on| {
            SettingsEdit::Integrations(IntegrationsEdit::ScrobbleFourMinuteRule(on))
        }),
    )
    .description(t("scrobble_four_minute_rule_help"))
    .bind("scrobble_four_minute_rule", cx)
    .shown(cx);

    let source_rows: Vec<_> = sources
        .iter()
        .filter_map(|source| {
            let skipped = is_skipped(&skip_providers, &source.id, &source.service.id);
            let current_list = skip_providers.clone();
            let source_id = source.id.clone();
            let service_id = source.service.id.clone();
            let siblings: Vec<String> = sources
                .iter()
                .filter(|other| other.service.id.eq_ignore_ascii_case(&service_id))
                .map(|other| other.id.clone())
                .collect();
            let row_key = SharedString::from(format!("scrobble-skip-{}", source.id));
            toggle_row(
                row_key.clone(),
                t_with(
                    "scrobble_skip_source",
                    &[("name", source.name.clone().into())],
                ),
                skipped,
                move |on, cx| {
                    let next =
                        updated_skip_list(&current_list, &source_id, &service_id, &siblings, on);
                    ConfigModel::edit(
                        cx,
                        SettingsEdit::Integrations(IntegrationsEdit::ScrobbleSkipProviders(next)),
                    );
                },
            )
            .key(row_key)
            .description(t("scrobble_skip_source_help"))
            .bind("scrobble_skip_providers", cx)
            .shown(cx)
        })
        .collect();

    section(t("settings_scrobbling"))
        .children(threshold_row)
        .children(four_minute_row)
        .children(source_rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_threshold_from_settings_file_stays_visible() {
        assert_eq!(threshold_options(65), [50, 60, 65, 70, 75, 80, 90, 100]);
        assert_eq!(threshold_options(50).len(), THRESHOLD_PRESETS.len());
    }

    #[test]
    fn skip_list_toggle_adds_and_removes_cleanly() {
        let added = updated_skip_list(&[], "srv-1", "subsonic", &["srv-1".into()], true);
        assert_eq!(added, vec!["srv-1"]);
        assert!(is_skipped(&added, "srv-1", "subsonic"));

        let removed = updated_skip_list(
            &["subsonic".into(), "other".into()],
            "srv-1",
            "subsonic",
            &["srv-1".into(), "srv-2".into()],
            false,
        );
        assert_eq!(removed, vec!["other", "srv-2"]);
    }
}
