import QtQuick

QtObject {
    id: selection
    property var keys: ({})
    property int count: 0
    property int anchor: -1
    property var rows: []

    function has(key) {
        return keys[key] === true
    }

    function clear() {
        keys = ({})
        count = 0
        anchor = -1
        if (Nav.selection === selection)
            Nav.selection = null
    }

    function set(next) {
        keys = next
        count = Object.keys(next).length
        if (count > 0)
            Nav.take(selection)
        else if (Nav.selection === selection)
            Nav.selection = null
    }

    function click(index, modifiers) {
        const row = rows[index]
        if (!row)
            return false
        Nav.listFocus = selection
        if (modifiers & Qt.ShiftModifier) {
            const from = anchor < 0 ? index : anchor
            const next = (modifiers & Qt.ControlModifier) ? Object.assign({}, keys) : {}
            for (let at = Math.min(from, index); at <= Math.max(from, index); at++)
                if (rows[at])
                    next[rows[at].key] = true
            set(next)
            return true
        }
        if (modifiers & Qt.ControlModifier) {
            const next = Object.assign({}, keys)
            if (next[row.key])
                delete next[row.key]
            else
                next[row.key] = true
            anchor = index
            set(next)
            return true
        }
        anchor = index
        if (count > 0) {
            clear()
            anchor = index
        }
        return false
    }

    function all() {
        const next = {}
        for (const row of rows)
            next[row.key] = true
        set(next)
    }

    function tracks() {
        return rows.filter(row => keys[row.key] === true)
    }

    function menuFor(track, single) {
        if (count > 1 && has(track.key))
            return Nav.tracksMenu(tracks(), () => selection.clear())
        if (count > 0)
            clear()
        return single()
    }

    Component.onDestruction: {
        if (Nav.selection === selection)
            Nav.selection = null
        if (Nav.listFocus === selection)
            Nav.listFocus = null
    }
}
