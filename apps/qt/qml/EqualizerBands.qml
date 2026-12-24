import QtQuick
import QtQuick.Layouts

Item {
    id: bands
    property var gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    property var held: null
    readonly property var shown: held || gains
    readonly property var labels: ["32", "64", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"]
    signal preview(var gains)
    signal committed(var gains)

    implicitHeight: 220
    property int cursor: 0

    function adjust(index, value) {
        const next = gains.slice()
        next[index] = Math.max(-12, Math.min(12, value))
        committed(next)
    }

    Canvas {
        id: curve
        anchors.fill: row
        anchors.topMargin: 22
        anchors.bottomMargin: 22
        onPaint: {
            const context = getContext("2d")
            context.reset()
            const step = width / 10
            context.strokeStyle = Theme.alpha(Theme.primary, 0.35)
            context.lineWidth = 2
            context.beginPath()
            for (let i = 0; i < 10; i++) {
                const slot = bands.LayoutMirroring.enabled ? 9 - i : i
                const x = step * (slot + 0.5)
                const y = height / 2 - bands.shown[i] / 12 * (height / 2 - 2)
                if (i === 0)
                    context.moveTo(x, y)
                else
                    context.lineTo(x, y)
            }
            context.stroke()
        }
    }
    onShownChanged: curve.requestPaint()

    RowLayout {
        id: row
        anchors.fill: parent
        spacing: 0

        Repeater {
            id: columns
            model: 10
            delegate: ColumnLayout {
                id: band
                required property int index
                property alias target: track
                readonly property real gain: bands.shown[index] || 0
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 4

                AppText {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    text: (band.gain > 0 ? "+" : "") + band.gain.toFixed(band.gain % 1 === 0 ? 0 : 1)
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.small
                    font.features: { "tnum": 1 }
                }
                Item {
                    id: track
                    Layout.fillHeight: true
                    Layout.preferredWidth: 28
                    Layout.alignment: Qt.AlignHCenter
                    objectName: "frequency." + band.index
                    activeFocusOnTab: band.index === bands.cursor
                    Accessible.role: Accessible.Slider
                    Accessible.name: bands.labels[band.index].replace("k", "000") + " Hz, " + band.gain + " dB"
                    Accessible.onIncreaseAction: bands.adjust(band.index, band.gain + 0.5)
                    Accessible.onDecreaseAction: bands.adjust(band.index, band.gain - 0.5)
                    Keys.onShortcutOverride: event => event.accepted = Nav.boundary(event)
                        || (Nav.plain(event) && [Qt.Key_Left, Qt.Key_Right, Qt.Key_Up, Qt.Key_Down].includes(event.key))
                    Keys.onPressed: event => {
                        if (!Nav.plain(event)) return
                        if (event.key === Qt.Key_Left || event.key === Qt.Key_Right) {
                            const forward = (event.key === Qt.Key_Right) !== LayoutMirroring.enabled
                            const next = Math.max(0, Math.min(9, band.index + (forward ? 1 : -1)))
                            columns.itemAt(next).target.forceActiveFocus(Qt.TabFocusReason)
                            bands.cursor = next
                        } else if (event.key === Qt.Key_Up || event.key === Qt.Key_Down)
                            bands.adjust(band.index, band.gain + (event.key === Qt.Key_Up ? 0.5 : -0.5))
                        else if (Nav.boundary(event))
                            bands.adjust(band.index, event.key === Qt.Key_Home ? -12 : 12)
                        else return
                        event.accepted = true
                    }
                    Rectangle {
                        anchors.fill: parent
                        radius: Theme.rounding.small
                        visible: Desktop.keyboardNavigation && track.activeFocus
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.primaryIndicator
                    }
                    readonly property real middle: height / 2
                    readonly property real handleY: middle - band.gain / 12 * (height / 2 - 2)

                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: 8
                        height: parent.height
                        radius: 4
                        color: Theme.secondaryContainer
                    }
                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: 8
                        y: Math.min(track.middle, track.handleY)
                        height: Math.abs(track.handleY - track.middle)
                        radius: 2
                        color: Theme.primaryIndicator
                    }
                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: area.pressed ? 26 : 22
                        height: area.pressed ? 2.5 : 4
                        radius: height / 2
                        y: track.handleY - height / 2
                        color: Theme.primaryIndicator
                        Behavior on width { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
                    }
                    MouseArea {
                        id: area
                        anchors.fill: parent
                        anchors.leftMargin: -8
                        anchors.rightMargin: -8
                        cursorShape: Qt.PointingHandCursor
                        preventStealing: true
                        function gainAt(y) {
                            const raw = (track.middle - y) / (track.height / 2 - 2) * 12
                            return Math.max(-12, Math.min(12, Math.round(raw * 2) / 2))
                        }
                        function set(y) {
                            const next = (bands.held || bands.gains).slice()
                            next[band.index] = gainAt(y)
                            bands.held = next
                            bands.preview(next)
                        }
                        onPressed: mouse => set(mouse.y)
                        onPositionChanged: mouse => { if (pressed) set(mouse.y) }
                        onReleased: {
                            const committedGains = bands.held
                            bands.held = null
                            if (committedGains)
                                bands.committed(committedGains)
                        }
                        onCanceled: bands.held = null
                        onDoubleClicked: {
                            bands.held = null
                            const next = bands.gains.slice()
                            next[band.index] = 0
                            bands.committed(next)
                        }
                    }
                }
                AppText {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    text: bands.labels[band.index]
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.small
                }
            }
        }
    }
}
