import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Artist"
    width: 1100
    height: 750
    visible: true
    when: windowShown
    Component { id: artist; ArtistPage { anchors.fill: parent; artistKey: "a" } }
    readonly property var songs: [
        { key: "a", title: "First", album: "A", durationMs: 1200, trackNumber: 2, offline: true },
        { key: "b", title: "Second", album: "A", durationMs: 800, trackNumber: 1, cached: true },
        { key: "c", title: "Third", album: "B", durationMs: 900 }
    ]

    function last(name) {
        return Api.waiting.filter(item => item.name === name).pop()
    }
    function init() {
        UiPrefs.load([])
        Store.network = {}
        Store.activeSource = { id: "local" }
        Store.capabilities = { artistInfo: true }
        Api.waiting = []
    }
    Component { id: genre; GenrePage { anchors.fill: parent; genre: "Jazz" } }
    function test_multi_genre() {
        const page = createTemporaryObject(genre, test)
        last("GetGenres").done({ genres: ["Jazz", "Rock; Jazz / Soul", "Jazz fusion"] })
        compare(last("GetGenreTracks").request.genre, "Jazz")
        last("GetGenreTracks").done({ items: songs.slice(0, 1) })
        compare(last("GetGenreTracks").request.genre, "Rock; Jazz / Soul")
        last("GetGenreTracks").done({ items: songs.slice(1) })
        verify(page.loaded)
        compare(page.tracks, songs)
        const table = findChild(page, "genreTable")
        const header = findChild(page, "genreHeader")
        verify(!!table.selection)
        compare(table.rows.length, 3)
        waitForRendering(page)
        const selectAll = header.children[0].children[0]
        verify(selectAll.visible)
        selectAll.clicked()
        compare(table.selection.count, 3)
        selectAll.clicked()
        compare(table.selection.count, 0)
        Store.network = { offlineMode: "OFFLINE_MODE_REQUESTED" }
        compare(page.tracks.map(item => item.key), ["a", "b"])
        Store.network = {}
        table.press("durationMs")
        compare(page.tracks.map(item => item.key), ["b", "c", "a"])
        page.load()
        last("GetGenres").fail({ message: "Failed" })
        compare(page.failure, "Failed")
        page.load()
        last("GetGenres").done({ genres: [] })
        verify(page.loaded && !page.tracks.length && !page.failure)
    }

    function test_artist_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_artist(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(artist, test)
        verify(page.loading)
        last("GetArtist").done({ info: { name: "Band", albumCount: 2 } })
        last("GetArtistTracks").done({ items: songs, total: songs.length })
        last("GetAlbums").done({ albums: [{ id: "id", title: "A", year: 2001 }] })
        waitForRendering(page)
        compare(page.totalMs, 2900)
        const table = findChild(page, "artistTable")
        table.press("album")
        compare(page.tracks.map(item => item.key), ["b", "a", "c"])
        table.press("album")
        compare(page.tracks.map(item => item.key), ["c", "b", "a"])
        table.press("album")
        compare(page.tracks, songs)
        Store.network = { offlineMode: "OFFLINE_MODE_REQUESTED" }
        compare(page.tracks, songs.slice(0, 2))
        compare(page.totalMs, 2000)
        const sections = findChild(page, "artistSwitch")
        compare(sections.options.length, 2)
        sections.chosen("albums")
        compare(page.section, "albums")
        compare(page.fields, ["title", "year"])
        page.criterion("ALBUM_ORDER_FIELD_TITLE", false)
        compare(last("GetAlbums").request.query.sort.map(item => item.field), ["ALBUM_ORDER_FIELD_YEAR", "ALBUM_ORDER_FIELD_TITLE"])
        page.criterion("ALBUM_ORDER_FIELD_YEAR")
        compare(last("GetAlbums").request.query.sort, [{ field: "ALBUM_ORDER_FIELD_TITLE", descending: false }])
        last("GetArtistInfo").done({ about: { biography: "Biography" } })
        compare(sections.options.length, 3)
        sections.chosen("about")
        compare(page.section, "about")
        const other = createTemporaryObject(artist, test)
        compare(other.section, "albums")
        last("GetAlbums").fail({ message: "Failed" })
        compare(other.issue, "Failed")
        other.readAlbums()
        verify(other.reading)
        last("GetAlbums").done({ albums: [] })
        verify(other.empty && !other.issue && !other.reading)
    }

    function test_artist_tracks_stamp_and_similar_pref() {
        UiPrefs.set("similarArtists", false)
        Api.waiting = []
        const page = createTemporaryObject(artist, test)
        last("GetArtist").done({ info: { name: "Band", albumCount: 1 } })
        last("GetArtistTracks").done({ items: songs, total: songs.length })
        last("GetAlbums").done({ albums: [] })
        compare(Api.waiting.filter(item => item.name === "GetSimilarArtists").length, 0)

        Api.waiting = []
        Store.bump(["TABLE_TRACKS"])
        verify(!!last("GetArtistTracks"))
        compare(Api.waiting.filter(item => item.name === "GetSimilarArtists").length, 0)

        UiPrefs.set("similarArtists", true)
        verify(!!last("GetSimilarArtists"))
    }
}
