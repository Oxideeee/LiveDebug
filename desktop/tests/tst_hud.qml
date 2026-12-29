import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    width: 720
    height: 680
    HudCapsule {
        id: hud
        backend: QtObject {
            property var reads: ({count:0})
            function readRawHex(addr, len) { ++reads.count; return "00000000" }
        }
        collapsed: false
        live: true
        hardwareConnected: false
        tick: 0
        formats: []
        typeFormatter: w => w.dtype
        valueFormatter: w => "0"
        watches: []
        symbols: []
    }
    SignalSpy { id: writes; target: hud; signalName: "writeRequested" }
    TestCase {
        name: "HudScroll"
        when: windowShown
        property var list
        function test_directDoubleClick() {
            const rows = roots.slice()
            rows[52] = {name:"gain",dtype:"f32",count:1,size:4,addr:0x20000000}
            hud.watches = rows
            hud.hardwareConnected = true
            writes.clear()
            try {
                list.forceLayout()
                wait(100)
                const row = list.itemAtIndex(52)
                const value = findChild(row,"hudValue")
                verify(!!value)
                mouseDoubleClickSequence(value, value.width/2, value.height/2, Qt.LeftButton)
                compare(row.editingInline,true)
                keyClick(Qt.Key_7)
                keyClick(Qt.Key_Return)
                compare(writes.count,1)
                compare(writes.signalArguments[0][0].addr,0x20000000)
                compare(writes.signalArguments[0][1],"7")
                row.beginInlineEdit()
                hud.hardwareConnected = false
                compare(row.editingInline,false)
                row.beginInlineEdit()
                compare(row.editingInline,false)
                compare(writes.count,1)
            } finally {
                hud.hardwareConnected = false
                hud.watches = roots
            }
        }
        function test_writeTarget() {
            verify(hud.writableScalar({addr:0x20000000,count:1}))
            verify(!hud.writableScalar({addr:0,is_dynamic_ptr:true}))
            verify(!hud.writableScalar({addr:0x20000000,is_dynamic_ptr:true}))
            verify(!hud.writableScalar({addr:0x20000000,count:3}))
        }
        property var roots
        function initTestCase() {
            const rows=[]
            for (let i=0;i<80;i++)
                rows.push({name:"sensor"+i,dtype:"struct",is_struct:true,size:32,addr:4096+i*32})
            hud.symbols=[
                {name:"sensor52.samples",member:true,dtype:"u32",count:64,size:256,addr:5760},
                {name:"sensor52.status",member:true,dtype:"u32",size:4,addr:6016}
            ]
            roots=rows
            hud.watches=rows
            list=findChild(hud,"hudTreeList")
            verify(!!list)
            tryCompare(list,"count",80)
            wait(350)
        }
        function init() {
            hud.watches=roots
            hud.expandedMap=({})
            hud.aiMode=false
            tryCompare(list,"count",80)
            list.positionViewAtIndex(52,ListView.Center)
            list.forceLayout()
            list.contentY+=7
            wait(30)
            verify(list.contentY-list.originY>1000)
        }
        function toggle(index,byName) {
            const row=list.itemAtIndex(index)
            verify(!!row)
            const p=row.caretCenter()
            const local=list.mapFromItem(null,p.x,p.y)
            mouseClick(list,local.x+(byName ? 40 : 0),local.y,Qt.LeftButton)
        }
        function checkAnchor(offset) {
            list.forceLayout()
            fuzzyCompare(list.contentY-list.originY,offset,1)
            verify(!!list.itemAtIndex(52))
        }
        function test_nested_data() {
            return [{tag:"watch",ai:false},{tag:"ai",ai:true}]
        }
        function test_nested(data) {
            hud.aiMode=data.ai
            const offset=list.contentY-list.originY
            for (const [index,expected] of [[52,82],[53,146],[53,82],[52,80]]) {
                toggle(index,index===53)
                tryCompare(list,"count",expected)
                wait(35)
                checkAnchor(offset)
            }
        }
        function test_collapseNearEnd() {
            hud.watches=roots.slice(0,54)
            hud.expandedMap=({"sensor52":true,"sensor52.samples":true})
            tryCompare(list,"count",120)
            list.positionViewAtIndex(52,ListView.Center)
            list.forceLayout()
            wait(30)
            toggle(52,false)
            tryCompare(list,"count",54)
            wait(100)
            fuzzyCompare(list.contentY-list.originY,list.contentHeight-list.height,1)
            verify(!!list.itemAtIndex(52))
        }
        function test_repeatedMember() {
            // The same array can also be watched independently above the parent.
            hud.watches=[hud.symbols[0]].concat(roots)
            hud.expandedMap=({"sensor52":true})
            tryCompare(list,"count",83)
            list.positionViewAtIndex(54,ListView.Center)
            list.forceLayout()
            wait(30)
            const y=list.itemAtIndex(54).caretCenter().y
            toggle(54,false)
            wait(60)
            const i=hud.flatRows.findIndex(r=>!r.isRoot && r.key==="sensor52.samples")
            verify(i>0 && hud.flatRows[i].expanded)
            verify(!!list.itemAtIndex(i))
            fuzzyCompare(list.itemAtIndex(i).caretCenter().y,y,1)
            toggle(i,false)
            wait(60)
            fuzzyCompare(list.itemAtIndex(54).caretCenter().y,y,1)
        }
        function test_watchExpandedMember() {
            hud.expandedMap=({"sensor52":true})
            tryCompare(list,"count",82)
            list.positionViewAtIndex(52,ListView.Center)
            list.forceLayout()
            wait(30)
            const offset=list.contentY-list.originY
            // Project.qml appends a root when the user watches a member.
            hud.watches=roots.concat([hud.symbols[1]])
            tryCompare(list,"count",83)
            wait(35)
            checkAnchor(offset)
            verify(list.itemAtIndex(54).watchedSub)
            hud.watches=roots
            tryCompare(list,"count",82)
            wait(35)
            checkAnchor(offset)
            verify(!list.itemAtIndex(54).watchedSub)
        }
        function test_structPreviewRate() {
            hud.tick=0
            const before=hud.backend.reads.count
            for (let i=1;i<=3;i++) hud.tick=i
            compare(hud.backend.reads.count,before)
            hud.tick=4
            verify(hud.backend.reads.count>before)
            hud.collapsed=true
            const folded=hud.backend.reads.count
            hud.tick=8
            compare(hud.backend.reads.count,folded)
            hud.collapsed=false
            verify(hud.backend.reads.count>folded)
            hud.visible=false
            const hidden=hud.backend.reads.count
            hud.tick=12
            compare(hud.backend.reads.count,hidden)
            hud.visible=true
            verify(hud.backend.reads.count>hidden)
        }
        function test_toggleDuringFlick() {
            list.flick(0,-900)
            wait(35)
            verify(list.flicking)
            const offset=list.contentY-list.originY
            hud.toggleExpand("sensor52",52)
            wait(250)
            verify(!list.flicking)
            checkAnchor(offset)
        }
        function test_rapidClicks() {
            const offset=list.contentY-list.originY
            for (let i=0;i<40;i++) {
                toggle(52,i%2===1)
                hud.tick+=3
                compare(list.count,i%2===0 ? 82 : 80)
                checkAnchor(offset)
            }
            wait(100)
            checkAnchor(offset)
        }
    }
}
