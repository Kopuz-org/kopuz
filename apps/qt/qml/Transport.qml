import QtQuick
import QtQuick.Layouts

RowLayout {
    id: controls
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true
    property real factor: 1
    property bool large: false
    property color ink: Theme.m3onSurfaceVariant
    readonly property real buttonSize: Math.round((large || Theme.material ? Theme.spacing.large * 2 : Theme.spacing.larger * 2) * factor)
    readonly property real skipSize: large ? Theme.spacing.extraLarge * 2 : Theme.material ? buttonSize : Math.round((Theme.spacing.larger * 2 + 2) * factor)
    readonly property real playSize: large ? (Theme.material ? Math.round(68 * factor) : skipSize + Theme.spacing.small) : Theme.material ? buttonSize : Math.round((Theme.spacing.large * 2 + 2) * factor)
    spacing: large ? Theme.spacing.larger : Theme.material ? Math.round(Theme.spacing.smaller * factor) : Theme.spacing.small * factor
    Layout.alignment: Qt.AlignHCenter

    IconButton {
        visible: controls.large || UiPrefs.values.shuffle
        icon: "shuffle"
        ink: controls.ink
        size: controls.buttonSize
        toggle: true
        checked: Store.shuffle
        tip: Commands.tip("player.shuffle", Store.shuffleLabel)
        disabled: !Store.track
        onClicked: Store.toggleShuffle()
    }
    RowLayout {
        spacing: Theme.material ? (controls.large ? 8 : Math.round(8 * controls.factor)) : controls.spacing
        IconButton {
            tip: Commands.tip("player.previous", Api.t("previous_track"))
            icon: "previous"
            size: controls.skipSize
            kind: Theme.material || controls.large ? "tonal" : "standard"
            disabled: !Store.track
            onClicked: Store.previous()
        }
        PlayBlob {
            size: controls.playSize
            large: controls.large
            disabled: !Store.track
        }
        IconButton {
            tip: Commands.tip("player.next", Api.t("next_track"))
            icon: "next"
            size: controls.skipSize
            kind: Theme.material || controls.large ? "tonal" : "standard"
            disabled: !Store.track
            onClicked: Store.next()
        }
    }
    IconButton {
        visible: controls.large || UiPrefs.values.repeat
        icon: Store.loop === "LOOP_MODE_TRACK" ? "repeat_one" : "repeat"
        ink: controls.ink
        size: controls.buttonSize
        toggle: true
        checked: Store.loop !== "LOOP_MODE_NONE"
        tip: Commands.tip("player.repeat", Store.repeatLabel)
        disabled: !Store.track
        onClicked: Store.cycleLoop()
    }
}
