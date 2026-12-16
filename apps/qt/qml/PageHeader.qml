import QtQuick
import QtQuick.Layouts

RowLayout {
    id: header
    property string title
    default property alias trailing: end.data

    spacing: 12

    AppText {
        Layout.fillWidth: true
        text: header.title
        color: Theme.m3onSurface
        font.pixelSize: width < 180 ? Theme.font.title : Theme.material && header.width >= 880 ? Theme.font.display : Theme.font.headline
        font.weight: Font.Bold
        elide: Text.ElideRight
    }
    RowLayout {
        id: end
        spacing: 8
    }
}
