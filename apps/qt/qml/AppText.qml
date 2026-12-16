import QtQuick

// Plain Qt Quick text does not inherit the ApplicationWindow font.
Text {
    textFormat: Text.PlainText
    font.pixelSize: Theme.font.normal
    font.family: Theme.interfaceFont
}
