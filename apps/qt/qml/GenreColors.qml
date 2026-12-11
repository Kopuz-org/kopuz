pragma Singleton
import QtQuick

/// A steady color per genre, so a genre keeps its card from visit to visit, toned to sit under
/// white text on the dark scheme.
QtObject {
    function of(genre) {
        let hash = 5381
        for (let i = 0; i < genre.length; i++)
            hash = ((hash << 5) + hash + genre.charCodeAt(i)) >>> 0
        return Qt.hsla((hash % 360) / 360, 0.42, 0.36, 1)
    }
}
