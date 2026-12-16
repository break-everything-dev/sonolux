/*
 * Settings of the Sonolux wallpaper: visualization, palette, picture, fit,
 * halo and rendering resolution. The visualizations and palettes are listed
 * by the running Sonolux daemon (the wallpaper starts it).
 *
 * SPDX-License-Identifier: MIT
 */
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.plasma.plasma5support as P5Support

Kirigami.FormLayout {
    id: page

    property string cfg_Visualization
    property string cfg_Palette
    property string cfg_Image
    property string cfg_Fit
    property real cfg_Halo
    property real cfg_Scale

    readonly property string sonolux: "@SONOLUX_BIN@".indexOf("@") === 0 ? "sonolux" : "@SONOLUX_BIN@"

    property var presets: []
    property var palettes: []
    property string problem: ""
    property int attempts: 0

    function quote(s) {
        return "'" + String(s).replace(/'/g, "'\\''") + "'"
    }

    function list(what) {
        attempts += 1
        lister.connectSource([sonolux, "--json", "list", what].map(quote).join(" ") + " # " + attempts)
    }

    function fileName(url) {
        const s = decodeURIComponent(String(url))
        return s.substring(s.lastIndexOf("/") + 1)
    }

    P5Support.DataSource {
        id: lister
        engine: "executable"
        connectedSources: []
        onNewData: (source, data) => {
            disconnectSource(source)
            let reply = null
            try {
                reply = JSON.parse(data["stdout"])
            } catch (e) {
                reply = null
            }
            if (data["exit code"] !== 0 || !Array.isArray(reply)) {
                page.problem = data["exit code"] === 127
                    ? "The sonolux command was not found."
                    : "Waiting for Sonolux to start…"
                if (page.attempts < 20) {
                    retry.restart()
                }
                return
            }
            page.problem = ""
            if (source.indexOf("'presets'") >= 0) {
                page.presets = reply.map(p => ({ id: p.id, name: p.transparent ? p.name : p.name + " (covers the picture)" }))
            } else {
                page.palettes = reply.map(p => ({ id: p.id, name: p.name }))
            }
        }
    }

    Timer {
        id: retry
        interval: 1500
        onTriggered: {
            if (page.presets.length === 0) {
                page.list("presets")
            }
            if (page.palettes.length === 0) {
                page.list("palettes")
            }
        }
    }

    Component.onCompleted: {
        list("presets")
        list("palettes")
    }

    QQC2.ComboBox {
        id: visualization
        Kirigami.FormData.label: "Visualization:"
        textRole: "name"
        valueRole: "id"
        model: [{ id: "", name: "Rotate through the playlist" }].concat(page.presets)
        onModelChanged: currentIndex = Math.max(0, indexOfValue(page.cfg_Visualization))
        onActivated: page.cfg_Visualization = currentValue
    }

    QQC2.ComboBox {
        Kirigami.FormData.label: "Colours:"
        textRole: "name"
        valueRole: "id"
        model: [{ id: "preset", name: "Each visualization's own" },
                { id: "auto", name: "Change with the music" },
                { id: "accent", name: "My accent colour" }].concat(page.palettes)
        onModelChanged: currentIndex = Math.max(0, indexOfValue(page.cfg_Palette))
        onActivated: page.cfg_Palette = currentValue
    }

    RowLayout {
        Kirigami.FormData.label: "Picture:"
        QQC2.Label {
            text: page.cfg_Image ? page.fileName(page.cfg_Image) : "None"
            elide: Text.ElideMiddle
            Layout.maximumWidth: Kirigami.Units.gridUnit * 14
        }
        QQC2.Button {
            text: "Choose…"
            icon.name: "document-open"
            onClicked: picker.open()
        }
        QQC2.Button {
            text: "None"
            icon.name: "edit-clear"
            enabled: page.cfg_Image !== ""
            onClicked: page.cfg_Image = ""
        }
    }

    QQC2.ComboBox {
        Kirigami.FormData.label: "Fit:"
        enabled: page.cfg_Image !== ""
        textRole: "name"
        valueRole: "id"
        model: [{ id: "cover", name: "Fill (crop the edges)" },
                { id: "contain", name: "Whole picture" },
                { id: "stretch", name: "Stretch" },
                { id: "center", name: "Center, actual size" }]
        Component.onCompleted: currentIndex = Math.max(0, indexOfValue(page.cfg_Fit))
        onActivated: page.cfg_Fit = currentValue
    }

    RowLayout {
        Kirigami.FormData.label: "Dark halo:"
        QQC2.Slider {
            from: 0
            to: 1
            stepSize: 0.05
            value: page.cfg_Halo
            onMoved: page.cfg_Halo = value
            Layout.preferredWidth: Kirigami.Units.gridUnit * 12
        }
        QQC2.Label {
            text: page.cfg_Halo <= 0 ? "Off" : Math.round(page.cfg_Halo * 100) + "%"
        }
    }

    QQC2.ComboBox {
        Kirigami.FormData.label: "Resolution:"
        textRole: "name"
        valueRole: "id"
        model: [{ id: 1, name: "Full" },
                { id: 0.75, name: "Three quarters" },
                { id: 0.5, name: "Half (lightest)" }]
        Component.onCompleted: currentIndex = Math.max(0, indexOfValue(page.cfg_Scale))
        onActivated: page.cfg_Scale = currentValue
    }

    QQC2.Label {
        visible: page.problem !== ""
        text: page.problem
        color: Kirigami.Theme.neutralTextColor
    }

    Dialogs.FileDialog {
        id: picker
        title: "Choose a picture"
        nameFilters: ["Pictures (*.png *.jpg *.jpeg *.webp *.jxl)"]
        onAccepted: page.cfg_Image = selectedFile.toString()
    }
}
