import QtQuick
import QtQuick.Layouts

Row {
    id: cells
    required property var row
    required property TrackTable table
    readonly property var track: row.track
    readonly property bool hovered: row.hovered
    spacing: table.gap

    Item {
        width: cells.table.lead
        height: cells.height
        AppText {
            anchors.centerIn: parent
            visible: !cells.row.picking && !cells.hovered && !cells.row.current
            text: cells.row.position + 1
            color: cells.row.detail
            font.features: { "tnum": 1 }
        }
        Equalizer {
            anchors.centerIn: parent
            visible: cells.row.current && Store.playing && !cells.row.picking && !cells.hovered
            color: cells.row.ink
        }
        IconButton {
            anchors.centerIn: parent
            visible: cells.row.picking || cells.hovered || (cells.row.current && !Store.playing)
            size: Theme.spacing.extraLarge
            toggle: cells.row.picking
            checked: cells.row.selected
            icon: cells.row.picking ? (checked ? "check" : "add") : "play"
            iconColor: cells.row.ink
            tip: cells.row.picking ? cells.track.title || "" : Api.t("play")
            focusable: false
            onClicked: cells.row.picking ? cells.row.selection.click(cells.row.position, Qt.ControlModifier) : cells.row.play()
        }
    }
    function thumbnail() {
        const at = table.columnIds.indexOf("title")
        return at >= 0 ? columns.itemAt(at)?.art : null
    }
    Repeater {
        id: columns
        model: cells.table.columnIds
        delegate: RowLayout {
            id: cell
            readonly property alias art: cover
            required property string modelData
            readonly property string field: modelData
            readonly property bool title: field === "title"
            readonly property bool link: (field === "artist" && (cells.track.credits || []).some(item => !!item.key))
                || (field === "album" && !!cells.track.albumId)
            width: cells.table.columnWidths[field] || 0
            height: cells.height
            spacing: Theme.spacing.small
            Item {
                visible: cell.title && !cells.table.compact && Store.config.showRowImages !== false
                Layout.preferredHeight: Theme.sectioned ? Theme.trackImage : cells.height - Theme.spacing.larger
                Layout.preferredWidth: Layout.preferredHeight
                Cover {
                    id: cover
                    objectName: "rowThumbnail"
                    anchors.fill: parent
                    artwork: cells.track.artwork || null
                    radius: Theme.material ? Theme.corner(8) : Theme.rounding.normal
                }
                Rectangle {
                    objectName: "offlineMark"
                    readonly property bool downloaded: !!cells.track.offline || Store.downloads.has(cells.track.key)
                    visible: downloaded || !!cells.track.cached
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    radius: width / 2
                    width: Theme.font.larger
                    height: width
                    color: downloaded ? Theme.primary : Theme.surfaceContainerHighest
                    Accessible.role: Accessible.Indicator
                    Accessible.name: Api.t(downloaded ? "offline_mark" : "cached_mark")
                    Icon {
                        anchors.centerIn: parent
                        name: parent.downloaded ? "check" : "save"
                        size: Theme.font.smaller
                        color: parent.downloaded ? Theme.m3onPrimary : Theme.m3onSurface
                    }
                    HoverHandler { id: mark }
                    Tooltip { shown: mark.hovered; text: Api.t(parent.downloaded ? "offline_mark" : "cached_mark") }
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                spacing: 0
                ArtistLinks {
                    visible: cell.field === "artist"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    track: cells.track
                    color: cells.row.detail
                    hoverColor: cells.row.detail
                    fontSize: Theme.font.normal
                    disabled: cells.row.picking
                }
                AppText {
                    visible: cell.field !== "artist"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    text: cells.table.cell(cells.track, cell.field)
                    elide: Text.ElideRight
                    font.pixelSize: cell.title ? Theme.font.larger : Theme.font.normal
                    font.weight: Theme.weighted(cell.title && cells.row.current ? Font.DemiBold : Font.Normal, cell.title ? Theme.font.larger : Theme.font.normal)
                    font.underline: cell.link && (linkArea.containsMouse || linkArea.activeFocus)
                    font.features: { "tnum": 1 }
                    horizontalAlignment: cell.field === "durationMs" || cell.field === "plays" ? Text.AlignRight : Text.AlignLeft
                    color: cell.title ? (cells.row.current && !Theme.material ? Theme.primaryText : cells.row.ink) : cells.row.detail
                    StateLayer {
                        id: linkArea
                        focusable: false
                        disabled: !cell.link || cells.row.picking
                        role: Accessible.Link
                        onPressed: mouse => {
                            if (mouse.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))
                                mouse.accepted = false
                        }
                        label: parent.text
                        onActivated: cell.field === "album" ? Nav.openAlbum(cells.track.albumId, cells.track.album) : Nav.openArtistOf(cells.track)
                    }
                }
                AppText {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    visible: cell.title && cells.table.stacked
                    text: [cells.track.artist, cells.track.album, cells.table.cell(cells.track, "durationMs")].filter(Boolean).join(" · ")
                    color: cells.row.detail
                    font.pixelSize: Theme.font.smaller
                    elide: Text.ElideRight
                }
            }
            AppText {
                visible: cell.title && !!cells.track.explicit
                text: Api.t("explicit").slice(0, 1)
                Accessible.name: Api.t("explicit")
                font.weight: Theme.weighted(Font.Bold, Theme.font.smaller)
                font.pixelSize: Theme.font.smaller
                color: cells.row.detail
            }
        }
    }
    IconButton {
        anchors.verticalCenter: parent.verticalCenter
        objectName: "trackActions"
        focusable: false
        size: cells.table.end
        icon: "more"
        iconColor: cells.row.detail
        opacity: cells.hovered || focused || containsMouse ? 1 : 0
        tip: Api.t("palette_hint_actions")
        onClicked: cells.row.showMenu(x, y + height)
    }
}
