#include "input_mode.h"
#include "open_requests.h"

#include <QtCore/QEvent>
#include <QtCore/QPointer>
#ifdef Q_OS_MACOS
#include <QtCore/QTimer>
#include <QtGui/QWindow>
#include <QtQml/QQmlProperty>
#include <CoreGraphics/CGGeometry.h>
#include <objc/message.h>
#include <objc/runtime.h>
#endif
#ifdef Q_OS_LINUX
#include <QtCore/QDir>
#include <QtCore/QFileInfo>
#include <QtCore/QFileSystemWatcher>
#include <QtCore/QSettings>
#include <QtCore/QStandardPaths>
#include <QtCore/QTimer>
#include <QtGui/QScreen>
#include <QtGui/QWindow>
#include <QtQml/QQmlProperty>
#include <QtQuick/QQuickWindow>
#if defined(KOPUZ_WAYLAND) && QT_VERSION >= QT_VERSION_CHECK(6, 8, 0) && __has_include(<wayland-client.h>)
#include <QtWaylandClient/private/qwaylandwindow_p.h>
#define KOPUZ_WAYLAND_FRAME
#endif
#endif
#include <QtCore/QBuffer>
#include <QtCore/QMimeData>
#include <QtCore/QSaveFile>
#include <QtCore/QTranslator>
#include <QtGui/QClipboard>
#include <QtGui/QImage>
#include <QtGui/QFontInfo>
#include <QtGui/QIcon>
#include <QtQml/QQmlApplicationEngine>
#include <QtWidgets/QApplication>
#include <QtWidgets/QStyle>
#include <QtWidgets/QSizePolicy>

extern "C" {
char *kopuz_translate_text(const char *source);
void kopuz_free_string(char *ptr);
}

namespace {

QQmlApplicationEngine *g_engine = nullptr;

#ifdef Q_OS_MACOS
CGRect nativeFrame(id object)
{
#ifdef __x86_64__
    return reinterpret_cast<CGRect (*)(id, SEL)>(objc_msgSend_stret)(object, sel_registerName("frame"));
#else
    return reinterpret_cast<CGRect (*)(id, SEL)>(objc_msgSend)(object, sel_registerName("frame"));
#endif
}

// AppKit pins the traffic lights to the top of a standard titlebar. Grow their
// container to the height of our own bar so they sit on its center line.
void centerTrafficLights(id nsWindow, double height)
{
    if (height <= 0)
        return;
    using MsgId = id (*)(id, SEL);
    auto parent = [](id view) {
        return reinterpret_cast<MsgId>(objc_msgSend)(view, sel_registerName("superview"));
    };
    id container = nil;
    for (long button = 0; button < 3; ++button) {
        auto *view = reinterpret_cast<id (*)(id, SEL, long)>(objc_msgSend)(
            nsWindow, sel_registerName("standardWindowButton:"), button);
        if (!view)
            return;
        if (!container) {
            id directParent = parent(view);
            container = directParent ? parent(directParent) : nil;
            if (!container)
                return;
            auto frame = nativeFrame(container);
            const auto window = nativeFrame(nsWindow);
            if (frame.size.height != height || frame.origin.y != window.size.height - height) {
                frame.origin.y = window.size.height - height;
                frame.size.height = height;
                reinterpret_cast<void (*)(id, SEL, CGRect)>(objc_msgSend)(
                    container, sel_registerName("setFrame:"), frame);
            }
        }
        const auto frame = nativeFrame(view);
        const double y = qRound((height - frame.size.height) / 2);
        if (frame.origin.y != y)
            reinterpret_cast<void (*)(id, SEL, CGPoint)>(objc_msgSend)(
                view, sel_registerName("setFrameOrigin:"), CGPointMake(frame.origin.x, y));
    }
}

void applyMacTitlebar(QObject *root)
{
    if (QApplication::platformName() != "cocoa")
        return;
    const bool extended = root->property("macTitlebar").toBool();
#if QT_VERSION >= QT_VERSION_CHECK(6, 9, 0)
    // Main reserves room beside the traffic lights, not below the whole titlebar.
    // Re-apply after SafeArea updates on expose/fullscreen transitions because
    // setting 0 while topPadding is still 0 is a no-op in QQuickControl.
    if (extended && root->property("topPadding").toDouble() != 0.0)
        root->setProperty("topPadding", 0.0);
#endif
    auto *window = qobject_cast<QWindow *>(root);
    /* winId() creates a missing native window, and one closing still sends events here without end. */
    if (!window || !window->handle())
        return;
    auto *view = reinterpret_cast<id>(window->winId());
    if (!view)
        return;
    using MsgId = id (*)(id, SEL);
    auto *nsWindow = reinterpret_cast<MsgId>(objc_msgSend)(view, sel_registerName("window"));
    if (!nsWindow)
        return;
    // NSWindowTitleHidden = 1 hides the native title beside the traffic lights
    // while keeping the title in Mission Control and the Window menu.
    using MsgSetLong = void (*)(id, SEL, long);
    reinterpret_cast<MsgSetLong>(objc_msgSend)(
        nsWindow, sel_registerName("setTitleVisibility:"), extended ? 1L : 0L);
    if (extended && !window->windowStates().testFlag(Qt::WindowFullScreen))
        centerTrafficLights(nsWindow, root->property("titlebarHeight").toDouble());
}
#endif

class DesktopHints final : public QObject {
public:
    void attach(QObject *root)
    {
        new InputMode(root);
        root->installEventFilter(this);
#ifdef Q_OS_MACOS
        if (QApplication::platformName() == "cocoa") {
            QApplication::setQuitOnLastWindowClosed(false);
            // Cocoa forces this signal for a Dock reopen even when already active.
            // Activating the app through its mini player must not swap it for this window.
            connect(qApp, &QGuiApplication::applicationStateChanged, root, [root](Qt::ApplicationState state) {
                if (state != Qt::ApplicationActive)
                    return;
                for (const auto *window : QGuiApplication::topLevelWindows())
                    if (window->isVisible() && window->type() == Qt::Window)
                        return;
                QMetaObject::invokeMethod(root, "reopen");
            });
#if QT_VERSION >= QT_VERSION_CHECK(6, 9, 0)
            auto *sync = new QTimer(root);
            sync->setSingleShot(true);
            connect(sync, &QTimer::timeout, root, [root] { applyMacTitlebar(root); });
            QQmlProperty(root, "topPadding").connectNotifySignal(sync, SLOT(start()));
            QQmlProperty(root, "macTitlebar").connectNotifySignal(sync, SLOT(start()));
            QQmlProperty(root, "titlebarHeight").connectNotifySignal(sync, SLOT(start()));
            applyMacTitlebar(root);
#endif
        }
#endif
#ifdef Q_OS_LINUX
#ifdef KOPUZ_WAYLAND_FRAME
        auto *window = qobject_cast<QWindow *>(root);
        if (window && waylandWindow(window)) {
            auto *menu = new QTimer(window);
            menu->setSingleShot(true);
            connect(window, SIGNAL(windowMenuRequested()), menu, SLOT(start()));
            connect(menu, &QTimer::timeout, window, [window] {
                auto *platform = waylandWindow(window);
                if (platform && platform->shellSurface()) {
                    if (auto *seat = platform->display()->lastInputDevice())
                        platform->shellSurface()->showWindowMenu(seat);
                }
            });
            if (hasClientFrame()) {
                auto *update = new QTimer(window);
                update->setSingleShot(true);
                waylandUpdate = update;
                auto resize = [this, guard = QPointer<QWindow>(window)] {
                    if (!guard)
                        return;
                    auto *platform = waylandWindow(guard);
                    if (!platform)
                        return;
                    const int margin = guard->property("shadowMargin").toInt();
                    if (margin != appliedMargin || platform != appliedSurface) {
                        appliedMargin = margin;
                        appliedSurface = platform;
                        platform->setCustomMargins(QMargins(margin, margin, margin, margin));
                    }
                    const int inset = guard->property("inputInset").toInt();
                    const QRect area(QPoint(), guard->size());
                    guard->setMask(inset ? QRegion(area.adjusted(inset, inset, -inset, -inset)) : QRegion());
                };
                connect(update, &QTimer::timeout, this, resize);
                QQmlProperty(window, "shadowMargin").connectNotifySignal(update, SLOT(start()));
                connect(window, &QWindow::widthChanged, update, [update] { update->start(); });
                connect(window, &QWindow::heightChanged, update, [update] { update->start(); });
                resize();
            }
        }
#endif
        if (session.split(':').contains("GNOME", Qt::CaseInsensitive)) {
            auto *refresh = new QTimer(root);
            refresh->setSingleShot(true);
            connect(refresh, &QTimer::timeout, this, [this, root = QPointer<QObject>(root)] {
                if (!root)
                    return;
                const auto theme = root->property("iconTheme").toString();
                auto paths = QStandardPaths::locateAll(QStandardPaths::GenericDataLocation, QStringLiteral("icons"),
                                                       QStandardPaths::LocateDirectory);
                const QString legacy = QDir::homePath() + QStringLiteral("/.icons");
                if (QFileInfo(legacy).isDir())
                    paths.prepend(legacy);
                for (const auto &path : QIcon::themeSearchPaths())
                    if (!paths.contains(path))
                        paths << path;
                if (paths != QIcon::themeSearchPaths())
                    QIcon::setThemeSearchPaths(paths);
                if (theme != QIcon::themeName())
                    QIcon::setThemeName(theme);
                root->setProperty("desktopHints", values());
            });
            QQmlProperty(root, "iconTheme").connectNotifySignal(refresh, SLOT(start()));
            if (!root->property("iconTheme").toString().isEmpty())
                refresh->start();
        }
        if (!session.split(':').contains("KDE", Qt::CaseInsensitive))
            return;
        const QString dir = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation);
        const QString file = dir + "/kdeglobals";
        const QString kwin = dir + "/kwinrc";
        auto *watcher = new QFileSystemWatcher(this);
        auto *debounce = new QTimer(this);
        debounce->setSingleShot(true);
        debounce->setInterval(100);
        auto needsWatch = [watcher](const QString &path) {
            return !watcher->files().contains(path) && QFileInfo::exists(path);
        };
        auto refresh = [this, root = QPointer<QObject>(root), watcher, file, kwin, needsWatch] {
            if (!root)
                return;
            for (const auto &path : {file, kwin})
                if (needsWatch(path))
                    watcher->addPath(path);
            QSettings decoration(kwin, QSettings::IniFormat);
            decoration.beginGroup("org.kde.kdecoration2");
            const auto buttons = decoration.value("ButtonsOnLeft", "MS").toString() + ':'
                + decoration.value("ButtonsOnRight", "HIAX").toString();
            QSettings settings(file, QSettings::IniFormat);
            const auto rgb = settings.value("Colors:Window/DecorationFocus").toStringList();
            QString accent;
            if (rgb.size() == 3) {
                bool r, g, b;
                const QColor color(rgb[0].toInt(&r), rgb[1].toInt(&g), rgb[2].toInt(&b));
                if (r && g && b && color.isValid())
                    accent = color.name();
            }
            if (accent != kdeAccent || buttons != kdeButtons) {
                kdeAccent = accent;
                kdeButtons = buttons;
                root->setProperty("desktopHints", values());
            }
        };
        connect(debounce, &QTimer::timeout, this, refresh);
        connect(watcher, &QFileSystemWatcher::fileChanged, debounce, [debounce] { debounce->start(); });
        connect(watcher, &QFileSystemWatcher::directoryChanged, debounce, [debounce, file, kwin, needsWatch] {
            if (needsWatch(file) || needsWatch(kwin))
                debounce->start();
        });
        watcher->addPath(dir);
        refresh();
#endif
    }

    void prepareWindow() const
    {
#ifdef Q_OS_LINUX
        if (hasClientFrame() && QApplication::platformName().startsWith("wayland"))
            QQuickWindow::setDefaultAlphaBuffer(true);
#endif
    }

    QVariantMap values() const
    {
        const QFont font = QApplication::font();
        auto *style = QApplication::style();
        int spacing = style->pixelMetric(QStyle::PM_LayoutVerticalSpacing);
        if (spacing <= 0)
            spacing = style->layoutSpacing(QSizePolicy::DefaultType, QSizePolicy::DefaultType, Qt::Vertical);
        return {
#if defined(Q_OS_MACOS) && QT_VERSION >= QT_VERSION_CHECK(6, 9, 0)
            {"macTitlebar", QApplication::platformName() == "cocoa"},
#endif
            {"family", font.family()},
            {"pixels", QFontInfo(font).pixelSize()},
            {"spacing", spacing},
            // Fusion is the generic fallback and carries no desktop scrollbar preference.
            {"alwaysShowScrollbars", style->name().compare(QStringLiteral("fusion"), Qt::CaseInsensitive) != 0
                                         && !style->styleHint(QStyle::SH_ScrollBar_Transient)},
            {"animations", style->styleHint(QStyle::SH_Widget_Animation_Duration) != 0},
#ifdef Q_OS_LINUX
#ifdef KOPUZ_WAYLAND_FRAME
            {"waylandFrame", QApplication::platformName().startsWith("wayland")},
#endif
            {"kdeAccent", kdeAccent},
            {"kdeButtons", kdeButtons},
            {"windowIcons", windowIcons()},
            {"dpi", QApplication::primaryScreen() ? QApplication::primaryScreen()->logicalDotsPerInch() : 96.0},
#endif
            {"session", session}
        };
    }

    bool eventFilter(QObject *window, QEvent *event) override
    {
        switch (event->type()) {
#ifdef Q_OS_MACOS
        case QEvent::Expose:
        case QEvent::Resize:
        case QEvent::Show:
        case QEvent::WindowStateChange:
            applyMacTitlebar(window);
            break;
#endif
#ifdef KOPUZ_WAYLAND_FRAME
        case QEvent::Hide:
            appliedMargin = -1;
            appliedSurface = nullptr;
            break;
        case QEvent::PlatformSurface:
            appliedMargin = -1;
            appliedSurface = nullptr;
            if (waylandUpdate)
                waylandUpdate->start();
            break;
        case QEvent::Show:
            if (appliedMargin < 0 && waylandUpdate)
                waylandUpdate->start();
            break;
        case QEvent::Expose:
        case QEvent::Resize:
        case QEvent::WindowStateChange:
            if (auto *win = qobject_cast<QWindow *>(window)) {
                if (auto *platform = waylandWindow(win)) {
                    const bool tiled = !!platform->toplevelWindowTilingStates();
                    if (tiled != isTiled) {
                        isTiled = tiled;
                        window->setProperty("tiled", tiled);
                    }
                    if ((appliedMargin < 0 || platform != appliedSurface) && waylandUpdate)
                        waylandUpdate->start();
                }
            }
            break;
#endif
        case QEvent::ApplicationFontChange:
        case QEvent::ApplicationPaletteChange:
        case QEvent::ThemeChange:
        case QEvent::StyleChange:
            window->setProperty("desktopHints", values());
            break;
        default:
            break;
        }
        return false;
    }

private:
    const QString session = qEnvironmentVariable("XDG_CURRENT_DESKTOP", qEnvironmentVariable("XDG_SESSION_DESKTOP"));
#ifdef Q_OS_LINUX
#ifdef KOPUZ_WAYLAND_FRAME
    int appliedMargin = -1;
    QPointer<QtWaylandClient::QWaylandWindow> appliedSurface;
    QPointer<QTimer> waylandUpdate;
    bool isTiled = false;
    static QtWaylandClient::QWaylandWindow *waylandWindow(QWindow *window)
    {
        if (!window)
            return nullptr;
        auto *native = window->nativeInterface<QNativeInterface::Private::QWaylandWindow>();
        return qobject_cast<QtWaylandClient::QWaylandWindow *>(native);
    }
#endif
    QVariantMap windowIcons() const
    {
        const auto desktops = session.split(':');
        const bool gnome = desktops.contains("GNOME", Qt::CaseInsensitive);
        QVariantMap icons;
        if (!gnome && !desktops.contains("KDE", Qt::CaseInsensitive))
            return icons;
        for (auto action : {"close", "minimize", "maximize", "restore"}) {
            const QString name = QStringLiteral("window-") + action + (gnome ? "-symbolic" : "");
            // Quick's icon loader can miss platform-engine icons. Use the same decoded
            // pixels we checked, and change the URL when the live theme changes.
            const auto pixmap = QIcon::fromTheme(name).pixmap(QSize(16, 16), qApp->devicePixelRatio());
            // Without Qt's SVG image plugin, KDE's icon engine returns a blank pixmap for
            // Breeze's SVG-only symbols instead of a null one.
            const auto image = pixmap.toImage().convertToFormat(QImage::Format_ARGB32);
            bool painted = false;
            for (int y = 0; y < image.height() && !painted; ++y)
                for (int x = 0; x < image.width() && !painted; ++x)
                    painted = qAlpha(image.pixel(x, y)) != 0;
            QBuffer buffer;
            if (painted && buffer.open(QIODevice::WriteOnly) && pixmap.save(&buffer, "PNG"))
                icons.insert(name, QStringLiteral("data:image/png;base64,") + QString::fromLatin1(buffer.data().toBase64()));
        }
        return icons;
    }
    bool hasClientFrame() const
    {
        const auto desktops = session.split(':');
        return desktops.contains("GNOME", Qt::CaseInsensitive) || desktops.contains("KDE", Qt::CaseInsensitive);
    }
    QString kdeButtons;
    QString kdeAccent;
#endif
};

class KopuzTranslator final : public QTranslator {
public:
    using QTranslator::QTranslator;

    QString translate(const char *context, const char *sourceText,
                      const char *disambiguation, int n) const override
    {
        Q_UNUSED(context);
        Q_UNUSED(disambiguation);
        Q_UNUSED(n);
        if (!sourceText || !*sourceText) {
            return {};
        }
        char *translated = kopuz_translate_text(sourceText);
        if (!translated) {
            return {};
        }
        QString out = QString::fromUtf8(translated);
        kopuz_free_string(translated);
        return out;
    }
};

} // namespace

extern "C" bool kopuz_export_image(const unsigned char *data, size_t size,
                                   const char *path, size_t len)
{
    if (!data && size > 0)
        return false;
    const auto image = QImage::fromData(QByteArrayView(reinterpret_cast<const char *>(data), size));
    if (image.isNull())
        return false;
    if (!len) {
        auto *clipboard = QApplication::clipboard();
        if (!clipboard)
            return false;
        QBuffer png;
        if (!png.open(QIODevice::WriteOnly) || !image.save(&png, "PNG"))
            return false;
        auto *mime = new QMimeData;
        mime->setImageData(image);
        mime->setData(QStringLiteral("image/png"), png.data());
        clipboard->setMimeData(mime);
        const auto copied = clipboard->image();
        return !copied.isNull() && copied.size() == image.size()
            && copied.convertToFormat(QImage::Format_ARGB32_Premultiplied)
                == image.convertToFormat(QImage::Format_ARGB32_Premultiplied);
    }
    if (!path)
        return false;
    QSaveFile file(QString::fromUtf8(path, len));
    return file.open(QIODevice::WriteOnly) && image.save(&file, "PNG") && file.commit();
}

extern "C" void kopuz_retranslate()
{
    if (g_engine) {
        g_engine->retranslate();
    }
}

extern "C" int kopuz_exec(const char *url, const char *open)
{
    static int argc = 1;
    static char name[] = "kopuz-qt";
    static char *argv[] = { name, nullptr };
    QApplication app(argc, argv);
    const auto message = QJsonDocument::fromJson(open).object();
    const auto nameShown = message["name"].toString();
    QApplication::setApplicationName(nameShown);
    QApplication::setApplicationDisplayName(nameShown);
    QApplication::setOrganizationName(QStringLiteral("Kopuz"));
    QApplication::setDesktopFileName(message["desktop"].toString());
    QApplication::setWindowIcon(QIcon(QStringLiteral(":/qt/qml/Kopuz/assets/logo.png")));
    OpenRequests requests(message["address"].toString(), message["tcp"].toBool());
    app.installEventFilter(&requests);
    if (requests.handedOff(message["launch"].toObject()))
        return 0;
    KopuzTranslator translator;
    app.installTranslator(&translator);
    DesktopHints hints;
    hints.prepareWindow();
    QQmlApplicationEngine engine;
    g_engine = &engine;
    engine.setInitialProperties({{"desktopHints", hints.values()}});
    engine.load(QUrl(QString::fromUtf8(url)));
    if (engine.rootObjects().isEmpty()) {
        g_engine = nullptr;
        return 1;
    }
    hints.attach(engine.rootObjects().first());
    requests.attach(engine.rootObjects().first());
    int code = app.exec();
    g_engine = nullptr;
    return code;
}
