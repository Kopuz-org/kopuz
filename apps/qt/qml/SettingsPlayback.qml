import QtQuick
import QtQuick.Layouts

/// Where the sound goes, how one song gives way to the next, and how streams play.
SettingsPane {
    id: pane
    property var devices: []

    Component.onCompleted: Api.call("GetOutputDevices", {}, reply => pane.devices = reply.devices || [], () => {})

    SettingsCard {
        title: qsTr("Output")
        SettingChoice {
            title: qsTr("Output device")
            setting: "outputDevice"
            value: Store.config.outputDevice || ""
            options: [{ value: "", label: qsTr("System Default") }].concat(pane.devices.map(device => ({ value: device.id, label: device.name })))
            onChosen: value => Store.setConfig("outputDevice", value ? { value: value } : {})
        }
        SettingSwitch {
            title: qsTr("Exclusive access")
            subtitle: qsTr("Take the device for Kopuz alone, so nothing else mixes into the signal.")
            setting: "exclusiveOutput"
        }
        SettingChoice {
            title: qsTr("Sample rate")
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
                { value: "DEVICE_CHANGE_BEHAVIOR_RESUME", label: qsTr("Keep playing") },
                { value: "DEVICE_CHANGE_BEHAVIOR_PAUSE", label: qsTr("Pause") }
            ]
        }
        SettingChoice {
            title: qsTr("Channels")
            setting: "channelMode"
            options: [
                { value: "CHANNEL_MODE_STEREO", label: qsTr("Stereo") },
                { value: "CHANNEL_MODE_MONO", label: qsTr("Mono") },
                { value: "CHANNEL_MODE_LEFT_ONLY", label: qsTr("Left only") },
                { value: "CHANNEL_MODE_RIGHT_ONLY", label: qsTr("Right only") },
                { value: "CHANNEL_MODE_SWAP_LEFT_RIGHT", label: qsTr("Swap left and right") }
            ]
        }
    }

    SettingsCard {
        title: qsTr("Transitions")
        SettingSlider {
            title: qsTr("Crossfade")
            subtitle: qsTr("Overlap the end of one song with the start of the next.")
            setting: "crossfadeSeconds"
            from: 0
            to: 12
            step: 1
            value: Store.config.crossfadeSeconds || 0
            format: value => value === 0 ? qsTr("Off") : qsTr("%1 s").arg(value)
            onCommitted: value => Store.setConfig("crossfadeSeconds", value)
        }
        SettingSwitch {
            title: qsTr("Smart crossfade")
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
            title: qsTr("Volume step")
            subtitle: qsTr("How far one notch of the scroll wheel moves the volume.")
            setting: "volumeScrollStep"
            from: 0.01
            to: 0.2
            step: 0.01
            value: Store.config.volumeScrollStep || 0.05
            format: value => Math.round(value * 100) + "%"
            onCommitted: value => Store.setConfig("volumeScrollStep", value)
        }
    }

    SettingsCard {
        title: qsTr("Streaming")
        SettingChoice {
            visible: !!Store.capabilities.streamQuality
            title: qsTr("Quality")
            setting: "streamQuality"
            options: [
                { value: "STREAM_QUALITY_LOW", label: qsTr("Low") },
                { value: "STREAM_QUALITY_NORMAL", label: qsTr("Normal") },
                { value: "STREAM_QUALITY_HIGH", label: qsTr("High") }
            ]
        }
        SettingSwitch {
            title: qsTr("Autoplay")
            subtitle: qsTr("Keep playing similar music when the queue ends.")
            setting: "autoplayRadio"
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
}
