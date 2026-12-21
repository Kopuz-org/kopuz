import QtQuick
import QtQuick.Layouts

SettingsPane {
    id: pane
    property OutputDevices outputs: OutputDevices {}

    Component.onCompleted: {
        outputs.refresh()
        ArtworkSettings.refresh()
    }

    SettingsCard {
        title: Api.t("settings_group_output")
        SettingChoice {
            title: Api.t("output_device")
            setting: "outputDevice"
            subtitle: pane.outputs.failure ? Api.t("settings_read_failed") : Api.t("output_device_description")
            value: pane.outputs.chosen
            options: pane.outputs.options
            encode: value => value ? { value: value } : {}
        }
        SettingSwitch {
            visible: pane.outputs.exclusive
            title: Api.t("mac_exclusive_access")
            subtitle: Api.t("mac_take_the_device_for_kopuz_alone")
            setting: "exclusiveOutput"
        }
        SettingChoice {
            title: Api.t("sample_rate")
            setting: "sampleRateMode"
            options: [
                { value: "SAMPLE_RATE_MODE_SYSTEM", label: Api.t("mac_follow_the_system") },
                { value: "SAMPLE_RATE_MODE_SOURCE", label: Api.t("mac_match_each_track") }
            ]
        }
        SettingChoice {
            title: Api.t("mac_when_the_output_device_changes")
            setting: "deviceChangeBehavior"
            options: [
                { value: "DEVICE_CHANGE_BEHAVIOR_RESUME", label: Api.t("device_change_resume") },
                { value: "DEVICE_CHANGE_BEHAVIOR_PAUSE", label: Api.t("pause") }
            ]
        }
        SettingChoice {
            title: Api.t("mac_channels")
            setting: "channelMode"
            options: [
                { value: "CHANNEL_MODE_STEREO", label: Api.t("channel_mode_stereo") },
                { value: "CHANNEL_MODE_MONO", label: Api.t("channel_mode_mono") },
                { value: "CHANNEL_MODE_LEFT_ONLY", label: Api.t("channel_mode_left_only") },
                { value: "CHANNEL_MODE_RIGHT_ONLY", label: Api.t("channel_mode_right_only") },
                { value: "CHANNEL_MODE_SWAP_LEFT_RIGHT", label: Api.t("mac_swap_left_and_right") }
            ]
        }
    }

    SettingsCard {
        title: Api.t("mac_transitions")
        SettingSlider {
            title: Api.t("crossfade")
            subtitle: Api.t("mac_overlap_the_end_of_one_song")
            setting: "crossfadeSeconds"
            from: 0
            to: 12
            step: 1
            value: Store.config.crossfadeSeconds || 0
            format: value => value === 0 ? Api.t("crossfade_off") : Api.t("qt_seconds", { seconds: value })
            onCommitted: value => Store.queueSetting("crossfadeSeconds", value)
        }
        SettingSwitch {
            title: Api.t("smart_crossfade")
            subtitle: Api.t("mac_skip_the_fade_inside_an_album_and_over_silence")
            setting: "smartCrossfade"
            objectName: "smartCrossfade"
            visible: Store.config.crossfadeSeconds > 0
        }
        SettingSwitch {
            title: Api.t("soft_switch")
            subtitle: Api.t("soft_switch_description")
            setting: "softSwitch"
            objectName: "softSwitch"
        }
        SettingChoice {
            title: Api.t("mac_previous_button")
            setting: "backBehavior"
            options: [
                { value: "BACK_BEHAVIOR_REWIND_THEN_PREV", label: Api.t("mac_rewind_then_go_back") },
                { value: "BACK_BEHAVIOR_ALWAYS_PREV", label: Api.t("mac_always_go_back") }
            ]
        }
        SettingSlider {
            visible: !Desktop.touchNavigation
            title: Api.t("volume_scroll_step")
            subtitle: Api.t("volume_scroll_step_description")
            setting: "volumeScrollStep"
            preferenceLock: "wheelVolumeOff"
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
            title: Api.t("mac_autoplay")
            subtitle: Api.t("mac_keep_playing_similar_music_when_the_queue_ends")
            setting: "autoplayRadio"
        }
        SettingSwitch {
            title: Api.t("skip_sponsors")
            subtitle: Api.t("skip_sponsors_hint")
            setting: "skipSponsors"
        }
        SettingSwitch {
            visible: !!Store.capabilities.explicitFlags
            title: Api.t("mac_skip_explicit_songs")
            setting: "skipExplicit"
        }
        SettingSwitch {
            visible: !!Store.capabilities.watchHistory
            title: Api.t("mac_pause_listening_history")
            subtitle: Api.t("mac_don_t_add_what_you_play")
            setting: "pauseWatchHistory"
        }
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: ArtworkSettings.loading
        size: Theme.toolbarButton
    }
    EmptyState {
        objectName: "artworkFailure"
        Layout.alignment: Qt.AlignHCenter
        visible: !!ArtworkSettings.failure
        error: true
        title: Api.t("settings_read_failed")
        detail: ArtworkSettings.failure
        onAction: ArtworkSettings.refresh()
    }
    SchemaForm {
        title: Api.t("mac_artwork")
        visible: !ArtworkSettings.loading && !ArtworkSettings.failure && ArtworkSettings.fields.length > 0
        fields: ArtworkSettings.fields
        answers: ArtworkSettings.answers
        onAnswer: (key, value) => ArtworkSettings.save(key, value)
    }
}
