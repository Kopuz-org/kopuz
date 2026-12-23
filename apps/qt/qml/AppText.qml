import QtQuick

// Plain Qt Quick text does not inherit the ApplicationWindow font.
Text {
    textFormat: Text.PlainText
    // Follow the interface direction, or a right-to-left name leaves its row's icon.
    horizontalAlignment: Text.AlignLeft
    font.pixelSize: Theme.font.normal
    font.family: Theme.interfaceFont
}
