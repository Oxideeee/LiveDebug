import QtQuick
import LiveDebug 1.0

Transition {
    id: motion
    property bool closing: false
    property bool compact: false
    readonly property int ms: compact ? Theme.microAnimMs : closing ? Math.round(Theme.animMs * 0.72) : Theme.animMs
    ParallelAnimation {
        NumberAnimation {
            property: "opacity"
            from: motion.closing ? 1 : 0
            to: motion.closing ? 0 : 1
            duration: motion.ms
            easing.type: motion.closing ? Easing.InCubic : Easing.OutCubic
        }
        NumberAnimation {
            property: "scale"
            from: motion.closing ? 1 : motion.compact ? 0.985 : 0.96
            to: motion.closing ? (motion.compact ? 0.985 : 0.97) : 1
            duration: motion.ms
            easing.type: motion.closing ? Easing.InCubic : Easing.OutCubic
        }
    }
}
