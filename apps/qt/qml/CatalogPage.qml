import QtQuick
import QtQuick.Layouts

Item {
    id: page
    property alias contentY: body.contentY
    readonly property alias contentHeight: body.contentHeight
    readonly property alias scrollEdges: body.scrollEdges
    readonly property string barTitle: heading
    readonly property bool album: shownKind === "CATALOG_ITEM_ALBUM"
    readonly property bool split: album && !!detail && width >= Theme.albumSplitWidth
        && (Window.window?.height || height) >= Theme.albumSplitHeight
    readonly property real totalMs: album ? tracks.reduce((sum, track) => sum + (track.durationMs || 0), 0) : 0
    property string kind
    property string itemId
    property string title
    property var detail: null
    readonly property var tracks: detail?.tracks || []
    readonly property var shelves: detail?.shelves || []
    readonly property string heading: Store.marks["details:" + itemId]?.name || detail?.title || title
    readonly property string description: Store.marks["details:" + itemId]?.description ?? detail?.description ?? ""
    readonly property string shownKind: detail?.kind || kind
    readonly property bool artist: shownKind === "CATALOG_ITEM_ARTIST"
    readonly property bool playlist: shownKind === "CATALOG_ITEM_PLAYLIST"
    readonly property bool catalog: ["CATALOG_ITEM_PAGE", "CATALOG_ITEM_MOOD"].includes(kind)
    readonly property bool titleOnly: catalog && !["CATALOG_HEADER_ARTIST", "CATALOG_HEADER_DETAIL"].includes(detail?.header)
    readonly property var refs: Store.marked(detail?.actions || {})
    readonly property var songs: tracks.length || !artist ? tracks
        : (shelves.find(shelf => shelf.items?.some(item => item.track))?.items || []).filter(item => item.track).map(item => item.track)
    property var picked: null
    readonly property string showing: picked || itemId
    property int serial: 0
    property bool loading: false
    property string failure: ""
    property bool signIn: false
    property int paging: -2
    property int stalled: -2
    readonly property bool empty: !tracks.length && !shelves.some(shelf => shelf.items?.length)
    readonly property var playContext: !detail ? null
        : shownKind === "CATALOG_ITEM_ALBUM" ? { album: { id: detail.playbackId || itemId } }
        : playlist ? { playlist: { id: detail.playbackId || itemId } }
        : null

    Component.onCompleted: load()
    Connections {
        target: Store
        function onPagesRefreshed() { page.load(true) }
    }
    Connections {
        target: CatalogCache
        function onSourceChanged() {
            page.detail = null
            page.picked = null
            Qt.callLater(page.load)
        }
    }

    function load(refresh = false) {
        const mine = ++serial
        loading = true
        failure = ""
        signIn = false
        paging = stalled = -2
        const id = showing
        function ask(type) {
            CatalogCache.get(type, id, (reply, stale) => {
                if (!page || mine !== page.serial)
                    return
                page.detail = Object.assign({ kind: type, id }, reply)
                page.loading = !!stale
            }, error => {
                if (!page || mine !== page.serial)
                    return
                if (type === "CATALOG_ITEM_PLAYLIST" && error.code !== 16 && error.code !== 9) {
                    ask("CATALOG_ITEM_ALBUM")
                    return
                }
                page.loading = false
                page.failure = error.message || Api.t("library_read_failed")
                page.signIn = error.code === 16 || error.code === 9
            }, refresh, true)
        }
        ask(picked ? "CATALOG_ITEM_PAGE" : kind)
    }

    function selected(chip) { return picked === null ? !!chip.selected : picked === chip.id }

    function pick(chip) {
        picked = selected(chip) ? "" : chip.id
        load()
    }

    function more(index) {
        if (loading || paging !== -2 || !detail || failure)
            return
        const token = index < 0 ? detail.continuation : shelves[index]?.continuation
        if (!token)
            return
        const mine = serial
        paging = index
        stalled = -2
        Api.call("GetCatalogDetail", { kind: shownKind, id: showing, continuation: token }, reply => {
            if (!page || mine !== page.serial)
                return
            const next = Object.assign({}, page.detail)
            if (index < 0) {
                next.tracks = page.tracks.concat(reply.tracks || [])
                next.shelves = page.shelves.concat(reply.shelves || [])
                next.continuation = reply.continuation === token ? "" : reply.continuation
            } else {
                const addition = reply.shelves?.[0]
                const prior = page.shelves[index]
                next.shelves = page.shelves.slice()
                next.shelves[index] = Object.assign({}, prior, {
                    items: (prior.items || []).concat(addition?.items || []),
                    continuation: addition?.continuation === token ? "" : addition?.continuation
                })
            }
            page.detail = next
            CatalogCache.update(page.shownKind, page.showing, next)
            page.paging = -2
        }, () => {
            if (page && mine === page.serial) {
                page.stalled = index
                page.paging = -2
            }
        })
    }

    onContentYChanged: {
        if (contentY > 0 && contentY + height > contentHeight - UiPrefs.tileWidth * 2 && stalled === -2)
            page.more(detail?.continuation ? -1 : shelves.length - 1)
    }

    function play(shuffled = false) {
        if (catalog && detail.playbackId)
            Store.playCatalog({ kind: "CATALOG_ITEM_PLAYLIST", id: detail.playbackId })
        else if (playContext)
            Store.play(playContext, null, shuffled)
        else if (songs.length)
            Store.playTracks(songs, null, shuffled)
    }

    Hero {
        id: hero
        objectName: "catalogHero"
        viewportHeight: page.height - Nav.floatingInset
        stacked: page.split
        coverSize: page.album ? Theme.catalogCoverSize : implicitCoverSize
        coverMenu: () => options.entries
        enabled: !page.loading && !page.failure
        opacity: enabled ? 1 : 0.5
        openSubtitle: page.detail?.artistKey ? () => Nav.openArtist(page.detail.artistKey, page.detail.subtitle) : null
        artwork: page.detail ? page.detail.artwork || null : null
        round: page.artist || page.detail?.header === "CATALOG_HEADER_ARTIST"
        icon: page.kind === "CATALOG_ITEM_ARTIST" ? "person" : page.playlist ? "playlist" : "album"
        kicker: page.kind === "CATALOG_ITEM_ARTIST" ? Api.t("artist") : page.playlist ? Api.t("pinned_playlist") : page.shownKind === "CATALOG_ITEM_ALBUM" ? Api.t("album") : ""
        title: page.heading
        subtitle: page.detail ? page.detail.subtitle || page.detail.owner || "" : ""
        detail: page.detail ? Api.joined([page.detail.year, page.detail.monthlyListeners, page.detail.plays,
            page.album && page.tracks.length ? Api.t("showcase_song_count", { count:page.tracks.length }) : "",
            page.totalMs ? Api.clock(page.totalMs) : ""]) : ""

        Row {
            readonly property bool hasPlay: page.songs.length > 0 || (page.catalog && !!page.detail?.playbackId)
            readonly property bool hasShuffle: (page.songs.length > 0 && !page.detail?.shuffleRadio && !page.catalog) || !!(page.detail && page.detail.shuffleRadio)
            visible: hasPlay || hasShuffle
            spacing: Theme.material ? 2 : 10
            TextButton {
                visible: parent.hasPlay
                text: Api.t("play")
                icon: "play"
                kind: "filled"
                connected: Theme.material && parent.hasShuffle
                first: true
                onClicked: page.play()
            }
            TextButton {
                visible: page.songs.length > 0 && !page.detail?.shuffleRadio && !page.catalog
                text: Api.t("shuffle")
                icon: "shuffle"
                kind: "tonal"
                connected: Theme.material && parent.hasPlay
                last: true
                onClicked: page.play(true)
            }
            TextButton {
                visible: !!(page.detail && page.detail.shuffleRadio)
                text: Api.t("shuffle")
                icon: "shuffle"
                kind: Theme.material && parent.hasPlay ? "tonal" : "filled"
                connected: Theme.material && parent.hasPlay
                last: true
                onClicked: Store.play({ playlistRadio: { id: page.detail.shuffleRadio } })
            }
        }
        TextButton {
            visible: !!(page.detail && page.detail.mixRadio)
            text: Api.t("qt_mix")
            icon: "radio"
            kind: Theme.material ? "tonal" : "outlined"
            onClicked: Store.play({ playlistRadio: { id: page.detail.mixRadio } })
        }
        TextButton {
            visible: !!Store.capabilities.save && !!page.refs.saveRef && !page.playlist
            text: page.refs.saved ? Api.t("setting_saved") : Api.t("save")
            icon: page.refs.saved ? "check" : "add"
            kind: Theme.material ? "tonal" : "outlined"
            toggle: Theme.material
            checked: !!page.refs.saved
            onClicked: Store.saveItem(page.refs.saveRef, !page.refs.saved)
        }
        TextButton {
            visible: !!Store.capabilities.follow && !!page.refs.followRef
            text: page.refs.followed ? Api.t("catalog_following") : Api.t("catalog_follow")
            icon: "person"
            kind: Theme.material ? "tonal" : "outlined"
            toggle: Theme.material
            checked: !!page.refs.followed
            onClicked: Store.followArtist(page.refs.followRef, !page.refs.followed)
        }
        IconButton {
            id: options
            icon: "more"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("more_options")
            visible: entries.length > 0
            readonly property var entries: {
                if (!page.detail)
                    return []
                const list = Nav.catalogEntries(page.detail.actions).filter(entry => entry.icon !== "person"
                    && (page.playlist ? entry.icon !== "check" : !["add", "check"].includes(entry.icon)))
                if (page.detail.artistKey)
                    list.push({ label: Api.t("go_to_artist"), icon: "person", action: () => Nav.openArtist(page.detail.artistKey, page.detail.subtitle) })
                if (page.tracks.length > 0 && Store.canEditPlaylists)
                    list.push({ label: Api.t("add_to_playlist"), icon: "playlist_add", submenu: true, action: () => Nav.addToPlaylist(page.tracks) })
                if (page.tracks.length > 0 && Store.capabilities.downloads)
                    list.push({ label: Api.t("downloader_download"), icon: "download", action: () => Nav.download(page.tracks) })
                if (page.detail.webUrl)
                    list.push({ divider: true }, { label: Api.t("mac_copy_link"), icon: "link", action: () => Nav.copy(page.detail.webUrl, Api.t("qt_copied")) })
                if (page.playlist)
                    list.push(...Nav.catalogPlaylistMenu(page.detail))
                return list
            }
            onClicked: Nav.menu(entries, options, 0, options.height + 4)
        }
    }

    ScrollPage {
        id: artworkPane
        visible: page.split
        anchors.left: parent.left
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: Theme.catalogCoverSize + Theme.spacing.extraLarge * 2
        topPadding: !Nav.hasBar && Nav.depth > 1 ? Theme.spacing.extraLarge : 0
        LayoutItemProxy {
            target: hero
            Layout.fillWidth: true
            visible: page.split
        }
    }

    ScrollPage {
        id: body
        anchors.fill: parent
        anchors.leftMargin: page.split ? artworkPane.width : 0
        topPadding: page.split ? Theme.spacing.extraLarge : 0
        headerInset: pinned.visible ? pinned.height : 0
        LoadingHero { visible: page.loading && !page.detail; round: page.artist }

        AppText {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge + (Theme.material && !Store.materialTopBar && Nav.depth > 1 ? Theme.spacing.extraLarge * 2 : 0)
            Layout.topMargin: Theme.spacing.extraLarge
            visible: page.titleOnly && !!text
            text: page.heading
            color: Theme.m3onSurface
            font.pixelSize: Theme.material ? Theme.font.headline : Theme.font.title
            font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.Bold, Theme.material ? Theme.font.headline : Theme.font.title)
            elide: Text.ElideRight
        }

        LayoutItemProxy {
            id: header
            target: hero
            Layout.fillWidth: true
            visible: !page.split && !!page.detail && !page.titleOnly
        }

        AppText {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            visible: !page.artist && !!page.description
            text: page.description
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            wrapMode: Text.Wrap
            maximumLineCount: 4
            elide: Text.ElideRight
        }

        Flow {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            visible: chips.count > 0
            spacing: Theme.spacing.small
            Repeater {
                id: chips
                model: page.detail?.chips || []
                delegate: Chip {
                    required property var modelData
                    text: modelData.label
                    selected: page.selected(modelData)
                    onClicked: page.pick(modelData)
                }
            }
        }

        EmptyState {
            Layout.alignment: Qt.AlignHCenter
            Layout.topMargin: Theme.spacing.extraLarge
            visible: !page.loading && (!!page.failure || page.empty)
            title: page.failure ? Api.t("qt_error") : Api.t("catalog_page_empty")
            detail: page.failure
            icon: "explore"
            error: !!page.failure
            actionLabel: page.failure ? Api.t(page.signIn ? "library_sign_in" : "update_retry") : ""
            onAction: {
                if (page.signIn) {
                    SettingsIndex.open("sources")
                } else {
                    page.load(true)
                }
            }
        }

        TrackColumn {
            visible: page.tracks.length > 0
            tracks: page.tracks
            selectable: false
            enabled: !page.loading && !page.failure
            opacity: enabled ? 1 : 0.5
            context: page.playContext
            numbered: page.shownKind === "CATALOG_ITEM_ALBUM"
            showsAlbum: !numbered
        }

        CatalogShelves {
            model: page.shelves
            enabled: !page.loading && !page.failure
            opacity: enabled ? 1 : 0.5
            artistName: page.artist ? page.heading : ""
            pageable: true
            paging: page.paging
            stalled: page.stalled
            onTopUp: index => page.more(index)
        }

        TextButton {
            Layout.alignment: Qt.AlignHCenter
            visible: !!page.detail?.continuation && !page.loading && page.paging < 0
            text: page.stalled === -1 ? Api.t("discover_more_failed") + " · " + Api.t("update_retry")
                : Api.t(page.paging === -1 ? "discover_more_loading" : "discover_show_more")
            disabled: page.paging !== -2
            kind: Theme.material ? "tonal" : "text"
            onClicked: page.more(-1)
        }

        Rectangle {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            implicitHeight: about.implicitHeight + Theme.spacing.large * 2
            visible: page.artist && !!page.description
            color: Theme.surfaceContainer
            radius: Theme.material ? Theme.corner(28) : Theme.rounding.large
            ColumnLayout {
                id: about
                anchors.fill: parent
                anchors.margins: Theme.spacing.large
                spacing: Theme.spacing.small
                AppText {
                    text: Api.t("artist_about")
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.material ? Theme.font.title : Theme.font.normal
                    font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.Bold, Theme.material ? Theme.font.title : Theme.font.normal)
                }
                AppText { Layout.fillWidth: true; text: page.description; color: Theme.m3onSurfaceVariant; wrapMode: Text.Wrap }
            }
        }
    }

    readonly property var barPlay: artist && songs.length ? () => play() : null
    Rectangle {
        id: pinned
        parent: page
        z: 4
        width: page.width
        height: Theme.spacing.large * 3
        color: page.scrollEdges.headerTone
        visible: !page.scrollEdges.barInset && page.artist && page.contentY > header.y + header.height
        RowLayout {
            anchors.fill: parent
            anchors.margins: Theme.spacing.small
            anchors.leftMargin: Theme.spacing.extraLarge + (Theme.material && !Store.materialTopBar && Nav.depth > 1 ? Theme.spacing.extraLarge * 2 : 0)
            anchors.rightMargin: Theme.spacing.extraLarge
            spacing: Theme.spacing.normal
            Cover {
                Layout.preferredHeight: parent.height
                Layout.preferredWidth: parent.height
                artwork: page.detail?.artwork || null
                icon: "person"
                radius: width / 2
            }
            AppText { Layout.fillWidth: true; text: page.heading; color: Theme.m3onSurface; font.weight: Theme.weighted(Theme.material ? Font.Bold : Font.Normal, Theme.font.normal); elide: Text.ElideRight }
            IconButton { visible: page.songs.length > 0; icon: "play"; kind: Theme.material ? "filled" : "standard"; tip: Api.t("play"); onClicked: page.play() }
        }
    }
}
