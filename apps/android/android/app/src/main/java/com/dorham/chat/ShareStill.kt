package com.dorham.chat

import android.graphics.Bitmap
import android.graphics.Matrix
import android.util.Base64
import io.livekit.android.room.track.VideoTrack as LiveVideoTrack
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.withTimeout
import livekit.org.webrtc.VideoFrame
import livekit.org.webrtc.VideoSink
import livekit.org.webrtc.VideoTrack
import java.io.ByteArrayOutputStream
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.roundToInt

/** Read one frame from the existing capture without opening another projection. */
internal suspend fun captureShareStill(track: Any): String {
    val still = CompletableDeferred<String>()
    val claimed = AtomicBoolean()
    val sink = VideoSink { frame ->
        if (claimed.compareAndSet(false, true)) {
            try { still.complete(encodeShareStill(frame)) }
            catch (error: Exception) { still.completeExceptionally(error) }
        }
    }
    when (track) {
        is VideoTrack -> track.addSink(sink)
        is LiveVideoTrack -> track.addRenderer(sink)
        else -> error("Screen capture is unavailable.")
    }
    return try { withTimeout(4500) { still.await() } }
    finally {
        when (track) {
            is VideoTrack -> track.removeSink(sink)
            is LiveVideoTrack -> track.removeRenderer(sink)
        }
    }
}

private fun encodeShareStill(frame: VideoFrame): String {
    val source = frame.buffer
    val rotated = frame.rotation % 180 != 0
    val tinyScale = minOf(48.0 / frame.rotatedWidth, 28.0 / frame.rotatedHeight, 1.0)
    val width = (source.width * tinyScale).roundToInt().coerceAtLeast(1)
    val height = (source.height * tinyScale).roundToInt().coerceAtLeast(1)
    val scaled = source.cropAndScale(0, 0, source.width, source.height, width, height)
    val pixels = try {
        val buffer = requireNotNull(scaled.toI420())
        try {
            val yPlane = buffer.dataY
            val uPlane = buffer.dataU
            val vPlane = buffer.dataV
            IntArray(width * height) { index ->
                val x = index % width
                val y = index / width
                val luma = (yPlane[y * buffer.strideY + x].toInt() and 255) - 16
                val u = (uPlane[y / 2 * buffer.strideU + x / 2].toInt() and 255) - 128
                val v = (vPlane[y / 2 * buffer.strideV + x / 2].toInt() and 255) - 128
                val red = ((298 * luma + 409 * v + 128) shr 8).coerceIn(0, 255)
                val green = ((298 * luma - 100 * u - 208 * v + 128) shr 8).coerceIn(0, 255)
                val blue = ((298 * luma + 516 * u + 128) shr 8).coerceIn(0, 255)
                0xff000000.toInt() or (red shl 16) or (green shl 8) or blue
            }
        } finally { buffer.release() }
    } finally { scaled.release() }
    val scale = minOf(640.0 / frame.rotatedWidth, 360.0 / frame.rotatedHeight, 1.0)
    val outputWidth = ((if (rotated) frame.rotatedHeight else frame.rotatedWidth) * scale).roundToInt().coerceAtLeast(1)
    val outputHeight = ((if (rotated) frame.rotatedWidth else frame.rotatedHeight) * scale).roundToInt().coerceAtLeast(1)
    val tiny = Bitmap.createBitmap(pixels, width, height, Bitmap.Config.ARGB_8888)
    val blurred = Bitmap.createScaledBitmap(tiny, outputWidth, outputHeight, true)
    val upright = Bitmap.createBitmap(blurred, 0, 0, outputWidth, outputHeight, Matrix().apply { setRotate(frame.rotation.toFloat()) }, true)
    return ByteArrayOutputStream().use { output ->
        try {
            check(upright.compress(Bitmap.CompressFormat.JPEG, 62, output))
            Base64.encodeToString(output.toByteArray(), Base64.NO_WRAP)
        } finally {
            if (upright !== blurred) upright.recycle()
            if (blurred !== tiny) blurred.recycle()
            tiny.recycle()
        }
    }
}
