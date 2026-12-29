import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    SvdView {
        id: panel
        backend: QtObject {
            id: mock
            property var writes: []
            signal svdLoaded(int reqId, string jsonText)
            function discoverSvds(source, hint) { return "[]" }
            function loadSvd(id, source, path) {}
            function readSvdRegisters(addrs) { return "{}" }
            function writeSvdRegister(addr, value, bits) {
                writes.push([addr, value, bits])
                return ""
            }
        }
        hardwareConnected: true
        collecting: false
        demoMode: false
        projectSource: ""
        initialState: ({})
        panelIndex: 0
    }
    TestCase {
        name: "SvdWrite"
        property var reg
        property var field
        function init() {
            mock.writes = []
            panel.device = null
            panel.loading = false
            panel.regValues = ({"4": 0xa5})
            reg = {addr: 4, size_bits: 8, access: "RW", name: "R"}
            field = {bit_offset: 4, bit_width: 3, access: "RW", name: "F"}
        }
        function test_register() {
            panel.commitRegisterWrite(reg, "0b1111_1111")
            panel.commitRegisterWrite(Object.assign({}, reg, {size_bits: 16}), "65_535")
            panel.commitRegisterWrite(Object.assign({}, reg, {addr: 0xfffffffc, size_bits: 32}), "0xFFFF_FFFF")
            compare(mock.writes, [[4,255,8], [4,65535,16], [4294967292,4294967295,32]])
        }
        function test_invalid() {
            for (const s of ["", "0x", "0b2", "1.", "+1", "-1", "1e2", "1foo", "_1",
                             "1_", "0x_1", "1__2", "256", "0x100000000"]) {
                panel.commitRegisterWrite(reg, s)
                panel.commitFieldWrite(reg, field, s)
            }
            for (const patch of [{addr: -1}, {addr: 1.5}, {addr: 4294967296}, {addr: null},
                                 {size_bits: 24}, {addr: 3, size_bits: 16}, {access: "RO"}]) {
                panel.commitRegisterWrite(Object.assign({}, reg, patch), "1")
                panel.commitFieldWrite(Object.assign({}, reg, patch), field, "1")
            }
            compare(mock.writes.length, 0)
        }
        function test_field() {
            panel.commitFieldWrite(reg, field, "7")
            panel.commitFieldWrite(Object.assign({}, reg, {size_bits: 32}), Object.assign({}, field, {bit_offset: 29}), "4")
            compare(mock.writes, [[4,245,8], [4,0x800000a5,32]])
        }
        function test_unsafeField() {
            panel.includeSideEffects = true
            panel.commitFieldWrite(reg, field, "8")
            for (const patch of [{access: "WO"}, {access: "WO1"}, {read_action: "clear"},
                                 {fields: [{access: "WO"}]}, {modified_write_values: "oneToClear"}])
                panel.commitFieldWrite(Object.assign({}, reg, patch), field, "0")
            for (const patch of [{bit_offset: -1}, {bit_width: 0}, {bit_width: 5},
                                 {bit_width: 1.5}, {access: "RO"}, {access: "WO"}])
                panel.commitFieldWrite(reg, Object.assign({}, field, patch), "0")
            for (const v of [undefined, null, "0", false, NaN, -1, 1.2, 256]) {
                panel.regValues = ({"4": v})
                panel.commitFieldWrite(reg, field, "0")
            }
            compare(mock.writes.length, 0)
        }
        function test_aliasWidths() {
            panel.device = {peripherals: [{name: "P", registers: [reg, Object.assign({},reg,{size_bits:32})]}]}
            panel.refreshRegisters()
            verify(!panel.canWriteField(reg,field))
        }
        function test_failedRefresh() {
            panel.device = {peripherals: [{name: "P", registers: [reg]}]}
            panel.refreshRegisters()
            panel.commitFieldWrite(reg, field, "1")
            compare(mock.writes.length, 0)
        }
    }
}
