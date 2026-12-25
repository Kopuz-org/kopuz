import QtQuick
import QtQuick.Effects

Item {
    id: backdrop
    readonly property string custom: Store.config.customBackgroundPath || ""
    readonly property var art: Store.track ? Store.track.artwork || null : null
    property string image: !Theme.backdrop ? "" : custom ? Api.fileUrl(custom) : Api.art(art, true)
    property real darkening: Math.max(0, Math.min(95, Store.config.coverArtDarkening === undefined ? 60 : Store.config.coverArtDarkening)) / 100
    property real blurPixels: Math.max(0, Math.min(100, Store.config.coverArtBlur || 0))

    readonly property bool ready: picture.status === Image.Ready
    visible: !!image
    clip: true

    Image {
        id: picture
        anchors.fill: parent
        source: backdrop.image
        sourceSize: backdrop.blurPixels > 0
            ? (GraphicsInfo.api === GraphicsInfo.Software
                ? Qt.size(Math.max(4, Math.round(width / backdrop.blurPixels)), Math.max(4, Math.round(height / backdrop.blurPixels)))
                : backdrop.blurPixels >= 24 ? Qt.size(128, 128) : Qt.size(256, 256))
            : Qt.size(1440, 1440)
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        smooth: true
        cache: backdrop.blurPixels === 0
        visible: backdrop.blurPixels === 0 || GraphicsInfo.api === GraphicsInfo.Software
        opacity: status === Image.Ready ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Theme.anim.large } }
    }
    MultiEffect {
        anchors.fill: parent
        source: picture
        visible: !picture.visible && picture.status === Image.Ready
        autoPaddingEnabled: false
        blurEnabled: true
        blurMax: 64
        blur: Math.min(1, backdrop.blurPixels / 64)
    }
    Rectangle {
        anchors.fill: parent
        color: Theme.surface
        opacity: backdrop.darkening
    }
}
