#include "../cpp/input_mode.h"
#include <QtCore/QPointer>
#include <QtGui/QPointingDevice>
#include <QtGui/QWheelEvent>
#include <QtQml/QQmlContext>
#include <QtQml/QQmlEngine>
#include <QtQuick/QQuickItem>
#include <QtQuick/QQuickWindow>
#include <QtQuickTest/quicktest.h>
#include <QtWidgets/QApplication>

// TestCase.mouseWheel only supplies angleDelta. Send pixels and gesture phases
// through the window so Qt performs the same hit testing as a trackpad.
class WheelInput final : public QObject {
    Q_OBJECT
    QPointer<InputMode> mode;
    QPointingDevice touchpad { QStringLiteral("touchpad"), 1, QInputDevice::DeviceType::TouchPad,
        QPointingDevice::PointerType::Finger, QInputDevice::Capability::Position | QInputDevice::Capability::Scroll,
        2, 0 };
public slots:
    void qmlEngineAvailable(QQmlEngine *engine)
    {
        engine->rootContext()->setContextProperty("wheelInput", this);
    }

    void inputMode(QObject *window, QString type)
    {
        if (!mode || mode->parent() != window)
            mode = new InputMode(window);
        mode->update(type == "keys" ? QEvent::KeyPress : type == "touch" ? QEvent::TouchBegin : QEvent::MouseButtonPress);
    }

    void send(QQuickItem *item, QPoint pixels, QPoint angle, int phase, int modifiers)
    {
        const auto center = item->boundingRect().center();
        QWheelEvent event(item->mapToScene(center), item->mapToGlobal(center), pixels, angle,
                          Qt::NoButton, Qt::KeyboardModifiers(modifiers), Qt::ScrollPhase(phase), false);
        QCoreApplication::sendEvent(item->window(), &event);
    }

    // Wayland laptops share a TouchPad-typed seat device across touchpad and external mouse wheels.
    void sendWaylandMouse(QQuickItem *item, QPoint pixels, QPoint angle)
    {
        const auto center = item->boundingRect().center();
        QWheelEvent event(item->mapToScene(center), item->mapToGlobal(center), pixels, angle,
                          Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false,
                          Qt::MouseEventNotSynthesized, &touchpad);
        QCoreApplication::sendEvent(item->window(), &event);
    }
};

// Qt Labs Platform falls back to widget menus when the test platform has no native ones.
int main(int argc, char **argv)
{
    QApplication app(argc, argv);
    WheelInput setup;
    return quick_test_main_with_setup(argc, argv, "DesktopInput", nullptr, &setup);
}
#include "wheel.moc"
