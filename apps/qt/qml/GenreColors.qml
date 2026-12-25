pragma Singleton
import QtQuick
import Kopuz

QtObject {
    function names(field) {
        return field.split(/[\/;,]/).map(name => name.trim()).filter(Boolean)
    }

    function of(genre) {
        let hash = 5381
        for (let i = 0; i < genre.length; i++)
            hash = ((hash << 5) + hash + genre.charCodeAt(i)) >>> 0
        return Qt.hsla((hash % 360) / 360, 0.42, 0.36, 1)
    }
}
