pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

PaneSurface {
    id: panel
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    property bool merged: false
    property bool compactRail: false
    property bool onRight: false
    readonly property bool resizing: grip.pressed
    readonly property bool compactHeader: width < UiPrefs.defaults.panelWidth
    readonly property real desired: Math.max(merged ? UiPrefs.defaults.panelWidth * 0.75 : 0, grip.pressed ? grip.preview : UiPrefs.values.panelWidth)
    readonly property bool collapsed: compactRail || (!floating && !merged && width <= UiPrefs.railWidth)
    readonly property int pinCount: UiPrefs.values.pins ? Store.visiblePins.length : 0
    readonly property var rows: (UiPrefs.values.pins
        ? Store.visiblePins.map(pin => ({ kind: "pin", pin, playlist: pin.kind === "playlist"
            ? Store.playlists.find(item => item.id === pin.id) : null })) : [])
        .concat(UiPrefs.values.playlists ? Store.panelEntries : [])
    property real slide: 0
    transform: Translate { x: panel.slide }
    NumberAnimation {
        id: enterSlide
        target: panel
        property: "slide"
        to: 0
        duration: Theme.anim.fastSpatial
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.curve.emphasizedDecel
    }
    onVisibleChanged: {
        if (visible && Theme.spatial && !resizing && !floating) {
            slide = onRight ? 24 : -24
            enterSlide.restart()
        } else {
            enterSlide.stop()
            slide = 0
        }
    }
    readonly property var current: Nav.trail[Nav.trail.length - 1]
    readonly property bool customOrder: UiPrefs.values.panelOrder.length > 0
    property var artwork: new Map()
    readonly property int artStamp: Store.generation("TABLE_ALBUMS") + Store.generation("TABLE_ARTISTS")
    function clearArtwork() {
        artwork = new Map()
    }
    onArtStampChanged: clearArtwork()
    Connections {
        target: Store
        function onSourceIdChanged() { panel.clearArtwork() }
    }
    implicitWidth: desired
    readonly property bool dismissible: !floating && !UiPrefs.values.panelAlwaysVisible
    Keys.onShortcutOverride: event => event.accepted = dismissible && event.key === Qt.Key_Escape
    Keys.onEscapePressed: event => {
        if (!dismissible)
            event.accepted = false
        else
            UiPrefs.set("panel", false)
    }
    signal navigated()
    function monogram(text) {
        const parts = (text || "").trim().split(/\s+/).filter(Boolean)
        if (!parts.length)
            return ""
        if (parts.length > 1)
            return (Array.from(parts[0])[0] + Array.from(parts[1])[0]).toLocaleUpperCase()
        return Array.from(parts[0]).slice(0, 2).join("").toLocaleUpperCase()
    }

    function openRow(row) {
        Store.rowOpen(row)
        navigated()
    }

    function selected(row) {
        const kind = row.pin?.kind || row.kind
        const id = (row.pin || row.playlist || row.folder).id
        // A pinned shortcut and its playlist can both be visible. Highlight only the library entry.
        if (row.pin && UiPrefs.values.playlists && Store.panelEntries.some(entry => entry.kind === kind
                && (entry.playlist || entry.folder)?.id === id))
            return false
        const props = current?.properties
        return !!props && (props[{ album: "albumId", artist: "artistKey", playlist: "playlistId", folder: "folderId" }[kind]] === id
            || (props.itemId === id && props.kind === "CATALOG_ITEM_" + kind.toUpperCase()))
    }

    function fetchArt(pin) {
        if (!pin || !["artist", "album"].includes(pin.kind))
            return
        const key = pin.kind + ":" + pin.id
        if (artwork.has(key))
            return
        artwork.set(key, null)
        const album = pin.kind === "album"
        const cache = artwork
        Api.call(album ? "GetAlbum" : "GetArtist", album ? { id: pin.id } : { key: pin.id }, reply => {
            if (panel && panel.artwork === cache) {
                cache.set(key, (reply.album || reply.info)?.artwork || null)
                panel.artworkChanged()
            }
        }, () => cache.delete(key))
    }

    function move(from, to) {
        if (from === to || from < 0 || from >= rows.length || to < 0 || to >= rows.length
                || (from < pinCount) !== (to < pinCount))
            return
        if (from < pinCount)
            Store.movePin(from, to)
        else
            UiPrefs.move("panelOrder", Store.panelEntries, from - pinCount, to - pinCount)
        list.currentIndex = to
        list.positionViewAtIndex(to, ListView.Contain)
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.topMargin: Theme.spacing.small
        anchors.bottomMargin: Theme.spacing.small
        anchors.leftMargin: panel.collapsed ? Theme.unit : Theme.spacing.small
        anchors.rightMargin: anchors.leftMargin
        spacing: Theme.unit

        PanelToggle {
            visible: available && !panel.floating && !panel.merged && panel.collapsed
            Layout.alignment: Qt.AlignHCenter
        }
        ScrollHeader {
            edges: panelBar.edges
            visible: !panel.collapsed
            Layout.fillWidth: true
            spacing: 0
            PanelToggle { visible: available && !panel.floating && !panel.merged }
            AppText {
                Layout.fillWidth: true
                Layout.leftMargin: Theme.material ? Theme.spacing.normal : Theme.unit
                Layout.minimumWidth: 0
                font.pixelSize: Theme.font.title
                color: Theme.m3onSurface
                text: Api.t(panel.pinCount && UiPrefs.values.playlists ? "library" : UiPrefs.values.playlists ? "playlists" : "pinned")
                font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.Bold, Theme.font.title)
                elide: Text.ElideRight
            }
            IconButton {
                id: create
                visible: Store.canEditPlaylists && UiPrefs.values.playlists && !panel.compactHeader
                icon: "add"
                kind: Theme.material ? "tonal" : "standard"
                size: Theme.toolbarButton
                tip: Api.t("create_new_playlist")
                onClicked: Nav.menu(Nav.createMenu(), create, 0, create.height)
            }
            IconButton {
                id: overflow
                objectName: "panelOrderMenu"
                visible: (panel.customOrder || (panel.compactHeader && Store.canEditPlaylists)) && UiPrefs.values.playlists
                icon: "more"
                kind: Theme.material ? "tonal" : "standard"
                size: create.size
                tip: Api.t("more_options")
                onClicked: {
                    const options = panel.compactHeader && Store.canEditPlaylists ? Nav.createMenu() : []
                    if (panel.customOrder)
                        options.push({ label: Api.t("panel_reset_order"), icon: "history", action: () => Store.resetPanelOrder() })
                    Nav.menu(options, overflow, 0, overflow.height)
                }
            }
        }

        ListView {
            id: list
            objectName: "panelList"
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            clip: true
            spacing: panel.collapsed ? 6 : Theme.material ? 2 : 0
            boundsBehavior: Flickable.StopAtBounds
            activeFocusOnTab: count > 0
            keyNavigationEnabled: false
            property Wheel wheel: Wheel { flick: list }
            bottomMargin: contentHeight > height ? Theme.spacing.normal : 0
            Controls.ScrollBar.vertical: ThemedScrollBar {
                id: panelBar
                policy: panel.collapsed ? Controls.ScrollBar.AlwaysOff : Controls.ScrollBar.AsNeeded
            }
            model: panel.rows
            Keys.onShortcutOverride: event => event.accepted = Nav.boundary(event)
            Keys.onPressed: event => {
                if (Nav.boundary(event)) {
                    event.accepted = true
                    Nav.jump(list, event.key === Qt.Key_End)
                    return
                }
                if (!count || currentIndex < 0)
                    return
                if (event.key === Qt.Key_Up || event.key === Qt.Key_Down) {
                    const next = currentIndex + (event.key === Qt.Key_Up ? -1 : 1)
                    if (event.modifiers & Qt.AltModifier)
                        panel.move(currentIndex, next)
                    else {
                        currentIndex = Math.max(0, Math.min(count - 1, next))
                        positionViewAtIndex(currentIndex, ListView.Contain)
                    }
                } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                    panel.openRow(panel.rows[currentIndex])
                } else if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers & Qt.ShiftModifier)) {
                    Nav.menu(Store.rowMenu(panel.rows[currentIndex]), currentItem, currentItem.width / 2, currentItem.height / 2)
                } else {
                    return
                }
                event.accepted = true
            }

            footer: AppText {
                width: list.width
                leftPadding: Theme.unit
                rightPadding: Theme.unit
                visible: !panel.collapsed && UiPrefs.values.playlists && !Store.panelEntries.length
                text: Api.t("no_playlists_yet")
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
                wrapMode: Text.Wrap
            }

            delegate: Column {
                id: row
                required property var modelData
                required property int index
                readonly property var pin: modelData.pin
                readonly property string title: Store.rowLabel(modelData)
                readonly property string detail: pin ? Store.pinType(pin.kind)
                    : modelData.folder ? Api.t("playlist_folder_count", { count: modelData.folder.playlistIds?.length || 0 })
                    : Api.t("playlist_track_count", { count: modelData.playlist.trackKeys?.length || 0 })
                readonly property bool selected: panel.selected(modelData)
                readonly property bool covers: UiPrefs.values.playlistCovers
                readonly property bool wantsArt: covers || panel.collapsed
                readonly property var art: wantsArt
                    ? modelData.playlist?.artwork || (pin && panel.artwork.get(pin.kind + ":" + pin.id)) || null
                    : null
                readonly property string iconName: Store.rowIcon(modelData)
                readonly property string initials: panel.monogram(title)
                readonly property bool showInitials: panel.collapsed && !row.art && !modelData.folder && !pin && iconName === "playlist" && initials.length > 0
                readonly property string dragKind: pin ? "panel-pin" : "panel-entry"
                width: list.width
                Component.onCompleted: if (wantsArt) panel.fetchArt(pin)
                onWantsArtChanged: if (wantsArt) panel.fetchArt(pin)
                Connections {
                    target: panel
                    function onArtworkChanged() {
                        if (row.wantsArt && row.pin && !panel.artwork.has(row.pin.kind + ":" + row.pin.id))
                            panel.fetchArt(row.pin)
                    }
                }

                AppText {
                    width: parent.width
                    visible: !panel.collapsed && panel.pinCount && UiPrefs.values.playlists
                        && (row.index === 0 || row.index === panel.pinCount)
                    text: Api.t(row.pin ? "pinned" : "playlists")
                    leftPadding: Theme.material ? Theme.navInset : Theme.unit
                    rightPadding: leftPadding
                    topPadding: Theme.spacing.smaller
                    bottomPadding: Theme.unit
                    font.weight: Theme.weighted(Font.DemiBold, Theme.font.smaller)
                    font.pixelSize: Theme.font.smaller
                    color: Theme.m3onSurfaceVariant
                }
                Rectangle {
                    id: cell
                    objectName: "panelRow." + row.index
                    readonly property real tileSize: Math.min(parent.width, 44)
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: panel.collapsed ? tileSize : parent.width
                    height: panel.collapsed ? tileSize : Math.max(Theme.navRowHeight, rowContent.implicitHeight + Theme.unit)
                    radius: panel.collapsed
                        ? (row.pin?.kind === "artist" ? width / 2 : Theme.material ? (hover.pressed ? Theme.corner(12) : Theme.corner(16)) : Theme.rounding.normal)
                        : (Theme.material ? (hover.pressed ? Theme.corner(12) : height / 2) : Theme.rounding.normal)
                    readonly property color ink: row.selected && Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                    readonly property color detail: row.selected ? ink : Theme.m3onSurfaceVariant
                    color: row.selected
                        ? (Theme.material ? Theme.secondaryContainer : Theme.surfaceContainerHigh)
                        : (panel.collapsed && !row.art ? Theme.surfaceContainerHigh : Theme.alpha(Theme.surface, 0))
                    Behavior on color {
                        ColorAnimation {
                            duration: Theme.anim.effects
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.effects
                        }
                    }
                    Behavior on radius {
                        NumberAnimation {
                            duration: Theme.anim.fastSpatial
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.fastSpatial
                        }
                    }
                    border.width: Desktop.keyboardNavigation && list.activeFocus && list.currentIndex === row.index
                        ? Theme.unit / 3
                        : (panel.collapsed && row.selected && !!row.art ? 2 : 0)
                    border.color: Theme.primaryIndicator
                    Cover {
                        id: tileArt
                        visible: panel.collapsed && !!row.art
                        anchors.fill: parent
                        artwork: row.art
                        radius: cell.radius
                    }
                    AppText {
                        visible: row.showInitials
                        anchors.centerIn: parent
                        text: row.initials
                        color: row.selected ? cell.ink : Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.normal
                        font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
                    }
                    Icon {
                        visible: panel.collapsed && !row.art && !row.showInitials
                        anchors.centerIn: parent
                        name: row.iconName
                        filled: row.selected
                        size: Theme.navIcon
                        color: row.selected ? cell.ink : Theme.m3onSurfaceVariant
                    }
                    GridLayout {
                        id: rowContent
                        visible: !panel.collapsed
                        anchors.fill: parent
                        anchors.leftMargin: Theme.navInset
                        anchors.rightMargin: anchors.leftMargin
                        columns: 3
                        columnSpacing: Theme.material ? Theme.spacing.normal : Theme.spacing.smaller
                        rowSpacing: 0
                        Cover {
                            id: art
                            visible: !!row.art
                            Layout.alignment: Qt.AlignHCenter
                            Layout.preferredHeight: Theme.spacing.extraLarge
                            Layout.preferredWidth: Layout.preferredHeight
                            artwork: row.art
                            radius: row.pin?.kind === "artist" ? width / 2 : Theme.material ? Theme.corner(8) : Theme.unit
                        }
                        Icon {
                            visible: !row.art
                            Layout.alignment: Qt.AlignHCenter
                            name: row.iconName
                            filled: row.selected
                            size: Theme.navIcon
                            color: cell.detail
                        }
                        ColumnLayout {
                            id: labels
                            Layout.fillWidth: true
                            spacing: 0
                            AppText {
                                Layout.fillWidth: true
                                text: row.title
                                elide: Text.ElideRight
                                color: cell.ink
                                font.weight: Theme.weighted(row.selected ? Font.Bold : Font.Medium, Theme.font.normal)
                            }
                            AppText {
                                Layout.fillWidth: true
                                visible: Theme.material
                                text: row.detail
                                color: cell.detail
                                font.pixelSize: Theme.font.smaller
                                elide: Text.ElideRight
                            }
                        }
                        AppText {
                            visible: !Theme.material && !row.pin
                            text: row.modelData.folder?.playlistIds?.length ?? row.modelData.playlist?.trackKeys?.length ?? 0
                            color: cell.detail
                            font.pixelSize: Theme.font.smaller
                        }
                    }
                    StateLayer {
                        id: hover
                        radius: cell.radius
                        color: cell.ink
                        focusable: false
                        role: Accessible.ListItem
                        label: row.title + ", " + row.detail
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        onPressed: {
                            list.currentIndex = row.index
                            list.forceActiveFocus(Qt.MouseFocusReason)
                        }
                        onClicked: mouse => {
                            if (mouse.button === Qt.RightButton)
                                Nav.menu(Store.rowMenu(row.modelData), cell, mouse.x, mouse.y, panel.collapsed ? tileArt : art, row.title)
                        }
                        onActivated: panel.openRow(row.modelData)
                        Tooltip { shown: (panel.collapsed || !Theme.material) && hover.containsMouse; text: row.title + " · " + row.detail }
                    }
                    RowDrag { kind: row.dragKind; label: row.title; position: row.index; owner: panel }
                    RowDrop {
                        keys: [row.dragKind]
                        accepts: source => source.owner === panel
                        onPlaced: (source, after) => {
                            const at = row.index + (after ? 1 : 0)
                            panel.move(source.position, at > source.position ? at - 1 : at)
                        }
                    }
                    PlaylistDrop { playlist: row.modelData.playlist || null }
                }
            }
        }
    }

    MouseArea {
        id: grip
        enabled: !panel.floating && !panel.compactRail && !UiPrefs.locked("panelWidth")
        objectName: "panelGrip"
        width: Theme.unit
        height: parent.height
        x: panel.onRight ? 0 : parent.width - width
        hoverEnabled: true
        Rectangle {
            visible: grip.containsMouse || grip.pressed
            anchors.centerIn: parent
            width: parent.width / 2
            height: Theme.spacing.large * 2
            radius: width / 2
            color: Theme.primaryIndicator
        }
        cursorShape: Qt.SplitHCursor
        property real start
        property real preview
        property bool dragged: false
        function offset(x) { return mapToItem(panel.parent, x, 0).x * (panel.onRight ? -1 : 1) }
        onPressed: mouse => {
            dragged = false
            preview = panel.width
            start = preview - offset(mouse.x)
        }
        onPositionChanged: mouse => {
            if (pressed) {
                dragged = true
                preview = UiPrefs.panelSize(preview, start + offset(mouse.x))
            }
        }
        onReleased: if (dragged) UiPrefs.set("panelWidth", panel.desired)
        onDoubleClicked: {
            dragged = false
            UiPrefs.set("panelWidth", UiPrefs.defaults.panelWidth)
        }
    }
}
