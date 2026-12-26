pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: jam
    property string policy: "JAM_CONTROL_POLICY_HOST_TRANSPORT_SHARED_QUEUE"
    property bool seed: true
    property bool busy: false
    readonly property var room: Hub.room
    readonly property var policies: [
        { value: "JAM_CONTROL_POLICY_HOST_TRANSPORT_SHARED_QUEUE", label: Api.t("mac_host_controls_playback_everyone_adds_songs") },
        { value: "JAM_CONTROL_POLICY_EVERYONE", label: Api.t("mac_everyone_controls_playback") },
        { value: "JAM_CONTROL_POLICY_HOST_ONLY", label: Api.t("mac_only_the_host_controls_anything") }
    ]

    function run(method, body, done) {
        if (busy)
            return
        busy = true
        Api.call(method, body, reply => {
            if (jam)
                jam.busy = false
            if (done)
                done(reply)
            else
                Hub.loadJam()
        }, failure => {
            if (jam)
                jam.busy = false
            Store.raise(failure.message, "NOTICE_LEVEL_ERROR")
            Hub.loadJam()
        })
    }

    Layout.fillWidth: true
    spacing: 28

    SettingsCard {
        title: Api.t("hub_jam")
        footer: Hub.jam.lastError || (jam.room ? "" : Api.t("hub_jam_description"))

        SettingRow {
            visible: !!jam.room
            title: jam.room ? jam.room.name || Api.t("hub_jam") : ""
            subtitle: jam.room ? Api.t("qt_invite", { code: jam.room.inviteCode }) : ""
            Row {
                spacing: Theme.material ? 2 : Theme.spacing.small
                TextButton {
                    kind: "tonal"
                    connected: Theme.material
                    first: true
                    text: Api.t("hub_jam_copy_invite")
                    onClicked: Nav.copy(jam.room.inviteUrl || jam.room.inviteCode, Api.t("hub_jam_invite_copied"))
                }
                TextButton {
                    objectName: "jamLeave"
                    kind: Theme.material ? "tonal" : "outlined"
                    connected: Theme.material
                    last: true
                    text: Api.t("hub_jam_leave")
                    disabled: jam.busy
                    onClicked: jam.run("JamLeave", {})
                }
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
                objectName: "jamRoomName"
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
                objectName: "jamCreate"
                icon: "group"
                text: Api.t("hub_jam_start")
                disabled: jam.busy
                onClicked: jam.run("JamCreate", { name: roomName.text, policy: jam.policy, seedCurrentQueue: jam.seed }, reply => Hub.joinedJam(reply))
            }
        }
        SettingRow {
            visible: !jam.room
            title: Api.t("hub_jam_join")
            TextInputField {
                id: invite
                objectName: "jamInvite"
                Layout.preferredWidth: 180
                placeholder: Api.t("hub_jam_invite_code")
            }
            TextButton {
                objectName: "jamJoin"
                kind: "tonal"
                text: Api.t("hub_jam_join")
                disabled: jam.busy || !invite.text.trim()
                onClicked: jam.run("JamJoin", { inviteCode: invite.text.trim() }, reply => {
                    invite.text = ""
                    Hub.joinedJam(reply)
                })
            }
        }
    }

    SettingsCard {
        id: queueCard
        visible: !!jam.room
        readonly property bool canControl: !!jam.room && (jam.room.isHost || jam.room.policy === "JAM_CONTROL_POLICY_EVERYONE")
        readonly property bool canQueue: Hub.canQueueJam
        readonly property var queue: jam.room?.playback?.queue || []
        title: Api.t("hub_jam_queue")
        footer: jam.room && queue.length === 0 ? Api.t("mac_nothing_queued") : ""
        Repeater {
            model: queueCard.queue
            delegate: SettingRow {
                id: entry
                required property var modelData
                required property int index
                readonly property bool current: index === jam.room?.playback?.currentIndex
                selected: Theme.material && current
                title: (current ? "▶  " : "") + modelData.title
                subtitle: modelData.addedByName ? modelData.artist + "  ·  " + modelData.addedByName : modelData.artist
                IconButton {
                    objectName: "jamPlay." + entry.index
                    visible: queueCard.canControl
                    disabled: jam.busy
                    icon: "play"
                    kind: Theme.material ? (entry.current ? "filled" : "tonal") : "standard"
                    size: 36
                    tip: Api.t("play")
                    onClicked: jam.run("JamSetPlayback", { currentIndex: entry.index, playing: true, positionMs: 0 })
                }
                IconButton {
                    objectName: "jamRemove." + entry.index
                    visible: queueCard.canQueue
                    disabled: jam.busy
                    icon: "close"
                    kind: Theme.material ? "tonal" : "standard"
                    size: 36
                    tip: Api.t("remove")
                    onClicked: jam.run("JamRemoveTrack", { entryId: entry.modelData.entryId })
                }
            }
        }
        SettingRow {
            visible: queueCard.canQueue
            title: Api.t("hub_jam_add_current")
            TextButton {
                objectName: "jamAddCurrent"
                kind: "tonal"
                icon: "add"
                text: Api.t("add")
                disabled: jam.busy || !Store.track
                onClicked: Hub.enqueue([Store.track.key])
            }
        }
    }
}
