import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Detail"
    width: 1000
    height: 720
    visible: true
    when: windowShown
    readonly property var songs: [
        { key: "a", discNumber: 1, offline: true },
        { key: "b", discNumber: 2, cached: true },
        { key: "c", discNumber: 2 }
    ]
    Component { id: album; AlbumPage { anchors.fill: parent; albumId: "first" } }
    Component { id: genre; GenrePage { width: 720; height: 290; genre: "Electronic" } }
    Component { id: shortAlbum; AlbumPage { width: 720; height: 290; albumId: "short" } }
    Component { id: rip; RipDialog { tracks: test.songs } }
    Component { id: download; DownloadToggle { tracks: test.songs } }
    Component { id: playlist; PlaylistPage { anchors.fill: parent; playlistId: "mix" } }
    Component { id: list; TrackColumn { width: test.width; tracks: test.songs; context: ({ playlist: { id: "mix" } }) } }

    function init() {
        Store.playlists = [{ id: "mix", name: "My mix", trackKeys: [] }]
        Store.activeSource = { id: "source" }
        Store.capabilities = { sync: true, editTags: true, scanFolders: true }
        Store.queueContext = {}
        Store.network = {}
        Nav.trail = []
        Nav.depth = 1
        Api.waiting = []
    }

    SignalSpy { id: menus; target: Nav; signalName: "menuRequested" }

    function test_track_actions() {
        const song = { key: "a", title: "First" }
        Plugins.actions = [{ places: ["ACTION_PLACE_TRACK"], plugin: "one", id: "two", label: "Send" }]
        try {
            const library = Nav.trackMenu(song)
            verify(!library.some(item => item.destructive || item.icon === "play"))
            compare(library[library.length - 1].pluginId, "two")
            const queue = Nav.trackMenu(song, { jump: () => QueueState.jump(1) })
            compare(queue[0].icon, "play")
            verify(!queue.some(item => item.pluginId || item.destructive))
            const detail = Nav.trackMenu(song, { canDelete: true })
            verify(detail.some(item => item.destructive))
            const picked = Nav.tracksMenu([song, songs[1]])
            compare(picked[0].label, "First +1")
            verify(!picked.some(item => item.destructive))
        } finally {
            Plugins.actions = []
        }
    }

    function test_folder_destinations() {
        const mix = Store.playlists[0]
        const menu = () => Nav.playlistMenu(mix)
        const move = () => menu().find(item => item.label === Api.t("move_to_folder"))
        verify(!move())
        verify(!menu().some(item => item.label === Api.t("add_all_to_queue")))
        Store.capabilities = { folders: true }
        Store.playlistFolders = [{ id: "one", name: "One", playlistIds: ["mix"] }]
        try {
            menus.clear()
            move().action()
            const current = menus.signalArguments[0][0][0]
            verify(current.checked)
            current.action()
            compare(Api.waiting.length, 0)
            Store.playlistFolders = []
            move().action()
            verify(menus.signalArguments[1][0][0].disabled)
            compare(menus.signalArguments[1][0][1].icon, "add")
        } finally {
            Store.playlistFolders = []
        }
    }

    function test_album_data() {
        return [{ tag: "kopuz" }, { tag: "material" }]
    }
    function test_shortActions_data() { return test_album_data() }
    function test_shortActions(data) {
        Theme.forced = data.tag
        const record = createTemporaryObject(shortAlbum, test)
        record.album = { title: "Short Stories", artist: "Band", year: 2024 }
        record.allTracks = songs
        const style = createTemporaryObject(genre, test)
        style.loaded = true
        for (const [page, name] of [[record, "heroActions"], [style, "genreActions"]]) {
            const actions = findChild(page, name)
            waitForRendering(page)
            verify(actions.visible && actions.height > 0)
            const bottom = actions.mapToItem(page, 0, actions.height).y
            verify(bottom <= page.height - Theme.spacing.extraLarge, name + " bottom " + bottom)
        }
    }
    function test_album(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(album, test)
        const record = { title: "Record", artist: "Band", artistKey: "band" }
        Api.waiting.filter(item => item.name === "GetAlbum").pop().done({ album: record })
        Api.waiting.pop().done({ albums: ["first", "second"].map(id => Object.assign({ id }, record)).concat([Object.assign({ id: "third", year: 2000 }, record)]) })
        compare(page.albumIds, ["first", "second"])
        const calls = Api.waiting.filter(item => item.name === "GetAlbumTracks")
        calls[calls.length - 1].done({ items: songs.slice(1) })
        calls[calls.length - 2].done({ items: [songs[0]] })
        compare(page.tracks, songs)
        verify(page.loaded)
        verify(findChild(page, "heroCover").enabled)
        findChild(page, "artistLink").activated()
        compare(Nav.trail[0].properties.artistKey, "band")
        Store.network = { offlineMode: "OFFLINE_MODE_REQUESTED" }
        compare(page.tracks, songs.slice(0, 2))
        page.play(false)
        compare(Api.waiting.pop().request.context.tracks.keys, ["a", "b"])
        Store.activeSource = { worksOffline: true }
        compare(page.tracks, songs)
        Store.capabilities = { artists: "ARTIST_PRESENTATION_REMOTE", albums: "ALBUM_PRESENTATION_REMOTE" }
        verify(!findChild(page, "pickAll").visible)
        verify(!Nav.listFocus)
        Nav.openAlbum("remote", "Remote")
        Nav.openArtist("artist", "Artist")
        compare(Nav.trail.map(item => item.page), ["ArtistPage", "CatalogPage", "CatalogPage"])
    }

    function test_playlist_refresh() {
        Store.playlists = [{ id: "mix", name:"Mix", trackKeys: ["a"] }]
        const page = createTemporaryObject(playlist, test)
        const latest = () => Api.waiting.filter(item => item.name === "GetTracksByKeys").pop()
        const initial = latest()
        Store.downloads = new Set(["a"])
        const offline = latest()
        verify(offline !== initial)
        offline.done({ items: [songs[0]] })
        initial.done({ items: [] })
        compare(page.tracks.length, 1)
        verify(page.tracks[0].offline)
        Store.activeSource = { id: "another" }
        verify(latest() !== offline)
        Store.playlists = [{ id: "mix", name:"Mix", trackKeys: ["b"] }]
        compare(latest().request.keys, ["b"])
    }

    function test_batch_menu_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_batch_menu(data) {
        Theme.forced = data.tag
        Store.capabilities = { downloads: true }
        Store.favorites = {a:true}
        Store.downloads = new Set(["a"])
        let cleared = 0
        const options = () => Nav.tracksMenu([songs[0], songs[1], songs[0]], () => ++cleared)
        const action = label => options().find(item => item.label === label)
        verify(action("add_to_favorites") && !action("remove_from_favorites"))
        verify(!options().some(item => item.icon === "play"))
        verify(!action("remove_download"))
        action("download_offline").action()
        const download = Api.waiting.pop()
        compare(download.name, "StartDownloads")
        compare(download.request.keys, ["b"])
        download.done({})
        Store.favorites = {a:true,b:true}
        Store.downloads = new Set(["a","b"])
        verify(!action("add_to_favorites") && action("remove_from_favorites"))
        verify(!action("download_offline"))
        action("remove_download").action()
        compare(cleared, 2)
        const calls = Api.waiting.filter(item => item.name === "RemoveDownload")
        compare(calls.map(item => item.request.key), ["a","b"])
        Api.waiting = []
        calls[1].fail({message:"Busy"})
        calls[0].done({})
        compare(Api.waiting.filter(item => item.name === "GetDownloads").length, 1)
        compare(Store.notice, "Busy")
        Store.noticeAction.run()
        const retry = Api.waiting.pop()
        compare(retry.name, "RemoveDownload")
        compare(retry.request.key, "b")
        retry.done({})
        Store.capabilities = {}
        verify(!action("download_offline") && !action("remove_download"))
        Store.favorites = {}
    }

    function test_download() {
        Store.capabilities = { downloads: true }
        Store.downloads = new Set(["a"])
        const toggle = createTemporaryObject(download, test)
        toggle.clicked()
        const call = Api.waiting.pop()
        compare(call.name, "StartDownloads")
        compare(call.request.keys, ["b", "c"])
        call.done({})
        Api.waiting.filter(item => item.name === "GetDownloads").pop().done({ keys: ["a", "b", "c"] })
        verify(toggle.checked)
        toggle.clicked()
        compare(Api.waiting.slice(-3).map(item => item.request.key), ["a", "b", "c"])
    }

    function test_rip() {
        const dialog = createTemporaryObject(rip, test)
        dialog.output = "/tmp/music"
        dialog.start()
        const first = Api.waiting.pop()
        compare(first.name, "RipAudio")
        Store.handle({ jobFinished: { kind: "JOB_KIND_AUDIO_RIP", id: "1", ok: true } })
        first.done({ jobId: "1" })
        verify(!dialog.busy)
        compare(dialog.outcome, Api.t("cd_rip_finished"))
        dialog.start()
        Api.waiting.pop().done({ jobId: "2" })
        Store.handle({ jobProgress: { id: "2", total: 3, current: 1 } })
        compare(dialog.progress.current, 1)
        dialog.cancel()
        compare(Api.waiting.pop().request.id, "2")
        Store.handle({ jobFinished: { id: "2", ok: false } })
        compare(dialog.outcome, Api.t("cd_rip_cancelled"))
        verify(!dialog.busy)
        dialog.start()
        Api.waiting.pop().fail({ message: "Failed" })
        verify(dialog.failed)
        verify(!dialog.busy)
    }

    function test_playlist_data() { return test_album_data() }
    SignalSpy { id: confirmation; target: Nav; signalName: "promptRequested" }
    function test_playlist(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(playlist, test)
        verify(page.refreshed)
        page.load()
        compare(Api.waiting.filter(item => item.name === "RefreshPlaylist").length, 1)
        const column = createTemporaryObject(list, test)
        column.playAt(1)
        compare(Api.waiting.pop().name, "SetQueue")
        Store.queueContext = { playlist: { id: "mix" } }
        column.playAt(2)
        Api.waiting.pop().done({ items: column.tracks })
        compare(Api.waiting.pop().request.jumpPhysical.index, 2)
        column.playAt(2)
        Api.waiting.pop().done({ items: column.tracks.slice(1) })
        compare(Api.waiting.pop().request.startIndex, 2)
        Nav.open("PlaylistPage", { playlistId: "mix" })
        Nav.depth = 2
        const before = Api.waiting.length
        Nav.confirmPlaylistRemoval({ id: "mix", name: "Mix" })
        compare(Api.waiting.length, before)
        confirmation.signalArguments.pop()[0].done()
        compare(Api.waiting[before].name, "DeletePlaylist")
        Api.waiting.pop().done({})
        compare(Nav.trail.length, 0)
        compare(Nav.ahead.length, 0)
    }

    function test_playlist_table_select_all() {
        Store.playlists = [{ id: "mix", name: "Mix", trackKeys: ["a", "b"] }]
        const page = createTemporaryObject(playlist, test)
        Api.waiting.filter(item => item.name === "GetTracksByKeys").pop().done({ items: songs.slice(0, 2) })
        waitForRendering(page)
        const table = findChild(page, "playlistTable")
        const header = findChild(page, "playlistHeader")
        verify(!!table && !!table.selection)
        verify(header.visible)
        const selectAll = header.children[0].children[0]
        verify(selectAll.visible)
        verify(!table.selection.everything)
        selectAll.clicked()
        verify(table.selection.everything)
        compare(table.selection.count, 2)
        selectAll.clicked()
        compare(table.selection.count, 0)
    }
}
