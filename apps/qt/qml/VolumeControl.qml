import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls

RowLayout {
    id: control
    property bool folded: false
    property bool large: false
    property real buttonSize: Theme.spacing.large * 2
    property real sliderWidth: Theme.font.normal * 7
    property real notches: 0
    property color ink: Theme.m3onSurfaceVariant
    spacing: Theme.unit
    onFoldedChanged: if (!folded) volumePopover.close()

    function stepWheel(event) {
        event.accepted = true
        if (event.phase === Qt.ScrollMomentum)
            return
        const delta = (event.inverted ? -1 : 1) * (event.pixelDelta.y && (event.phase !== Qt.NoScrollPhase || !event.angleDelta.y)
            ? event.pixelDelta.y / 60 : event.angleDelta.y / 120)
        control.notches = Math.max(-3, Math.min(3, control.notches + delta))
        const step = Math.trunc(control.notches)
        if (step) {
            control.notches -= step
            Store.setVolume(Store.volume + step * Store.volumeStep)
        }
    }

    WheelHandler {
        target: null
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        enabled: Store.volumeStep > 0 && (Nav.openPopups === 0 || volumePopover.visible)
        onWheel: event => control.stepWheel(event)
    }
    IconButton {
        id: muteButton
        objectName: "mute"
        icon: Store.muted || !Store.volume ? "volume_off" : Store.volume < 0.5 ? "volume_low" : "volume"
        size: control.buttonSize
        ink: control.ink
        toggle: control.folded
        checked: control.folded && volumePopover.visible
        tip: control.folded ? Api.t("volume") : Commands.tip("player.mute", Api.t(Store.muted || !Store.volume ? "unmute" : "toggle_mute"))
        onClicked: {
            if (control.folded) {
                if (volumePopover.visible) volumePopover.close()
                else volumePopover.open()
            } else {
                Store.toggleMute()
            }
        }
    }
    Slider {
        objectName: "volumeSlider"
        visible: !control.folded
        hit: control.large ? 24 : 18
        Layout.preferredWidth: control.sliderWidth
    }
    Controls.Popup {
        id: volumePopover
        objectName: "volumePopover"
        parent: muteButton
        closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutsideParent
        x: Api.rtl ? 0 : muteButton.width - width
        y: Store.config.playerBarPosition === "PLAYER_BAR_POSITION_TOP" ? muteButton.height + Theme.spacing.small : -height - Theme.spacing.small
        focus: true
        scale: Desktop.uiScale
        transformOrigin: Controls.Popup.TopLeft
        padding: Theme.spacing.small
        readonly property PopupCount counter: PopupCount { shown: volumePopover.visible }
        background: Rectangle {
            radius: Theme.material ? Theme.rounding.large : Theme.rounding.normal
            color: Theme.surfaceContainerHigh
            border.width: Theme.material ? 0 : 1
            border.color: Theme.outlineVariant
        }
        contentItem: RowLayout {
            spacing: Theme.spacing.small
            WheelHandler {
                target: null
                acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                enabled: Store.volumeStep > 0
                onWheel: event => control.stepWheel(event)
            }
            IconButton {
                objectName: "popoverMute"
                icon: Store.muted || !Store.volume ? "volume_off" : Store.volume < 0.5 ? "volume_low" : "volume"
                size: Theme.toolbarButton
                ink: control.ink
                tip: Commands.tip("player.mute", Api.t(Store.muted || !Store.volume ? "unmute" : "toggle_mute"))
                onClicked: Store.toggleMute()
            }
            Slider {
                objectName: "popoverVolumeSlider"
                hit: 20
                Layout.preferredWidth: Math.max(Theme.font.normal * 8, control.sliderWidth)
            }
            AppText {
                Layout.preferredWidth: Theme.font.normal * 2.8
                horizontalAlignment: Text.AlignRight
                text: Math.round((Store.muted ? 0 : Store.volume) * 100) + "%"
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.small
                font.features: { "tnum": 1 }
            }
        }
    }
}
