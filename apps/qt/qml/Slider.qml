import QtQuick

WavySlider {
    label: Api.t("volume")
    active: Theme.primaryIndicator
    hit: 18
    value: Store.muted ? 0 : Store.volume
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
