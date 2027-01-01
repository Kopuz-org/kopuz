import QtQuick
import QtQuick.Layouts
import QtQuick.Effects

Item {
    id: hero
    property var artwork: null
    property string kicker
    property string title
    property string subtitle
    property string detail
    property var pickCover: null
    property var coverMenu: null
    property var clearCover: null
    property var openSubtitle: null
    property string coverTip: Api.t("choose_image")
    property bool round: false
    property bool stacked: false
    readonly property bool narrow: stacked || (width > 0 && width < Theme.minimumPageWidth)
    property real viewportHeight: Infinity
    readonly property real implicitCoverSize: Theme.heroSize
    property real coverSize: implicitCoverSize
    readonly property real pictureSize: narrow ? Math.min(coverSize, Math.max(Theme.spacing.extraLarge * 4, width - 2 * Theme.spacing.extraLarge))
        : Math.min(coverSize, Math.max(Theme.spacing.extraLarge * 4, viewportHeight - 3 * Theme.spacing.extraLarge))
    property string icon: "album"
    default property alias actions: buttons.data

    Layout.fillWidth: true
    implicitHeight: Math.max(Math.min(pictureSize, Theme.heroSize) + Theme.spacing.extraLarge * 3,
        heroRow.implicitHeight + 40 + Theme.spacing.extraLarge)

    Item {
        anchors.fill: parent
        clip: true
        Image {
            id: washCover
            anchors.fill: parent
            clip: true
            source: Api.art(hero.artwork, false)
            sourceSize: Qt.size(128, 128)
            fillMode: Image.PreserveAspectCrop
            asynchronous: true
            visible: false
        }
        RoundedMask {
            id: outline
            radius: Theme.material ? Theme.corner(28) : 0
            bottomLeftRadius: 0
            bottomRightRadius: 0
        }
        MultiEffect {
            visible: GraphicsInfo.api !== GraphicsInfo.Software
            anchors.fill: parent
            source: washCover
            autoPaddingEnabled: false
            maskEnabled: outline.radius > 0
            maskSource: outline
            blurEnabled: true
            blur: 1
            blurMax: 64
            saturation: Theme.material ? 0.3 : 0.2
            opacity: Theme.material ? 0.38 : 0.45
        }
        Rectangle {
            anchors.fill: parent
            radius: outline.radius
            bottomLeftRadius: 0
            bottomRightRadius: 0
            gradient: Gradient {
                GradientStop { position: 0; color: Theme.material ? Theme.alpha(Theme.surfaceContainerLow, 0.42) : Theme.alpha(Theme.surface, 0.2) }
                GradientStop { position: 1; color: Theme.surface }
            }
        }
    }

    GridLayout {
        id: heroRow
        columns: hero.narrow ? 1 : 2
        anchors.fill: parent
        anchors.margins: Theme.spacing.extraLarge
        anchors.topMargin: 40
        columnSpacing: Theme.spacing.extraLarge
        rowSpacing: Theme.spacing.large

        Cover {
            id: picture
            Layout.preferredWidth: hero.pictureSize
            Layout.preferredHeight: hero.pictureSize
            Layout.alignment: Qt.AlignBottom
            artwork: hero.artwork
            hq: true
            icon: hero.icon
            radius: hero.round ? width / 2 : Theme.material ? Theme.corner(28) : Theme.rounding.large
            PaneCorners {
                radius: picture.software ? picture.radius : 0
                fill: Theme.surface
            }
            StateLayer {
                id: coverAction
                objectName: "heroCover"
                disabled: !hero.pickCover && !hero.coverMenu
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                radius: parent.radius
                label: hero.pickCover ? hero.coverTip : hero.title
                onActivated: {
                    if (hero.pickCover)
                        hero.pickCover()
                    else
                        menuRequested(width / 2, height / 2)
                }
                onMenuRequested: (x, y) => {
                    if (hero.coverMenu)
                        Nav.menu(hero.coverMenu(), coverAction, x, y, picture, Nav.pictureName(hero.title, hero.icon === "album" ? hero.subtitle : ""))
                }
                Tooltip {
                    text: hero.coverTip
                    shown: !!hero.pickCover && (coverAction.containsMouse || coverAction.activeFocus)
                }
            }
            IconButton {
                objectName: "removeArtwork"
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.margins: Theme.spacing.small
                visible: picture.ready && !!hero.clearCover
                opacity: coverAction.containsMouse || coverAction.activeFocus || focused || containsMouse ? 1 : 0
                kind: "tonal"
                tip: Api.t("remove_cover")
                icon: "delete"
                onClicked: hero.clearCover()
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignBottom
            spacing: 6

            Rectangle {
                visible: hero.kicker.length > 0
                color: Theme.material ? Theme.secondaryContainer : "transparent"
                radius: Theme.material ? Theme.corner(height / 2) : 0
                implicitWidth: kickerLabel.implicitWidth + (Theme.material ? 20 : 0)
                implicitHeight: kickerLabel.implicitHeight + (Theme.material ? 4 : 0)
                AppText {
                    id: kickerLabel
                    anchors.centerIn: parent
                    text: Theme.material ? hero.kicker : hero.kicker.toUpperCase()
                    color: Theme.material ? Theme.m3onSecondaryContainer : Theme.primaryText
                    font.pixelSize: Theme.font.smaller
                    font.weight: Theme.weighted(Theme.material ? Font.DemiBold : Font.Bold, Theme.font.smaller)
                    plainSpacing: 1
                }
            }
            AppText {
                Layout.fillWidth: true
                text: hero.title
                color: Theme.m3onSurface
                font.pixelSize: hero.narrow || Theme.sectioned || hero.pictureSize < hero.coverSize ? Theme.font.headline : Theme.font.display
                font.weight: Theme.weighted(Font.Black, hero.narrow || Theme.sectioned || hero.pictureSize < hero.coverSize ? Theme.font.headline : Theme.font.display)
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
            }
            AppText {
                Layout.fillWidth: true
                visible: hero.subtitle.length > 0
                text: hero.subtitle
                font.underline: subtitleAction.enabled && (subtitleAction.containsMouse || subtitleAction.activeFocus)
                StateLayer {
                    id: subtitleAction
                    objectName: "artistLink"
                    label: hero.subtitle
                    disabled: !hero.openSubtitle
                    role: Accessible.Link
                    onActivated: hero.openSubtitle()
                }
                color: Theme.material && hero.openSubtitle ? Theme.primaryText : Theme.m3onSurface
                font.pixelSize: Theme.font.large
                font.weight: Theme.weighted(Theme.material ? Font.DemiBold : Font.Medium, Theme.font.large)
                elide: Text.ElideRight
            }
            AppText {
                Layout.fillWidth: true
                visible: hero.detail.length > 0
                text: hero.detail
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
                elide: Text.ElideRight
            }
            Flow {
                id: buttons
                objectName: "heroActions"
                Layout.fillWidth: true
                Layout.topMargin: Theme.material ? 10 : 14
                spacing: Theme.material ? 8 : 10
            }
        }
    }
}
