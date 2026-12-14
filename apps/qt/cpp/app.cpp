#include <QtGui/QIcon>
#include <QtQml/QQmlApplicationEngine>
#include <QtWidgets/QApplication>

extern "C" int kopuz_exec(const char *url)
{
    static int argc = 1;
    static char name[] = "kopuz-qt";
    static char *argv[] = { name, nullptr };
    QApplication app(argc, argv);
    QApplication::setApplicationName(QStringLiteral("Kopuz"));
    QApplication::setOrganizationName(QStringLiteral("Kopuz"));
    QApplication::setDesktopFileName(QStringLiteral("moe.kopuz.kopuz.qt"));
    QApplication::setWindowIcon(QIcon(QStringLiteral(":/qt/qml/Kopuz/assets/logo.png")));
    QQmlApplicationEngine engine;
    engine.load(QUrl(QString::fromUtf8(url)));
    if (engine.rootObjects().isEmpty()) {
        return 1;
    }
    return app.exec();
}
