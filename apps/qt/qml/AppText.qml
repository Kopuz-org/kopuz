import QtQuick

// Plain Qt Quick text does not inherit the ApplicationWindow font.
Text {
    textFormat: Text.PlainText
    // Follow the interface direction, or a right-to-left name leaves its row's icon.
    horizontalAlignment: Text.AlignLeft
    font.pixelSize: Theme.font.normal
    font.family: Theme.interfaceFont
    property real plainSpacing: 0
    // A binding on one font member that reads another is a loop, so tracking follows by signal.
    readonly property bool tracked: Theme.material
    onTrackedChanged: track()
    onFontChanged: track()
    Component.onCompleted: track()
    function track() {
        const spacing = Theme.material ? Theme.tracking(font.pixelSize, font.weight) : plainSpacing
        if (font.letterSpacing !== spacing)
            font.letterSpacing = spacing
    }
}
