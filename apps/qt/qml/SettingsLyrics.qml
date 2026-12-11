import QtQuick
import QtQuick.Layouts

/// Where lyrics come from and how their timing lines up with what you hear.
SettingsPane {
    SettingsCard {
        title: qsTr("Sources")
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
            title: qsTr("Romanize lyrics")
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
            format: value => value === 0 ? qsTr("None") : (value > 0 ? "+" : "") + (value / 1000).toFixed(1) + " s"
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
    }
}
