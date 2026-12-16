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
        title: qsTr("Timing")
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
            step: 100
            value: Store.config.lyricsOffsetMs || 0
            format: value => value === 0 ? Api.t("library_group_none") : (value > 0 ? "+" : "") + (value / 1000).toFixed(1) + " s"
            onCommitted: value => Store.setConfig("lyricsOffsetMs", value)
        }
    }

    SettingsCard {
        title: qsTr("Look")
        SettingSwitch {
            title: Api.t("lyrics_depth_blur")
            setting: "lyricsDepthBlur"
        }
        SettingSlider {
            title: Api.t("lyrics_depth_blur_strength")
            setting: "lyricsDepthBlurStrength"
            disabled: !Store.config.lyricsDepthBlur
            from: 10
            to: 200
            step: 5
            format: value => value + "%"
            onCommitted: value => Store.setConfig("lyricsDepthBlurStrength", value)
        }
    }
}
