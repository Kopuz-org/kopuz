#include <QtGui/QWheelEvent>
#include <QtQml/QQmlContext>
#include <QtQml/QQmlEngine>
#include <QtQuick/QQuickItem>
#include <QtQuick/QQuickWindow>
#include <QtQuickTest/quicktest.h>

// TestCase.mouseWheel only supplies angleDelta. Send pixels and gesture phases
// through the window so Qt performs the same hit testing as a trackpad.
class WheelInput final : public QObject {
    Q_OBJECT
public slots:
    void qmlEngineAvailable(QQmlEngine *engine)
    {
        engine->rootContext()->setContextProperty("wheelInput", this);
    }

    void send(QQuickItem *item, QPoint pixels, QPoint angle, int phase, int modifiers)
    {
        const auto center = item->boundingRect().center();
        QWheelEvent event(item->mapToScene(center), item->mapToGlobal(center), pixels, angle,
                          Qt::NoButton, Qt::KeyboardModifiers(modifiers), Qt::ScrollPhase(phase), false);
        QCoreApplication::sendEvent(item->window(), &event);
    }
};

QUICK_TEST_MAIN_WITH_SETUP(WheelEvents, WheelInput)
#include "wheel.moc"
