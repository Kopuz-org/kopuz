import QtQuick

Rectangle {
    id: card
    required property string genre
    property var artwork: null
    implicitWidth: UiPrefs.tileWidth
    implicitHeight: Theme.font.normal * 7
    radius: area.pressed ? Theme.rounding.normal : Theme.rounding.large
    color: GenreColors.of(genre)
    Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

    function menu(x, y) {
        Nav.menu([
            { label: Api.t("play"), icon: "play", action: () => Store.play({ genre: { name: card.genre } }) },
            { label: Api.t("shuffle"), icon: "shuffle", action: () => Store.play({ genre: { name: card.genre } }, null, true) }
        ], card, x, y, art, card.genre)
    }

    Cover {
        id: art
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.rightMargin: Theme.spacing.normal
        visible: !!card.artwork
        artwork: card.artwork
        width: Math.min(card.width / 3, card.height - Theme.spacing.normal * 2)
        height: width
        radius: Theme.rounding.small
    }
    AppText {
        id: name
        anchors.left: parent.left
        anchors.right: art.visible ? art.left : parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.margins: Theme.spacing.larger
        text: card.genre
        color: Theme.readable(Theme.m3onSurface, card.color)
        font.pixelSize: Theme.font.title
        font.weight: Font.Bold
        wrapMode: Text.Wrap
        maximumLineCount: 2
        elide: Text.ElideRight
    }
    StateLayer {
        id: area
        radius: card.radius
        color: name.color
        label: card.genre
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onActivated: Nav.open("GenrePage", { genre: card.genre })
        onMenuRequested: (x, y) => card.menu(x, y)
        onClicked: mouse => {
            if (mouse.button === Qt.RightButton)
                card.menu(mouse.x, mouse.y)
        }
    }
}
