import QtQuick

WavySlider {
    label: Api.t("volume")
    active: Theme.primaryIndicator
    value: Store.muted ? 0 : Store.volume
    // Only the level before the drag is worth returning to, not the last step on the way to zero.
    property bool dragging: false
    onMoved: value => {
        Store.setVolume(value, dragging)
        dragging = true
    }
    onCanceled: dragging = false
    onCommitted: value => {
        dragging = false
        if (Store.volume !== value || Store.muted) Store.setVolume(value)
    }
}
