import QtQuick
import QtQuick.Controls
import LiveDebug 1.0

// Dark Material Design 3 Menu (1:1 Python make_themed_menu — eliminates bright white Qt default menus)
Menu {
    id: menu
    topPadding: 5
    bottomPadding: 5
    leftPadding: 5
    rightPadding: 5
    palette.window: Theme.headBg
    palette.windowText: Theme.fg
    palette.text: Theme.fg
    palette.buttonText: Theme.fg
    palette.highlight: Theme.selBg
    palette.highlightedText: Theme.containerText

    delegate: ThemedMenuItem {}

    background: Rectangle {
        implicitWidth: 196
        radius: 12
        color: Theme.glassPopup
        border.width: 1
        border.color: Theme.glassBorder
    }
}
