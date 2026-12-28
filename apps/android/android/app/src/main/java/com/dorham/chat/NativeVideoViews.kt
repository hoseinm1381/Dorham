package com.dorham.chat

import android.app.Activity
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.util.Rational
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import io.livekit.android.renderer.TextureViewRenderer
import io.livekit.android.room.track.VideoTrack as LiveVideoTrack
import livekit.org.webrtc.VideoTrack
import livekit.org.webrtc.VideoSink
import org.json.JSONObject
import java.util.concurrent.atomic.AtomicLong
import kotlin.math.min

/** The host view supplies the viewport for native video surfaces. */
internal class NativeVideoViews(
    private val activity: Activity, private val web: View,
    private val initialize: (TextureViewRenderer) -> Unit,
    private val resolve: (String, String, Boolean) -> Any?,
    private val ready: (String, Boolean, Int, Int) -> Unit
) {
    private data class Entry(val id: String, var value: JSONObject, val view: TextureViewRenderer, val holder: FrameLayout, val pointer: PointerView, var rendered: Boolean = false, var track: Any? = null, var detach: (() -> Unit)? = null)
    private val entries = mutableMapOf<String, Entry>()
    private var visible = true
    private var miniId: String? = null
    private var miniActive = false

    private class PointerView(activity: Activity) : View(activity) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        var videoWidth = 0
        var videoHeight = 0
        var marker: JSONObject? = null
        override fun onDraw(canvas: Canvas) {
            val point = marker ?: return
            if (videoWidth == 0 || videoHeight == 0) return
            val scale = min(width.toFloat() / videoWidth, height.toFloat() / videoHeight)
            val x = (width - videoWidth * scale) / 2 + point.optInt("x") * videoWidth * scale / 10000
            val y = (height - videoHeight * scale) / 2 + point.optInt("y") * videoHeight * scale / 10000
            val unit = resources.displayMetrics.density
            paint.color = Color.rgb(115, 58, 220)
            canvas.drawCircle(x, y, 12 * unit, paint)
            paint.color = Color.WHITE
            canvas.drawCircle(x, y, 9 * unit, paint)
            paint.color = Color.rgb(88, 41, 168)
            canvas.drawCircle(x, y, 6 * unit, paint)
            val label = point.optString("name").take(28)
            paint.textSize = 12 * unit
            val labelWidth = paint.measureText(label)
            val labelX = (x + 15 * unit).coerceAtMost((width - labelWidth - 10 * unit).coerceAtLeast(0f))
            val labelY = y.coerceIn(13 * unit, (height - 9 * unit).coerceAtLeast(13 * unit))
            canvas.drawRoundRect(labelX - 4 * unit, labelY - 12 * unit, labelX + labelWidth + 4 * unit, labelY + 8 * unit, 4 * unit, 4 * unit, paint)
            paint.color = Color.WHITE
            canvas.drawText(label, labelX, labelY + 2 * unit, paint)
        }
    }

    private val layoutListener = View.OnLayoutChangeListener { _, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom ->
        if (left != oldLeft || top != oldTop || right != oldRight || bottom != oldBottom) {
            entries.values.forEach(::place)
        }
    }

    init {
        // Rotation can deliver new WebView bounds after the JavaScript resize.
        web.addOnLayoutChangeListener(layoutListener)
    }

    fun update(value: JSONObject) {
        val id = value.getString("id"); require(id.length in 1..80)
        val show = if (miniActive) id == miniId else value.optBoolean("visible") && visible
        if (!show) {
            entries[id]?.let { it.value = value; it.holder.visibility = View.INVISIBLE }
            return
        }
        require(entries.containsKey(id) || entries.size < 4) { "Too many video views" }
        val entry = entries[id] ?: run {
            val view = TextureViewRenderer(activity); initialize(view)
            view.setScalingType(livekit.org.webrtc.RendererCommon.ScalingType.SCALE_ASPECT_FIT)
            view.isClickable = false; view.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            val holder = FrameLayout(activity).apply { clipChildren = true; clipToPadding = true; isClickable = false }
            holder.addView(view, FrameLayout.LayoutParams(1, 1))
            val pointer = PointerView(activity).apply { importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO }
            holder.addView(pointer, FrameLayout.LayoutParams(1, 1))
            (activity.window.decorView as ViewGroup).addView(holder, FrameLayout.LayoutParams(1, 1))
            Entry(id, value, view, holder, pointer).also { entries[id] = it }
        }
        entry.value = value
        entry.holder.visibility = View.VISIBLE
        place(entry)
        bind(entry)
    }

    private fun place(entry: Entry) {
        if (miniActive) {
            entry.holder.visibility = if (entry.id == miniId) View.VISIBLE else View.INVISIBLE
            if (entry.id == miniId) {
                entry.holder.setBackgroundColor(Color.BLACK)
                entry.holder.layoutParams = FrameLayout.LayoutParams(-1, -1)
                entry.view.layoutParams = FrameLayout.LayoutParams(-1, -1)
                entry.pointer.layoutParams = FrameLayout.LayoutParams(-1, -1)
            }
            return
        }
        entry.holder.setBackgroundColor(Color.TRANSPARENT)
        entry.holder.visibility = if (visible && entry.value.optBoolean("visible")) View.VISIBLE else View.INVISIBLE
        val value = entry.value
        val density = activity.resources.displayMetrics.density
        val webPosition = IntArray(2); val rootPosition = IntArray(2)
        web.getLocationInWindow(webPosition); activity.window.decorView.getLocationInWindow(rootPosition)
        val fullLeft = (value.optDouble("x") * density).toInt()
        val fullTop = (value.optDouble("y") * density).toInt()
        val left = (value.optDouble("clipX") * density).toInt().coerceIn(0, web.width)
        val top = (value.optDouble("clipY") * density).toInt().coerceIn(0, web.height)
        val width = (value.optDouble("clipWidth") * density).toInt().coerceIn(0, web.width - left)
        val height = (value.optDouble("clipHeight") * density).toInt().coerceIn(0, web.height - top)
        // CSS coordinates are physical, including in a right-to-left WebView.
        val origin = Gravity.TOP or Gravity.LEFT
        entry.holder.layoutParams = FrameLayout.LayoutParams(width, height, origin).apply { leftMargin = webPosition[0] - rootPosition[0] + left; topMargin = webPosition[1] - rootPosition[1] + top }
        entry.view.layoutParams = FrameLayout.LayoutParams((value.optDouble("width") * density).toInt().coerceIn(0, web.width * 4), (value.optDouble("height") * density).toInt().coerceIn(0, web.height * 4), origin).apply { leftMargin = fullLeft - left; topMargin = fullTop - top }
        entry.pointer.layoutParams = FrameLayout.LayoutParams(entry.view.layoutParams as FrameLayout.LayoutParams)
    }
    private fun bind(entry: Entry) {
        val track = resolve(entry.value.optString("userId"), entry.value.optString("leaseId"), entry.value.optBoolean("local"))
        if (track === entry.track) return
        entry.detach?.invoke(); entry.detach = null; entry.track = track; entry.rendered = false; ready(entry.id, false, 0, 0)
        val dimensions = AtomicLong()
        val sink = VideoSink { frame ->
            entry.view.onFrame(frame)
            val width = frame.rotatedWidth
            val height = frame.rotatedHeight
            val size = (width.toLong() shl 32) or height.toLong()
            if (dimensions.getAndSet(size) != size) activity.runOnUiThread {
                if (entries[entry.id] === entry && entry.track === track) {
                    entry.pointer.videoWidth = width
                    entry.pointer.videoHeight = height
                    entry.pointer.invalidate()
                    entry.rendered = true
                    ready(entry.id, true, width, height)
                }
            }
        }
        when (track) {
            is VideoTrack -> { track.addSink(sink); entry.detach = { track.removeSink(sink) } }
            is LiveVideoTrack -> { track.addRenderer(sink); entry.detach = { track.removeRenderer(sink) } }
        }
    }
    fun marker(id: String, marker: JSONObject?) { entries[id]?.pointer?.let { it.marker = marker; it.invalidate() } }
    fun prepareMini(id: String): Rational {
        val entry = requireNotNull(entries[id]) { "Wait for the stream to connect." }
        require(!entry.value.optBoolean("local") && entry.track != null) { "Wait for the stream to connect." }
        miniId = id
        val width = entry.pointer.videoWidth
        val height = entry.pointer.videoHeight
        val ratio = if (height > 0) width.toFloat() / height else 0f
        return if (ratio in 0.43f..2.37f) Rational(width, height) else Rational(16, 9)
    }
    fun miniChanged(active: Boolean) {
        miniActive = active
        if (!active) miniId = null
        entries.values.forEach(::place)
    }
    fun showing(lease: String) = entries.values.any {
        it.value.optString("leaseId") == lease && it.holder.visibility == View.VISIBLE
    }
    fun rendered(track: LiveVideoTrack?) = track != null && entries.values.any {
        it.track === track && it.rendered && it.holder.visibility == View.VISIBLE
    }
    fun refresh() { entries.values.toList().forEach { bind(it) } }
    fun remove(id: String) { entries.remove(id)?.let { it.detach?.invoke(); (it.holder.parent as? ViewGroup)?.removeView(it.holder); it.view.release() } }
    fun clear() { entries.keys.toList().forEach { remove(it) } }
    fun destroy() {
        web.removeOnLayoutChangeListener(layoutListener)
        clear()
    }
    fun visibility(value: Boolean) { visible = value; if (!value && !miniActive && miniId == null) clear() }
}
