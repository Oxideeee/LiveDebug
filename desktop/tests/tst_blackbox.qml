import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    width: 800
    height: 600
    BlackBox {
        id: panel
        recording: QtObject {
            property bool active: false
            function blackboxCommand(raw) {
                const q = JSON.parse(raw)
                if (q.action === "enable") active = true
                if (q.action === "disable") active = false
                return JSON.stringify({ok:true, enabled:active, items:[
                    {id:"1-2", created_ms:1000, source:"x", trigger:0.1, frames:32, gaps:1}
                ]})
            }
        }
    }
    TestCase {
        name: "BlackBoxPanel"
        when: windowShown
        function test_openAndToggle() {
            panel.open()
            tryCompare(panel, "opened", true)
            compare(panel.armed, false)
            compare(panel.captures.length, 1)
            panel.request({action:"enable"})
            compare(panel.armed, true)
            panel.close()
            tryCompare(panel, "visible", false)
            compare(panel.recording.active, true)
            panel.request({action:"disable"})
            compare(panel.armed, false)
        }
    }
}
