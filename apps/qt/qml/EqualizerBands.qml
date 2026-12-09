import QtQuick
import QtQuick.Layouts

/// Ten vertical band sliders from -12 to +12 dB, each a Material 3 Expressive track with its
/// handle bar lying across it, and the curve they make drawn behind them.
Item {
    id: bands
    property var gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    property var held: null
    readonly property var shown: held || gains
    readonly property var labels: ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"]
    signal preview(var gains)
    signal committed(var gains)

    implicitHeight: 220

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
                const x = step * (i + 0.5)
                const y = height / 2 - bands.shown[i] / 12 * (height / 2 - 12)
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
            model: 10
            delegate: ColumnLayout {
                id: band
                required property int index
                readonly property real gain: bands.shown[index] || 0
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 4

                Text {
                    Layout.alignment: Qt.AlignHCenter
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
                        color: Theme.primary
                    }
                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: area.pressed ? 26 : 22
                        height: area.pressed ? 2.5 : 4
                        radius: height / 2
                        y: track.handleY - height / 2
                        color: Theme.primary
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
                            const final = bands.held
                            bands.held = null
                            if (final)
                                bands.committed(final)
                        }
                        onDoubleClicked: {
                            const next = bands.gains.slice()
                            next[band.index] = 0
                            bands.committed(next)
                        }
                    }
                }
                Text {
                    Layout.alignment: Qt.AlignHCenter
                    text: bands.labels[band.index]
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.small
                }
            }
        }
    }
}
