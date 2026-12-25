import QtQuick
import QtQuick.Controls
import LiveDebug 1.0

MenuSeparator {
    implicitHeight: visible ? 9 : 0
    height: visible ? 9 : 0
    topPadding: visible ? 4 : 0
    bottomPadding: visible ? 4 : 0
    leftPadding: 8
    rightPadding: 8
    contentItem: Rectangle {
        implicitHeight: 1
        color: Theme.withAlpha(Theme.border, 0.55)
    }
    background: Item {}
}
