import QtQuick

SettingsPane {
    id: pane
    property var devices: []

    Component.onCompleted: {
        Api.call("GetOutputDevices", {}, reply => pane.devices = reply.devices || [], () => {})
        loadArtwork()
    }

    SettingsCard {
        title: Api.t("settings_group_output")
        SettingChoice {
            title: Api.t("output_device")
            setting: "outputDevice"
            value: Store.config.outputDevice || ""
            options: [{ value: "", label: Api.t("output_device_system_default") }].concat(pane.devices.map(device => ({ value: device.id, label: device.name })))
            encode: value => value ? { value: value } : {}
        }
        SettingSwitch {
            title: qsTr("Exclusive access")
            subtitle: qsTr("Take the device for Kopuz alone, so nothing else mixes into the signal.")
            setting: "exclusiveOutput"
        }
        SettingChoice {
            title: Api.t("sample_rate")
            setting: "sampleRateMode"
            options: [
                { value: "SAMPLE_RATE_MODE_SYSTEM", label: qsTr("Follow the system") },
                { value: "SAMPLE_RATE_MODE_SOURCE", label: qsTr("Match each track") }
            ]
        }
        SettingChoice {
            title: qsTr("When the output device changes")
            setting: "deviceChangeBehavior"
            options: [
                { value: "DEVICE_CHANGE_BEHAVIOR_RESUME", label: Api.t("device_change_resume") },
                { value: "DEVICE_CHANGE_BEHAVIOR_PAUSE", label: Api.t("pause") }
            ]
        }
        SettingChoice {
            title: qsTr("Channels")
            setting: "channelMode"
            options: [
                { value: "CHANNEL_MODE_STEREO", label: Api.t("channel_mode_stereo") },
                { value: "CHANNEL_MODE_MONO", label: Api.t("channel_mode_mono") },
                { value: "CHANNEL_MODE_LEFT_ONLY", label: Api.t("channel_mode_left_only") },
                { value: "CHANNEL_MODE_RIGHT_ONLY", label: Api.t("channel_mode_right_only") },
                { value: "CHANNEL_MODE_SWAP_LEFT_RIGHT", label: qsTr("Swap left and right") }
            ]
        }
    }

    SettingsCard {
        title: qsTr("Transitions")
        SettingSlider {
            title: Api.t("crossfade")
            subtitle: qsTr("Overlap the end of one song with the start of the next.")
            setting: "crossfadeSeconds"
            from: 0
            to: 12
            step: 1
            value: Store.config.crossfadeSeconds || 0
            format: value => value === 0 ? Api.t("crossfade_off") : qsTr("%1 s").arg(value)
            onCommitted: value => Store.queueSetting("crossfadeSeconds", value)
        }
        SettingSwitch {
            title: Api.t("smart_crossfade")
            subtitle: qsTr("Skip the fade inside an album and over silence.")
            setting: "smartCrossfade"
            disabled: !Store.config.crossfadeSeconds
        }
        SettingChoice {
            title: qsTr("Previous button")
            setting: "backBehavior"
            options: [
                { value: "BACK_BEHAVIOR_REWIND_THEN_PREV", label: qsTr("Rewind, then go back") },
                { value: "BACK_BEHAVIOR_ALWAYS_PREV", label: qsTr("Always go back") }
            ]
        }
        SettingSlider {
            title: Api.t("volume_scroll_step")
            subtitle: Api.t("volume_scroll_step_description")
            setting: "volumeScrollStep"
            from: 0
            to: 0.5
            step: 0.01
            value: Store.volumeStep
            format: value => Math.round(value * 100) + "%"
            onCommitted: value => {
                UiPrefs.set("wheelVolumeOff", value === 0)
                if (value) Store.queueSetting("volumeScrollStep", value)
            }
        }
    }

    SettingsCard {
        title: Api.t("settings_group_streaming")
        SettingChoice {
            visible: !!Store.capabilities.streamQuality
            title: Api.t("library_column_quality")
            setting: "streamQuality"
            options: [
                { value: "STREAM_QUALITY_LOW", label: Api.t("stream_quality_low") },
                { value: "STREAM_QUALITY_NORMAL", label: Api.t("ui_normal") },
                { value: "STREAM_QUALITY_HIGH", label: Api.t("stream_quality_high") }
            ]
        }
        SettingSwitch {
            title: qsTr("Autoplay")
            subtitle: qsTr("Keep playing similar music when the queue ends.")
            setting: "autoplayRadio"
        }
        SettingSwitch {
            title: Api.t("skip_sponsors")
            subtitle: Api.t("skip_sponsors_hint")
            setting: "skipSponsors"
        }
        SettingSwitch {
            visible: !!Store.capabilities.explicitFlags
            title: qsTr("Skip explicit songs")
            setting: "skipExplicit"
        }
        SettingSwitch {
            visible: !!Store.capabilities.watchHistory
            title: qsTr("Pause listening history")
            subtitle: qsTr("Don't add what you play to your history on the service.")
            setting: "pauseWatchHistory"
        }
    }

    property var artworkFields: []
    property var artworkAnswers: ({})
    function loadArtwork() {
        Api.call("GetArtworkSettings", {}, reply => {
            if (!pane)
                return
            pane.artworkFields = reply.fields || []
            pane.artworkAnswers = Api.formAnswers(pane.artworkFields)
        }, () => {})
    }

    SchemaForm {
        id: artworkForm
        title: qsTr("Artwork")
        visible: artworkFields.length > 0
        fields: artworkFields
        answers: artworkAnswers
        onAnswer: (key, value) => {
            const next = Object.assign({}, artworkAnswers)
            next[key] = value
            artworkAnswers = next
            Api.call("SetArtworkSettings", { values: [{ key: key, value: value }] }, reply => {
                if (pane)
                    pane.artworkFields = reply.fields || pane.artworkFields
            })
        }
    }
}
