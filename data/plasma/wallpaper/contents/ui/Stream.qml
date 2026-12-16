/*
 * Shows the Sonolux stream with KPipeWire's PipeWireSourceItem.
 *
 * Newer KPipeWire connects by object serial (never reused) and reports its
 * state; older versions connect by node id and report nothing, so both are
 * handled. `lost` asks main.qml to request the stream again.
 *
 * SPDX-License-Identifier: MIT
 */
import QtQuick
import org.kde.pipewire as PipeWire

PipeWire.PipeWireSourceItem {
    id: video

    signal lost()

    // Something to show: KPipeWire says so, or (older versions) a frame
    // size arrived.
    readonly property bool showing: video.ready === undefined
        ? (video.streamSize !== undefined && video.streamSize.width > 0)
        : video.ready === true
    // KPipeWire with its own stream state (a number; older versions only
    // have Qt Quick's state string).
    readonly property bool knowsState: typeof video.state === "number"
    property bool wasStreaming: false
    // The stream last connected to: a new serial is a new stream, even when
    // PipeWire gave it the same node id as the old one.
    property var lastSerial: undefined

    function show(reply) {
        const fresh = reply.serial !== lastSerial
        lastSerial = reply.serial
        if (reply.serial && video.objectSerial !== undefined) {
            if (video.objectSerial !== reply.serial) {
                video.objectSerial = reply.serial
            }
        } else if (fresh || video.nodeId !== reply.node) {
            // Same node id, new stream: disconnect first so that it reconnects.
            video.nodeId = 0
            video.nodeId = reply.node
        }
    }

    onStateChanged: {
        if (!knowsState) {
            return
        }
        if (video.state === PipeWire.PipeWireSourceItem.Streaming) {
            wasStreaming = true
        } else if (video.state === PipeWire.PipeWireSourceItem.Error
                   || (wasStreaming && video.state === PipeWire.PipeWireSourceItem.Unconnected)) {
            wasStreaming = false
            lost()
        }
    }
}
