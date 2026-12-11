import QtQuick
import QtQuick.Layouts

/// A page's large title, with whatever controls sit at its end.
RowLayout {
    id: header
    property string title
    default property alias trailing: end.data

    spacing: 12

    Text {
        Layout.fillWidth: true
        text: header.title
        color: Theme.m3onSurface
        font.pixelSize: Theme.material ? Theme.font.display : Theme.font.headline
        font.weight: Font.Bold
        elide: Text.ElideRight
    }
    RowLayout {
        id: end
        spacing: 8
    }
}
