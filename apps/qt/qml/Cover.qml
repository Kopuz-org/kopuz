import QtQuick
import QtQuick.Effects

Item {
    id: cover
    property var artwork: null
    property bool hq: false
    property bool clipSoftware: false
    property real radius: Theme.rounding.normal
    property string icon: "note"

    readonly property real pixels: Math.max(width, height) * Screen.devicePixelRatio
    readonly property int bucket: pixels <= 0 ? 0 : pixels <= 64 ? 64 : pixels <= 128 ? 128 : pixels <= 256 ? 256 : pixels <= 512 ? 512 : Math.pow(2, Math.ceil(Math.log(pixels) / Math.LN2))
    property string source: bucket > 0 ? Api.art(artwork, hq || bucket > 256) : ""
    readonly property bool software: GraphicsInfo.api === GraphicsInfo.Software
    readonly property bool ready: image.status === Image.Ready
    readonly property bool failed: image.status === Image.Error

    Rectangle {
        anchors.fill: parent
        radius: cover.radius
        color: Theme.surfaceContainerHighest
        visible: !cover.ready || image.opacity < 1

        Icon {
            anchors.centerIn: parent
            objectName: "coverPlaceholder"
            visible: parent.width >= size && parent.height >= size
            name: cover.icon
            size: Math.max(14, Math.min(parent.width, parent.height) * 0.36)
            color: Theme.m3onSurfaceVariant
            opacity: 0.6
        }
    }

    Image {
        id: image
        anchors.fill: parent
        source: cover.source
        sourceSize.width: cover.bucket
        sourceSize.height: cover.bucket
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        cache: true
        smooth: true
        mipmap: true
        visible: cover.software && !cover.clipSoftware
        clip: cover.software
        opacity: status === Image.Ready ? 1 : 0

        Behavior on opacity {
            NumberAnimation {
                duration: Theme.anim.normal
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.standard
            }
        }
    }

    // Software has no shader mask. Clip before painting so artwork can sit on a wash or photo.
    Loader {
        anchors.fill: parent
        active: cover.software && cover.clipSoftware && cover.ready
        sourceComponent: Canvas {
            id: canvas
            antialiasing: true
            opacity: image.opacity
            readonly property real radius: Math.min(width / 2, height / 2, cover.radius)
            onRadiusChanged: requestPaint()
            Component.onCompleted: loadImage(image.source, image.sourceSize)
            Connections {
                target: image
                function onSourceChanged() { canvas.loadImage(image.source, image.sourceSize) }
                function onSourceSizeChanged() {
                    canvas.unloadImage(image.source)
                    canvas.loadImage(image.source, image.sourceSize)
                    canvas.requestPaint()
                }
            }
            onImageLoaded: requestPaint()
            onPaint: {
                const ctx = getContext("2d")
                ctx.reset()
                ctx.beginPath()
                ctx.roundedRect(0, 0, width, height, radius, radius)
                ctx.clip()
                ctx.drawImage(image.source.toString(), (width - image.paintedWidth) / 2, (height - image.paintedHeight) / 2,
                    image.paintedWidth, image.paintedHeight)
            }
        }
    }

    MultiEffect {
        anchors.fill: parent
        source: image
        opacity: image.opacity
        visible: cover.ready && !cover.software
        maskEnabled: true
        maskSource: mask
        maskThresholdMin: 0.5
        maskSpreadAtMin: 1
    }

    RoundedMask {
        id: mask
        radius: cover.radius
        layer.enabled: !cover.software
    }

    Rectangle {
        anchors.fill: parent
        color: "transparent"
        radius: cover.software && !cover.clipSoftware ? 0 : cover.radius
        border.width: 1
        border.color: Theme.alpha(Theme.scrim, 0.1)
        visible: cover.ready
    }
}
