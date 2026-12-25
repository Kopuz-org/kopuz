import QtQuick
import QtQuick.Layouts

RowLayout {
    id: controls
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true
    property real factor: 1
    property bool large: false
    property color ink: Theme.m3onSurfaceVariant
    readonly property real buttonSize: Math.round(Theme.spacing.large * 2 * factor)
    readonly property real skipSize: large ? Theme.spacing.extraLarge * 2 : buttonSize
    readonly property bool connected: !large && Theme.material
    spacing: large ? Theme.spacing.larger : Theme.material ? Theme.unit / 2 : Theme.spacing.small * factor
    Layout.alignment: Qt.AlignHCenter

    IconButton {
        visible: controls.large || UiPrefs.values.shuffle
        connected: controls.connected
        first: true
        icon: "shuffle"
        ink: controls.ink
        size: controls.buttonSize
        toggle: true
        checked: Store.shuffle
        tip: Commands.tip("player.shuffle", Store.shuffleLabel)
        disabled: !Store.track
        onClicked: Store.toggleShuffle()
    }
    IconButton {
        tip: Commands.tip("player.previous", Api.t("previous_track"))
        connected: controls.connected
        first: !UiPrefs.values.shuffle
        last: true
        icon: "previous"
        size: controls.skipSize
        kind: controls.large ? "tonal" : "standard"
        disabled: !Store.track
        onClicked: Store.previous()
    }
    PlayBlob {
        size: controls.large ? controls.skipSize + Theme.spacing.small : controls.buttonSize
        disabled: !Store.track
    }
    IconButton {
        tip: Commands.tip("player.next", Api.t("next_track"))
        connected: controls.connected
        first: true
        last: !UiPrefs.values.repeat
        icon: "next"
        size: controls.skipSize
        kind: controls.large ? "tonal" : "standard"
        disabled: !Store.track
        onClicked: Store.next()
    }
    IconButton {
        visible: controls.large || UiPrefs.values.repeat
        connected: controls.connected
        last: true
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
