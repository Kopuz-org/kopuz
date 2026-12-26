import QtQuick
import QtQuick.Layouts

RowLayout {
    id: header
    property string title
    default property alias trailing: end.data

    spacing: Theme.material ? 16 : 12

    AppText {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        text: header.title
        color: Theme.m3onSurface
        font.pixelSize: header.width - end.implicitWidth - header.spacing < 180 ? Theme.font.title : Theme.material && header.width >= 880 ? Theme.font.display : Theme.font.headline
        font.weight: Theme.material ? Font.ExtraBold : Font.Bold
        font.letterSpacing: Theme.material ? -0.4 : 0
        elide: Text.ElideRight
    }
    RowLayout {
        id: end
        spacing: Theme.material ? 6 : 8
    }
}
