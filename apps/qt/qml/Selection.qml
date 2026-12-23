import QtQuick

QtObject {
    id: selection
    property var rows: []
    property int total: rows.length
    property var fetchAll: null
    property var expand: null
    property var singleMenu: null
    property var remove: null
    property bool canDelete: false
    property bool menuDelete: canDelete
    property bool selectable: true
    property bool active: false
    property var keys: ({})
    property var excluded: ({})
    property var rangeBase: null
    property int anchor: -1
    property bool everything: false
    property bool resolving: false
    property int revision: 0
    readonly property int count: everything ? Math.max(0, total - Object.keys(excluded).length) : Object.keys(keys).length
    readonly property bool complete: rows.length === total
    signal cursor(int index)

    onActiveChanged: {
        if (active && selectable)
            Nav.listFocus = selection
        else {
            if (Nav.listFocus === selection)
                Nav.listFocus = null
            clear()
        }
    }

    function idFor(row) {
        return row.selectionId || row.key || row.id
    }

    function has(key) {
        return everything ? excluded[key] !== true : keys[key] === true
    }

    function clear() {
        revision++
        resolving = false
        everything = false
        keys = {}
        excluded = {}
        rangeBase = null
        anchor = -1
        if (Nav.selection === selection)
            Nav.selection = null
    }

    function set(next) {
        revision++
        resolving = false
        everything = false
        keys = next
        excluded = {}
        if (count > 0)
            Nav.take(selection)
        else
            clear()
    }

    function retain() {
        if (!complete || (!everything && !count))
            return
        if (!rows.length) {
            clear()
            return
        }
        if (everything)
            return
        const held = {}
        const at = anchor
        anchor = -1
        rows.forEach((row, i) => {
            if (has(idFor(row))) {
                held[idFor(row)] = true
                if (anchor < 0 || i === at)
                    anchor = i
            }
        })
        rangeBase = null
        set(held)
    }

    function click(index, modifiers) {
        const row = rows[index]
        if (!row)
            return false
        cursor(index)
        if (!selectable)
            return false
        Nav.listFocus = selection
        if (count && (modifiers & Qt.ShiftModifier) && !(modifiers & Qt.ControlModifier)) {
            const from = anchor < 0 ? index : anchor
            if (!rangeBase)
                rangeBase = Object.assign({}, keys)
            const next = Object.assign({}, rangeBase)
            for (let at = Math.min(from, index); at <= Math.max(from, index); at++)
                next[idFor(rows[at])] = true
            set(next)
            return true
        }
        if (count || (modifiers & Qt.ControlModifier)) {
            if (everything && !complete) {
                const nextExcluded = Object.assign({}, excluded)
                const id = idFor(row)
                if (nextExcluded[id] === true) {
                    delete nextExcluded[id]
                    anchor = index
                } else {
                    nextExcluded[id] = true
                }
                revision++
                resolving = false
                rangeBase = null
                excluded = nextExcluded
                if (count > 0)
                    Nav.take(selection)
                else
                    clear()
                return true
            }
            const next = Object.assign({}, keys)
            if (everything && complete)
                for (const item of rows)
                    if (excluded[idFor(item)] !== true)
                        next[idFor(item)] = true
            if (next[idFor(row)] === true)
                delete next[idFor(row)]
            else {
                next[idFor(row)] = true
                anchor = index
            }
            rangeBase = null
            set(next)
            return true
        }
        return false
    }

    function all() {
        if (!selectable || !total)
            return
        clear()
        everything = true
        Nav.take(selection)
    }

    function tracks() {
        return rows.filter(row => has(idFor(row)))
    }

    function resolve(run) {
        if (resolving || !count)
            return
        const mine = revision
        const fail = error => {
            if (selection && mine === selection.revision) {
                selection.resolving = false
                Store.raise(error.message || Api.t("library_read_failed"), "NOTICE_LEVEL_ERROR")
            }
        }
        const deliver = items => {
            if (!selection || mine !== selection.revision)
                return
            selection.resolving = false
            if (items.length)
                run(items)
            else
                fail({ message: Api.t("no_tracks_found") })
        }
        const collect = items => {
            if (expand)
                expand(items, deliver, fail)
            else
                deliver(items)
        }
        resolving = true
        const loaded = tracks()
        if (!fetchAll || (!everything && loaded.length === count)) {
            collect(loaded)
            return
        }
        fetchAll(items => {
            if (!selection || mine !== selection.revision)
                return
            collect(items.filter(item => selection.has(selection.idFor(item))))
        }, fail)
    }

    function perform(run, index = -1) {
        if (count) {
            resolve(items => {
                run(items)
                selection.clear()
            })
        } else if (rows[index]) {
            run([rows[index]])
        }
    }

    function showMenu(item, x, y) {
        if (singleMenu && count === 1 && tracks().length) {
            Nav.menu(singleMenu(tracks()[0]), item, x, y)
            return
        }
        resolve(items => {
            const entries = items.length === 1 ? Nav.trackMenu(items[0], { canDelete: selection.menuDelete })
                : Nav.tracksMenu(items, () => selection.clear(), selection.menuDelete)
            if (selection.remove) {
                const before = selection.revision
                const plugin = entries.findIndex(entry => entry.pluginId)
                entries.splice(plugin < 0 ? entries.length : Math.max(0, plugin - 1), 0, {
                    label: Api.t("remove_from_playlist"), icon: "remove",
                    action: () => { if (selection && selection.revision === before) selection.removeSelected() }
                })
            }
            Nav.menu(entries, item, x, y)
        })
    }

    function handles(event) {
        return (event.key === Qt.Key_D && event.modifiers === Qt.ControlModifier)
            || (event.key === Qt.Key_Delete && (canDelete || !!remove))
            || (event.key === Qt.Key_Backspace && !!remove)
    }

    function key(event, index) {
        if (!handles(event))
            return
        event.accepted = true
        if (event.isAutoRepeat)
            return
        if (event.key === Qt.Key_D) {
            perform(items => {
                const favorite = items.some(item => !Store.isFavorite(item.key))
                Store.setFavorites(items.map(item => item.key), favorite)
            }, index)
        } else {
            removeSelected(index)
        }
    }

    function removeSelected(index = -1) {
        if (remove) {
            const indices = count ? rows.map((row, i) => has(idFor(row)) ? i : -1).filter(i => i >= 0) : [index]
            remove(indices)
            clear()
        } else if (canDelete) {
            perform(items => Nav.deleteTracks(items), index)
        }
    }

    Component.onDestruction: {
        if (Nav.selection === selection)
            Nav.selection = null
        if (Nav.listFocus === selection)
            Nav.listFocus = null
    }
}
