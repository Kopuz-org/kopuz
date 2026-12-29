import QtQuick

Flow {
    id: bar
    spacing: Theme.spacing.small
    readonly property var filters: Nav.libraryFilters
    readonly property bool tracks: ["songs", "favorites"].includes(Nav.libraryTab)
    readonly property bool albums: tracks || Nav.libraryTab === "albums"
    readonly property string search: filters.search || ""
    function forTab(tab, source = filters) {
        const tracksTab = ["songs", "favorites"].includes(tab)
        const albumsTab = tracksTab || tab === "albums"
        const kept = {}
        if (source.search) kept.search = source.search
        if (albumsTab) {
            if (source.genre) kept.genre = source.genre
            if (source.decade !== undefined) kept.decade = source.decade
        }
        if (tracksTab) {
            if (tab === "songs" && source.favorite) kept.favorite = source.favorite
            if (source.downloaded) kept.downloaded = source.downloaded
            if (source.folder) kept.folder = source.folder
        }
        return kept
    }
    readonly property bool narrowed: Object.keys(forTab(Nav.libraryTab)).length > 0
    readonly property var common: {
        const query = search ? { search } : {}
        if (filters.genre)
            query.genre = filters.genre
        if (filters.decade !== undefined) {
            query.yearFrom = filters.decade
            query.yearTo = filters.decade + 9
        }
        return query
    }
    readonly property var trackFilter: {
        const query = Object.assign({}, common)
        if (Nav.libraryTab === "favorites" || filters.favorite)
            query.favorite = true
        if (filters.downloaded)
            query.downloaded = true
        return query
    }
    property var genres: []
    property var decades: []
    property var counts: ({})
    property int revision: 0
    readonly property string sourceId: Store.activeSource ? Store.activeSource.id || "" : ""
    readonly property int stamp: Store.generation("TABLE_TRACKS") + Store.generation("TABLE_ALBUMS") + Store.generation("TABLE_ARTISTS")
    onStampChanged: reload.restart()
    onSourceIdChanged: reload.restart()
    Component.onCompleted: reload.restart()
    Timer {
        id: reload
        interval: 0
        onTriggered: bar.load()
    }

    function load() {
        const mine = ++revision
        counts = {}
        genres = []
        decades = []
        const page = { limit: 1 }
        for (const [tab, method] of [["songs", "GetTracks"], ["albums", "GetAlbums"], ["artists", "GetArtists"]]) {
            Api.call(method, { page }, reply => {
                if (!bar || mine !== bar.revision)
                    return
                bar.counts = Object.assign({}, bar.counts, { [tab]: reply.total || 0 })
                if (tab === "songs" && !reply.total && !Store.capabilities.scanFolders && Nav.libraryTab !== "favorites")
                    Store.syncOnce("JOB_KIND_LIBRARY_SYNC")
            }, Api.diagnostic(method))
        }
        Api.call("GetGenres", {}, reply => {
            if (bar && mine === bar.revision)
                bar.genres = reply.genres || []
        }, Api.diagnostic("GetGenres"))
        const ends = []
        for (const descending of [false, true]) {
            const query = { yearFrom: 1, sort: [{ field: "ALBUM_ORDER_FIELD_YEAR", descending }] }
            Api.call("GetAlbums", { query, page }, reply => {
                if (!bar || mine !== bar.revision || !reply.albums?.length)
                    return
                ends[Number(descending)] = reply.albums[0].year
                if (ends[0] && ends[1]) {
                    const options = []
                    for (let year = Math.floor(ends[0] / 10) * 10; year <= Math.min(ends[1], 9999); year += 10)
                        options.push(year)
                    bar.decades = options
                }
            }, Api.diagnostic("GetAlbums"))
        }
    }

    function update(key, value, push = true) {
        const next = Object.assign({}, filters)
        if (value === undefined || value === false || value === "")
            delete next[key]
        else
            next[key] = value
        if (JSON.stringify(filters) !== JSON.stringify(next))
            Nav.libraryView(Nav.libraryTab, next, push)
    }
    function clear() {
        delay.stop()
        field.text = ""
        Nav.libraryView(Nav.libraryTab, {})
    }
    function title(key, value) {
        if (key === "folder")
            return value.split(/[\\/]/).filter(Boolean).pop() || value
        if (key === "decade")
            return value + "–" + (value + 9)
        return value
    }
    function options(key, values) {
        return [undefined].concat(values).map(value => ({
            label: value === undefined ? Api.t("library_chip_any") : title(key, value),
            checked: filters[key] === value,
            action: () => update(key, value)
        }))
    }

    Connections {
        target: Nav
        function onFocusLibraryFilter() {
            if (bar.visible)
                field.focusInput()
        }
    }
    Timer {
        id: delay
        interval: 180
        onTriggered: bar.update("search", field.text.trim(), false)
    }
    onSearchChanged: if (field.text.trim() !== search) field.text = search
    SearchBar {
        id: field
        objectName: "libraryFilter"
        width: Math.min(implicitWidth, bar.width)
        placeholder: Api.t("library_filter_placeholder")
        onTextChanged: if (text.trim() !== bar.search) delay.restart()
    }
    Chip {
        rowHeight: field.height
        visible: Nav.libraryTab === "songs"
        selected: !!bar.filters.favorite
        icon: Theme.material ? "favorite" : ""
        text: Api.t("favorites")
        onClicked: bar.update("favorite", !selected)
    }
    Chip {
        rowHeight: field.height
        visible: bar.tracks && (!!Store.capabilities.downloads || selected)
        selected: !!bar.filters.downloaded
        icon: Theme.material ? "download" : ""
        text: Api.t("library_chip_downloaded")
        onClicked: bar.update("downloaded", !selected)
    }
    Repeater {
        model: [
            { key: "genre", label: Api.t("genre"), values: bar.genres, allowed: bar.albums },
            { key: "decade", label: Api.t("library_chip_years"), values: bar.decades, allowed: bar.albums },
            { key: "folder", label: Api.t("library_chip_folder"), values: Store.capabilities.scanFolders ? Store.scanRoots : [], allowed: bar.tracks }
        ]
        delegate: Chip {
            id: chip
            rowHeight: field.height
            required property var modelData
            readonly property var value: bar.filters[modelData.key]
            visible: modelData.allowed && (selected || modelData.values.length > 0)
            selected: value !== undefined
            text: selected ? bar.title(modelData.key, value) : modelData.label
            icon: "expand_more"
            onClicked: Nav.menu(bar.options(modelData.key, modelData.values), chip, 0, height)
        }
    }
    Item {
        visible: bar.narrowed
        implicitWidth: reset.implicitWidth
        implicitHeight: field.height
        TextButton {
            id: reset
            anchors.verticalCenter: parent.verticalCenter
            kind: "text"
            text: Api.t("clear")
            onClicked: bar.clear()
        }
    }
}
