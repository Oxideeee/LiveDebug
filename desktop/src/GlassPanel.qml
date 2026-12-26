import QtQuick
import LiveDebug 1.0

Rectangle {
    id: panel
    property bool underlay: false
    // A second popup must mask the controls below it, even at minimum glass opacity.
    readonly property real fillAlpha: underlay ? 1 : Theme.glassPopup.a
    radius: Theme.radiusLg
    border.color: Theme.glassBorder
    gradient: Gradient {
        GradientStop { position: 0; color: Theme.withAlpha(Theme.mix(Theme.headBg, Theme.primary, 0.055), panel.fillAlpha) }
        GradientStop { position: 1; color: Theme.withAlpha(Theme.headBg, panel.fillAlpha) }
    }
}
