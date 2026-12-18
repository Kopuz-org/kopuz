import QtQuick

Rectangle {
    id: card
    required property string genre
    property var artwork: null
    property bool landscape: false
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
        objectName: "genreCover"
        anchors.fill: parent
        visible: ready
        artwork: card.artwork
        radius: card.radius
    }
    PaneCorners {
        radius: art.ready && art.software ? card.radius : 0
        fill: Theme.surface
    }
    Rectangle {
        anchors.fill: parent
        visible: art.ready
        radius: card.radius
        gradient: Gradient {
            GradientStop { position: 0; color: Theme.alpha(Theme.scrim, 0) }
            GradientStop { position: Math.max(0, name.y / Math.max(1, card.height)); color: Theme.alpha(Theme.scrim, 0.7) }
            GradientStop { position: 1; color: Theme.alpha(Theme.scrim, 0.86) }
        }
    }
    AppText {
        id: name
        objectName: "genreName"
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: card.landscape ? parent.bottom : undefined
        anchors.verticalCenter: card.landscape ? undefined : parent.verticalCenter
        anchors.margins: Theme.spacing.larger
        text: card.genre
        color: art.ready ? Theme.readable(Theme.m3onSurface, Theme.scrim, 18)
                         : Theme.readable(Theme.m3onSurface, card.color)
        font.pixelSize: card.landscape ? Theme.font.large : Theme.font.title
        font.weight: Font.Bold
        wrapMode: Text.Wrap
        maximumLineCount: 2
        elide: Text.ElideRight
        Tooltip { text: name.text; shown: name.truncated && (area.containsMouse || area.activeFocus) }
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
