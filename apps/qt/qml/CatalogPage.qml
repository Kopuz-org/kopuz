import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    topPadding: 0
    property string kind
    property string itemId
    property string title
    property var detail: null
    property var tracks: []
    property var shelves: []
    property string continuation: ""
    property bool loading: false

    Component.onCompleted: load("")

    function load(after) {
        if (loading)
            return
        loading = true
        const request = { kind: kind, id: itemId }
        if (after)
            request.continuation = after
        Api.call("GetCatalogDetail", request, reply => {
            page.loading = false
            if (after && after !== page.continuation)
                return
            if (!after)
                page.detail = reply
            page.tracks = after ? page.tracks.concat(reply.tracks || []) : reply.tracks || []
            page.shelves = after ? page.shelves.concat(reply.shelves || []) : reply.shelves || []
            page.continuation = reply.continuation || ""
        }, error => {
            page.loading = false
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    onContentYChanged: {
        if (continuation && !loading && contentY + height > contentHeight - 600)
            load(continuation)
    }

    readonly property var playContext: !detail ? null
        : kind === "CATALOG_ITEM_ALBUM" ? { album: { id: detail.playbackId || itemId } }
        : kind === "CATALOG_ITEM_PLAYLIST" ? { playlist: { id: detail.playbackId || itemId } }
        : null

    Hero {
        artwork: page.detail ? page.detail.artwork || null : null
        round: page.kind === "CATALOG_ITEM_ARTIST"
        icon: page.kind === "CATALOG_ITEM_ARTIST" ? "person" : page.kind === "CATALOG_ITEM_PLAYLIST" ? "playlist" : "album"
        kicker: page.kind === "CATALOG_ITEM_ARTIST" ? Api.t("artist") : page.kind === "CATALOG_ITEM_PLAYLIST" ? Api.t("pinned_playlist") : page.kind === "CATALOG_ITEM_ALBUM" ? Api.t("album") : ""
        title: page.detail ? page.detail.title : page.title
        subtitle: page.detail ? page.detail.subtitle || page.detail.owner || "" : ""
        detail: page.detail ? [page.detail.year || "", page.detail.monthlyListeners || "", page.detail.plays || ""].filter(part => !!part).join("  ·  ") : ""

        TextButton {
            visible: page.tracks.length > 0
            text: Api.t("play")
            icon: "play"
            onClicked: page.playContext ? Store.play(page.playContext) : Store.playTracks(page.tracks, 0)
        }
        TextButton {
            visible: page.tracks.length > 0
            text: Api.t("shuffle")
            icon: "shuffle"
            kind: "tonal"
            onClicked: page.playContext ? Store.play(page.playContext, null, true) : Store.playTracks(page.tracks, 0, true)
        }
        TextButton {
            visible: !!(page.detail && page.detail.shuffleRadio) && page.tracks.length === 0
            text: Api.t("shuffle")
            icon: "shuffle"
            onClicked: Store.play({ playlistRadio: { id: page.detail.shuffleRadio } })
        }
        TextButton {
            visible: !!(page.detail && page.detail.mixRadio)
            text: qsTr("Mix")
            icon: "radio"
            kind: "outlined"
            onClicked: Store.play({ playlistRadio: { id: page.detail.mixRadio } })
        }
        TextButton {
            readonly property var refs: page.detail ? Store.marked(page.detail.actions || {}) : ({})
            visible: !!Store.capabilities.save && !!refs.saveRef
            text: refs.saved ? Api.t("setting_saved") : Api.t("save")
            icon: refs.saved ? "check" : "add"
            kind: "outlined"
            onClicked: Store.saveItem(refs.saveRef, !refs.saved)
        }
        TextButton {
            readonly property var refs: page.detail ? Store.marked(page.detail.actions || {}) : ({})
            visible: !!Store.capabilities.follow && !!refs.followRef
            text: refs.followed ? Api.t("catalog_following") : Api.t("catalog_follow")
            icon: "person"
            kind: "outlined"
            onClicked: Store.followArtist(refs.followRef, !refs.followed)
        }
        IconButton {
            id: more
            icon: "more"
            tip: qsTr("More")
            visible: entries.length > 0
            readonly property var entries: {
                if (!page.detail)
                    return []
                const list = Nav.catalogEntries(page.detail.actions).filter(entry => entry.icon !== "check" && entry.icon !== "add" && entry.icon !== "person")
                if (page.detail.artistKey)
                    list.push({ label: qsTr("Go to Artist"), icon: "person", action: () => Nav.openArtist(page.detail.artistKey, page.detail.subtitle) })
                if (page.tracks.length > 0 && Store.canEditPlaylists)
                    list.push({ label: Api.t("add_to_playlist"), icon: "playlist_add", submenu: true, action: () => Nav.addToPlaylist(page.tracks) })
                if (page.tracks.length > 0 && Store.capabilities.downloads)
                    list.push({ label: Api.t("downloader_download"), icon: "download", action: () => Nav.download(page.tracks) })
                if (page.detail.webUrl)
                    list.push({ divider: true }, { label: qsTr("Copy Link"), icon: "link", action: () => Nav.copy(page.detail.webUrl, qsTr("Copied")) })
                return list
            }
            onClicked: Nav.menu(entries, more, 0, more.height + 4)
        }
    }

    AppText {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: !!(page.detail && page.detail.description)
        text: page.detail && page.detail.description || ""
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        wrapMode: Text.Wrap
        maximumLineCount: 4
        elide: Text.ElideRight
    }

    TrackColumn {
        visible: page.tracks.length > 0
        tracks: page.tracks
        context: page.playContext
        numbered: page.kind === "CATALOG_ITEM_ALBUM"
        showsAlbum: page.kind !== "CATALOG_ITEM_ALBUM"
    }

    CatalogShelves {
        model: page.shelves
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: page.loading
    }
}
