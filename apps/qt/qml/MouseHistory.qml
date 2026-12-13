import QtQuick

Item {
    anchors.fill: parent

    TapHandler {
        acceptedButtons: Qt.BackButton | Qt.ForwardButton
        onTapped: (point, button) => Commands.run(button === Qt.BackButton ? "nav.back" : "nav.forward")
    }
}
