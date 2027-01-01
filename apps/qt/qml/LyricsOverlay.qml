import QtQuick
import QtQuick.Window
import Kopuz

// Hyprland only: the synced line floating over the desktop on every workspace.
// Hyprland floats, pins and places it through the rule set below; clicks pass through.
Window {
    id: overlay
    readonly property string edge: UiPrefs.values.hyprLyricsEdge
    readonly property var lines: tracker.lines
    readonly property int activeIndex: tracker.active
    readonly property string current: activeIndex >= 0 && activeIndex < lines.length ? lines[activeIndex].text : ""
    readonly property string upcoming: activeIndex >= 0 && activeIndex + 1 < lines.length ? lines[activeIndex + 1].text : ""

    title: Application.displayName + " · " + Api.t("qt_lyrics")
    onTitleChanged: if (visible) place()
    width: Math.min(1100, Math.round(Screen.width * 0.7))
    height: Math.max(150, textColumn.implicitHeight + 24)
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint | Qt.WindowTransparentForInput | Qt.WindowDoesNotAcceptFocus
    visible: false

    function place() {
        visible = false
        Hyprland.placeOverlay(title, edge, 56)
        visible = true
    }
    Component.onCompleted: place()
    Component.onDestruction: Hyprland.dropOverlay()
    // A rule applies when the window maps, so a new edge needs a fresh map.
    onEdgeChanged: place()

    LyricsView {
        id: tracker
        trackingOnly: true
        visible: false
        width: 0
        height: 0
    }

    Column {
        id: textColumn
        anchors.centerIn: parent
        width: parent.width - 48
        spacing: 6

        Text {
            id: line
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: overlay.current
            color: "#ffffff"
            style: Text.Outline
            styleColor: Qt.rgba(0, 0, 0, 0.55)
            font.family: Theme.interfaceFont
            font.pixelSize: 34 * UiPrefs.values.lyricsSize / 100
            font.weight: Theme.weighted(Font.Bold, 34 * UiPrefs.values.lyricsSize / 100)
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            Behavior on text {
                enabled: !Theme.still
                SequentialAnimation {
                    NumberAnimation { target: line; property: "opacity"; to: 0; duration: Theme.anim.small }
                    PropertyAction {}
                    NumberAnimation { target: line; property: "opacity"; to: 1; duration: Theme.anim.small }
                }
            }
        }
        Text {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: overlay.upcoming
            color: Qt.rgba(1, 1, 1, 0.7)
            style: Text.Outline
            styleColor: Qt.rgba(0, 0, 0, 0.45)
            font.family: Theme.interfaceFont
            font.pixelSize: 20 * UiPrefs.values.lyricsSize / 100
            font.weight: Theme.weighted(Font.DemiBold, 20 * UiPrefs.values.lyricsSize / 100)
            elide: Text.ElideRight
        }
    }
}
