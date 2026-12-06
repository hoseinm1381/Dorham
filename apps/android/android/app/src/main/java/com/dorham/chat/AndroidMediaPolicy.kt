package com.dorham.chat

import java.nio.ByteBuffer

internal object AndroidMediaPolicy {
    fun shouldSubscribe(source: String, lease: String?, watched: Set<String>, audio: Boolean): Boolean = source == "MICROPHONE" || (lease != null && lease in watched && (source == "SCREEN_SHARE" || (source == "SCREEN_SHARE_AUDIO" && audio)))
    fun eraseInput(buffer: ByteBuffer, bytes: Int) { require(bytes >= 0 && bytes <= buffer.capacity()); for (index in 0 until bytes) buffer.put(index, 0.toByte()); buffer.position(0) }
    fun captureSize(longEdge: Int, shortEdge: Int, displayWidth: Int, displayHeight: Int): Pair<Int, Int> {
        require(displayWidth > 0 && displayHeight > 0)
        val bound = minOf(longEdge.coerceIn(160, 1920), maxOf(displayWidth, displayHeight)) / 2 * 2
        val short = maxOf(480, shortEdge.coerceAtMost(1080), (bound.toDouble() * minOf(displayWidth, displayHeight) / maxOf(displayWidth, displayHeight)).toInt() / 2 * 2)
        val long = maxOf(short, bound)
        return if (displayWidth <= displayHeight) short to long else long to short
    }

    fun screenEncoding(bitrate: Int, fps: Int, ratio: Double): Pair<Int, Int> =
        if (ratio >= 1) bitrate to fps
        else minOf(bitrate, maxOf(32000, (bitrate * ratio / 10000).toInt() * 10000)) to maxOf(1, (fps * ratio).toInt())
}
