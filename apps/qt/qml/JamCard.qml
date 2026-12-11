import QtQuick
import QtQuick.Layouts

/// Listening together: start a room or join one by its code, then its people and shared queue.
ColumnLayout {
    id: jam
    property string policy: "JAM_CONTROL_POLICY_HOST_TRANSPORT_SHARED_QUEUE"
    property bool seed: true
    readonly property var room: Hub.room
    readonly property var policies: [
        { value: "JAM_CONTROL_POLICY_HOST_TRANSPORT_SHARED_QUEUE", label: qsTr("Host controls playback, everyone adds songs") },
        { value: "JAM_CONTROL_POLICY_EVERYONE", label: qsTr("Everyone controls playback") },
        { value: "JAM_CONTROL_POLICY_HOST_ONLY", label: qsTr("Only the host controls anything") }
    ]

    Layout.fillWidth: true
    spacing: 28

    SettingsCard {
        title: qsTr("Jam")
        footer: Hub.jam.lastError || (jam.room ? "" : qsTr("Listen along with friends: everyone hears the same queue at the same moment, from their own source."))

        SettingRow {
            visible: !!jam.room
            title: jam.room ? jam.room.name || qsTr("Jam") : ""
            subtitle: jam.room ? qsTr("Invite code %1").arg(jam.room.inviteCode) : ""
            TextButton {
                kind: "tonal"
                text: qsTr("Copy Invite")
                onClicked: Nav.copy(jam.room.inviteUrl || jam.room.inviteCode, qsTr("Invite copied"))
            }
            TextButton {
                kind: "outlined"
                text: qsTr("Leave")
                onClicked: Api.call("JamLeave", {}, () => Hub.loadJam())
            }
        }
        SettingRow {
            visible: !!jam.room
            title: qsTr("Control")
            subtitle: jam.room ? (jam.policies.find(item => item.value === jam.room.policy) || jam.policies[0]).label : ""
        }
        SettingRow {
            visible: !!jam.room
            title: qsTr("People")
            subtitle: jam.room ? (jam.room.members || []).map(member => member.isHost ? member.displayName + " (" + qsTr("host") + ")" : member.displayName).join(", ") : ""
        }

        SettingRow {
            visible: !jam.room
            title: qsTr("Room name")
            TextInputField {
                id: roomName
                Layout.preferredWidth: 240
                placeholder: qsTr("Optional")
            }
        }
        SettingChoice {
            visible: !jam.room
            title: qsTr("Control")
            value: jam.policy
            options: jam.policies
            onChosen: value => jam.policy = value
        }
        SettingSwitch {
            visible: !jam.room
            title: qsTr("Start with my queue")
            value: jam.seed
            onToggled: value => jam.seed = value
        }
        SettingRow {
            visible: !jam.room
            title: qsTr("Start a Jam")
            TextButton {
                icon: "group"
                text: qsTr("Start Jam")
                onClicked: Api.call("JamCreate", { name: roomName.text, policy: jam.policy, seedCurrentQueue: jam.seed }, () => Hub.loadJam())
            }
        }
        SettingRow {
            visible: !jam.room
            title: qsTr("Join a Jam")
            TextInputField {
                id: invite
                Layout.preferredWidth: 180
                placeholder: qsTr("Invite code")
            }
            TextButton {
                kind: "tonal"
                text: qsTr("Join")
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
        title: qsTr("Jam queue")
        footer: jam.room && (jam.room.playback.queue || []).length === 0 ? qsTr("Nothing queued") : ""
        Repeater {
            model: jam.room ? jam.room.playback.queue || [] : []
            delegate: SettingRow {
                required property var modelData
                required property int index
                readonly property bool current: jam.room && index === jam.room.playback.currentIndex
                title: (current ? "▶  " : "") + modelData.title
                subtitle: modelData.addedByName ? modelData.artist + "  ·  " + modelData.addedByName : modelData.artist
                IconButton {
                    visible: jam.room.isHost || jam.room.policy === "JAM_CONTROL_POLICY_EVERYONE"
                    icon: "play"
                    size: 36
                    tip: qsTr("Play")
                    onClicked: Api.call("JamSetPlayback", { currentIndex: index, playing: true, positionMs: 0 }, () => Hub.loadJam())
                }
                IconButton {
                    icon: "close"
                    size: 36
                    tip: qsTr("Remove")
                    onClicked: Api.call("JamRemoveTrack", { entryId: modelData.entryId }, () => Hub.loadJam())
                }
            }
        }
        SettingRow {
            title: qsTr("Add the song that's playing")
            TextButton {
                kind: "tonal"
                icon: "add"
                text: qsTr("Add")
                disabled: !Store.track
                onClicked: Hub.enqueue([Store.track.key])
            }
        }
    }
}
