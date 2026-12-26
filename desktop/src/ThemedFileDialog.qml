import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of Python live_debug/filedialog_theme.py::ThemedFileDialog
Popup {
    enter: PopupMotion { }
    exit: PopupMotion { closing: true }
    id: dlg
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    focus: true
    closePolicy: Popup.CloseOnEscape
    width: Math.min(820, (parent?.width || 960) - 48)
    height: Math.min(540, (parent?.height || 640) - 48)
    padding: 0

    required property QtObject backend
    property string title: "打开文件"
    property bool saveMode: false
    property string defaultName: ""
    property string defaultSuffix: ""
    property string initialDir: ""
    property var filterItems: [{label: "所有文件 (*)", exts: ""}]
    property int filterIndex: 0

    signal fileAccepted(string filePath)

    property string currentDir: ""
    property string parentDir: ""
    property string rememberKey: ""
    property var places: []
    property var entries: []
    property var history: []
    property int historyPos: -1
    property int selectedIndex: -1
    property bool detailMode: true

    function formatMtime(ts) {
        if (!ts) return ""
        const d = new Date(ts * 1000)
        const pad = n => String(n).padStart(2, "0")
        return d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate()) + " " + pad(d.getHours()) + ":" + pad(d.getMinutes())
    }

    function normalizePath(path) {
        const p = (path || "").replace(/\\/g, "/")
        return /^[A-Za-z]:$/.test(p) ? p + "/" : p
    }

    function navigate(dir, pushHist) {
        const exts = (filterItems[filterIndex] && filterItems[filterIndex].exts) ? filterItems[filterIndex].exts : ""
        try {
            const data = JSON.parse(backend.listDirectory(normalizePath(dir), exts))
            currentDir = normalizePath(data.dir)
            parentDir = /^[A-Za-z]:\/$/.test(currentDir) ? "" : normalizePath(data.parent)
            places = data.places || []
            entries = data.entries || []
            selectedIndex = -1
            if (pushHist !== false && currentDir) {
                const next = history.slice(0, historyPos + 1)
                if (next.length === 0 || next[next.length - 1] !== currentDir) {
                    next.push(currentDir)
                    history = next
                    historyPos = next.length - 1
                }
            }
        } catch (e) {
            entries = []
        }
    }

    function acceptCurrent() {
        let name = fileNameEdit.text.trim()
        if (!name && selectedIndex >= 0 && selectedIndex < entries.length) {
            const ent = entries[selectedIndex]
            if (ent.is_dir) {
                navigate(ent.path, true)
                return
            }
            name = ent.name
        }
        if (!name) return
        name = normalizePath(name)
        let full = /^(?:[A-Za-z]:)?\//.test(name) ? name : (currentDir.replace(/\/$/, "") + "/" + name)
        if (saveMode && defaultSuffix && !full.toLowerCase().endsWith("." + defaultSuffix.toLowerCase())) {
            full += "." + defaultSuffix
        }
        Theme.rememberDir(rememberKey, full, backend)
        dlg.close()
        dlg.fileAccepted(full)
    }

    onAboutToShow: {
        fileNameEdit.text = defaultName
        const startDir = initialDir || (rememberKey ? Theme.lastDir(rememberKey) : "") || currentDir || backend.cwdDir()
        navigate(startDir, true)
        fileNameEdit.forceActiveFocus()
    }

    background: GlassPanel { underlay: true }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Title bar matching Python "打开 LiveDebug 工程 — Live Debug"
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 38
            radius: Theme.radiusLg
            color: Theme.headBg
            Rectangle {
                anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
                height: 12
                color: Theme.headBg
            }
            Rectangle {
                anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
                height: 1
                color: Theme.withAlpha(Theme.border, 0.5)
            }
            Label {
                anchors.centerIn: parent
                text: dlg.title + " — Live Debug"
                color: Theme.fg
                font.pixelSize: 13
                font.bold: true
            }
            PillButton {
                anchors { right: parent.right; rightMargin: 8; verticalCenter: parent.verticalCenter }
                compact: true; variant: "ghost"
                implicitWidth: 24; implicitHeight: 24
                leftPadding: 0; rightPadding: 0
                text: "×"
                onClicked: dlg.close()
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.margins: 12
            spacing: 10

            // Top "Look in:" navigation row
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                Label { text: "Look in:"; color: Theme.fg; font.pixelSize: 12 }
                ThemedTextField {
                    id: pathField
                    Layout.fillWidth: true
                    text: dlg.currentDir
                    onAccepted: dlg.navigate(text.trim(), true)
                }
                PillButton {
                    compact: true; implicitWidth: 28; implicitHeight: 28; leftPadding: 0; rightPadding: 0
                    text: "←"; enabled: dlg.historyPos > 0
                    onClicked: { dlg.historyPos -= 1; dlg.navigate(dlg.history[dlg.historyPos], false) }
                }
                PillButton {
                    compact: true; implicitWidth: 28; implicitHeight: 28; leftPadding: 0; rightPadding: 0
                    text: "→"; enabled: dlg.historyPos >= 0 && dlg.historyPos + 1 < dlg.history.length
                    onClicked: { dlg.historyPos += 1; dlg.navigate(dlg.history[dlg.historyPos], false) }
                }
                PillButton {
                    compact: true; implicitWidth: 28; implicitHeight: 28; leftPadding: 0; rightPadding: 0
                    text: "↑"; enabled: dlg.parentDir.length > 0 && dlg.parentDir !== dlg.currentDir
                    onClicked: dlg.navigate(dlg.parentDir, true)
                }
                PillButton {
                    compact: true; implicitWidth: 28; implicitHeight: 28; leftPadding: 0; rightPadding: 0
                    text: "+"
                    onClicked: newDirPopup.open()
                }
                PillButton {
                    compact: true; implicitWidth: 28; implicitHeight: 28; leftPadding: 0; rightPadding: 0
                    highlighted: !dlg.detailMode; text: "☷"
                    onClicked: dlg.detailMode = false
                }
                PillButton {
                    compact: true; implicitWidth: 28; implicitHeight: 28; leftPadding: 0; rightPadding: 0
                    highlighted: dlg.detailMode; text: "☰"
                    onClicked: dlg.detailMode = true
                }
            }

            // Middle sidebar + file list
            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 8

                // Left places sidebar ("Computer", user home)
                Rectangle {
                    Layout.preferredWidth: 130
                    Layout.fillHeight: true
                    radius: Theme.radiusSm
                    color: Theme.plotBg
                    border.color: Theme.withAlpha(Theme.border, 0.55)
                    Column {
                        anchors { fill: parent; margins: 6 }
                        spacing: 4
                        Repeater {
                            model: dlg.places
                            delegate: Rectangle {
                                required property var modelData
                                width: parent.width; height: 30; radius: 6
                                color: placeMa.containsMouse ? Theme.hover : (dlg.currentDir === dlg.normalizePath(modelData.path) ? Theme.selBg : "transparent")
                                Row {
                                    anchors { fill: parent; leftMargin: 8; rightMargin: 6 }
                                    spacing: 6
                                    Label { anchors.verticalCenter: parent.verticalCenter; text: modelData.icon; font.pixelSize: 13 }
                                    Label {
                                        anchors.verticalCenter: parent.verticalCenter
                                        text: modelData.label; color: Theme.fg; font.pixelSize: 12; elide: Text.ElideRight
                                    }
                                }
                                MouseArea {
                                    id: placeMa
                                    anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: dlg.navigate(modelData.path, true)
                                }
                            }
                        }
                    }
                }

                // Right file table
                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    radius: Theme.radiusSm
                    color: Theme.plotBg
                    border.color: Theme.withAlpha(Theme.border, 0.55)
                    clip: true

                    ColumnLayout {
                        anchors.fill: parent
                        spacing: 0

                        // Column headers
                        Rectangle {
                            visible: dlg.detailMode
                            Layout.fillWidth: true
                            implicitHeight: 28
                            color: Theme.headBg
                            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 1; color: Theme.withAlpha(Theme.border, 0.45) }
                            RowLayout {
                                anchors { fill: parent; leftMargin: 10; rightMargin: 10 }
                                spacing: 8
                                Label { Layout.fillWidth: true; text: "Name"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                                Label { Layout.preferredWidth: 76; horizontalAlignment: Text.AlignRight; text: "Size"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                                Label { Layout.preferredWidth: 96; text: "Type"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                                Label { Layout.preferredWidth: 118; text: "Date Modified"; color: Theme.muted; font.pixelSize: 12; font.bold: true }
                            }
                        }

                        ListView {
                            id: fileList
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            model: dlg.entries
                            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                            delegate: Rectangle {
                                required property var modelData
                                required property int index
                                width: fileList.width
                                height: 28
                                radius: 4
                                color: dlg.selectedIndex === index ? Theme.selBg
                                     : rowMa.containsMouse ? Theme.withAlpha(Theme.hover, 0.6)
                                     : "transparent"
                                RowLayout {
                                    anchors { fill: parent; leftMargin: 10; rightMargin: 10 }
                                    spacing: 8
                                    Label {
                                        text: modelData.is_dir ? "📁" : "📄"
                                        font.pixelSize: 12
                                    }
                                    Label {
                                        Layout.fillWidth: true
                                        text: modelData.name
                                        textFormat: Text.PlainText
                                        elide: Text.ElideRight
                                        color: Theme.fg
                                        font.pixelSize: 12
                                    }
                                    Label {
                                        visible: dlg.detailMode
                                        Layout.preferredWidth: 76
                                        horizontalAlignment: Text.AlignRight
                                        text: modelData.size_text || ""
                                        color: Theme.muted
                                        font.pixelSize: 11
                                    }
                                    Label {
                                        visible: dlg.detailMode
                                        Layout.preferredWidth: 96
                                        text: modelData.type_label || ""
                                        elide: Text.ElideRight
                                        color: Theme.muted
                                        font.pixelSize: 11
                                    }
                                    Label {
                                        visible: dlg.detailMode
                                        Layout.preferredWidth: 118
                                        text: dlg.formatMtime(modelData.mtime)
                                        elide: Text.ElideRight
                                        color: Theme.muted
                                        font.pixelSize: 11
                                    }
                                }
                                MouseArea {
                                    id: rowMa
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    onClicked: {
                                        dlg.selectedIndex = index
                                        if (!modelData.is_dir) fileNameEdit.text = modelData.name
                                    }
                                    onDoubleClicked: {
                                        if (modelData.is_dir) dlg.navigate(modelData.path, true)
                                        else {
                                            fileNameEdit.text = modelData.name
                                            dlg.acceptCurrent()
                                        }
                                    }
                                }
                            }
                            Label {
                                anchors.centerIn: parent
                                visible: fileList.count === 0
                                text: "此目录无匹配文件"
                                color: Theme.muted
                                font.pixelSize: 12
                            }
                        }
                    }
                }
            }

            // Bottom File name + Files of type + Open/Cancel
            GridLayout {
                Layout.fillWidth: true
                columns: 3
                columnSpacing: 8
                rowSpacing: 8

                Label { text: "File name:"; color: Theme.fg; font.pixelSize: 12 }
                ThemedTextField {
                    id: fileNameEdit
                    Layout.fillWidth: true
                    onAccepted: dlg.acceptCurrent()
                }
                PillButton {
                    compact: true; Layout.preferredWidth: 92
                    variant: fileNameEdit.text.trim().length > 0 || dlg.selectedIndex >= 0 ? "primary" : "tonal"
                    text: dlg.saveMode ? "Save" : "Open"
                    onClicked: dlg.acceptCurrent()
                }

                Label { text: "Files of type:"; color: Theme.fg; font.pixelSize: 12 }
                ThemedComboBox {
                    id: filterCombo
                    Layout.fillWidth: true
                    model: dlg.filterItems.map(f => f.label)
                    currentIndex: dlg.filterIndex
                    onActivated: i => {
                        dlg.filterIndex = i
                        dlg.navigate(dlg.currentDir, false)
                    }
                }
                PillButton {
                    compact: true; Layout.preferredWidth: 92
                    variant: "tonal"
                    text: "Cancel"
                    onClicked: dlg.close()
                }
            }
        }
    }

    Dialog {
        enter: PopupMotion { }
        exit: PopupMotion { closing: true }
        id: newDirPopup
        anchors.centerIn: parent
        title: "新建文件夹"
        modal: true
        standardButtons: Dialog.Ok | Dialog.Cancel
        onAccepted: {
            const name = newDirField.text.trim()
            if (name) {
                const full = dlg.currentDir.replace(/\/$/, "") + "/" + name
                const res = dlg.backend.createDir(full)
                if (!res.startsWith("ERROR:")) dlg.navigate(dlg.currentDir, false)
            }
            newDirField.text = ""
        }
        ThemedTextField { id: newDirField; implicitWidth: 240; placeholderText: "文件夹名称" }
    }
}
