import QtQuick
import QtQuick.Controls
import LiveDebug 1.0

Button {
    id: control
    property string variant: "tonal" // "primary" | "tonal" | "ghost" | "danger" | "ok"
    property int cornerRadius: Theme.radiusPill
    property bool compact: false

    implicitHeight: compact ? 28 : 32
    leftPadding: compact ? 10 : 14
    rightPadding: compact ? 10 : 14
    topPadding: 0
    bottomPadding: 0
    hoverEnabled: true

    readonly property color fillNormal: {
        if (variant === "primary") return Theme.primary
        if (variant === "danger") return Theme.withAlpha(Theme.danger, Theme.isDark ? 0.22 : 0.18)
        if (variant === "ok") return Theme.withAlpha(Theme.ok, Theme.isDark ? 0.22 : 0.18)
        if (variant === "ghost") return "transparent"
        return highlighted ? Theme.primaryContainer : Theme.btnBg
    }
    readonly property color fillHover: {
        if (variant === "primary") return Theme.primaryActive
        if (variant === "danger") return Theme.withAlpha(Theme.danger, Theme.isDark ? 0.34 : 0.28)
        if (variant === "ok") return Theme.withAlpha(Theme.ok, Theme.isDark ? 0.34 : 0.28)
        if (variant === "ghost") return Theme.withAlpha(Theme.hover, 0.72)
        return highlighted ? Theme.btnActive : Theme.hover
    }
    readonly property color textTint: {
        if (variant === "primary") return Theme.primaryText
        if (variant === "danger") return Theme.danger
        if (variant === "ok") return Theme.ok
        return highlighted ? Theme.containerText : Theme.fg
    }

    contentItem: Text {
        text: control.text
        font.pixelSize: control.compact ? 12 : 13
        font.weight: control.variant === "primary" || control.highlighted ? Font.DemiBold : Font.Medium
        color: control.enabled ? control.textTint : Theme.muted
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }

    background: Rectangle {
        radius: control.cornerRadius
        color: !control.enabled ? Theme.withAlpha(Theme.btnBg, 0.45)
             : control.down ? Theme.btnActive
             : control.hovered ? control.fillHover
             : control.fillNormal
        border.width: control.variant === "ghost" && !control.hovered ? 0 : 1
        border.color: control.variant === "primary" ? "transparent"
                    : control.variant === "danger" ? Theme.withAlpha(Theme.danger, 0.55)
                    : control.variant === "ok" ? Theme.withAlpha(Theme.ok, 0.55)
                    : control.highlighted ? Theme.withAlpha(Theme.primary, 0.48)
                    : Theme.glassBorder
        Behavior on color { ColorAnimation { duration: Theme.microAnimMs } }
        Behavior on border.color { ColorAnimation { duration: Theme.microAnimMs } }
    }
}
