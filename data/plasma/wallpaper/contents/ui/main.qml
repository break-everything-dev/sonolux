/*
 * The Sonolux wallpaper for KDE Plasma 6.
 *
 * The Sonolux daemon renders the visualizer and streams it through PipeWire
 * (`sonolux wallpaper open`); this wallpaper shows that stream with
 * KPipeWire, one stream per screen, and the chosen picture until the first
 * frame arrives. It asks for the stream again every 30 seconds, which keeps
 * it alive and finds it again after the daemon restarted.
 *
 * SPDX-License-Identifier: MIT
 */
import QtQuick
import QtQuick.Window
import org.kde.plasma.plasmoid
import org.kde.plasma.plasma5support as P5Support

WallpaperItem {
    id: root

    // The sonolux command; `sonolux wallpaper install` writes its full path here.
    readonly property string sonolux: "@SONOLUX_BIN@".indexOf("@") === 0 ? "sonolux" : "@SONOLUX_BIN@"

    readonly property string instanceName:
        "wallpaper-" + String(Screen.name || "screen").replace(/[^A-Za-z0-9_.-]/g, "-")
    readonly property real renderScale: Math.min(1, Math.max(0.25, Number(configuration.Scale) || 1))
    readonly property int frameWidth: Math.max(16, Math.round(width * Screen.devicePixelRatio * renderScale))
    readonly property int frameHeight: Math.max(16, Math.round(height * Screen.devicePixelRatio * renderScale))

    // Why nothing moves, if so (shown in a corner): the stream's problem,
    // and the one of KDE's PipeWire module, which stays.
    property string problem: ""
    property string moduleProblem: ""
    // Makes every command unique (the executable engine runs a command
    // string once while it is connected).
    property int serial: 0
    // Waits longer after each failure (5 s, 10 s, ... 2 minutes).
    property int failures: 0

    function quote(s) {
        return "'" + String(s).replace(/'/g, "'\\''") + "'"
    }

    function localPath(url) {
        const s = String(url)
        return s.indexOf("file://") === 0 ? decodeURIComponent(s.substring(7)) : s
    }

    function run(args) {
        serial += 1
        executable.connectSource(args.map(quote).join(" ") + " # " + serial)
    }

    function openStream() {
        if (width <= 0 || height <= 0) {
            return
        }
        const c = configuration
        const args = [sonolux, "--json", "wallpaper", "open", instanceName,
                      "--size", frameWidth + "x" + frameHeight,
                      "--owner", "parent", "--expire", "120",
                      "--palette", c.Palette || "preset",
                      "--background", c.Image ? localPath(c.Image) : "none",
                      "--fit", c.Fit || "cover",
                      "--backdrop", String(Math.min(1, Math.max(0, Number(c.Halo) || 0)))]
        if (c.Visualization) {
            args.push("--preset", c.Visualization)
        }
        run(args)
    }

    function answered(stdout, stderr, code) {
        let reply = null
        try {
            reply = JSON.parse(stdout)
        } catch (e) {
            reply = null
        }
        if (code !== 0 || !reply || reply.error) {
            const why = reply && reply.error ? reply.error.message
                      : (String(stderr || "").trim().split("\n").pop() || "the sonolux command failed")
            problem = code === 127 ? "Sonolux is not installed (no sonolux command)" : why
            failures += 1
            retry.interval = Math.min(120000, 5000 * Math.pow(2, failures - 1))
            retry.restart()
            return
        }
        problem = ""
        failures = 0
        video.show(reply)
    }

    function fillMode(fit) {
        switch (fit) {
        case "contain": return Image.PreserveAspectFit
        case "stretch": return Image.Stretch
        case "center": return Image.Pad
        default: return Image.PreserveAspectCrop
        }
    }

    P5Support.DataSource {
        id: executable
        engine: "executable"
        connectedSources: []
        onNewData: (source, data) => {
            disconnectSource(source)
            if (source.indexOf(" 'open' ") >= 0) {
                root.answered(data["stdout"], data["stderr"], data["exit code"])
            }
        }
    }

    // Settle size and settings changes, then ask once.
    Timer {
        id: settle
        interval: 300
        onTriggered: root.openStream()
    }
    Timer {
        id: retry
        interval: 5000
        onTriggered: root.openStream()
    }
    // Keep-alive (while things work; after a failure `retry` asks).
    Timer {
        interval: 30000
        running: true
        repeat: true
        onTriggered: {
            if (root.failures === 0) {
                root.openStream()
            }
        }
    }

    onFrameWidthChanged: settle.restart()
    onFrameHeightChanged: settle.restart()
    onInstanceNameChanged: settle.restart()
    Connections {
        target: root.configuration
        function onValueChanged() {
            settle.restart()
        }
    }
    Component.onCompleted: settle.restart()
    Component.onDestruction: run([sonolux, "wallpaper", "close", instanceName])

    Rectangle {
        anchors.fill: parent
        color: "black"
    }

    // The picture, until the stream shows (and if it cannot).
    Image {
        anchors.fill: parent
        visible: !video.showing
        source: root.configuration.Image || ""
        asynchronous: true
        fillMode: root.fillMode(root.configuration.Fit)
    }

    // KPipeWire's item, in its own file so that a missing module only
    // costs the stream, not the whole wallpaper.
    Loader {
        id: video
        anchors.fill: parent
        source: "Stream.qml"
        readonly property bool showing: item !== null && item.showing === true
        function show(reply) {
            if (item) {
                item.show(reply)
            }
        }
        onStatusChanged: {
            if (status === Loader.Error) {
                root.moduleProblem = "KDE's PipeWire module for QML (kpipewire) is missing"
            }
        }
        Connections {
            target: video.item
            ignoreUnknownSignals: true
            function onLost() {
                retry.restart()
            }
        }
    }

    Text {
        visible: text !== ""
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        anchors.margins: 24
        width: Math.min(implicitWidth, parent.width - 48)
        wrapMode: Text.Wrap
        color: "white"
        style: Text.Outline
        styleColor: "black"
        text: [root.moduleProblem, root.problem].filter(p => p !== "").map(p => "Sonolux: " + p).join("\n")
    }
}
