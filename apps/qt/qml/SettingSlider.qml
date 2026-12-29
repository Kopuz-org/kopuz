import QtQuick
import QtQuick.Layouts

SettingRow {
    id: row
    property real from: 0
    property real to: 1
    property real step: 1
    property real value: preference ? UiPrefs.values[preference] : setting ? Store.config[setting] || 0 : 0
    property var format: value => String(value)
    property real held: NaN
    signal committed(real value)
    signal held_(real value)

    readonly property real shown: isNaN(held) ? value : held
    readonly property real fraction: row.to > row.from ? Math.max(0, Math.min(1, (row.shown - row.from) / (row.to - row.from))) : 0

    function snap(fraction) {
        const raw = from + fraction * (to - from)
        return Math.max(from, Math.min(to, Number((from + Math.round((raw - from) / step) * step).toFixed(6))))
    }

    function commit(value) {
        held = NaN
        if (preference) UiPrefs.set(preference, value)
        else if (setting) Store.queueSetting(setting, value)
        committed(value)
    }

    function nudge(direction) {
        commit(snap((shown + step * direction - from) / (to - from)))
    }

    IconButton {
        objectName: "decrease"
        kind: Theme.material ? "tonal" : "standard"
        size: Theme.toolbarButton
        icon: "remove"
        tip: row.title + " −"
        disabled: row.shown <= row.from
        onClicked: row.nudge(-1)
    }

    WavySlider {
        visible: !Theme.material
        Layout.fillWidth: true
        Layout.preferredWidth: Theme.font.normal * 12
        Layout.minimumWidth: Theme.spacing.large * 2
        label: row.title
        keyStep: row.to > row.from ? Math.max(row.step / (row.to - row.from), 0.01) : 0.05
        value: row.fraction
        onMoved: fraction => {
            const next = row.snap(fraction)
            if (next !== row.held)
                row.held_(next)
            row.held = next
        }
        onCommitted: fraction => row.commit(row.snap(fraction))
    }

    Item {
        id: m3Slider
        visible: Theme.material
        LayoutMirroring.enabled: false
        LayoutMirroring.childrenInherit: true
        Layout.fillWidth: true
        Layout.preferredWidth: Theme.font.normal * 12
        Layout.minimumWidth: Theme.spacing.large * 2
        implicitHeight: 44
        activeFocusOnTab: true
        Accessible.role: Accessible.Slider
        Accessible.name: row.title
        Accessible.description: row.format(row.shown)
        Accessible.focusable: enabled
        Accessible.onIncreaseAction: row.nudge(1)
        Accessible.onDecreaseAction: row.nudge(-1)

        readonly property real keyFraction: row.to > row.from ? Math.max(row.step / (row.to - row.from), 0.01) : 0.05
        readonly property real handleX: row.fraction * width
        readonly property real gap: 6
        readonly property real activeEnd: Math.max(0, handleX - m3Handle.width / 2 - gap)
        readonly property real restStart: Math.min(width, handleX + m3Handle.width / 2 + gap)

        Keys.onShortcutOverride: event => event.accepted = Nav.plain(event) && [Qt.Key_Left, Qt.Key_Right, Qt.Key_Up, Qt.Key_Down, Qt.Key_Home, Qt.Key_End, Qt.Key_PageUp, Qt.Key_PageDown].indexOf(event.key) >= 0
        Keys.onPressed: event => {
            if (!Nav.plain(event))
                return
            if (event.key === Qt.Key_Left || event.key === Qt.Key_Down)
                row.nudge(-1)
            else if (event.key === Qt.Key_Right || event.key === Qt.Key_Up)
                row.nudge(1)
            else if (event.key === Qt.Key_PageUp)
                row.commit(row.snap(Math.min(1, row.fraction + m3Slider.keyFraction * 10)))
            else if (event.key === Qt.Key_PageDown)
                row.commit(row.snap(Math.max(0, row.fraction - m3Slider.keyFraction * 10)))
            else if (event.key === Qt.Key_Home)
                row.commit(row.from)
            else if (event.key === Qt.Key_End)
                row.commit(row.to)
            else
                return
            event.accepted = true
        }

        Rectangle {
            anchors.fill: parent
            anchors.margins: -4
            radius: height / 2
            color: "transparent"
            border.width: 2
            border.color: Theme.primaryIndicator
            visible: Desktop.keyboardNavigation && m3Slider.activeFocus
        }

        Rectangle {
            visible: width > 1
            x: m3Slider.restStart
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(0, m3Slider.width - x)
            height: 16
            topLeftRadius: Theme.corner(2)
            bottomLeftRadius: Theme.corner(2)
            topRightRadius: height / 2
            bottomRightRadius: height / 2
            color: Theme.secondaryContainer

            Rectangle {
                visible: parent.width >= 12
                width: 4
                height: 4
                radius: 2
                anchors.verticalCenter: parent.verticalCenter
                anchors.right: parent.right
                anchors.rightMargin: 4
                color: Theme.m3onSecondaryContainer
            }
        }

        Rectangle {
            visible: width > 1
            anchors.verticalCenter: parent.verticalCenter
            width: m3Slider.activeEnd
            height: 16
            topLeftRadius: height / 2
            bottomLeftRadius: height / 2
            topRightRadius: Theme.corner(2)
            bottomRightRadius: Theme.corner(2)
            color: Theme.primary
        }

        Rectangle {
            id: m3Handle
            width: dragArea.pressed || m3Slider.activeFocus && Desktop.keyboardNavigation ? 2 : 4
            height: 44
            x: Math.max(0, Math.min(m3Slider.width - width, m3Slider.handleX - width / 2))
            anchors.verticalCenter: parent.verticalCenter
            radius: width / 2
            color: Theme.primary
            Behavior on width {
                NumberAnimation {
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
            }
            Behavior on height {
                NumberAnimation {
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
            }
        }

        MouseArea {
            id: dragArea
            anchors.fill: parent
            anchors.topMargin: -4
            anchors.bottomMargin: -4
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            preventStealing: true
            function at(x) {
                return Math.max(0, Math.min(1, x / Math.max(1, m3Slider.width)))
            }
            onPressed: mouse => {
                const next = row.snap(at(mouse.x))
                if (next !== row.held)
                    row.held_(next)
                row.held = next
            }
            onPositionChanged: mouse => {
                if (pressed) {
                    const next = row.snap(at(mouse.x))
                    if (next !== row.held)
                        row.held_(next)
                    row.held = next
                }
            }
            onReleased: mouse => row.commit(row.snap(at(mouse.x)))
            onCanceled: row.held = NaN
        }
    }

    IconButton {
        objectName: "increase"
        kind: Theme.material ? "tonal" : "standard"
        size: Theme.toolbarButton
        icon: "add"
        tip: row.title + " +"
        disabled: row.shown >= row.to
        onClicked: row.nudge(1)
    }

    Rectangle {
        Layout.minimumWidth: Math.max(readout.implicitWidth + (Theme.material ? 20 : 0), Theme.font.normal * 5)
        implicitHeight: Theme.material ? Math.max(28, readout.implicitHeight + 10) : readout.implicitHeight
        radius: Theme.material ? height / 2 : 0
        color: Theme.material ? Theme.surfaceContainerHighest : "transparent"
        AppText {
            id: readout
            anchors.verticalCenter: parent.verticalCenter
            anchors.horizontalCenter: Theme.material ? parent.horizontalCenter : undefined
            anchors.right: Theme.material ? undefined : parent.right
            text: row.format(row.shown)
            color: Theme.material ? Theme.m3onSurface : Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            font.weight: Theme.material ? Font.Medium : Font.Normal
            font.features: { "tnum": 1 }
        }
    }
}
