import QtQuick
import QtTest
import LiveDebug 1.0

Item {
    width: 800
    height: 640
    SymbolPaletteDialog {
        id: palette
        watches: []
        symbols: []
        typeFormatter: w => w.dtype
    }
    SvdView {
        id: svd
        anchors.fill: parent
        backend: QtObject {
            signal svdLoaded(int reqId,string jsonText)
            function discoverSvds(source,hint){return "[]"}
            function loadSvd(id,source,path){}
        }
        projectSource: ""
        initialState: ({})
        panelIndex: 0
        demoMode: true
        collecting: false
    }
    TestCase {
        name: "PaletteScroll"
        when: windowShown
        function test_register() {
            const regs=[]
            for(let i=0;i<100;i++)
                regs.push({name:"reg"+i,addr:4096+4*i,size:32,access:"RO",fields:[{name:"bit",offset:0,width:1,access:"RO"}]})
            svd.device={name:"test",peripherals:[{name:"P",base:4096,registers:regs}]}
            svd.loading=false
            const list=findChild(svd,"registerTreeList")
            tryCompare(list,"count",100)
            list.positionViewAtIndex(60,ListView.Center)
            list.forceLayout()
            wait(50)
            const offset=list.contentY-list.originY
            verify(offset>1000)
            for(const n of [101,100]){
                svd.toggleExpand("reg60")
                tryCompare(list,"count",n)
                wait(50)
                fuzzyCompare(list.contentY-list.originY,offset,1)
            }
        }
        function test_array() {
            const rows=[]
            for(let i=0;i<100;++i)
                rows.push({name:"data"+i,dtype:"f32",count:64,size:256,addr:4096+i*256})
            palette.symbols=rows
            palette.open()
            tryCompare(palette,"opened",true)
            const list=findChild(palette.contentItem,"symbolTreeList")
            verify(!!list)
            list.positionViewAtIndex(60,ListView.Center)
            list.forceLayout()
            list.contentY+=9
            wait(60)
            const offset=list.contentY-list.originY
            verify(offset>1000)
            for(const n of [164,100,164,100]){
                const row=list.itemAtIndex(60)
                verify(!!row)
                const p=row.caretCenter()
                const local=list.mapFromItem(null,p.x,p.y)
                mouseClick(list,local.x,local.y,Qt.LeftButton)
                tryCompare(list,"count",n)
                wait(70)
                fuzzyCompare(list.contentY-list.originY,offset,1)
                compare(palette.selectedIndex,60)
            }
            palette.setSearchText("data")
            tryCompare(list,"contentY",list.originY)
            for(let i=0;i<60;i++) keyClick(Qt.Key_Down)
            compare(palette.selectedIndex,60)
            wait(50)
            const keyboardOffset=list.contentY-list.originY
            verify(keyboardOffset>1000)
            keyClick(Qt.Key_Right)
            tryCompare(list,"count",164)
            keyClick(Qt.Key_Left)
            tryCompare(list,"count",100)
            wait(60)
            fuzzyCompare(list.contentY-list.originY,keyboardOffset,1)
            palette.setSearchText("data97")
            tryCompare(list,"count",1)
            compare(list.contentY,list.originY)
            palette.close()
        }
    }
}
