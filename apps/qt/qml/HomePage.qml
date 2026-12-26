pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: homePage
    topPadding: Theme.spacing.large
    scrollEdges.sideInset: Theme.spacing.extraLarge
    property bool editing: false
    function exitEditing() {
        if (!editing) return false
        editing = false
        return true
    }
    readonly property HomeData library: HomeData { active: homePage.visible }
    property var positions: new Map()
    readonly property int upcoming: Math.max(0, Store.queueLength - Store.queueIndex - 1)
    readonly property bool featured: !!library.lead && !UiPrefs.hidden.includes("hero")
    readonly property bool resume: !!Store.track && !Store.playing && !Store.opening && !(featured && Store.track.albumId === library.lead.id)
    readonly property string chipsAt: {
        if (!UiPrefs.catalog || (!editing && UiPrefs.hidden.includes("catalog"))) return ""
        return UiPrefs.home.find(entry => (editing || !UiPrefs.hidden.includes(entry.id))
            && ((entry.id === "dial" && library.dialItems.length > 0) || entry.id === "catalog"
                || (entry.id === "mix" && library.showMix)))?.id || ""
    }
    readonly property bool allHidden: {
        if (!library.loaded) return false
        let anyPopulated = false
        for (let i = 0; i < sections.count; ++i) {
            const row = sections.itemAt(i) as HomeSection
            if (row && row.populated) {
                anyPopulated = true
                if (row.shown) return false
            }
        }
        return anyPopulated
    }
    readonly property bool empty: {
        if (editing || !library.loaded || !Store.activeSource || (homePage.resume && !Store.offlineReads)) return false
        for (let i = 0; i < sections.count; ++i) {
            const row = sections.itemAt(i) as HomeSection
            if (row && row.shown && row.populated) return false
        }
        return true
    }
    Keys.onShortcutOverride: event => event.accepted = editing && event.key === Qt.Key_Escape
    Keys.onEscapePressed: event => {
        event.accepted = editing
        editing = false
    }
    Connections {
        target: Store
        function onSourceIdChanged() { homePage.positions = new Map() }
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        AppText {
            Layout.fillWidth: true
            text: Api.t("home")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.display
            font.weight: Font.Bold
            elide: Text.ElideRight
        }
        TextButton {
            objectName: "customizeHome"
            visible: !homePage.editing
            kind: "tonal"
            icon: "tune"
            text: Api.t("customize_home")
            onClicked: {
                homePage.editing = true
                homePage.forceActiveFocus()
            }
        }
        TextButton {
            visible: homePage.editing
            disabled: UiPrefs.locked(UiPrefs.homeOrderKey) && UiPrefs.locked(UiPrefs.homeHiddenKey)
                && UiPrefs.locked("homeHeroHeight") && UiPrefs.locked("heroImage")
                && UiPrefs.locked("dialRows") && UiPrefs.locked("listenLayout")
            kind: "text"
            text: Api.t("reset_home")
            onClicked: UiPrefs.resetHome()
        }
        TextButton {
            visible: homePage.editing
            icon: "check"
            text: Api.t("done_editing")
            onClicked: homePage.editing = false
        }
    }

    Rectangle {
        id: resume
        objectName: "resumeCard"
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: homePage.resume
        implicitHeight: info.implicitHeight + Theme.spacing.large * 2
        radius: Theme.material ? Theme.rounding.extraLarge : Theme.rounding.large
        color: Theme.material ? Theme.surfaceContainerHigh : Theme.surfaceContainerLow
        function menu(x, y) {
            if (Store.track) Nav.menu(Nav.trackMenu(Store.track), resume, x, y, resumeArt, Nav.pictureName(Store.track.title, Store.track.artist))
        }
        StateLayer {
            label: Api.t("home_continue") + " " + (Store.track?.title || "")
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onActivated: {
                if (Store.track?.albumId) Nav.openAlbum(Store.track.albumId, Store.track.album || "")
                else Nav.openArtistOf(Store.track)
            }
            onMenuRequested: (x, y) => resume.menu(x, y)
        }
        RowLayout {
            id: info
            anchors.fill: parent
            anchors.margins: Theme.spacing.large
            spacing: Theme.spacing.large
            Cover {
                id: resumeArt
                Layout.preferredWidth: Math.min(Theme.spacing.extraLarge * 4, info.width / 4)
                Layout.preferredHeight: Layout.preferredWidth
                artwork: Store.track?.artwork || null
                radius: Theme.material ? Theme.rounding.large : Theme.rounding.normal
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: Theme.unit
                AppText {
                    text: Api.t("home_continue")
                    color: Theme.primaryText
                    font.pixelSize: Theme.font.smaller
                    font.weight: Font.Bold
                }
                AppText {
                    Layout.fillWidth: true
                    text: Store.track?.title || ""
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.title
                    font.weight: Font.Bold
                    elide: Text.ElideRight
                }
                AppText {
                    Layout.fillWidth: true
                    text: [Store.track?.artist, homePage.upcoming ? Api.t("home_queue_left", { count: homePage.upcoming }) : ""].filter(Boolean).join(" · ")
                    color: Theme.m3onSurfaceVariant
                    elide: Text.ElideRight
                }
            }
            IconButton {
                size: Theme.spacing.extraLarge * 2
                kind: "filled"
                filledColor: Theme.material ? Theme.primaryContainer : Theme.primary
                iconColor: Theme.material ? Theme.m3onPrimaryContainer : Theme.m3onPrimary
                iconSize: Theme.material ? 28 : Math.round(size * 0.5)
                icon: "play"
                tip: Api.t("play")
                onClicked: Store.toggle()
            }
        }
    }

    Repeater {
        id: sections
        model: UiPrefs.home.length
        delegate: HomeSection {
            objectName: "home." + key
            page: homePage
            library: homePage.library
            entry: UiPrefs.home[index]
            editing: homePage.editing
            positions: homePage.positions
            filters: homePage.chipsAt === key
        }
    }
    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        visible: homePage.empty
        readonly property bool signedOut: !homePage.allHidden && !Store.offlineReads
            && !!Store.activeSource && !Store.activeSource.authenticated && !Store.activeSource.anonymous
        icon: homePage.allHidden ? "tune" : Store.offlineReads ? "download" : "album"
        error: !homePage.allHidden && !Store.offlineReads && !signedOut && !!homePage.library.failure
        title: Api.t(homePage.allHidden ? "customize_home" : Store.offlineReads ? "library_empty_offline" : signedOut ? "library_empty_signed_out" : error ? "library_read_failed" : "no_albums_found")
        detail: homePage.allHidden ? "" : Store.offlineReads ? Api.t("library_empty_offline_detail") : signedOut ? Store.activeSource.name || "" : homePage.library.failure || Api.t("add_music_to_get_started")
        actionLabel: homePage.allHidden ? Api.t("customize_home") : Store.offlineReads ? "" : Api.t(signedOut ? "library_sign_in" : error ? "retry" : "add_source")
        onAction: {
            if (homePage.allHidden) {
                homePage.editing = true
                homePage.forceActiveFocus()
            } else if (signedOut) Store.signIn(Store.activeSource)
            else if (error) homePage.library.read()
            else Nav.setupRequested()
        }
    }
}
