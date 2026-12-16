pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: jam
    property string policy: "JAM_CONTROL_POLICY_HOST_TRANSPORT_SHARED_QUEUE"
    property bool seed: true
    readonly property var room: Hub.room
    readonly property var policies: [
        { value: "JAM_CONTROL_POLICY_HOST_TRANSPORT_SHARED_QUEUE", label: Api.t("mac_host_controls_playback_everyone_adds_songs") },
        { value: "JAM_CONTROL_POLICY_EVERYONE", label: Api.t("mac_everyone_controls_playback") },
        { value: "JAM_CONTROL_POLICY_HOST_ONLY", label: Api.t("mac_only_the_host_controls_anything") }
    ]

    Layout.fillWidth: true
    spacing: 28

    SettingsCard {
        title: Api.t("hub_jam")
        footer: Hub.jam.lastError || (jam.room ? "" : Api.t("hub_jam_description"))

        SettingRow {
            visible: !!jam.room
            title: jam.room ? jam.room.name || Api.t("hub_jam") : ""
            subtitle: jam.room ? Api.t("qt_invite", { code: jam.room.inviteCode }) : ""
            TextButton {
                kind: "tonal"
                text: Api.t("hub_jam_copy_invite")
                onClicked: Nav.copy(jam.room.inviteUrl || jam.room.inviteCode, Api.t("hub_jam_invite_copied"))
            }
            TextButton {
                kind: "outlined"
                text: Api.t("hub_jam_leave")
                onClicked: Api.call("JamLeave", {}, () => Hub.loadJam())
            }
        }
        SettingRow {
            visible: !!jam.room
            title: Api.t("mac_control")
            subtitle: jam.room ? (jam.policies.find(item => item.value === jam.room.policy) || jam.policies[0]).label : ""
        }
        SettingRow {
            visible: !!jam.room
            title: Api.t("hub_jam_members")
            subtitle: jam.room ? (jam.room.members || []).map(member => member.isHost ? member.displayName + " (" + Api.t("jam_host") + ")" : member.displayName).join(", ") : ""
        }

        SettingRow {
            visible: !jam.room
            title: Api.t("jam_name")
            TextInputField {
                id: roomName
                Layout.preferredWidth: 240
                placeholder: Api.t("mac_optional")
            }
        }
        SettingChoice {
            visible: !jam.room
            title: Api.t("mac_control")
            value: jam.policy
            options: jam.policies
            onChosen: value => jam.policy = value
        }
        SettingSwitch {
            visible: !jam.room
            title: Api.t("jam_seed_queue")
            value: jam.seed
            onToggled: value => jam.seed = value
        }
        SettingRow {
            visible: !jam.room
            title: Api.t("hub_jam_start")
            TextButton {
                icon: "group"
                text: Api.t("hub_jam_start")
                onClicked: Api.call("JamCreate", { name: roomName.text, policy: jam.policy, seedCurrentQueue: jam.seed }, () => Hub.loadJam())
            }
        }
        SettingRow {
            visible: !jam.room
            title: Api.t("hub_jam_join")
            TextInputField {
                id: invite
                Layout.preferredWidth: 180
                placeholder: Api.t("hub_jam_invite_code")
            }
            TextButton {
                kind: "tonal"
                text: Api.t("hub_jam_join")
                disabled: !invite.text.trim()
                onClicked: Api.call("JamJoin", { inviteCode: invite.text.trim() }, () => {
                    invite.text = ""
                    Hub.loadJam()
                }, failure => {
                    Store.raise(failure.message, "NOTICE_LEVEL_ERROR")
                    Hub.loadJam()
                })
            }
        }
    }

    SettingsCard {
        visible: !!jam.room
        readonly property bool canControl: !!jam.room && (jam.room.isHost || jam.room.policy === "JAM_CONTROL_POLICY_EVERYONE")
        readonly property bool canQueue: !!jam.room && (jam.room.isHost || jam.room.policy !== "JAM_CONTROL_POLICY_HOST_ONLY")
        readonly property var queue: jam.room && jam.room.playback && jam.room.playback.queue ? jam.room.playback.queue : []
        title: Api.t("hub_jam_queue")
        footer: jam.room && queue.length === 0 ? Api.t("mac_nothing_queued") : ""
        Repeater {
            model: jam.room && jam.room.playback && jam.room.playback.queue ? jam.room.playback.queue : []
            delegate: SettingRow {
                id: entry
                required property var modelData
                required property int index
                readonly property bool current: !!jam.room && !!jam.room.playback && index === jam.room.playback.currentIndex
                title: (current ? "▶  " : "") + modelData.title
                subtitle: modelData.addedByName ? modelData.artist + "  ·  " + modelData.addedByName : modelData.artist
                IconButton {
                    visible: !!jam.room && (jam.room.isHost || jam.room.policy === "JAM_CONTROL_POLICY_EVERYONE")
                    icon: "play"
                    size: 36
                    tip: Api.t("play")
                    onClicked: Api.call("JamSetPlayback", { currentIndex: entry.index, playing: true, positionMs: 0 }, () => Hub.loadJam())
                }
                IconButton {
                    visible: !!jam.room && (jam.room.isHost || jam.room.policy !== "JAM_CONTROL_POLICY_HOST_ONLY")
                    icon: "close"
                    size: 36
                    tip: Api.t("remove")
                    onClicked: Api.call("JamRemoveTrack", { entryId: entry.modelData.entryId }, () => Hub.loadJam())
                }
            }
        }
        SettingRow {
            visible: !!jam.room && (jam.room.isHost || jam.room.policy !== "JAM_CONTROL_POLICY_HOST_ONLY")
            title: Api.t("hub_jam_add_current")
            TextButton {
                kind: "tonal"
                icon: "add"
                text: Api.t("add")
                disabled: !Store.track
                onClicked: Hub.enqueue([Store.track.key])
            }
        }
    }
}
