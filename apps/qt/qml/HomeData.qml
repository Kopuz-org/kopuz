pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: data
    property bool active: true
    readonly property string source: JSON.stringify([Store.sourceId, Store.offlineReads, UiPrefs.catalog, firstPage])
    readonly property string firstPage: Store.capabilities.pages?.[0]?.id || ""
    readonly property int albumsGeneration: Store.generation("TABLE_ALBUMS")
    readonly property int recentsGeneration: Store.generation("TABLE_RECENTS")
    property bool dirtyFull: false
    property bool dirtyRecents: false
    property int serial: 0
    property int pending: 0
    property string failure
    readonly property bool loaded: serial > 0 && !pending
    property var albums: []
    property var recent: []
    property var artists: []
    property var added: []
    readonly property var releases: albums.filter(named).sort((a, b) => (b.year || 0) - (a.year || 0)).slice(0, 18)
    property string genre
    property var daemonDial: null
    property var samples: new Map()
    readonly property var listen: shuffled(albums.filter(named), "listen").slice(0, 10)
    readonly property var made: genre ? shuffled(albums.filter(album => album.genre === genre && named(album)), "genre").slice(0, 18) : []
    readonly property var lists: Store.playlists.filter(list => !Store.offlineReads
        || (list.trackKeys || []).some(key => Store.downloads.has(key))).slice().reverse().slice(0, 18)
    readonly property var byId: new Map(albums.map(album => [album.id, album]))
    readonly property var lead: {
        for (const track of recent) {
            if (!track.albumId) continue
            const album = byId.get(track.albumId)
            const title = album ? album.title : track.album
            if (known(title, "album"))
                return { id: track.albumId, title, artist: known(album?.artist, "artist") ? album.artist : track.artist,
                    artwork: album?.artwork || track.artwork || null }
        }
        // Catalog sources can have a synced library before they have local play history.
        if (UiPrefs.catalog || UiPrefs.values.heroImage)
            return added.find(named) || albums.find(named) || null
        return null
    }
    readonly property var jump: {
        const seen = new Set()
        const out = []
        for (const track of recent) {
            if (!track.title?.trim()) continue
            const album = byId.get(track.albumId)
            if (album) {
                if (seen.has(album.id) || !named(album)) continue
                seen.add(album.id)
                out.push(Object.assign({ via: track }, album))
            } else if (known(track.artist, "artist")) {
                out.push(track)
            }
            if (out.length === 18) break
        }
        return out
    }
    readonly property var played: recent.filter(track => track.title?.trim()).slice(0, 18)

    function known(value, kind) {
        return !!value?.trim() && value.trim().toLowerCase() !== "unknown " + kind
    }
    function named(album) { return known(album.title, "album") && known(album.artist, "artist") }
    function shuffled(list, group) {
        // Keep a visit's order stable when listening updates or more albums arrive.
        for (const album of list) {
            const id = group + album.id
            if (!samples.has(id)) samples.set(id, Math.random())
        }
        return list.sort((a, b) => samples.get(group + a.id) - samples.get(group + b.id))
    }
    function rank(tracks, counts, pictures) {
        const totals = new Map()
        for (const track of tracks) {
            const count = Number(counts[track.uid] || 0)
            const credit = track.credits?.[0]
            if (!credit?.key || count <= 0 || !known(track.artist, "artist")) continue
            if (!totals.has(credit.key))
                totals.set(credit.key, { key: credit.key, name: credit.name, count: 0 })
            totals.get(credit.key).count += count
        }
        const ranked = Array.from(totals.values()).sort((a, b) =>
            b.count - a.count || a.name.localeCompare(b.name) || a.key.localeCompare(b.key)).slice(0, 8)
        const artworkByKey = new Map(pictures.map(row => [row.key, row.artwork]))
        return ranked.map(artist => Object.assign(artist, { artwork: artworkByKey.get(artist.key) || null }))
    }

    property Timer refresh: Timer { interval: 800; onTriggered: data.flushDirty() }
    onAlbumsGenerationChanged: {
        dirtyFull = true
        if (active) refresh.restart()
    }
    onRecentsGenerationChanged: {
        dirtyRecents = true
        if (active) refresh.restart()
    }
    onActiveChanged: {
        if (active && (dirtyFull || dirtyRecents))
            Qt.callLater(flushDirty)
    }
    function flushDirty() {
        refresh.stop()
        const full = dirtyFull
        const recentsOnly = dirtyRecents && !full
        dirtyFull = false
        dirtyRecents = false
        if (full) read()
        else if (recentsOnly) readRecents()
    }
    onSourceChanged: Qt.callLater(start)
    Component.onCompleted: Qt.callLater(start)
    readonly property bool needAlbums: !UiPrefs.catalog
        || !UiPrefs.hidden.includes("jump") || !UiPrefs.hidden.includes("genre")
    readonly property bool needArtists: !UiPrefs.hidden.includes("artists")
    readonly property bool needGenre: !UiPrefs.hidden.includes("genre")
    property bool fetchedAlbums: false
    property bool fetchedArtists: false
    property bool fetchedGenre: false
    onNeedAlbumsChanged: if (needAlbums && !fetchedAlbums && serial > 0 && Store.activeSource) read()
    onNeedArtistsChanged: if (needArtists && !fetchedArtists && serial > 0 && Store.activeSource) read()
    onNeedGenreChanged: if (needGenre && !fetchedGenre && serial > 0 && Store.activeSource) readRecents()
    function start() {
        refresh.stop()
        dirtyFull = false
        dirtyRecents = false
        fetchedAlbums = fetchedArtists = fetchedGenre = false
        samples = new Map()
        albums = recent = artists = added = []
        daemonDial = null
        genre = ""
        resetMix()
        picked = null
        chips = catalog = []
        feedError = ""
        fetching = false
        ++feedSerial
        if (UiPrefs.catalog && !Store.offlineReads)
            feed()
        read()
    }

    function readRecents() {
        if (!Store.activeSource || serial === 0) return
        const token = serial
        Api.call("GetRecentTracks", { limit: 50 }, reply => {
            if (data && token === data.serial) data.recent = reply.items || []
        }, Api.diagnostic("GetRecentTracks"))
        if (needGenre) {
            fetchedGenre = true
            Api.call("GetTopGenre", {}, reply => {
                if (data && token === data.serial) data.genre = reply.genre || ""
            }, Api.diagnostic("GetTopGenre"))
        }
        if (dialVisible) readDial()
    }

    function read() {
        const token = ++serial
        failure = ""
        pending = 0
        if (!Store.activeSource) return
        const batch = { counts: null, tracks: null, pictures: null }
        function rankReady() {
            if (batch.counts && batch.tracks && batch.pictures)
                data.artists = data.rank(batch.tracks, batch.counts, batch.pictures)
        }
        function request(method, args, apply, collect = "") {
            ++data.pending
            function finish(result, error) {
                if (!data || token !== data.serial) return
                if (error && method === "GetAlbums")
                    data.failure = error.message || Api.t("library_read_failed")
                if (!error) apply(result)
                else if (collect === "artists") apply([])
                --data.pending
            }
            if (collect)
                Api.all(method, args, reply => reply[collect] || [],
                    result => finish(result), error => finish(null, error))
            else
                Api.call(method, args, reply => finish(reply), error => finish(null, error))
        }
        if (needAlbums) {
            fetchedAlbums = true
            request("GetAlbums", { query: {} }, items => data.albums = items, "albums")
        }
        request("GetRecentlyAddedAlbums", { limit: 18 }, reply => data.added = (reply.albums || []).filter(data.named).slice(0, 18))
        request("GetRecentTracks", { limit: 50 }, reply => data.recent = reply.items || [])
        if (needGenre) {
            fetchedGenre = true
            request("GetTopGenre", {}, reply => data.genre = reply.genre || "")
        }
        if (needArtists) {
            fetchedArtists = true
            request("GetTracks", { filter: { sort: "TRACK_SORT_PLAY_COUNT" }, page: { limit: 200 } }, reply => {
                batch.tracks = reply.items || []
                rankReady()
            })
            request("GetStats", {}, reply => {
                batch.counts = reply.listenCounts || {}
                rankReady()
            })
            request("GetArtists", { query: {} }, items => {
                batch.pictures = items
                rankReady()
            }, "artists")
        }
        if (dialVisible)
            request("GetQuickDial", { limit: 36 }, reply => data.daemonDial = reply.items || [])
    }

    readonly property bool dialVisible: !UiPrefs.hidden.includes("dial")
    onDialVisibleChanged: if (dialVisible && daemonDial === null && serial > 0 && Store.activeSource) readDial()
    function readDial() {
        const token = serial
        Api.call("GetQuickDial", { limit: 36 }, reply => {
            if (data && token === data.serial) data.daemonDial = reply.items || []
        }, Api.diagnostic("GetQuickDial"))
    }

    property int mixSerial: 0
    property var mix: []
    property string mixError
    property bool asked: false
    property bool mixing: false
    readonly property bool canMix: serial > 0 && !!Store.capabilities.trackRadio && !Store.offline
    readonly property bool showMix: canMix && (!asked || mixing || !!mix.length || !!mixError)
    onCanMixChanged: resetMix()
    function resetMix() {
        ++mixSerial
        mix = []
        mixError = ""
        mixing = asked = false
    }
    function askMix(force = false) {
        if (!canMix || mixing || (!force && asked)) return
        const token = ++mixSerial
        mixing = asked = true
        mixError = ""
        Api.call(force ? "RefreshForYou" : "GetForYou", {}, reply => {
            if (!data || token !== data.mixSerial) return
            data.mix = reply.mix?.items || []
            data.mixing = false
        }, error => {
            if (!data || token !== data.mixSerial) return
            data.mix = []
            data.mixError = error.message || Api.t("for_you_failed")
            data.mixing = false
        })
    }

    property int feedSerial: 0
    property var picked: null
    property var catalog: []
    property var chips: []
    property string feedError
    property bool fetching: false
    function selected(chip) { return picked === null ? !!chip.selected : picked === chip.id }
    function feed(chip) {
        const token = ++feedSerial
        if (chip) picked = selected(chip) ? "" : chip.id
        const id = picked || firstPage
        fetching = true
        feedError = ""
        function ready(reply) {
            if (!data || token !== data.feedSerial) return
            data.fetching = false
            data.catalog = reply.shelves || []
            if (!data.picked || reply.chips?.length)
                data.chips = reply.chips || []
        }
        function failed(error) {
            if (!data || token !== data.feedSerial) return
            data.fetching = false
            data.feedError = error.message || Api.t("library_read_failed")
        }
        if (id) CatalogCache.get("CATALOG_ITEM_PAGE", id, ready, failed)
        else Api.call("GetCatalog", {}, ready, failed)
    }
    function glyph(kind) {
        return /artist$/i.test(kind) ? "person" : /playlist$/i.test(kind) ? "playlist" : "album"
    }
    readonly property var dialItems: {
        const seen = new Set()
        const out = []
        function add(kind, key, item, icon, artwork = item.artwork) {
            if (seen.has(key) || out.length >= 36) return
            seen.add(key)
            out.push({ kind, item, icon, title: item.title, artwork: artwork || null, pinned: kind === "pin" })
        }
        const addAlbum = album => add("album", "a:" + album.id, album, "album")
        const addTrack = track => add("track", "t:" + track.key, track, "note")
        const addCatalog = entry => add("catalog", "c:" + entry.kind + ":" + entry.id, entry, glyph(entry.kind))
        for (const pin of Store.visiblePins) {
            const match = item => item.id === pin.id
            const source = pin.kind === "playlist" ? Store.playlists.find(match)
                : pin.kind === "album" ? byId.get(pin.id) || jump.find(match) || added.find(match)
                : pin.kind === "artist" ? artists.find(item => item.key === pin.id) : null
            add("pin", "p:" + pin.kind + ":" + pin.id, Object.assign({}, pin, { title: Store.pinLabel(pin) }), glyph(pin.kind), source?.artwork)
        }
        if (daemonDial !== null) {
            for (const entry of daemonDial) {
                if (entry.album) addAlbum(entry.album)
                else if (entry.track) addTrack(entry.track)
                else if (entry.catalog) addCatalog(entry.catalog)
            }
            return out
        }
        jump.filter(item => item.id).forEach(addAlbum)
        recent.filter(track => !track.albumId || !seen.has("a:" + track.albumId)).forEach(addTrack)
        for (const entry of catalog[0]?.items || []) addCatalog(entry)
        added.forEach(addAlbum)
        return out
    }
}
