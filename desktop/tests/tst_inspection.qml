import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    width: 760
    height: 800
    Item {
        id: stacked
        width: 120; height: 80
        Rectangle { id: backdrop; anchors.fill: parent; color: "red" }
        GlassPanel { anchors.fill: parent; underlay: true }
    }
    TargetPopover {
        id: popup
        backend: QtObject {
            property string requested: ""
            property string reply: ""
            function recent(action, path) { return [] }
            function inspectTarget(source, elf) { requested = elf; return "" }
            function takeInspection() { const value = reply; reply = ""; return value }
        }
        projectPath: "/tmp/debug.livedebug"
        elfPath: "firmware.elf"
        deviceName: "STM32F407IG"
        probeType: "jlink"
        probeSerial: ""
        speedKhz: 4000
        pollMs: 0.5
        autoReloadElf: false
    }
    TestCase {
        name: "TargetCheck"
        when: windowShown
        function test_maskPixels() {
            waitForRendering(stacked)
            const first = grabImage(stacked)
            backdrop.color = "lime"
            waitForRendering(backdrop)
            const second = grabImage(stacked)
            verify(first.red(0, 0) > second.red(0, 0))
            for (const y of [4, 40, 75])
                compare(first.pixel(60, y), second.pixel(60, y))
        }
        function test_inspect() {
            popup.open()
            tryCompare(popup, "opened", true)
            const button = findChild(popup, "inspectTargetButton")
            const details = findChild(popup, "targetInspection")
            verify(!!button && !!details)
            verify(!button.enabled)
            popup.hardwareConnected = true
            verify(button.enabled)
            button.clicked()
            tryCompare(details, "opened", true)
            const original = Theme.config
            try {
                Theme.config = Object.assign({}, original, {glass_opacity: 45})
                fuzzyCompare(popup.background.fillAlpha, 0.45, 0.005)
                for (const stop of details.background.gradient.stops)
                    compare(stop.color.a, 1)
            } finally {
                Theme.config = original
            }
            verify(!button.enabled)
            compare(popup.backend.requested, "firmware.elf")
            for (const status of ["mismatch", "unknown", "match"]) {
                popup.backend.reply = JSON.stringify({check: {status, message: "测试"}})
                tryVerify(() => details.check.status === status)
                verify(button.enabled)
                details.run()
                verify(!button.enabled)
            }
            popup.hardwareConnected = false
            tryCompare(details, "visible", false)
            verify(!button.enabled)
            popup.close()
        }
    }
}
