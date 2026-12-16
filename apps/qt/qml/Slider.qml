import QtQuick

WavySlider {
    label: Api.t("volume")
    active: Theme.primaryIndicator
    value: Store.muted ? 0 : Store.volume
    onMoved: value => Store.setVolume(value)
    onCommitted: value => {
        if (Store.volume !== value || Store.muted) Store.setVolume(value)
    }
}
