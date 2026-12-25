import QtQuick
import QtQuick.Controls
import LiveDebug 1.0

// Sleek dark Material Design 3 Slider matching Python qt_theme.py QSlider (Screenshot 13)
Slider {
    id: control
    implicitHeight: 24

    background: Rectangle {
        x: control.leftPadding
        y: control.topPadding + control.availableHeight / 2 - height / 2
        width: control.availableWidth
        height: 4
        radius: 2
        color: Theme.withAlpha(Theme.border, 0.72)

        Rectangle {
            width: control.visualPosition * parent.width
            height: parent.height
            radius: 2
            color: Theme.primary
        }
    }

    handle: Rectangle {
        x: control.leftPadding + control.visualPosition * (control.availableWidth - width)
        y: control.topPadding + control.availableHeight / 2 - height / 2
        width: 14
        height: 14
        radius: 7
        color: control.pressed ? Theme.primaryActive : Theme.primary
        border.width: 2
        border.color: Theme.winBg
    }
}
