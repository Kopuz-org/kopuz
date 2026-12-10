import QtQuick
import QtQuick.Effects
import QtQuick.Layouts

/// Lyrics for the playing song. Synced lines light up as they are sung and keep the current one
/// in view; clicking a line seeks to it.
Item {
    id: view
    property var lyrics: null
    property bool loaded: false
    property real fontSize: Theme.font.headline
    property bool centered: false

    readonly property var lines: lyrics ? (lyrics.synced || []).filter(line => !line.background) : []
    readonly property bool synced: lines.length > 0
    readonly property real delay: Store.config.lyricsOffsetAuto ? Store.latencyMs : (Store.config.lyricsOffsetMs || 0)
    property int active: -1

    readonly property string key: Store.track ? Store.track.key : ""
    onKeyChanged: load()
    Component.onCompleted: load()

    function load() {
        lyrics = null
        loaded = false
        active = -1
        if (!key)
            return
        const asked = key
        Api.call("GetLyrics", { key: asked }, reply => {
            if (asked !== view.key)
                return
            view.lyrics = reply
            view.loaded = true
        }, () => {
            if (asked === view.key)
                view.loaded = true
        })
    }

    Timer {
        interval: 120
        repeat: true
        running: view.synced && view.visible
        triggeredOnStart: true
        onTriggered: {
            const now = Store.positionMs() - view.delay
            let at = -1
            for (let i = 0; i < view.lines.length; i++) {
                if (view.lines[i].startMs <= now)
                    at = i
                else
                    break
            }
            if (at !== view.active) {
                view.active = at
                if (at >= 0)
                    list.positionViewAtIndex(at, ListView.Center)
            }
        }
    }

    Item {
        id: fade
        anchors.fill: parent
        visible: false
        layer.enabled: true
        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                GradientStop { position: 0; color: "transparent" }
                GradientStop { position: 0.2; color: "white" }
                GradientStop { position: 0.85; color: "white" }
                GradientStop { position: 1; color: "transparent" }
            }
        }
    }

    ListView {
        id: list
        anchors.fill: parent
        visible: view.synced
        model: view.lines
        clip: true
        spacing: 14
        layer.enabled: true
        layer.effect: MultiEffect {
            maskEnabled: true
            maskSource: fade
            maskThresholdMin: 0.5
            maskSpreadAtMin: 1
        }
        topMargin: height / 3
        bottomMargin: height / 2
        highlightMoveDuration: Theme.anim.normal
        boundsBehavior: Flickable.StopAtBounds
        delegate: Text {
            id: line
            required property var modelData
            required property int index
            readonly property bool current: index === view.active
            width: ListView.view.width
            text: modelData.text || "♪"
            wrapMode: Text.Wrap
            horizontalAlignment: view.centered ? Text.AlignHCenter : Text.AlignLeft
            color: current ? Theme.m3onSurface : index < view.active ? Theme.alpha(Theme.m3onSurface, 0.45) : Theme.alpha(Theme.m3onSurface, 0.3)
            font.pixelSize: view.fontSize
            font.weight: Font.Bold
            scale: current ? 1 : 0.94
            transformOrigin: view.centered ? Item.Center : Item.Left
            Behavior on color { ColorAnimation { duration: Theme.anim.normal } }
            Behavior on scale { NumberAnimation { duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.defaultSpatial } }
            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: Store.seek(line.modelData.startMs + view.delay)
            }
        }
    }

    Flickable {
        id: plainScroll
        property Wheel wheel: Wheel { flick: plainScroll }
        anchors.fill: parent
        visible: !view.synced && !!(view.lyrics && view.lyrics.plain)
        contentHeight: plain.implicitHeight + 120
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        Text {
            id: plain
            width: parent.width
            text: view.lyrics && view.lyrics.plain || ""
            wrapMode: Text.Wrap
            horizontalAlignment: view.centered ? Text.AlignHCenter : Text.AlignLeft
            color: Theme.m3onSurface
            font.pixelSize: view.fontSize * 0.7
            lineHeight: 1.4
        }
    }

    ColumnLayout {
        anchors.centerIn: parent
        visible: view.loaded && !view.synced && !(view.lyrics && view.lyrics.plain)
        spacing: 10
        Icon {
            Layout.alignment: Qt.AlignHCenter
            name: "lyrics"
            size: 48
            color: Theme.outline
        }
        Text {
            text: Store.track ? qsTr("No lyrics for this song") : qsTr("Nothing playing")
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.larger
        }
    }

    Loading {
        anchors.centerIn: parent
        visible: !view.loaded && !!Store.track
    }
}
