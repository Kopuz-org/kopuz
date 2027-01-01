import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    property var results: null
    property bool loading: false
    property int serial: 0
    property var suggestions: []
    property string failure: ""
    property bool signIn: false
    property string filter: ""
    property string continuation: ""
    property bool paging: false
    property bool stalled: false
    property bool initializing: false
    property bool deferred: false
    property var genres: []
    property var added: []
    property alias text: bar.text
    readonly property string query: bar.text.trim()
    readonly property string source: Store.activeSource?.id || ""
    readonly property var filters: Store.capabilities.searchFilters || []
    readonly property bool filtered: filters.length > 0 && filters[0].id !== filter
    readonly property var tracks: results?.tracks || []
    readonly property var albums: results?.albums || []
    readonly property var shelves: results?.shelves || []
    readonly property var recent: UiPrefs.values.history ? UiPrefs.values.recentActions
        .filter(key => typeof key === "string" && key.startsWith("q:")).map(key => key.slice(2)) : []
    // What the results answer, so typing on does not reorder them.
    property string searched
    readonly property var artists: {
        const found = new Map()
        function add(key, name) {
            if (key && name?.trim() && !found.has(key))
                found.set(key, { key, name: name.trim() })
        }
        for (const track of tracks) {
            const credit = track.credits?.[0]
            if (credit)
                add(credit.key, credit.name)
        }
        for (const album of albums)
            add(album.artistKey, album.artist)
        const all = Array.from(found.values())
        const typed = searched.toLowerCase()
        const matches = artist => artist.name.toLowerCase().includes(typed)
        return all.filter(matches).concat(all.filter(artist => !matches(artist))).slice(0, 16)
    }

    Component.onCompleted: {
        initializing = true
        bar.text = Nav.query
        initializing = false
        if (Theme.material && !Store.materialTopBar)
            bar.focusInput()
        reset()
    }
    onSourceChanged: Qt.callLater(reset)
    onFiltersChanged: {
        if (query && !filters.some(item => item.id === filter))
            delay.restart()
    }
    function reset() {
        filter = ""
        results = null
        suggestions = []
        genres = []
        added = []
        const current = source
        Api.call("GetGenres", {}, reply => {
            if (page && page.source === current)
                page.genres = reply.genres || []
        }, Api.diagnostic("GetGenres"))
        Api.call("GetRecentlyAddedAlbums", { limit: 16 }, reply => {
            if (page && page.source === current)
                page.added = reply.albums || []
        }, Api.diagnostic("GetRecentlyAddedAlbums"))
        run()
    }
    Connections {
        target: Store
        function onPagesRefreshed() { page.query ? page.run() : page.reset() }
    }
    Connections {
        target: Nav
        function onQueryChanged() {
            if (page.visible && bar.text !== Nav.query)
                bar.text = Nav.query
        }
    }
    onVisibleChanged: {
        if (visible && bar.text !== Nav.query) bar.text = Nav.query
        else if (visible && deferred) delay.restart()
        else if (!visible) {
            delay.stop()
            suggestDelay.stop()
        }
    }
    Timer { id: delay; interval: 300; onTriggered: page.run() }
    Timer {
        id: suggestDelay
        interval: 150
        onTriggered: {
            const query = page.query
            const source = page.source
            if (!query)
                return
            Api.call("GetSearchSuggestions", { query }, reply => {
                if (page && page.query === query && page.source === source)
                    page.suggestions = (reply.suggestions || []).filter(item => (item.text || "").toLowerCase() !== query.toLowerCase() || item.item).slice(0, 8)
            }, Api.diagnostic("GetSearchSuggestions"))
        }
    }

    function choose(value) {
        if (value !== filter && filters.some(item => item.id === value)) {
            filter = value
            run()
        }
    }
    function search(value) {
        initializing = true
        bar.text = value
        initializing = false
        suggestDelay.stop()
        suggestions = []
        run()
    }
    function run() {
        delay.stop()
        deferred = false
        if (visible) Nav.query = query
        const mine = ++serial
        contentY = 0
        failure = ""
        signIn = false
        continuation = ""
        paging = false
        stalled = false
        loading = !!query
        if (!query) {
            results = null
            return
        }
        if (!filters.some(item => item.id === filter))
            filter = filters[0]?.id || ""
        const request = filter ? { query, filter } : { query }
        Api.call("Search", request, reply => {
            if (!page || mine !== page.serial)
                return
            page.searched = request.query
            page.results = reply
            page.continuation = reply.continuation || ""
            page.loading = false
            Qt.callLater(page.moreIfNeeded)
        }, error => {
            if (!page || mine !== page.serial)
                return
            page.results = null
            page.failure = error.message || Api.t("library_read_failed")
            page.signIn = error.code === 16 || error.code === 9
            page.loading = false
        })
    }

    onContentYChanged: moreIfNeeded()
    function moreIfNeeded() {
        if (!stalled && contentY + height * 1.5 >= contentHeight)
            more()
    }
    function more() {
        if (!continuation || loading || paging)
            return
        paging = true
        stalled = false
        const mine = serial
        const request = { query, continuation }
        if (filter)
            request.filter = filter
        Api.call("Search", request, reply => {
            if (!page || mine !== page.serial)
                return
            const rows = page.shelves.slice()
            const more = (reply.shelves || []).slice()
            if (rows.length && more.length) {
                const last = rows.pop()
                rows.push(Object.assign({}, last, { items: (last.items || []).concat(more.shift().items || []) }))
            }
            page.results = Object.assign({}, page.results, { shelves: rows.concat(more) })
            page.continuation = reply.continuation !== request.continuation ? reply.continuation || "" : ""
            page.paging = false
        }, () => {
            if (page && mine === page.serial) {
                page.stalled = true
                page.paging = false
            }
        })
    }

    ColumnLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        spacing: Theme.spacing.larger
        RowLayout {
            Layout.fillWidth: true
            AppText {
                color: Theme.m3onSurface
                text: page.query ? Api.t("discover_results_for", { query: page.query }) : Api.t("search")
                font.pixelSize: Theme.font.headline
                font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.Bold, Theme.font.headline)
                Layout.fillWidth: true
                elide: Text.ElideRight
            }
            Loading { visible: page.loading && !!page.results }
            TextButton {
                visible: !!page.query && Theme.material
                kind: "tonal"
                text: Api.t("discover_clear_search")
                icon: "close"
                onClicked: page.search("")
            }
            Chip {
                visible: !!page.query && !Theme.material
                text: Api.t("discover_clear_search")
                icon: "close"
                onClicked: page.search("")
            }
        }
        SearchBar {
            id: bar
            objectName: "searchField"
            Layout.fillWidth: true
            placeholder: Api.t("discover_search_hint")
            onTextChanged: {
                if (page.initializing)
                    return
                ++page.serial
                page.suggestions = []
                if (!page.query) page.results = null
                page.loading = !!page.query
                page.deferred = !!page.query
                delay.restart()
                suggestDelay.restart()
            }
            onAccepted: page.run()
        }
        Flow {
            Layout.fillWidth: true
            visible: page.suggestions.length > 0
            spacing: Theme.spacing.small
            Repeater {
                model: page.suggestions
                delegate: Chip {
                    required property var modelData
                    text: modelData.item ? modelData.item.title : modelData.text
                    icon: modelData.fromHistory ? "history" : modelData.item ? "open_new" : "search"
                    onClicked: modelData.item ? Nav.openItem(modelData.item) : page.search(modelData.text)
                }
            }
        }
        Row {
            visible: !!page.query && Theme.material && page.filters.length >= 2 && page.filters.length <= 5
            spacing: 2
            Repeater {
                model: parent.visible ? page.filters : []
                delegate: TextButton {
                    required property var modelData
                    required property int index
                    connected: true
                    first: index === 0
                    last: index === page.filters.length - 1
                    toggle: true
                    checked: page.filter === modelData.id
                    kind: "tonal"
                    text: Api.text(modelData.label)
                    onClicked: page.choose(modelData.id)
                }
            }
        }
        Flow {
            Layout.fillWidth: true
            visible: !!page.query && page.filters.length > 0 && !(Theme.material && page.filters.length >= 2 && page.filters.length <= 5)
            spacing: Theme.spacing.small
            Repeater {
                model: parent.visible ? page.filters : []
                delegate: Chip {
                    required property var modelData
                    text: Api.text(modelData.label)
                    selected: page.filter === modelData.id
                    onClicked: page.choose(modelData.id)
                }
            }
        }
        AppText {
            visible: !!page.results?.correction
            text: Api.t("search_showing_results_for", { query: page.results?.correction || "" })
            color: Theme.m3onSurfaceVariant
        }
    }

    Repeater {
        model: page.query ? [] : [
            { title: Api.t("palette_recent_searches"), items: page.recent, recent: true },
            { title: Api.t("genres"), items: page.genres, recent: false }
        ]
        delegate: ColumnLayout {
            id: group
            required property var modelData
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            visible: modelData.items.length > 0
            AppText { color: Theme.m3onSurface; text: group.modelData.title; font.pixelSize: Theme.font.title; font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.Bold, Theme.font.title)}
            Flow {
                Layout.fillWidth: true
                spacing: Theme.spacing.small
                Repeater {
                    model: group.modelData.items
                    delegate: Chip {
                        required property string modelData
                        text: modelData
                        icon: group.modelData.recent ? "history" : ""
                        onClicked: group.modelData.recent ? page.search(modelData) : Nav.open("GenrePage", { genre: modelData })
                    }
                }
            }
        }
    }
    Shelf {
        Layout.fillWidth: true
        visible: !page.query && page.added.length > 0
        title: Api.t("recently_added")
        model: page.added
        delegate: AlbumTile {}
    }

    Loading { Layout.alignment: Qt.AlignHCenter; visible: page.loading && !page.results && !page.filters.length }
    LoadingBands { visible: page.loading && !page.results && !!page.filters.length }
    ColumnLayout {
        objectName: "results"
        Layout.fillWidth: true
        spacing: Theme.spacing.extraLarge
        visible: !!page.results
        enabled: !page.loading
        opacity: enabled ? 1 : 0.45
        Shelf {
            Layout.fillWidth: true
            visible: page.albums.length > 0
            title: Api.t("albums")
            model: page.albums.slice(0, 16)
            delegate: AlbumTile {}
        }
        Shelf {
            Layout.fillWidth: true
            visible: page.artists.length > 0
            title: Api.t("artists")
            model: page.artists
            delegate: Tile {
                id: artist
                required property var modelData
                title: modelData.name
                round: true
                icon: "person"
                playing: Store.playingArtist(modelData.key)
                onOpen: Nav.openArtist(modelData.key, modelData.name)
                onPlay: Store.play({ artistKey: modelData.key })
                onMenu: (x, y) => Nav.menu(Nav.artistMenu(modelData), artist, x, y)
            }
        }
        ColumnLayout {
            Layout.fillWidth: true
            visible: page.tracks.length > 0
            AppText {
                color: Theme.m3onSurface
                Layout.leftMargin: Theme.spacing.extraLarge
                text: Api.t("tracks")
                font.pixelSize: Theme.font.title
                font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.Bold, Theme.font.title)
            }
            TrackColumn {
                tracks: page.tracks
                primaryList: true
                searchRadio: !!Store.capabilities.searchRadio
            }
        }
        CatalogShelves {
            model: page.shelves
            searching: true
            filtered: page.filtered
            onShowFilter: value => page.choose(value)
        }
    }
    TextButton {
        Layout.alignment: Qt.AlignHCenter
        visible: page.paging || page.stalled || !!page.continuation
        kind: Theme.material ? "tonal" : "text"
        text: page.paging ? Api.t("discover_more_loading") : page.stalled ? Api.t("discover_more_failed") + " · " + Api.t("update_retry") : Api.t("discover_show_more")
        disabled: page.paging
        onClicked: page.more()
    }
    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        visible: !!page.query && !page.loading && (!!page.failure || (!!page.results && !page.tracks.length
            && !page.albums.length && !page.shelves.some(shelf => shelf.items?.length)))
        icon: "search"
        error: !!page.failure
        title: page.failure ? Api.t("qt_error") : Api.t("no_results_found", { query: page.query })
        detail: page.failure
        actionLabel: page.failure ? Api.t(page.signIn ? "library_sign_in" : "update_retry") : ""
        onAction: {
            if (page.signIn) {
                SettingsIndex.open("sources")
            } else {
                page.run()
            }
        }
    }
}
