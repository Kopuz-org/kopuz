import QtQuick
import QtQuick.Layouts

SettingsPane {
    SettingsCard {
        title: Api.t("sources")
        SettingSwitch {
            title: qsTr("Prefer word-by-word lyrics")
            subtitle: qsTr("Use lyrics timed per word when a provider has them.")
            setting: "preferWordSyncedLyrics"
        }
        SettingSwitch {
            title: qsTr("Prefer lyrics in the music files")
            subtitle: qsTr("Use embedded and .lrc lyrics before looking online.")
            setting: "preferLocalLyrics"
        }
        SettingSwitch {
            title: Api.t("romanize_lyrics")
            subtitle: qsTr("Show a Latin-script reading under Japanese, Korean, Chinese and Cyrillic lines.")
            setting: "romanizeLyrics"
        }
    }

    SettingsCard {
        title: qsTr("Timing")
        SettingSwitch {
            title: qsTr("Adjust timing automatically")
            subtitle: qsTr("Compensate for the output device's delay.")
            setting: "lyricsOffsetAuto"
        }
        SettingSlider {
            title: qsTr("Offset")
            subtitle: qsTr("Positive shows each line later.")
            setting: "lyricsOffsetMs"
            disabled: !!Store.config.lyricsOffsetAuto
            from: -5000
            to: 5000
            step: 100
            value: Store.config.lyricsOffsetMs || 0
            format: value => value === 0 ? Api.t("library_group_none") : (value > 0 ? "+" : "") + (value / 1000).toFixed(1) + " s"
            onCommitted: value => Store.setConfig("lyricsOffsetMs", value)
        }
    }

    SettingsCard {
        title: qsTr("Look")
        SettingSwitch {
            title: qsTr("Depth blur")
            subtitle: qsTr("Soften the lines away from the one being sung.")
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
