import QtQuick

// Plain Qt Quick text does not inherit the ApplicationWindow font.
Text {
    textFormat: Text.PlainText
    // Follow the interface direction, or a right-to-left name leaves its row's icon.
    horizontalAlignment: Text.AlignLeft
    font.pixelSize: Theme.font.normal
    font.family: Theme.interfaceFont
    property real plainSpacing: 0
    // A binding on one font member that reads another is a loop, so tracking follows by signal. Set
    // members of the font, never the whole of it: this write would replace that binding.
    property bool settled: false
    readonly property bool tracked: Theme.material
    onTrackedChanged: if (settled) Qt.callLater(track)
    onFontChanged: if (settled) Qt.callLater(track)
    Component.onCompleted: {
        settled = true
        track()
    }
    function track() {
        const spacing = Theme.material ? Theme.tracking(font.pixelSize, font.weight) : plainSpacing
        if (Math.abs(font.letterSpacing - spacing) > 0.02)
            font.letterSpacing = spacing
    }
}
