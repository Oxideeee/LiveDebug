import QtQuick
import LiveDebug 1.0

Canvas {
    property color baseColor: Theme.winBg
    property color accent: Theme.primary
    property color container: Theme.primaryContainer
    property bool dark: Theme.isDark
    property real contrast: Theme.uiContrast
    onBaseColorChanged: requestPaint()
    onAccentChanged: requestPaint()
    onContainerChanged: requestPaint()
    onDarkChanged: requestPaint()
    onContrastChanged: requestPaint()
    onVisibleChanged: if (visible) requestPaint()
    onPaint: {
        if (!width || !height) return
        const ctx = getContext("2d")
        ctx.fillStyle = baseColor
        ctx.fillRect(0, 0, width, height)
        const gain = (dark ? 1 : 0.66) * Math.sqrt(contrast)
        function tint(offset) {
            return Qt.hsva((accent.hsvHue + offset + 1) % 1, accent.hsvSaturation, accent.hsvValue, 1)
        }
        function cloud(x, y, rx, ry, angle, color, strength) {
            ctx.save()
            ctx.translate(width*x, height*y)
            ctx.rotate(angle)
            ctx.scale(width*rx, height*ry)
            const g = ctx.createRadialGradient(0, 0, 0, 0, 0, 1)
            for (const stop of [[0,1],[0.18,0.92],[0.42,0.58],[0.68,0.21],[0.86,0.045],[1,0]])
                g.addColorStop(stop[0], Theme.withAlpha(color, gain*strength*stop[1]))
            ctx.fillStyle = g
            ctx.fillRect(-1,-1,2,2)
            ctx.restore()
        }
        cloud(0.39,0.46,0.64,0.52,-0.21,container,0.32)
        cloud(0.28,0.59,0.41,0.29,-0.37,tint(-0.066),0.083)
        cloud(0.68,0.38,0.49,0.34,0.28,tint(0.098),0.105)
        cloud(0.56,0.69,0.4,0.39,-0.5,container,0.23)
        cloud(0.49,0.44,0.34,0.24,0.13,accent,0.056)
        ctx.save()
        ctx.scale(width,height)
        const shade = ctx.createRadialGradient(0.48,0.49,0.23,0.48,0.49,0.73)
        shade.addColorStop(0,"transparent")
        shade.addColorStop(1,Theme.withAlpha("#050917",dark ? 0.22 : 0.055))
        ctx.fillStyle = shade
        ctx.fillRect(0,0,1,1)
        ctx.restore()
    }
}
