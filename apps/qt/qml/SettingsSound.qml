import QtQuick
import QtQuick.Layouts

SettingsPane {
    id: pane
    readonly property var gain: Store.config.replayGain || ({})
    readonly property var equalizer: Store.config.equalizer || ({})

    readonly property var presets: ({
        EQ_PRESET_FLAT: { label: Api.t("eq_preset_flat"), gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0], preamp: 0 },
        EQ_PRESET_BASS_BOOST: { label: Api.t("eq_preset_bass_boost"), gains: [7, 6.5, 5, 3.5, 1, -0.5, -1, -1.5, -1.5, -1.5], preamp: -4 },
        EQ_PRESET_TREBLE_BOOST: { label: Api.t("eq_preset_treble_boost"), gains: [-1.5, -1.5, -1, -0.5, 0, 0.5, 2, 4, 6, 6.5], preamp: -2 },
        EQ_PRESET_VOCAL_BOOST: { label: Api.t("eq_preset_vocal_boost"), gains: [-2.5, -2, -1.5, 0, 2.5, 3.5, 3, 2.5, 0.5, -0.5], preamp: -1.5 },
        EQ_PRESET_LOUDNESS: { label: Api.t("eq_preset_loudness"), gains: [5, 4.5, 3, 1.5, 0.5, 0, 1, 2.5, 4, 4.5], preamp: -5 },
        EQ_PRESET_CUSTOM: { label: Api.t("eq_preset_custom"), gains: null, preamp: null }
    })

    function bands(settings) {
        const preset = pane.presets[settings.preset] || pane.presets.EQ_PRESET_FLAT
        if (settings.preset === "EQ_PRESET_CUSTOM")
            return (settings.bands || []).length === 10 ? settings.bands : [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        return preset.gains
    }

    function decibels(value) {
        return (value > 0 ? "+" : "") + value.toLocaleString(Api.locale, "f", 1) + " dB"
    }

    readonly property var previews: new Map()
    function preview(method, settings) {
        previews.set(method, settings)
        const current = () => pane && pane.previews.get(method) === settings
        Api.call(method, settings, null, error => {
            if (current()) Store.retryError(error, () => {
                if (current()) pane.preview(method, settings)
            })
        })
    }

    function setGain(field, value) {
        const next = Object.assign({}, pane.gain)
        next[field] = value
        Store.setConfig("replayGain", next)
    }

    function setEqualizer(changes) {
        Store.setConfig("equalizer", Object.assign({}, pane.equalizer, changes))
    }

    SettingsCard {
        title: Api.t("replay_gain")
        footer: Store.lockFor("replayGain")
        enabled: !Store.lockFor("replayGain")
        SettingChoice {
            title: Api.t("qt_mode")
            value: pane.gain.mode || "REPLAY_GAIN_MODE_OFF"
            options: [
                { value: "REPLAY_GAIN_MODE_OFF", label: Api.t("replay_gain_mode_off") },
                { value: "REPLAY_GAIN_MODE_TRACK", label: Api.t("mac_track_gain") },
                { value: "REPLAY_GAIN_MODE_ALBUM", label: Api.t("mac_album_gain") },
                { value: "REPLAY_GAIN_MODE_AUTO", label: Api.t("mac_album_gain_for_albums_track_gain_otherwise") }
            ]
            onChosen: value => pane.setGain("mode", value)
        }
        SettingSwitch {
            title: Api.t("replay_gain_prevent_clipping")
            value: !!pane.gain.preventClipping
            visible: SettingsIndex.gainEnabled
            onToggled: value => pane.setGain("preventClipping", value)
        }
        SettingSwitch {
            title: Api.t("mac_normalize_streamed_music")
            subtitle: Api.t("mac_level_songs_from_streaming_services_by")
            value: pane.gain.normalizeLoudness === undefined ? true : pane.gain.normalizeLoudness
            onToggled: value => pane.setGain("normalizeLoudness", value)
        }
        SettingSlider {
            title: Api.t("replay_gain_preamp")
            visible: SettingsIndex.gainEnabled
            from: -15
            to: 15
            step: 0.5
            value: pane.gain.preampDb || 0
            format: pane.decibels
            onHeld_: value => pane.preview("PreviewReplayGain", Object.assign({}, pane.gain, { preampDb: value }))
            onCommitted: value => pane.setGain("preampDb", value)
        }
        SettingSlider {
            title: Api.t("mac_gain_for_untagged_songs")
            visible: SettingsIndex.gainEnabled
            from: -15
            to: 15
            step: 0.5
            value: pane.gain.fallbackGainDb || 0
            format: pane.decibels
            onHeld_: value => pane.preview("PreviewReplayGain", Object.assign({}, pane.gain, { fallbackGainDb: value }))
            onCommitted: value => pane.setGain("fallbackGainDb", value)
        }
    }

    SettingsCard {
        title: Api.t("equalizer")
        footer: Store.lockFor("equalizer") || (pane.equalizer.enabled ? Api.t("mac_moving_a_band_switches_the_preset_to_custom") : Api.t("eq_applies_when_on"))
        enabled: !Store.lockFor("equalizer")
        SettingSwitch {
            title: Api.t("equalizer")
            value: !!pane.equalizer.enabled
            onToggled: value => pane.setEqualizer({ enabled: value })
        }
        SettingChoice {
            opacity: pane.equalizer.enabled ? 1 : 0.5
            title: Api.t("eq_preset")
            value: pane.equalizer.preset || "EQ_PRESET_FLAT"
            options: Object.keys(pane.presets).map(key => ({ value: key, label: pane.presets[key].label }))
            onChosen: value => {
                const changes = { preset: value }
                if (pane.presets[value].preamp !== null)
                    changes.preampDb = pane.presets[value].preamp
                pane.setEqualizer(changes)
            }
        }
        SettingSlider {
            opacity: pane.equalizer.enabled ? 1 : 0.5
            title: Api.t("eq_preamp")
            from: -12
            to: 6
            step: 0.5
            value: pane.equalizer.preampDb || 0
            format: pane.decibels
            onHeld_: value => pane.preview("PreviewEqualizer", Object.assign({}, pane.equalizer, { preampDb: value }))
            onCommitted: value => pane.setEqualizer({ preampDb: value })
        }
        EqualizerBands {
            Layout.fillWidth: true
            Layout.margins: 16
            objectName: "equalizerBands"
            opacity: pane.equalizer.enabled ? 1 : 0.5
            gains: pane.bands(pane.equalizer)
            onPreview: gains => pane.preview("PreviewEqualizer", Object.assign({}, pane.equalizer, { preset: "EQ_PRESET_CUSTOM", bands: gains }))
            onCommitted: gains => pane.setEqualizer({ preset: "EQ_PRESET_CUSTOM", bands: gains })
        }
    }
}
