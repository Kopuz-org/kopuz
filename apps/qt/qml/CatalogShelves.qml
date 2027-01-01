import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: shelves
    property var model: []
    property bool searching: false
    property bool filtered: false
    signal showFilter(string value)
    property string artistName
    property bool pageable: false
    property int paging: -2
    property int stalled: -2
    signal topUp(int index)
    onModelChanged: Store.noteSongs(model || [])
    Layout.fillWidth: true
    spacing: Theme.spacing.extraLarge

    function more(shelf) {
        if (searching && shelf.searchFilter)
            return () => shelves.showFilter(shelf.searchFilter)
        if (!shelf.moreRef || shelf.moreKind === "CATALOG_ITEM_PODCAST")
            return null
        if (shelf.moreKind === "CATALOG_ITEM_ALBUM")
            return () => Nav.openAlbum(shelf.moreRef, shelf.title)
        const kind = shelf.moreKind === "CATALOG_ITEM_ARTIST" ? shelf.moreKind
            : ["CATALOG_ITEM_PAGE", "CATALOG_ITEM_MOOD"].includes(shelf.moreKind) ? "CATALOG_ITEM_PAGE" : "CATALOG_ITEM_PLAYLIST"
        return () => Nav.open("CatalogPage", { kind, itemId: shelf.moreRef, title: shelf.title || "" })
    }

    Repeater {
        model: shelves.model
        delegate: ColumnLayout {
            id: section
            required property var modelData
            required property int index
            readonly property var items: (modelData.items || []).filter(item =>
                !item.actions?.historyToken || !Store.removedHistory.has(item.actions.historyToken))
            readonly property string layout: modelData.layout || "SHELF_LAYOUT_CAROUSEL"
            readonly property bool songs: layout === "SHELF_LAYOUT_LIST" && items.every(item => !!item.track)
            readonly property bool picks: layout === "SHELF_LAYOUT_TRACK_GRID"
            readonly property bool grid: layout === "SHELF_LAYOUT_GRID" || (shelves.filtered && layout === "SHELF_LAYOUT_CAROUSEL")
            readonly property bool buttons: grid && items.every(item => !item.artwork && !item.track)
            readonly property bool hero: layout === "SHELF_LAYOUT_HERO"
            readonly property bool horizontal: !grid && !hero && !songs && layout !== "SHELF_LAYOUT_LIST"
            readonly property var more: shelves.more(modelData)
            visible: items.length > 0
            Layout.fillWidth: true
            spacing: Theme.spacing.normal

            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Theme.spacing.extraLarge
                Layout.rightMargin: Theme.spacing.extraLarge
                visible: !section.horizontal && (!!section.modelData.title || !!section.more)
                AppText {
                    color: Theme.m3onSurface
                    Layout.fillWidth: true
                    text: section.modelData.title || ""
                    font.pixelSize: Theme.font.title
                    font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.Bold, Theme.font.title)
                    elide: Text.ElideRight
                }
                TextButton {
                    visible: !!section.more
                    kind: Theme.material ? "tonal" : "text"
                    text: Api.t("discover_show_all")
                    onClicked: section.more()
                }
            }

            Shelf {
                id: carousel
                objectName: "catalogCarousel"
                Layout.fillWidth: true
                visible: section.horizontal
                title: section.modelData.title || ""
                strapline: section.modelData.strapline || ""
                more: section.more
                tileWidth: section.picks ? Math.min(shelves.width * 0.85, Theme.font.normal * 26) : UiPrefs.tileWidth
                rowHeight: section.picks ? (UiPrefs.compact ? 48 : 64) * Math.min(4, Math.max(1, section.items.length)) : tileWidth + Theme.spacing.extraLarge * 2
                model: visible ? (section.picks ? Math.ceil(section.items.length / 4) : section.items) : []
                delegate: section.picks ? picksColumn : card
                Component {
                    id: card
                    CatalogTile { width: UiPrefs.tileWidth; searching: shelves.searching }
                }
                Component {
                    id: picksColumn
                    Column {
                        id: group
                        required property int index
                        width: carousel.tileWidth
                        spacing: Theme.material ? 2 : 0
                        Repeater {
                            model: section.items.slice(group.index * 4, group.index * 4 + 4)
                            delegate: CatalogTile {
                                width: group.width
                                asRow: true
                                searching: shelves.searching
                            }
                        }
                    }
                }
            }

            TrackColumn {
                visible: section.songs
                selectable: false
                catalogItems: visible ? section.items : []
                tracks: catalogItems.map(item => {
                    const track = item.track
                    if (!shelves.artistName)
                        return track
                    const others = (track.credits || []).filter(credit => credit.name !== shelves.artistName)
                    return track.artist === shelves.artistName || others.length < (track.credits || []).length
                        ? Object.assign({}, track, { artist: others.map(credit => credit.name).join(", ") }) : track
                })
                actions: catalogItems.map(item => item.actions || null)
                searchRadio: shelves.searching && !!Store.capabilities.searchRadio
            }

            Flow {
                id: tileGrid
                Layout.fillWidth: true
                Layout.leftMargin: Theme.spacing.extraLarge
                Layout.rightMargin: Theme.spacing.extraLarge
                visible: section.grid
                spacing: Theme.spacing.normal
                readonly property int columns: Math.max(1, Math.floor((width + spacing) / (UiPrefs.tileWidth + spacing)))
                Repeater {
                    model: tileGrid.visible ? section.items : []
                    delegate: section.buttons ? mood : tile
                }
                Component {
                    id: mood
                    Chip {
                        required property var modelData
                        text: modelData.title || ""
                        onClicked: Nav.openItem(modelData)
                        Rectangle {
                            anchors.left: parent.left
                            anchors.leftMargin: Theme.spacing.small
                            anchors.verticalCenter: parent.verticalCenter
                            height: Theme.unit
                            width: Theme.unit
                            radius: width / 2
                            color: modelData.accent || Theme.primaryIndicator
                        }
                    }
                }
                Component {
                    id: tile
                    CatalogTile {
                        width: Math.floor((tileGrid.width + tileGrid.spacing) / tileGrid.columns - tileGrid.spacing)
                        searching: shelves.searching
                    }
                }
            }

            GridLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Theme.spacing.extraLarge
                Layout.rightMargin: Theme.spacing.extraLarge
                visible: section.hero || (!section.songs && section.layout === "SHELF_LAYOUT_LIST")
                columns: section.hero && width >= 664 ? 2 : 1
                columnSpacing: Theme.spacing.large
                CatalogTile {
                    visible: section.hero && !!section.items.length
                    Layout.alignment: Qt.AlignTop
                    Layout.preferredWidth: UiPrefs.tileWidth * 1.3
                    modelData: section.items[0] || ({})
                    searching: shelves.searching
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.alignment: Qt.AlignTop
                    spacing: Theme.material ? 2 : 0
                    Repeater {
                        model: parent.visible ? section.items.slice(section.hero ? 1 : 0) : []
                        delegate: CatalogTile {
                            Layout.fillWidth: true
                            asRow: true
                            searching: shelves.searching
                        }
                    }
                }
            }

            TextButton {
                Layout.alignment: Qt.AlignHCenter
                visible: shelves.pageable && !!section.modelData.continuation
                kind: Theme.material ? "tonal" : "text"
                disabled: shelves.paging !== -2
                text: shelves.stalled === section.index ? Api.t("discover_more_failed") + " · " + Api.t("update_retry")
                    : Api.t(shelves.paging === section.index ? "discover_more_loading" : "discover_show_more")
                onClicked: shelves.topUp(section.index)
            }
        }
    }
}
