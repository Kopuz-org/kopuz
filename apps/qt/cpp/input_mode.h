#pragma once

#include <QtCore/QCoreApplication>
#include <QtCore/QEvent>
#include <QtCore/QVariant>
#include <QtGui/QMouseEvent>

// A click outside a focusable control need not move Qt's active focus.
class InputMode final : public QObject {
public:
    explicit InputMode(QObject *window) : QObject(window)
    {
        QCoreApplication::instance()->installEventFilter(this);
    }

    bool eventFilter(QObject *, QEvent *event) override
    {
        if ((event->type() == QEvent::MouseButtonPress || event->type() == QEvent::MouseButtonDblClick)
            && static_cast<QMouseEvent *>(event)->source() == Qt::MouseEventSynthesizedByQt)
            return false;
        update(event->type());
        return false;
    }

    void update(QEvent::Type type)
    {
        switch (type) {
        case QEvent::KeyPress:
        case QEvent::ShortcutOverride:
            setMode(Keyboard);
            break;
        case QEvent::TouchBegin:
            setMode(Touch);
            break;
        case QEvent::MouseButtonPress:
        case QEvent::MouseButtonDblClick:
        case QEvent::TabletPress:
        case QEvent::Wheel:
            setMode(Pointer);
            break;
        default:
            break;
        }
    }

private:
    enum Mode { Pointer, Keyboard, Touch };
    Mode mode = Pointer;
    void setMode(Mode next)
    {
        if (mode == next)
            return;
        mode = next;
        parent()->setProperty("keyboardNavigation", mode == Keyboard);
        parent()->setProperty("touchNavigation", mode == Touch);
    }
};
