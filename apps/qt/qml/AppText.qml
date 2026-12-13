import QtQuick

// Plain Qt Quick text does not inherit the ApplicationWindow font.
Text {
    font.family: Theme.interfaceFont
}
