pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    readonly property var caps: Store.capabilities
    readonly property var pages: (caps.pages || []).filter(entry => entry.landing)
    readonly property bool librarySearch: !caps.searchFilters?.length
    readonly property string source: JSON.stringify([
        Store.sourceId,
        !!Store.activeSource?.authenticated,
        Store.activeSource?.state === "SOURCE_STATE_AUTH_EXPIRED",
        Store.activeSource?.detail || "",
        pages,
        librarySearch,
        caps.discover,
        caps.completePlayHistory
    ])
    readonly property int albums: Store.generation("TABLE_ALBUMS")
    property int serial: 0
    property int genreSerial: 0
    property var rows: null
    property var previews: []
    property var genres: null
    property var error: null
    property bool reading: false
    property bool readingGenres: false
    readonly property bool loading: reading || readingGenres || previews.some(row => row.waiting)
    readonly property bool signedOut: error?.code === 9 || previews.some(row => row.error?.code === 9)
    readonly property bool hasRows: !!(mixes.items.length || albumsBand.items.length || songs.items.length
        || previews.some(row => row.items.length))
    readonly property var failure: signedOut || loading || hasRows ? null : error || previews.find(row => row.error)?.error
    readonly property bool empty: !loading && !hasRows && !signedOut && !failure && !genres?.length

    onSourceChanged: Qt.callLater(follow)
    onAlbumsChanged: Qt.callLater(loadGenres)
    Connections {
        target: Store
        function onPagesRefreshed() { Qt.callLater(() => page.reload(true)) }
    }
    Component.onCompleted: Qt.callLater(follow)

    function follow() {
        rows = null
        ++genreSerial
        readingGenres = false
        genres = null
        previews = []
        contentY = originY
        reload()
    }

    function reload(force = false) {
        const token = ++serial
        reading = !!Store.activeSource
        error = null
        if (!reading)
            return
        if (force || genres === null)
            Qt.callLater(loadGenres)
        previews = pages.map((entry, index) => ({
            waiting: true, items: previews[index]?.items || [], error: null
        }))
        Api.call(force ? "RefreshDiscoverRows" : "GetDiscoverRows", {}, reply => {
            if (page.serial !== token) return
            page.rows = reply
            page.reading = false
        }, problem => {
            if (page.serial !== token) return
            page.error = problem.code === 12 ? null : problem
            page.rows = null
            page.reading = false
        })
        pages.forEach((entry, index) => {
            function finish(items, problem) {
                if (page.serial !== token) return
                const next = page.previews.slice()
                next[index] = { waiting: false, items, error: problem?.code === 12 ? null : problem }
                page.previews = next
            }
            CatalogCache.get("CATALOG_ITEM_PAGE", entry.id, reply => {
                const shelf = (reply.shelves || []).find(row => row.items?.length)
                finish(shelf?.items || [], null)
            }, problem => finish([], problem), force)
        })
    }

    function loadGenres() {
        const token = ++genreSerial
        readingGenres = librarySearch && !!Store.activeSource
        if (!readingGenres)
            return
        Api.all("GetAlbums", { query: {} }, reply => reply.albums || [], list => {
            if (page.genreSerial !== token) return
            const covers = new Map()
            for (const album of list)
                for (const genre of GenreColors.names(album.genre || ""))
                    if (!covers.get(genre))
                        covers.set(genre, album.artwork || null)
            page.genres = Array.from(covers.keys()).sort().map(name => ({ name, artwork: covers.get(name) }))
            page.readingGenres = false
        }, () => {
            if (page.genreSerial === token)
                page.readingGenres = false
        })
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        spacing: Theme.spacing.normal
        AppText {
            objectName: "discoverTitle"
            Layout.fillWidth: true
            Layout.minimumWidth: Math.min(implicitWidth, page.width / 2)
            text: Api.t("discover")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.display
            font.weight: Theme.material ? Font.ExtraBold : Font.Bold
            font.letterSpacing: Theme.material ? -0.5 : 0
            elide: Text.ElideRight
        }
        SearchTrigger {
            Layout.fillWidth: true
            Layout.maximumWidth: implicitWidth
            label: Api.t("discover_search_hint")
        }
        IconButton {
            id: refresh
            objectName: "discoverRefresh"
            disabled: page.loading || !Store.activeSource
            icon: "refresh"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("refresh_discover")
            onClicked: page.reload(true)
            RotationAnimation on rotation {
                running: page.loading && Theme.spatial
                from: 0
                to: 360
                duration: Theme.anim.extraLarge * 4
                loops: Animation.Infinite
                onStopped: refresh.rotation = 0
            }
        }
    }

    EmptyState {
        objectName: "discoverState"
        Layout.alignment: Qt.AlignHCenter
        Layout.maximumWidth: page.width - Theme.spacing.extraLarge * 2
        visible: page.signedOut || !!page.failure || page.empty
        title: page.signedOut ? Api.t("source_signed_out_discover", { source: Store.activeSource?.name || "" })
            : page.failure ? Api.t("discover_failed", { error: page.failure.message }) : Api.t("catalog_page_empty")
        icon: "explore"
        detail: page.empty ? Api.t("discover_search_hint") : ""
        error: !!page.failure
        actionLabel: page.signedOut ? Api.t("library_sign_in") : page.failure ? Api.t("retry") : ""
        onAction: {
            if (page.signedOut) {
                SettingsIndex.open("sources")
            } else {
                page.reload(true)
            }
        }
    }

    DiscoverBand {
        id: mixes
        visible: !page.signedOut && (cold || !!items.length)
        title: Api.t("discover_your_mixes")
        items: page.caps.discover && page.rows?.mixes || []
        waiting: !!page.caps.discover && page.reading
    }

    Repeater {
        model: page.signedOut || page.failure ? 0 : page.pages.length
        delegate: DiscoverBand {
            id: preview
            required property int index
            readonly property var entry: page.pages[index]
            readonly property var row: page.previews[index]
            title: Api.text(entry?.label) || ""
            items: row?.items || []
            waiting: !!row?.waiting
            failure: row?.error?.message || ""
            more: () => Nav.open("CatalogPage", { kind: "CATALOG_ITEM_PAGE", itemId: entry.id, title: preview.title })
            onRetry: page.reload(true)
        }
    }

    DiscoverBand {
        id: albumsBand
        visible: !page.signedOut && (cold || !!items.length)
        title: Api.t("discover_never_played")
        kind: "album"
        items: page.caps.completePlayHistory && page.rows?.neverPlayed || []
        waiting: !!page.caps.completePlayHistory && page.reading
    }
    DiscoverBand {
        id: songs
        visible: !page.signedOut && (cold || !!items.length)
        title: Api.t("discover_forgotten_favorites")
        kind: "radio"
        items: page.caps.completePlayHistory && page.rows?.forgottenFavorites || []
        waiting: !!page.caps.completePlayHistory && page.reading
    }

    ColumnLayout {
        visible: !!page.genres && !page.signedOut
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        spacing: Theme.spacing.normal
        AppText {
            text: Api.t("browse_genres")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Theme.material ? Font.ExtraBold : Font.Bold
        }
        AppText {
            Layout.fillWidth: true
            visible: !page.genres?.length
            text: Api.t("no_genres_found")
            color: Theme.m3onSurfaceVariant
            wrapMode: Text.Wrap
        }
        Flow {
            id: grid
            objectName: "discoverGenres"
            Layout.fillWidth: true
            spacing: Theme.spacing.normal
            readonly property int columns: Math.max(1, Math.floor((width + spacing) / (UiPrefs.tileWidth + spacing)))
            Repeater {
                model: page.genres || []
                delegate: GenreCard {
                    required property var modelData
                    genre: modelData.name
                    artwork: modelData.artwork
                    landscape: true
                    width: Math.floor((grid.width + grid.spacing) / grid.columns - grid.spacing)
                    height: Math.max(implicitHeight, Math.round(width * 9 / 16))
                }
            }
        }
    }
}
