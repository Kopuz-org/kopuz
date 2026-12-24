import QtQuick
import QtQuick.Layouts

RowLayout {
    id: control
    property bool folded: false
    property real buttonSize: Theme.spacing.large * 2
    property real sliderWidth: Theme.font.normal * 7
    property real notches: 0
    property color ink: Theme.m3onSurfaceVariant
    spacing: Theme.unit

    WheelHandler {
        target: null
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        enabled: Store.volumeStep > 0 && Nav.openPopups === 0
        onWheel: event => {
            event.accepted = true
            // The volume follows the fingers, and stops when they lift.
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
    }
    IconButton {
        objectName: "mute"
        icon: Store.muted || !Store.volume ? "volume_off" : Store.volume < 0.5 ? "volume_low" : "volume"
        size: control.buttonSize
        ink: control.ink
        tip: Commands.tip("player.mute", Api.t(Store.muted || !Store.volume ? "unmute" : "toggle_mute"))
        onClicked: Store.toggleMute()
    }
    Slider {
        objectName: "volumeSlider"
        visible: !control.folded
        Layout.preferredWidth: control.sliderWidth
    }
}
