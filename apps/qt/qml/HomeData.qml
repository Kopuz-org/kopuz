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
        return ranked.map(artist => Object.assign(artist, { artwork: pictures.find(row => row.key === artist.key)?.artwork || null }))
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
    function start() {
        refresh.stop()
        dirtyFull = false
        dirtyRecents = false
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
        Api.call("GetTopGenre", {}, reply => {
            if (data && token === data.serial) data.genre = reply.genre || ""
        }, Api.diagnostic("GetTopGenre"))
        if (!UiPrefs.hidden.includes("dial")) {
            Api.call("GetQuickDial", { limit: 36 }, reply => {
                if (data && token === data.serial) data.daemonDial = reply.items || []
            }, Api.diagnostic("GetQuickDial"))
        }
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
                Api.all(method, args, reply => ({ items: reply[collect] || [], total: reply.total || 0 }),
                    result => finish(result), error => finish(null, error))
            else
                Api.call(method, args, reply => finish(reply), error => finish(null, error))
        }
        request("GetAlbums", { query: {} }, items => data.albums = items, "albums")
        request("GetRecentlyAddedAlbums", { limit: 18 }, reply => data.added = (reply.albums || []).filter(data.named).slice(0, 18))
        request("GetRecentTracks", { limit: 50 }, reply => data.recent = reply.items || [])
        request("GetTopGenre", {}, reply => data.genre = reply.genre || "")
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
        if (!UiPrefs.hidden.includes("dial"))
            request("GetQuickDial", { limit: 36 }, reply => data.daemonDial = reply.items || [])
    }

    readonly property bool dialVisible: !UiPrefs.hidden.includes("dial")
    onDialVisibleChanged: if (dialVisible && daemonDial === null && serial > 0 && Store.activeSource) {
        const token = serial
        Api.call("GetQuickDial", { limit: 36 }, reply => {
            if (data && token === data.serial) data.daemonDial = reply.items || []
        })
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
    readonly property var dialItems: {
        const out = []
        const seen = {}
        const add = (key, entry) => {
            if (!key || seen[key] || out.length >= 36)
                return
            seen[key] = true
            out.push(entry)
        }
        for (const pin of Store.pins || []) {
            let artwork = null
            if (pin.kind === "playlist") {
                const pl = (Store.playlists || []).find(item => item.id === pin.id)
                artwork = pl ? pl.artwork || null : null
            } else if (pin.kind === "album") {
                const al = byId.get(pin.id) || jump.find(item => item.id === pin.id) || added.find(item => item.id === pin.id)
                artwork = al ? al.artwork || null : null
            } else if (pin.kind === "artist") {
                const ar = artists.find(item => item.key === pin.id)
                artwork = ar ? ar.artwork || null : null
            }
            add("p:" + pin.kind + ":" + pin.id, {
                kind: "pin",
                title: pin.title,
                artwork: artwork,
                icon: pin.kind === "artist" ? "person" : pin.kind === "playlist" ? "playlist" : "album",
                pinned: true,
                item: pin
            })
        }
        if (daemonDial !== null) {
            for (const entry of daemonDial) {
                if (entry.album) {
                    add("a:" + entry.album.id, {
                        kind: "album",
                        title: entry.album.title,
                        artwork: entry.album.artwork || null,
                        icon: "album",
                        pinned: false,
                        item: entry.album
                    })
                } else if (entry.track) {
                    add("t:" + entry.track.key, {
                        kind: "track",
                        title: entry.track.title,
                        artwork: entry.track.artwork || null,
                        icon: "note",
                        pinned: false,
                        item: entry.track
                    })
                } else if (entry.catalog) {
                    const c = entry.catalog
                    add("c:" + c.kind + ":" + c.id, {
                        kind: "catalog",
                        title: c.title,
                        artwork: c.artwork || null,
                        icon: c.kind === "CATALOG_ITEM_ARTIST" ? "person" : c.kind === "CATALOG_ITEM_PLAYLIST" ? "playlist" : "album",
                        pinned: false,
                        item: c
                    })
                }
            }
            return out
        }
        for (const album of jump) {
            if (!album.id) continue
            add("a:" + album.id, {
                kind: "album",
                title: album.title,
                artwork: album.artwork || null,
                icon: "album",
                pinned: false,
                item: album
            })
        }
        for (const track of recent) {
            if (track.albumId && seen["a:" + track.albumId])
                continue
            add("t:" + track.key, {
                kind: "track",
                title: track.title,
                artwork: track.artwork || null,
                icon: "note",
                pinned: false,
                item: track
            })
        }
        if (catalog.length > 0) {
            for (const entry of catalog[0].items || []) {
                add("c:" + entry.kind + ":" + entry.id, {
                    kind: "catalog",
                    title: entry.title,
                    artwork: entry.artwork || null,
                    icon: entry.kind === "CATALOG_ITEM_ARTIST" ? "person" : entry.kind === "CATALOG_ITEM_PLAYLIST" ? "playlist" : "album",
                    pinned: false,
                    item: entry
                })
            }
        }
        for (const album of added) {
            add("a:" + album.id, {
                kind: "album",
                title: album.title,
                artwork: album.artwork || null,
                icon: "album",
                pinned: false,
                item: album
            })
        }
        return out
    }
}
