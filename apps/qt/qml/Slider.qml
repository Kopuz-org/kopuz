import QtQuick

WavySlider {
    label: Api.t("volume")
    active: Theme.primaryIndicator
    value: Store.muted ? 0 : Store.volume
    // Only the level before the drag is worth returning to, not the last step on the way to zero.
    property bool moving: false
    onMoved: value => {
        Store.setVolume(value, moving)
        moving = true
    }
    onCanceled: moving = false
    onCommitted: value => {
        moving = false
        if (Store.volume !== value || Store.muted) Store.setVolume(value)
    }
}
