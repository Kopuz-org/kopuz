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

    implicitHeight: Theme.material ? 240 : 220
    property int cursor: 0

    function adjust(index, value) {
        const next = gains.slice()
        next[index] = Math.max(-12, Math.min(12, value))
        committed(next)
    }

    Canvas {
        id: curve
        anchors.fill: row
        anchors.topMargin: 24
        anchors.bottomMargin: 24
        onPaint: {
            const context = getContext("2d")
            context.reset()
            const step = width / 10
            const pts = []
            for (let i = 0; i < 10; i++) {
                const slot = bands.LayoutMirroring.enabled ? 9 - i : i
                const x = step * (slot + 0.5)
                const y = height / 2 - (bands.shown[i] || 0) / 12 * (height / 2 - 4)
                pts.push({ x, y })
            }
            if (!pts.length)
                return
            if (Theme.material) {
                context.beginPath()
                context.moveTo(pts[0].x, height / 2)
                context.lineTo(pts[0].x, pts[0].y)
                for (let i = 0; i < pts.length - 1; i++) {
                    const mx = (pts[i].x + pts[i + 1].x) / 2
                    const my = (pts[i].y + pts[i + 1].y) / 2
                    context.quadraticCurveTo(pts[i].x, pts[i].y, mx, my)
                }
                context.lineTo(pts[pts.length - 1].x, pts[pts.length - 1].y)
                context.lineTo(pts[pts.length - 1].x, height / 2)
                context.closePath()
                context.fillStyle = Theme.alpha(Theme.primary, 0.12)
                context.fill()
            }
            context.strokeStyle = Theme.alpha(Theme.primary, Theme.material ? 0.5 : 0.35)
            context.lineWidth = 2
            context.lineCap = "round"
            context.lineJoin = "round"
            context.beginPath()
            context.moveTo(pts[0].x, pts[0].y)
            if (Theme.material) {
                for (let i = 0; i < pts.length - 1; i++) {
                    const mx = (pts[i].x + pts[i + 1].x) / 2
                    const my = (pts[i].y + pts[i + 1].y) / 2
                    context.quadraticCurveTo(pts[i].x, pts[i].y, mx, my)
                }
                context.lineTo(pts[pts.length - 1].x, pts[pts.length - 1].y)
            } else {
                for (let i = 1; i < pts.length; i++)
                    context.lineTo(pts[i].x, pts[i].y)
            }
            context.stroke()
        }
    }
    onShownChanged: curve.requestPaint()
    onWidthChanged: curve.requestPaint()
    onHeightChanged: curve.requestPaint()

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
                spacing: Theme.material ? 6 : 4

                AppText {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    text: (band.gain > 0 ? "+" : "") + band.gain.toFixed(band.gain % 1 === 0 ? 0 : 1)
                    color: Theme.material && (area.pressed || band.gain !== 0) ? Theme.primaryText : Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.small
                    font.weight: Theme.weighted(Theme.material && area.pressed ? Font.DemiBold : Font.Normal, Theme.font.small)
                    font.features: { "tnum": 1 }
                }
                Item {
                    id: track
                    Layout.fillHeight: true
                    Layout.preferredWidth: Theme.material ? 32 : 28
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
                        radius: Theme.material ? Theme.corner(12) : Theme.rounding.small
                        visible: Desktop.keyboardNavigation && track.activeFocus
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.primaryIndicator
                    }
                    readonly property real middle: height / 2
                    readonly property real handleY: middle - band.gain / 12 * (height / 2 - 4)
                    readonly property real barWidth: Theme.material ? 16 : 8
                    readonly property real gap: Theme.material ? 4 : 0

                    Rectangle {
                        visible: !Theme.material
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: 8
                        height: parent.height
                        radius: 4
                        color: Theme.secondaryContainer
                    }
                    Rectangle {
                        visible: !Theme.material
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: 8
                        y: Math.min(track.middle, track.handleY)
                        height: Math.abs(track.handleY - track.middle)
                        radius: 2
                        color: Theme.primaryIndicator
                    }

                    Rectangle {
                        visible: Theme.material && height > 1
                        anchors.horizontalCenter: parent.horizontalCenter
                        y: 0
                        width: track.barWidth
                        height: Math.max(0, track.handleY - handleBar.height / 2 - track.gap)
                        topLeftRadius: width / 2
                        topRightRadius: width / 2
                        bottomLeftRadius: Theme.corner(2)
                        bottomRightRadius: Theme.corner(2)
                        color: Theme.secondaryContainer

                        Rectangle {
                            visible: parent.height >= 14
                            anchors.horizontalCenter: parent.horizontalCenter
                            anchors.top: parent.top
                            anchors.topMargin: 5
                            width: 4
                            height: 4
                            radius: 2
                            color: Theme.primary
                        }
                    }

                    Rectangle {
                        visible: Theme.material && height > 1
                        anchors.horizontalCenter: parent.horizontalCenter
                        y: Math.min(track.height, track.handleY + handleBar.height / 2 + track.gap)
                        width: track.barWidth
                        height: Math.max(0, track.height - y)
                        topLeftRadius: Theme.corner(2)
                        topRightRadius: Theme.corner(2)
                        bottomLeftRadius: width / 2
                        bottomRightRadius: width / 2
                        color: Theme.secondaryContainer

                        Rectangle {
                            visible: parent.height >= 14
                            anchors.horizontalCenter: parent.horizontalCenter
                            anchors.bottom: parent.bottom
                            anchors.bottomMargin: 5
                            width: 4
                            height: 4
                            radius: 2
                            color: Theme.primary
                        }
                    }

                    Rectangle {
                        visible: Theme.material && height > 1
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: track.barWidth
                        readonly property bool above: band.gain > 0
                        y: above ? Math.min(track.middle, track.handleY + handleBar.height / 2 + track.gap) : track.middle
                        height: above
                            ? Math.max(0, track.middle - (track.handleY + handleBar.height / 2 + track.gap))
                            : Math.max(0, (track.handleY - handleBar.height / 2 - track.gap) - track.middle)
                        topLeftRadius: Theme.corner(2)
                        topRightRadius: Theme.corner(2)
                        bottomLeftRadius: Theme.corner(2)
                        bottomRightRadius: Theme.corner(2)
                        color: Theme.primary
                    }

                    Rectangle {
                        id: handleBar
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: Theme.material ? (area.pressed ? 30 : 26) : (area.pressed ? 26 : 22)
                        height: area.pressed ? 2.5 : 4
                        radius: height / 2
                        y: Math.max(0, Math.min(track.height - height, track.handleY - height / 2))
                        color: Theme.material ? Theme.primary : Theme.primaryIndicator
                        Behavior on width { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
                        Behavior on height { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
                    }
                    MouseArea {
                        id: area
                        anchors.fill: parent
                        anchors.leftMargin: -8
                        anchors.rightMargin: -8
                        cursorShape: Qt.PointingHandCursor
                        preventStealing: true
                        function gainAt(y) {
                            const raw = (track.middle - y) / (track.height / 2 - 4) * 12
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
                    font.weight: Theme.material ? Font.Medium : Font.Normal
                }
            }
        }
    }
}
