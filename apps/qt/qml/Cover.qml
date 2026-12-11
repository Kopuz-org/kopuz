import QtQuick
import QtQuick.Effects

/// A cover with rounded corners, fading in once loaded, over a tinted placeholder with `icon`.
/// It asks for the image at the pixel size it is drawn, so small art stays sharp.
Item {
    id: cover
    property var artwork: null
    property bool hq: false
    property real radius: Theme.rounding.normal
    property string icon: "note"

    readonly property string source: Api.art(artwork, hq || width > 300)
    readonly property bool ready: image.status === Image.Ready

    Rectangle {
        anchors.fill: parent
        radius: cover.radius
        color: Theme.surfaceContainerHighest
        visible: !cover.ready || image.opacity < 1

        Icon {
            anchors.centerIn: parent
            name: cover.icon
            size: Math.max(14, parent.width * 0.36)
            color: Theme.m3onSurfaceVariant
            opacity: 0.6
        }
    }

    Image {
        id: image
        anchors.fill: parent
        source: cover.source
        sourceSize.width: Math.ceil(cover.width * Screen.devicePixelRatio)
        sourceSize.height: Math.ceil(cover.height * Screen.devicePixelRatio)
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        cache: true
        smooth: true
        mipmap: true
        visible: false
        opacity: status === Image.Ready ? 1 : 0

        Behavior on opacity {
            NumberAnimation {
                duration: Theme.anim.normal
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.standard
            }
        }
    }

    MultiEffect {
        anchors.fill: parent
        source: image
        opacity: image.opacity
        visible: cover.ready
        maskEnabled: true
        maskSource: mask
        maskThresholdMin: 0.5
        maskSpreadAtMin: 1
    }

    Item {
        id: mask
        anchors.fill: parent
        layer.enabled: true
        visible: false

        Rectangle {
            anchors.fill: parent
            radius: cover.radius
            antialiasing: true
        }
    }
}
