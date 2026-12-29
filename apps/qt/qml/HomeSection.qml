pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: section
    required property HomeData library
    required property ScrollPage page
    required property var entry
    required property int index
    required property bool editing
    required property var positions
    property bool filters: false
    readonly property string key: entry?.id || ""
    readonly property bool hidden: UiPrefs.hidden.includes(key)
    readonly property bool feed: key === "catalog"
    readonly property bool mix: key === "mix"
    readonly property bool ranking: key === "artists"
    readonly property bool listed: key === "listen" && UiPrefs.values.listenLayout === "list"
    readonly property bool shown: editing || !hidden
    readonly property var items: {
        switch (key) {
        case "mix": return library.mix
        case "jump": return library.jump
        case "listen": return library.listen
        case "recent": return library.played
        case "added": return library.added
        case "releases": return library.releases
        case "genre": return library.made
        case "lists": return library.lists
        case "artists": return library.artists
        case "dial": return library.dialItems
        case "catalog": return library.catalog
        default: return []
        }
    }
    readonly property bool populated: key === "hero" ? !!library.lead || !!UiPrefs.values.heroImage || editing : mix ? library.showMix
        : feed ? !!items.length || !!library.chips.length || library.fetching || !!library.feedError : !!items.length
    readonly property bool inView: visible && y < page.contentY + page.height && y + height > page.contentY
    // Give earlier shelves time to settle before treating this row as on screen.
    Timer {
        interval: 50
        running: section.mix && section.library.showMix && section.inView && !section.library.asked
            && (section.index === 0 || section.library.loaded)
        onTriggered: section.library.askMix()
    }
    Layout.fillWidth: true
    visible: editing || (shown && populated)
    spacing: Theme.spacing.larger

    RowLayout {
        visible: section.editing
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        spacing: Theme.unit
        AppText {
            Layout.fillWidth: true
            text: section.entry?.label || ""
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.large
            font.weight: Theme.weighted(Font.DemiBold, Theme.font.large)
            elide: Text.ElideRight
        }
        IconButton {
            visible: section.key === "hero"
            icon: "remove"
            tip: Api.t("hero_shorter")
            disabled: UiPrefs.locked("homeHeroHeight") || UiPrefs.values.homeHeroHeight <= UiPrefs.heroHeight(0)
            onClicked: UiPrefs.set("homeHeroHeight", UiPrefs.heroHeight(UiPrefs.values.homeHeroHeight - 40))
        }
        IconButton {
            visible: section.key === "hero"
            icon: "add"
            tip: Api.t("hero_taller")
            disabled: UiPrefs.locked("homeHeroHeight") || UiPrefs.values.homeHeroHeight >= UiPrefs.heroHeight(Infinity)
            onClicked: UiPrefs.set("homeHeroHeight", UiPrefs.heroHeight(UiPrefs.values.homeHeroHeight + 40))
        }
        TextButton {
            visible: section.key === "listen"
            disabled: UiPrefs.locked("listenLayout")
            text: Api.t(section.listed ? "layout_cards" : "layout_list")
            kind: "tonal"
            onClicked: UiPrefs.set("listenLayout", section.listed ? "cards" : "list")
        }
        IconButton {
            icon: "arrow_up"
            tip: Api.t("move_up")
            disabled: UiPrefs.locked(UiPrefs.homeOrderKey) || section.index === 0
            onClicked: UiPrefs.move(UiPrefs.homeOrderKey, UiPrefs.home, section.index, section.index - 1)
        }
        IconButton {
            icon: "arrow_down"
            tip: Api.t("move_down")
            disabled: UiPrefs.locked(UiPrefs.homeOrderKey) || section.index === UiPrefs.home.length - 1
            onClicked: UiPrefs.move(UiPrefs.homeOrderKey, UiPrefs.home, section.index, section.index + 1)
        }
        TextButton {
            text: Api.t(section.hidden ? "show_section" : "hide_section")
            disabled: UiPrefs.locked(UiPrefs.homeHiddenKey)
            kind: "text"
            onClicked: UiPrefs.show(UiPrefs.homeHiddenKey, section.key, section.hidden)
        }
    }

    Flow {
        id: chips
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: section.filters && !!section.library.chips.length
        spacing: Theme.spacing.small
        Repeater {
            model: chips.visible ? section.library.chips : []
            delegate: Chip {
                required property var modelData
                text: modelData.label
                selected: section.library.selected(modelData)
                onClicked: section.library.feed(modelData)
            }
        }
    }

    Loader {
        Layout.fillWidth: true
        active: section.visible && section.populated
        visible: active
        opacity: section.hidden ? 0.4 : 1
        sourceComponent: section.key === "hero" ? hero : section.key === "dial" ? dial
            : section.feed ? catalog : section.ranking || section.listed ? rows : carousel
    }
    Component {
        id: hero
        Item {
            implicitHeight: section.editing || UiPrefs.locked("homeHeroHeight") || UiPrefs.values.homeHeroHeight !== UiPrefs.builtin.homeHeroHeight
                ? banner.implicitHeight : Math.min(banner.implicitHeight, Math.max(168, section.page.height * 0.6))
            HomeHero {
                id: banner
                anchors.fill: parent
                anchors.leftMargin: Theme.spacing.extraLarge
                anchors.rightMargin: Theme.spacing.extraLarge
                album: section.library.lead
                editing: section.editing
            }
        }
    }
    Component {
        id: dial
        QuickDial { items: section.items; showHistory: !!section.library.recent.length }
    }
    Component {
        id: catalog
        ColumnLayout {
            spacing: Theme.spacing.normal
            Loading { Layout.alignment: Qt.AlignHCenter; visible: section.library.fetching }
            EmptyState {
                Layout.alignment: Qt.AlignHCenter
                visible: !!section.library.feedError
                title: section.library.feedError
                error: true
                actionLabel: Api.t("retry")
                onAction: section.library.feed()
            }
            CatalogShelves {
                model: section.items
                opacity: section.library.fetching ? 0.55 : 1
            }
        }
    }
    Component {
        id: carousel
        ColumnLayout {
            spacing: Theme.spacing.normal
            Shelf {
                id: shelf
                Layout.fillWidth: true
                title: section.entry?.label || ""
                lead: section.key === "jump"
                alwaysArrows: true
                positions: section.positions
                positionKey: section.key
                tileWidth: UiPrefs.tileWidth
                rowHeight: section.mix && section.library.mixError ? 0
                    : (lead ? tileWidth + Theme.spacing.extraLarge : tileWidth) + Theme.spacing.extraLarge * 2
                model: section.items
                actions: TextButton {
                    visible: section.mix
                    disabled: section.library.mixing
                    kind: "text"
                    text: Api.t("refresh")
                    onClicked: section.library.askMix(true)
                }
                delegate: HomeTile {
                    required property var modelData
                    required property int index
                    width: shelf.lead && index === 0 ? shelf.tileWidth + Theme.spacing.extraLarge : shelf.tileWidth
                    entry: modelData
                    radio: section.mix
                }
                waiting: section.mix && (!section.library.asked || section.library.mixing)
            }
            EmptyState {
                visible: section.mix && !!section.library.mixError
                Layout.alignment: Qt.AlignHCenter
                title: Api.t("for_you_failed")
                detail: section.library.mixError
                actionLabel: Api.t("retry")
                error: true
                onAction: section.library.askMix(true)
            }
        }
    }
    Component {
        id: rows
        ColumnLayout {
            spacing: Theme.spacing.normal
            AppText {
                Layout.leftMargin: Theme.spacing.extraLarge
                text: section.entry?.label || ""
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.title
                font.weight: Theme.weighted(Font.Bold, Theme.font.title)
            }
            GridLayout {
                id: rowsGrid
                Layout.leftMargin: Theme.spacing.extraLarge
                Layout.rightMargin: Theme.spacing.extraLarge
                Layout.fillWidth: true
                columns: Math.max(1, Math.min(section.ranking ? 2 : 3, Math.floor(width / (Theme.font.normal * 24))))
                columnSpacing: Theme.spacing.larger
                rowSpacing: Theme.material ? 2 : Theme.spacing.small
                uniformCellWidths: true
                Repeater {
                    id: rowsRepeater
                    model: section.items.slice(0, 8)
                    delegate: Rectangle {
                        id: row
                        required property int index
                        required property var modelData
                        readonly property int col: index % rowsGrid.columns
                        readonly property int rowIdx: Math.floor(index / rowsGrid.columns)
                        readonly property int colRows: Math.floor((rowsRepeater.count - 1 - col) / rowsGrid.columns) + 1
                        readonly property bool isFirst: rowIdx === 0
                        readonly property bool isLast: rowIdx === colRows - 1
                        readonly property real outerCorner: Theme.corner(20)
                        readonly property real innerCorner: Math.min(4, Theme.rounding.small)
                        Layout.fillWidth: true
                        implicitHeight: artist.visible ? artist.implicitHeight : album.implicitHeight + Theme.spacing.small
                        radius: Theme.rounding.normal
                        topLeftRadius: Theme.material ? (isFirst ? outerCorner : innerCorner) : radius
                        topRightRadius: topLeftRadius
                        bottomLeftRadius: Theme.material ? (isLast ? outerCorner : innerCorner) : radius
                        bottomRightRadius: bottomLeftRadius
                        color: Theme.material ? Theme.surfaceContainerHigh : (section.ranking ? Theme.surface : Theme.surfaceContainerLow)
                        AppText {
                            anchors.left: parent.left
                            anchors.leftMargin: Theme.material ? Theme.spacing.normal : 0
                            anchors.verticalCenter: parent.verticalCenter
                            visible: section.ranking
                            text: row.index + 1
                            color: Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.large
                            font.weight: Theme.weighted(Font.DemiBold, Theme.font.large)
                        }
                        Tile {
                            id: artist
                            anchors.fill: parent
                            anchors.leftMargin: Theme.spacing.extraLarge + (Theme.material ? Theme.spacing.small : 0)
                            anchors.rightMargin: Theme.material ? Theme.spacing.small : 0
                            visible: section.ranking
                            title: row.modelData.name || ""
                            subtitle: Api.t("home_plays", { count: row.modelData.count || 0 })
                            artwork: row.modelData.artwork || null
                            asRow: true
                            round: true
                            tintTitle: true
                            playing: Store.playingArtist(row.modelData.key)
                            playable: false
                            icon: "person"
                            onOpen: Nav.openArtist(row.modelData.key, title)
                            onMenu: (x, y) => Nav.menu(Nav.artistMenu(row.modelData), artist, x, y)
                        }
                        HomeTile {
                            id: album
                            anchors.fill: parent
                            anchors.leftMargin: Theme.spacing.small
                            anchors.rightMargin: Theme.material ? Theme.spacing.small : 0
                            visible: !section.ranking
                            entry: row.modelData
                            asRow: true
                        }
                    }
                }
            }
        }
    }
}
