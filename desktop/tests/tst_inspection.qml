import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    width: 760
    height: 800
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
