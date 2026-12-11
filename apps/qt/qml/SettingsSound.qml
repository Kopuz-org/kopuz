import QtQuick
import QtQuick.Layouts

/// Volume normalization and the ten band equalizer. Moving a band previews through the daemon so
/// the change is heard at once; letting go saves it as a custom curve.
SettingsPane {
    id: pane
    readonly property var gain: Store.config.replayGain || ({})
    readonly property var equalizer: Store.config.equalizer || ({})
    readonly property bool gainOff: !gain.mode || gain.mode === "REPLAY_GAIN_MODE_OFF"

    readonly property var presets: ({
        EQ_PRESET_FLAT: { label: qsTr("Flat"), gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0], preamp: 0 },
        EQ_PRESET_BASS_BOOST: { label: qsTr("Bass Boost"), gains: [7, 6.5, 5, 3.5, 1, -0.5, -1, -1.5, -1.5, -1.5], preamp: -4 },
        EQ_PRESET_TREBLE_BOOST: { label: qsTr("Treble Boost"), gains: [-1.5, -1.5, -1, -0.5, 0, 0.5, 2, 4, 6, 6.5], preamp: -2 },
        EQ_PRESET_VOCAL_BOOST: { label: qsTr("Vocal Boost"), gains: [-2.5, -2, -1.5, 0, 2.5, 3.5, 3, 2.5, 0.5, -0.5], preamp: -1.5 },
        EQ_PRESET_LOUDNESS: { label: qsTr("Loudness"), gains: [5, 4.5, 3, 1.5, 0.5, 0, 1, 2.5, 4, 4.5], preamp: -5 },
        EQ_PRESET_CUSTOM: { label: qsTr("Custom"), gains: null, preamp: null }
    })

    function bands(settings) {
        const preset = pane.presets[settings.preset] || pane.presets.EQ_PRESET_FLAT
        if (settings.preset === "EQ_PRESET_CUSTOM")
            return (settings.bands || []).length === 10 ? settings.bands : [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        return preset.gains
    }

    function decibels(value) {
        return (value > 0 ? "+" : "") + value.toFixed(1) + " dB"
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
        title: qsTr("Volume normalization")
        footer: Store.lockFor("replayGain")
        enabled: !Store.lockFor("replayGain")
        SettingChoice {
            title: qsTr("Use")
            value: pane.gain.mode || "REPLAY_GAIN_MODE_OFF"
            options: [
                { value: "REPLAY_GAIN_MODE_OFF", label: qsTr("Off") },
                { value: "REPLAY_GAIN_MODE_TRACK", label: qsTr("Track gain") },
                { value: "REPLAY_GAIN_MODE_ALBUM", label: qsTr("Album gain") },
                { value: "REPLAY_GAIN_MODE_AUTO", label: qsTr("Album gain for albums, track gain otherwise") }
            ]
            onChosen: value => pane.setGain("mode", value)
        }
        SettingSwitch {
            title: qsTr("Prevent clipping")
            value: !!pane.gain.preventClipping
            disabled: pane.gainOff
            onToggled: value => pane.setGain("preventClipping", value)
        }
        SettingSwitch {
            title: qsTr("Normalize streamed music")
            subtitle: qsTr("Level songs from streaming services by their loudness, even without tags.")
            value: pane.gain.normalizeLoudness === undefined ? true : pane.gain.normalizeLoudness
            onToggled: value => pane.setGain("normalizeLoudness", value)
        }
        SettingSlider {
            title: qsTr("Pre-amp")
            disabled: pane.gainOff
            from: -15
            to: 15
            step: 0.5
            value: pane.gain.preampDb || 0
            format: pane.decibels
            onCommitted: value => pane.setGain("preampDb", value)
        }
        SettingSlider {
            title: qsTr("Gain for untagged songs")
            disabled: pane.gainOff
            from: -15
            to: 15
            step: 0.5
            value: pane.gain.fallbackGainDb || 0
            format: pane.decibels
            onCommitted: value => pane.setGain("fallbackGainDb", value)
        }
    }

    SettingsCard {
        title: qsTr("Equalizer")
        footer: Store.lockFor("equalizer") || (pane.equalizer.enabled ? qsTr("Moving a band switches the preset to Custom.") : qsTr("Turn the equalizer on to hear these changes."))
        enabled: !Store.lockFor("equalizer")
        SettingSwitch {
            title: qsTr("Equalizer")
            value: !!pane.equalizer.enabled
            onToggled: value => pane.setEqualizer({ enabled: value })
        }
        SettingChoice {
            title: qsTr("Preset")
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
            title: qsTr("Pre-amp")
            from: -12
            to: 6
            step: 0.5
            value: pane.equalizer.preampDb || 0
            format: pane.decibels
            onCommitted: value => pane.setEqualizer({ preampDb: value })
        }
        EqualizerBands {
            Layout.fillWidth: true
            Layout.margins: 16
            enabled: !!pane.equalizer.enabled
            opacity: enabled ? 1 : 0.5
            gains: pane.bands(pane.equalizer)
            onPreview: gains => Api.call("PreviewEqualizer", Object.assign({}, pane.equalizer, { preset: "EQ_PRESET_CUSTOM", bands: gains }), null, () => {})
            onCommitted: gains => pane.setEqualizer({ preset: "EQ_PRESET_CUSTOM", bands: gains })
        }
    }
}
