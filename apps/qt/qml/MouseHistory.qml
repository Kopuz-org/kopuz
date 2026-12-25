import QtQuick

MouseArea {
    anchors.fill: parent
    hoverEnabled: false
    acceptedButtons: Qt.BackButton | Qt.ForwardButton | Qt.ExtraButton3 | Qt.ExtraButton4
    onPressed: mouse => {
        const back = mouse.button === Qt.BackButton || mouse.button === Qt.ExtraButton4
        Commands.run(back ? "nav.back" : "nav.forward")
        mouse.accepted = true
    }
}
