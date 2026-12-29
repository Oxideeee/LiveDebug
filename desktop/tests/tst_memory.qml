import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    width: 840; height: 480
    QtObject {
        id: device
        property bool fail: false
        property var writes: []
        function readMemoryPage(addr, size, unit, previous) {
            if (fail) return JSON.stringify({ok:false,error:"offline"})
            return JSON.stringify({ok:true,base_addr:addr,page_size:size,unit_bytes:unit,
                raw_hex:"AA".repeat(size),rows:[{addr:"0x20000000",ascii:"",cells:[{text:"AA"}]}]})
        }
        function writeMemoryBytes(addr, bytes) {
            writes.push([addr, bytes])
            return ""
        }
    }
    MemView {
        id: page
        anchors.fill: parent
        backend: device
        symbols: []
        collecting: false
        demoMode: true
        initialState: ({})
    }
    TestCase {
        name: "MemoryPage"
        when: windowShown
        function init() {
            device.fail = false
            device.writes = []
            page.restore()
        }
        function test_pageOverflow() {
            page.jumpTo(0xfffffff0, "")
            compare(page.rows.length, 0)
            verify(page.statusText.includes("32"))
        }
        function test_failedJump() {
            page.editingCell = true
            device.fail = true
            page.jumpTo(0x20000100, "")
            page.writeCellValue(0,0,"AA")
            compare(device.writes.length, 0)
            compare(page.rows.length, 0)
            compare(page.lastRawHex, "")
            verify(!page.editingCell)
        }
        function test_widthAndAddress() {
            page.writeCellValue(0,0,"123")
            page.writeCellValue(0,1,"01")
            page.unitBytes = 2
            page.writeCellValue(0,0,"1234")
            compare(device.writes.length, 0)
            page.refreshMemory()
            page.writeCellValue(0,0,"0x1234")
            compare(device.writes, [[0x20000000,"34 12"]])
            verify(isNaN(page.parseAddr("0x2000zz")))
        }
    }
}
