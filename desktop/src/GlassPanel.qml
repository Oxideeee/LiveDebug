import QtQuick
import LiveDebug 1.0

Rectangle {
    property bool underlay: false
    Rectangle {
        anchors.fill: parent; z: -1; radius: parent.radius
        visible: parent.underlay
        color: Theme.withAlpha(Theme.headBg, 0.72)
    }
    radius: Theme.radiusLg
    border.color: Theme.glassBorder
    gradient: Gradient {
        GradientStop { position: 0; color: Theme.withAlpha(Theme.mix(Theme.headBg, Theme.primary, 0.055), Theme.glassPopup.a) }
        GradientStop { position: 1; color: Theme.glassPopup }
    }
}
