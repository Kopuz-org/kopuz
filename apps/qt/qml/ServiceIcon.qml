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
    readonly property var glyphs: ({
        "fa-apple": "note", "fa-discord": "group", "fa-soundcloud": "cloud", "fa-spotify": "graphic_eq",
        "fa-youtube": "play", "fa-chart-simple": "stats", "fa-clock-rotate-left": "history", "fa-cloud": "cloud",
        "fa-compact-disc": "album", "fa-compass": "explore", "fa-computer": "speaker", "fa-folder-tree": "folder",
        "fa-house": "home", "fa-masks-theater": "category", "fa-microphone": "person", "fa-mobile-screen": "speaker",
        "fa-music": "note", "fa-podcast": "station", "fa-puzzle-piece": "extension", "fa-radio": "radio",
        "fa-record-vinyl": "album", "fa-server": "library", "fa-tower-broadcast": "station", "fa-tv": "speaker",
        "fa-upload": "open_new", "fa-user-check": "person", "fa-volume-high": "volume"
    })
    readonly property string glyph: {
        if (!source || source.kind !== "ICON_KIND_CLASS")
            return "library"
        const name = (source.value || "").split(" ").find(part => glyphs[part] !== undefined)
        return name ? glyphs[name] : "library"
    }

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
