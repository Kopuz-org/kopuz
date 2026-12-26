import QtQuick
import QtQuick.Layouts

Item {
    id: tile
    property string title
    property string subtitle
    property var artwork: null
    property string icon: "album"
    property bool round: false
    property bool playable: true
    property bool hasMenu: true
    property bool asRow: false
    property var selection: null
    property int position: -1
    property bool playing: false
    property bool tintTitle: false
    property bool listed: !!ListView.view || !!GridView.view
    readonly property bool focusedCard: activeFocus || rowArea.activeFocus
        || (!!ListView.view && ListView.view.activeFocus && ListView.isCurrentItem)
        || (!!GridView.view && GridView.view.activeFocus && GridView.isCurrentItem)
    readonly property bool selected: !!selection && position >= 0 && !!selection.rows[position]
        && selection.has(selection.idFor(selection.rows[position]))

    function activate(modifiers) {
        if (!selection || !selection.click(position, modifiers))
            open()
    }
    function playOrPause() {
        if (playing)
            Store.toggle()
        else
            play()
    }

    function showMenu(x, y) {
        if (selected && selection.count > 1)
            selection.showMenu(tile, x, y)
        else
            menu(x, y)
    }

    readonly property bool showArt: !asRow || Store.config.showRowImages !== false

    signal open
    signal play
    signal menu(real x, real y)
    readonly property string pictureName: Nav.pictureName(title, !round && (icon === "album" || icon === "note") ? subtitle : "")
    property var menuCover: null

    implicitWidth: 168
    implicitHeight: asRow ? (UiPrefs.compact ? 48 : 64) : width + 54

    readonly property bool framed: Theme.material && !tile.asRow
    readonly property bool hovered: rowArea.containsMouse || playArea.containsMouse || rowPlay.containsMouse || moreButton.containsMouse
    Accessible.selected: selected
    Accessible.role: Accessible.ListItem
    Accessible.name: subtitle ? title + ", " + subtitle : title

    Rectangle {
        id: card
        anchors.fill: parent
        color: tile.framed ? Theme.surfaceContainer : "transparent"
        radius: tile.asRow ? Theme.rounding.small
            : tile.framed ? (rowArea.pressed ? Theme.corner(16) : Theme.corner(22))
            : Theme.rounding.normal
        Behavior on radius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on color {
            ColorAnimation {
                duration: Theme.anim.effects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.effects
            }
        }

        StateLayer {
            id: rowArea
            focusable: !tile.listed
            radius: card.radius
            label: tile.subtitle ? tile.title + ", " + tile.subtitle : tile.title
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            property int heldModifiers: Qt.NoModifier
            onPressed: mouse => heldModifiers = mouse.modifiers
            onActivated: {
                tile.activate(heldModifiers)
                heldModifiers = Qt.NoModifier
            }
            onMenuRequested: (x, y) => {
                tile.menuCover = cover
                tile.showMenu(x, y)
                tile.menuCover = null
            }
        }
    }

    IconButton {
        id: rowPlay
        focusable: !tile.listed
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        visible: tile.asRow && tile.playable
        icon: tile.playing && Store.playing ? "pause" : "play"
        tip: Api.t(tile.playing && Store.playing ? "pause" : "play")
        onClicked: tile.playOrPause()
    }

    Cover {
        id: cover
        objectName: "tileThumbnail"
        visible: tile.showArt
        anchors.left: parent.left
        anchors.leftMargin: tile.asRow ? (statusBadge.visible ? statusBadge.width + Theme.spacing.normal : 0) : (tile.framed ? 8 : 0)
        y: tile.asRow ? 6 : (tile.framed ? 8 : 0)
        width: tile.asRow ? tile.height - 12 : (tile.framed ? Math.max(0, tile.width - 16) : tile.width)
        height: width
        artwork: tile.artwork
        icon: tile.icon
        radius: tile.round ? width / 2 : tile.framed ? Theme.corner(14) : Theme.material ? Theme.rounding.large : Theme.rounding.normal
        scale: !Theme.material || !Theme.spatial ? 1 : rowArea.pressed ? 0.98 : tile.hovered ? 1.015 : 1

        Behavior on scale {
            NumberAnimation {
                duration: Theme.anim.defaultSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.defaultSpatial
            }
        }

        Rectangle {
            id: playButton
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: 10
            width: 48
            height: 48
            radius: playArea.pressed ? 14 : 24
            color: Theme.primaryContainer
            visible: tile.playable && !tile.round && !tile.asRow
            opacity: tile.hovered || tile.focusedCard ? 1 : 0
            scale: tile.hovered || tile.focusedCard || !Theme.spatial ? 1 : 0.9

            Behavior on opacity {
                NumberAnimation {
                    duration: Theme.anim.fastEffects
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastEffects
                }
            }
            Behavior on scale {
                NumberAnimation {
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
            }
            Behavior on radius {
                NumberAnimation {
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
            }

            StateLayer {
                id: playArea
                focusable: false
                radius: playButton.radius
                color: Theme.m3onPrimaryContainer
                label: Api.t(tile.playing && Store.playing ? "pause" : "play")
                onActivated: tile.playOrPause()
            }

            Icon {
                anchors.centerIn: parent
                name: tile.playing && Store.playing ? "pause" : "play"
                size: 24
                color: Theme.m3onPrimaryContainer
            }
        }
    }

    IconButton {
        id: moreButton
        objectName: "tileMenu"
        anchors.top: tile.asRow ? undefined : cover.top
        anchors.verticalCenter: tile.asRow ? parent.verticalCenter : undefined
        anchors.right: tile.asRow ? (rowPlay.visible ? rowPlay.left : parent.right) : cover.right
        anchors.margins: tile.asRow ? 4 : 8
        size: 32
        kind: tile.asRow ? "standard" : "tonal"
        icon: "more_horiz"
        tip: Api.t("more_options")
        focusable: false
        opacity: tile.hovered || tile.focusedCard ? 1 : 0
        visible: tile.hasMenu && opacity > 0
        Behavior on opacity {
            NumberAnimation {
                duration: Theme.anim.fastEffects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastEffects
            }
        }
        onClicked: {
            const at = moreButton.mapToItem(tile, 0, moreButton.height + 4)
            tile.showMenu(at.x, at.y)
        }
    }

    IconButton {
        id: statusBadge
        anchors.left: tile.asRow ? parent.left : cover.left
        anchors.top: tile.asRow ? undefined : cover.top
        anchors.verticalCenter: tile.asRow ? parent.verticalCenter : undefined
        anchors.margins: tile.asRow ? 0 : Theme.spacing.small
        anchors.leftMargin: tile.asRow ? Theme.unit : Theme.spacing.small
        visible: tile.selected || tile.playing
        icon: tile.selected ? "check" : "volume"
        size: Theme.spacing.extraLarge
        kind: "filled"
        focusable: false
        tip: tile.title
        onClicked: tile.activate(Qt.NoModifier)
    }

    ColumnLayout {
        anchors.top: tile.asRow ? undefined : cover.bottom
        anchors.verticalCenter: tile.asRow ? parent.verticalCenter : undefined
        anchors.topMargin: tile.asRow ? 0 : (tile.framed ? 8 : 10)
        anchors.leftMargin: tile.asRow ? ((statusBadge.visible ? statusBadge.width + Theme.spacing.normal : 0) + (tile.showArt ? cover.width + 12 : 0)) : (tile.framed ? 10 : 0)
        anchors.rightMargin: tile.asRow ? (rowPlay.visible ? 84 : 44) : (tile.framed ? 10 : 0)
        anchors.left: parent.left
        anchors.right: parent.right
        spacing: 2

        AppText {
            Layout.fillWidth: true
            text: tile.title
            color: tile.playing || (tile.tintTitle && (tile.hovered || tile.focusedCard)) ? Theme.primaryText : Theme.m3onSurface
            font.pixelSize: Theme.font.larger
            font.weight: Font.DemiBold
            elide: Text.ElideRight
            horizontalAlignment: tile.round && !tile.asRow ? Text.AlignHCenter : Text.AlignLeft
        }
        AppText {
            Layout.fillWidth: true
            visible: tile.subtitle.length > 0
            text: tile.subtitle
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            elide: Text.ElideRight
            horizontalAlignment: tile.round && !tile.asRow ? Text.AlignHCenter : Text.AlignLeft
        }
    }
}
