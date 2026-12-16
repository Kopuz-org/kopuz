import QtQuick

SettingsPane {
    SettingsCard {
        title: Api.t("lyrics")
        SettingSwitch {
            title: Api.t("prefer_word_synced_lyrics")
            subtitle: Api.t("prefer_word_synced_lyrics_description")
            setting: "preferWordSyncedLyrics"
        }
        SettingSwitch {
            title: Api.t("prefer_local_lyrics")
            subtitle: Api.t("prefer_local_lyrics_description")
            setting: "preferLocalLyrics"
        }
        SettingSwitch {
            title: Api.t("romanize_lyrics")
            subtitle: Api.t("romanize_lyrics_description")
            setting: "romanizeLyrics"
        }
    }

    SettingsCard {
        title: Api.t("mac_timing")
        SettingSwitch {
            title: Api.t("lyrics_offset_auto")
            subtitle: Api.t("lyrics_offset_auto_description", {latency: Math.round(Store.latencyMs)})
            setting: "lyricsOffsetAuto"
        }
        SettingSlider {
            title: Api.t("lyrics_offset")
            subtitle: Api.t("lyrics_offset_description")
            setting: "lyricsOffsetMs"
            disabled: !!Store.config.lyricsOffsetAuto
            from: -1000
            to: 1000
            step: 50
            value: disabled ? Math.round(Store.latencyMs) : Store.config.lyricsOffsetMs || 0
            format: value => (!disabled && value > 0 ? "+" : "") + value + " ms"
            onCommitted: value => Store.queueSetting("lyricsOffsetMs", value)
        }
    }

    SettingsCard {
        title: Api.t("appearance")
        SettingSwitch {
            title: Api.t("lyrics_depth_blur")
            setting: "lyricsDepthBlur"
        }
        SettingSlider {
            title: Api.t("lyrics_depth_blur_strength")
            setting: "lyricsDepthBlurStrength"
            visible: !!Store.config.lyricsDepthBlur
            from: 10
            to: 200
            step: 10
            format: value => value + "%"
            onCommitted: value => Store.queueSetting("lyricsDepthBlurStrength", value)
        }
    }
}
