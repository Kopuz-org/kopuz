import QtQuick
import QtQuick.Effects

/// A service's own icon, drawn in `color`, or the nearest Material glyph to the Font Awesome class it names.
Item {
    id: icon
    property var source: null
    property color color: Theme.m3onSurface
    property real size: 22
    implicitWidth: size
    implicitHeight: size

    readonly property string url: Api.svg(source)
    readonly property string glyph: Api.glyph(source, "library")

    Image {
        id: image
        anchors.fill: parent
        source: icon.url
        sourceSize: Qt.size(icon.size * 2, icon.size * 2)
        fillMode: Image.PreserveAspectFit
        visible: false
    }
    MultiEffect {
        anchors.fill: parent
        source: image
        visible: icon.url !== "" && image.status === Image.Ready
        colorization: 1
        colorizationColor: icon.color
        brightness: 1
    }
    Icon {
        anchors.fill: parent
        visible: icon.url === "" || image.status === Image.Error
        name: icon.glyph
        size: icon.size
        color: icon.color
    }
}
