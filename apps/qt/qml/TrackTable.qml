import QtQuick

QtObject {
    id: table
    property string facet: "songs"
    property real available: 0
    property var rows: []
    property var selection: null
    property bool fixed: false
    property var initial: ["title", "artist", "album", "durationMs"]
    property var initialOrder: []
    property var sort: Nav.librarySort[facet] || ({})
    property var stats: ({})
    property var albums: ({})
    property var requested: new Set()
    property int epoch: 0
    readonly property var labels: ({
        title: Api.t("title"), artist: Api.t("artist"), album: Api.t("album"), genre: Api.t("genre"),
        plays: Api.t("library_column_plays"), rating: Api.t("library_column_rating"),
        format: Api.t("library_column_format"), khz: Api.t("sample_rate"), bitDepth: Api.t("bit_depth"),
        bitrate: Api.t("bitrate"), durationMs: Api.t("duration")
    })
    readonly property var fields: ({ title: "TRACK_SORT_TITLE", artist: "TRACK_SORT_ARTIST", album: "TRACK_SORT_ALBUM",
        plays: "TRACK_SORT_PLAY_COUNT", durationMs: "TRACK_SORT_FIELDS" })
    readonly property var layout: fixed ? ({}) : UiPrefs.values.facets[facet] || ({})
    readonly property bool compact: !UiPrefs.locked("density") && layout.density ? layout.density === "compact" : UiPrefs.compact
    readonly property string order: sort.local || Object.keys(fields).find(key => fields[key] === sort.sort) || ""
    readonly property bool descending: order === "plays" ? !sort.reverse : !!sort.reverse
    readonly property string group: layout.group && order === layout.group ? layout.group : ""
    readonly property bool whole: !!group || !!sort.local
    readonly property var visibleFields: (layout.fields || initial).filter(key => labels[key])
    readonly property var ordered: {
        const ids = (layout.order || initialOrder).filter(key => labels[key])
        return [...new Set(ids.concat(Object.keys(labels)))]
    }
    readonly property bool stacked: available < 520
    readonly property real gap: Theme.spacing.normal
    readonly property real lead: Theme.spacing.extraLarge + Theme.spacing.small
    readonly property real end: Theme.spacing.extraLarge + Theme.spacing.smaller
    readonly property real rowHeight: Math.max(Theme.font.normal * (stacked ? 3 : 2), Theme.sectioned && !compact ? Theme.trackHeight : Theme.spacing.extraLarge * (compact ? 1.6 : 2))
    readonly property var columns: arrange()
    property var columnIds: []
    property var columnWidths: ({})
    function syncColumns() {
        const arranged = columns
        const nextIds = arranged.map(col => col.id)
        if (nextIds.length !== columnIds.length || nextIds.some((id, index) => id !== columnIds[index]))
            columnIds = nextIds
        const widths = {}
        for (const col of arranged)
            widths[col.id] = col.width
        columnWidths = widths
    }
    onColumnsChanged: syncColumns()
    Component.onCompleted: syncColumns()
    readonly property bool metadata: group === "year" || visibleFields.includes("genre")
    readonly property bool counts: visibleFields.includes("plays") || visibleFields.includes("rating")
    readonly property int stamp: Store.generation("TABLE_TRACKS") + Store.generation("TABLE_ALBUMS") + Store.generation("TABLE_RECENTS")
    onStampChanged: {
        if (!metadata && !counts)
            return
        ++epoch
        if (metadata) {
            requested = new Set()
            albums = {}
            readAlbums()
        }
        if (counts)
            refreshStats()
    }
    onCountsChanged: refreshStats()
    onMetadataChanged: readAlbums()
    onRowsChanged: readAlbums()
    signal sorted(string field, bool down)

    function refreshStats() {
        if (!counts)
            return
        const mine = epoch
        Api.call("GetStats", {}, reply => {
            if (table && table.epoch === mine)
                table.stats = reply
        }, Api.diagnostic("GetStats"))
    }

    function readAlbums() {
        if (!metadata)
            return
        const ids = []
        for (const track of rows) {
            if (track.albumId && !requested.has(track.albumId)) {
                requested.add(track.albumId)
                ids.push(track.albumId)
            }
        }
        const mine = epoch
        while (ids.length) {
            const batch = ids.splice(0, 100)
            Api.call("GetAlbums", { query: { ids: { ids: batch } }, page: { limit: batch.length } }, reply => {
                if (!table || table.epoch !== mine)
                    return
                const next = Object.assign({}, table.albums)
                for (const album of reply.albums || [])
                    next[album.id] = album
                table.albums = next
            }, () => {
                if (table && table.epoch === mine)
                    batch.forEach(id => table.requested.delete(id))
            })
        }
    }

    function arrange() {
        if (stacked)
            return [{ id: "title", width: Math.max(0, available - lead - end - gap * 2) }]
        const base = { title: 200, artist: 150, album: 150, genre: 120, plays: 96, rating: 96, format: 90,
            khz: 112, bitDepth: 98, bitrate: 102, durationMs: 76 }
        let shown = ordered.filter(id => id === "title" || visibleFields.includes(id))
        const size = id => layout.widths?.[id] || base[id]
        const room = () => available - lead - end - (shown.length + 1) * gap - shown.reduce((sum, id) => sum + size(id), 0)
        for (const field of ["genre", "format", "khz", "bitDepth", "bitrate", "plays", "rating", "album", "artist"]) {
            if (room() >= 0)
                break
            if (facet === "stats" && field === "plays")
                continue
            shown = shown.filter(id => id !== field)
        }
        const weight = id => layout.widths?.[id] ? 0 : id === "title" ? 2 : ["artist", "album", "genre"].includes(id) ? 1 : 0
        const total = shown.reduce((sum, id) => sum + weight(id), 0)
        const extra = room()
        const arranged = shown.map(id => ({
            id, width: Math.max(id === "title" ? 120 : 0, size(id) + (extra < 0 || !total ? (id === "title" ? extra : 0) : extra * weight(id) / total))
        }))
        const overflow = arranged.reduce((sum, col) => sum + col.width, 0) - Math.max(0, available - lead - end - (shown.length + 1) * gap)
        if (overflow > 0) {
            const shrinkable = arranged.filter(col => col.id !== "title" && col.width > 60)
            const pool = shrinkable.reduce((sum, col) => sum + (col.width - 60), 0)
            if (pool > 0) {
                for (const col of shrinkable)
                    col.width = Math.max(60, col.width - overflow * ((col.width - 60) / pool))
            }
        }
        return arranged
    }

    function change(next) {
        UiPrefs.setFacet(facet, next)
    }
    function resize(id, value) {
        const widths = Object.assign({}, layout.widths || {})
        widths[id] = Math.max(60, Math.min(600, Math.round(value)))
        change({ widths })
    }
    function reorder(id, before) {
        if (id === before || !ordered.includes(id))
            return
        const order = ordered.filter(key => key !== id)
        order.splice(before && order.includes(before) ? order.indexOf(before) : order.length, 0, id)
        change({ order })
    }
    function toggle(id) {
        if (id !== "title")
            change({ fields: visibleFields.includes(id) ? visibleFields.filter(key => key !== id) : visibleFields.concat(id) })
    }

    function columnMenu(id) {
        const entries = ordered.filter(key => key !== "title").map(key => ({ label: labels[key], checked: visibleFields.includes(key),
            action: () => table.toggle(key) }))
        const index = columns.findIndex(item => item.id === id)
        if (index >= 0) {
            entries.push({ divider: true })
            if (index > 0)
                entries.push({ label: Api.t("column_move_left", { column: labels[id] }), action: () => table.reorder(id, columns[index - 1].id) })
            if (index + 1 < columns.length)
                entries.push({ label: Api.t("column_move_right", { column: labels[id] }), action: () => table.reorder(id, columns[index + 2]?.id) })
        }
        return entries
    }
    function menu() {
        return [
            { label: Api.t("library_group_by"), submenu: true, action: () => Nav.submenu(["", "album", "artist", "year"].map(id => ({
                label: id ? Api.t("sort_field_" + id) : Api.t("library_group_none"), checked: id === group, action: () => table.groupBy(id)
            }))) },
            { label: Api.t("library_density"), disabled: UiPrefs.locked("density"), submenu: true, action: () => Nav.submenu(["comfortable", "compact"].map(id => ({
                label: Api.t("library_density_" + id), disabled: UiPrefs.locked("density"), checked: compact === (id === "compact"), action: () => table.change({ density: id })
            }))) },
            { label: Api.t("library_columns"), submenu: true, action: () => Nav.submenu(table.columnMenu("")) }
        ]
    }
    function groupBy(id) {
        change({ group: id })
        if (id)
            setSort(id, false)
    }
    function sortable(id) {
        return id !== "genre" && id !== "rating"
    }
    function press(id) {
        if (!sortable(id))
            return
        const same = order === id
        if (same && descending && (facet === "favorites" || fixed))
            setSort("", false)
        else
            setSort(id, same && !descending)
    }
    function setSort(id, down) {
        if (fixed) {
            sorted(id, down)
            return
        }
        if (layout.group && layout.group !== id)
            change({ group: "" })
        const value = !id ? { sort: "TRACK_SORT_UNSPECIFIED" } : fields[id] ? { sort: fields[id] } : { local: id }
        if (id === "durationMs")
            value.sortFields = [{ field: "TRACK_SORT_FIELD_DURATION" }]
        value.reverse = id === "plays" ? !down : down
        Nav.setLibrarySort(facet, value)
    }
    function groupTitle(track) {
        const label = group === "year" ? albums[track.albumId]?.year : track[group]
        return label ? String(label) : Api.t("library_group_unknown")
    }
    function sortedRows(loaded) {
        if (!whole || !order)
            return loaded
        const field = order
        const value = row => field === "year" ? albums[row.albumId]?.year || 0 : row[field] || (["album", "artist", "format", "title"].includes(field) ? "" : 0)
        const sorted = loaded.slice().sort((a, b) => {
            const left = value(a)
            const right = value(b)
            const delta = typeof left === "number" ? left - right : left.toLowerCase().localeCompare(right.toLowerCase())
            if (delta)
                return descending ? -delta : delta
            return (a.album || "").localeCompare(b.album || "") || (a.discNumber || 0) - (b.discNumber || 0) || (a.trackNumber || 0) - (b.trackNumber || 0)
                || (a.title || "").localeCompare(b.title || "")
        })
        return group ? sorted.map(track => Object.assign({}, track, { groupLabel: groupTitle(track) })) : sorted
    }

    function cell(track, field) {
        switch (field) {
        case "durationMs": return track.durationMs ? Api.clock(track.durationMs) : ""
        case "genre": return albums[track.albumId]?.genre || "-"
        case "plays": return String(stats.listenCounts?.[track.uid] || 0)
        case "rating": return "★".repeat(Math.min(5, stats.ratings?.[track.key] || 0))
        case "khz": return track.khz ? Api.t("sample_rate_khz", { khz: track.khz / 1000 }) : ""
        case "bitDepth": return track.bitDepth ? Api.t("bit_depth_bits", { bits: track.bitDepth }) : ""
        case "bitrate": return track.bitrate ? Api.t("bitrate_kbps", { kbps: track.bitrate }) : ""
        default: return track[field] || ""
        }
    }
}
