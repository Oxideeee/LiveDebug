import QtQuick
import QtQuick.Effects
import LiveDebug 1.0
import QtQuick.Controls
import QtQuick.Layouts

Dialog {
    enter: PopupMotion {}
    exit: PopupMotion { closing: true }
    id: poseDialog
    required property var projectWindow
    required property Item workspaceStage
    ThemedFileDialog {
        id: meshPicker
        rememberKey: "model"
        backend: projectWindow.recording
        title: "选择 3MF / STL"
        filterItems: [{label: "3MF / STL (*.3mf *.stl)", exts: "3mf,stl"}, {label: "所有文件 (*)", exts: ""}]
        onFileAccepted: p => { poseDialog.edit("model", "文件"); poseDialog.edit("file", p) }
    }
    ThemedColorDialog {
        id: poseColor
        property string key
        onAccepted: poseDialog.edit(key,selectedColor.toString())
    }
    parent: Overlay.overlay
    title: target ? "3D 对象配置" : "新建 3D 姿态窗口"
    modal: true
    anchors.centerIn: parent
    width: Math.min(projectWindow.width-32,510)
    height: Math.min(projectWindow.height-32,620)
    background: GlassPanel {}
    header: Rectangle {
        implicitHeight: 38; radius: Theme.radiusLg; color: Theme.headBg
        Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
        Label { anchors.centerIn: parent; text: poseDialog.title; color: Theme.fg; font.pixelSize: 13; font.bold: true }
    }
    property var target: null
    property var objects: []
    property int slot: 0
    readonly property var obj: objects[slot] || {}
    readonly property var modes: ["四元数 (wxyz)","四元数 (W·X·Y·Z)","欧拉角 (RYP)","欧拉角 (R·Y·P)","旋转矩阵 (3×3)","齐次矩阵 (4×4)"]
    readonly property var fields: [["q"],["qw","qx","qy","qz"],["e"],["roll","yaw","pitch"],["r9"],["m4"]]
    readonly property var labels: ({q:"WXYZ 数组",qw:"W",qx:"X",qy:"Y",qz:"Z",e:"RYP 数组",roll:"Roll",yaw:"Yaw",pitch:"Pitch",r9:"3×3 数组",m4:"4×4 数组",px:"位置 X",py:"位置 Y",pz:"位置 Z"})
    readonly property var scalars: {
        const result = projectWindow.live ? projectWindow.names.slice() : []
        const seen = new Set(result)
        for (const w of projectWindow.watches) {
            if (w.is_struct) continue
            const base = w.watch_name || w.name
            if (w.count>1) {
                for (let i=0;i<Math.min(w.count,4096);i++) {
                    const k = base+"["+i+"]"
                    if (!seen.has(k)) { seen.add(k); result.push(k) }
                }
            } else if (!seen.has(base)) { seen.add(base); result.push(base) }
        }
        return result
    }
    function choices(key) {
        const n=({q:4,e:3,r9:9,m4:16})[key]
        if (!n) return scalars
        const names=new Set(scalars)
        return scalars.filter(x=>x.endsWith("[0]")).map(x=>x.slice(0,-3))
            .filter(x=>Array.from({length:n},(_,i)=>names.has(x+"["+i+"]")).every(Boolean))
    }
    function drawerChoices(key) {
        const base = choices(key)
        const seen = new Set(base)
        const extra = []
        const n = ({q:4,e:3,r9:9,m4:16})[key] || 0
        const validScalars = ["f32","f64","i32","u32","i16","u16","i8","u8"]
        for (const s of (projectWindow.liveSymbols || [])) {
            const sn = String(s.watch_name || s.name || "")
            if (!sn || seen.has(sn) || s.is_struct || s.dtype === "struct" || s.dtype === "union" || s.dtype === "array") continue
            if (!validScalars.includes(s.dtype)) continue
            const cnt = Number(s.count || 1)
            if (n > 0) {
                if (cnt === n) { seen.add(sn); extra.push(sn) }
            } else if (cnt === 1 && extra.length < 500) {
                seen.add(sn); extra.push(sn)
            }
        }
        extra.sort()
        return base.concat(extra)
    }
    function begin(panel) {
        target=panel
        slot=0
        objects=panel ? (panel.poseEdits ?? panel.modelData.state?.pose_objects ?? []).slice() : []
        if (!objects.length) appendObject()
        open()
    }
    function appendObject() {
        if (objects.length >= 30) return
        objects=objects.concat([{mode:modes[0],model:"正方体",fill:"实心",size:"0.5",trail:"1"}])
        slot=objects.length-1
    }
    function edit(key,value) {
        const copy=objects.slice()
        const next=Object.assign({},obj)
        next[key]=value
        copy[slot]=next
        objects=copy
    }
    contentItem: ColumnLayout {
        RowLayout {
            ComboBox {
                Layout.fillWidth: true
                model: poseDialog.objects.map((_,i)=>"对象 "+(i+1))
                currentIndex: poseDialog.slot
                onActivated: i=>poseDialog.slot=i
            }
            Button { objectName: "addPoseObject"; text: "＋ 对象"; enabled: poseDialog.objects.length < 30; onClicked: poseDialog.appendObject() }
            Button {
                text: "移除末项"
                enabled: poseDialog.objects.length>1
                onClicked: {
                    poseDialog.slot=Math.min(poseDialog.slot,poseDialog.objects.length-2)
                    poseDialog.objects=poseDialog.objects.slice(0,-1)
                }
            }
        }
        ComboBox {
            id: poseMode
            Layout.fillWidth: true
            model: poseDialog.modes
            currentIndex: Math.max(0,model.indexOf(({
                "四元数 (单变量 wxyz)":model[0],"四元数 (WXYZ 分量)":model[1],
                "欧拉角 (单变量 RYP)":model[2],"欧拉角 (ROLL·YAW·PITCH)":model[3],
                "旋转矩阵 (9 个 f32)":model[4],"4×4 齐次矩阵 HTM (16 个 f32)":model[5]
            })[poseDialog.obj.mode] || poseDialog.obj.mode))
            onActivated: i=>poseDialog.edit("mode",model[i])
        }
        ScrollView {
            id: poseScroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: availableWidth
            clip: true
            ColumnLayout {
                width: poseScroll.availableWidth
                Repeater {
                    id: poseFields
                    model: (poseDialog.fields[poseMode.currentIndex] || []).concat(["px","py","pz"])
                    RowLayout {
                        required property string modelData
                        function selectChannel(name) { channel.activated(channel.model.indexOf(name)) }
                        Label { text: poseDialog.labels[modelData]; Layout.preferredWidth: 108 }
                        ComboBox {
                            id: channel
                            Layout.fillWidth: true
                            model: [...new Set(["",poseDialog.obj[modelData] || ""].concat(poseDialog.choices(modelData)))]
                            currentIndex: model.indexOf(poseDialog.obj[modelData] || "")
                            displayText: currentText || "未绑定"
                            onActivated: i=>poseDialog.edit(modelData,model[i])
                        }
                    }
                }
                RowLayout {
                    Label { text: "模型" }
                    ComboBox {
                        id: modelChoice
                        model: ["正方体","球","无","文件"]
                        currentIndex: Math.max(0,model.indexOf(poseDialog.obj.model))
                        onActivated: i=>poseDialog.edit("model",model[i])
                    }
                    Label { text: "尺寸" }
                    SpinBox {
                        id: modelSize
                        from: 2; to: 10000
                        editable: true
                        value: Math.round(Number(poseDialog.obj.size ?? 0.5)*100)
                        textFromValue: (v,locale)=>(v/100).toLocaleString(locale,"f",2)
                        valueFromText: (t,locale)=>Math.round(Number.fromLocaleString(locale,t)*100)
                        validator: DoubleValidator { bottom: 0.02; top: 100; decimals: 2 }
                        onValueModified: poseDialog.edit("size",String(value/100))
                    }
                }
                RowLayout {
                    visible: poseDialog.obj.model==="文件"
                    Button { text: "选择模型…"; onClicked: meshPicker.open() }
                    Label {
                        Layout.fillWidth: true
                        Layout.minimumWidth: 40
                        elide: Text.ElideMiddle
                        text: poseDialog.obj.file || "未选择"
                    }
                    Label { text: "面数上限" }
                    SpinBox {
                        from: 500; to: 30000; stepSize: 500
                        editable: true
                        value: Number(poseDialog.obj.max_tris || 8000)
                        onValueModified: poseDialog.edit("max_tris",String(value))
                    }
                }
                RowLayout {
                    Repeater {
                        model: ["color","trail_color"]
                        RowLayout {
                            required property string modelData
                            Rectangle {
                                width: 18; height: 18; radius: 4
                                border.color: "#94a3b8"
                                color: poseDialog.obj[modelData] || "transparent"
                            }
                            Button {
                                text: modelData==="color" ? "模型颜色" : "轨迹颜色"
                                onClicked: {
                                    poseColor.key=modelData
                                    poseColor.selectedColor=poseDialog.obj[modelData] || "#81c6f5"
                                    poseColor.open()
                                }
                            }
                            Button { text: "默认"; onClicked: poseDialog.edit(modelData,"") }
                        }
                    }
                }
                RowLayout {
                    Label { text: "外观" }
                    ComboBox {
                        model: ["实心","边框"]
                        currentIndex: poseDialog.obj.fill==="边框" ? 1 : 0
                        onActivated: i=>poseDialog.edit("fill",model[i])
                    }
                    Label { text: "轨迹 (秒)" }
                    SpinBox {
                        from: 1; to: 600
                        editable: true
                        value: Math.round(Number(poseDialog.obj.trail ?? 1)*10)
                        textFromValue: (v,locale)=>(v/10).toLocaleString(locale,"f",1)
                        valueFromText: (t,locale)=>Math.round(Number.fromLocaleString(locale,t)*10)
                        validator: DoubleValidator { bottom: 0.1; top: 60; decimals: 1 }
                        onValueModified: poseDialog.edit("trail",String(value/10))
                    }
                }
            }
        }
    }
    standardButtons: Dialog.Ok | Dialog.Cancel
    property bool missingFile: objects.some(o=>o.model==="文件" && !o.file)
    onMissingFileChanged: if (visible) standardButton(Dialog.Ok).enabled=!missingFile
    onOpened: standardButton(Dialog.Ok).enabled=!missingFile
    function meshKeys(rows) {
        return JSON.stringify(rows.map(o=>o.model==="文件" ? [o.file,o.max_tris] : null))
    }
    onAccepted: {
        if (!target) {
            workspaceStage.addPose(objects)
            if (objects.some(o=>o.model==="文件")) workspaceStage.reloadMeshes()
        } else target.updatePose(objects)
    }

    function exerciseAppearance(panel, path) {
        if (panel?.modelData.kind!=="pose") return false
        poseDialog.begin(panel)
        if (poseDialog.objects.length<2) return false
        modelChoice.activated(3)
        poseDialog.edit("file",path+".missing")
        poseDialog.accept()
        poseDialog.begin(panel)
        meshPicker.fileAccepted(path)
        poseColor.key="color"
        poseColor.selectedColor="#33ccaa"
        poseColor.accepted()
        modelSize.value=125
        modelSize.valueModified()
        poseDialog.slot=1
        modelChoice.activated(1)
        poseColor.key="trail_color"
        poseColor.selectedColor="#ff8800"
        poseColor.accepted()
        poseDialog.accept()
        return panel.poseEdits[0].file===path && panel.poseEdits[1].model==="球"
    }
    function exercisePose(panels) {
        poseDialog.begin(null)
        for (let i=0;i<6;i++) {
            poseMode.activated(i)
            if (poseFields.count!==poseDialog.fields[i].length+3) return false
        }
        poseMode.activated(3)
        poseFields.itemAt(1).selectChannel(poseDialog.scalars[0])
        poseDialog.accept()
        const p=panels.itemAt(panels.count-1)
        poseDialog.begin(p)
        poseDialog.appendObject()
        poseFields.itemAt(1).selectChannel(poseDialog.scalars[1])
        poseDialog.accept()
        poseDialog.begin(p)
        poseDialog.edit("yaw","")
        poseDialog.reject()
        return p.poseEdits.length===2 && !!p.poseEdits[0].yaw && !!p.poseEdits[1].px
    }
}
