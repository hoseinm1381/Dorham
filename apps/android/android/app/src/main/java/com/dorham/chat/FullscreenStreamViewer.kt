package com.dorham.chat

import android.app.Activity
import android.view.Gravity
import android.view.ViewGroup
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import io.livekit.android.room.Room
import io.livekit.android.room.track.VideoTrack as LiveVideoTrack
import livekit.org.webrtc.EglBase
import livekit.org.webrtc.RendererCommon
import livekit.org.webrtc.SurfaceViewRenderer
import livekit.org.webrtc.VideoTrack

/**
 * Legacy full-screen native video viewer overlay used by DorhamMediaPlugin.showVideo().
 */
internal class FullscreenStreamViewer(private val activity: Activity) {
    private var viewer: FrameLayout? = null
    private val renderers = mutableListOf<Pair<SurfaceViewRenderer, () -> Unit>>()

    fun show(
        ids: List<String>,
        sfu: Room?,
        egl: EglBase?,
        meshTrackFor: (String) -> VideoTrack?,
        sfuTrackFor: (String) -> LiveVideoTrack?,
        onStopWatching: (String) -> Unit,
    ) {
        close()
        if (ids.isEmpty()) {
            throw IllegalStateException("The stream is still connecting. Try again shortly.")
        }

        val overlay = FrameLayout(activity).apply { setBackgroundColor(0xff11151d.toInt()) }
        val list = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        overlay.addView(list, FrameLayout.LayoutParams(-1, -1).apply { topMargin = 120 })

        ids.take(2).forEach { id ->
            val holder = FrameLayout(activity)
            val surface = SurfaceViewRenderer(activity)
            sfu?.initVideoRenderer(surface) ?: surface.init(requireNotNull(egl).eglBaseContext, null)
            surface.setScalingType(RendererCommon.ScalingType.SCALE_ASPECT_FIT)
            holder.addView(surface, FrameLayout.LayoutParams(-1, -1))

            val localTrack = meshTrackFor(id)
            val remoteTrack = sfuTrackFor(id)
            localTrack?.addSink(surface)
            remoteTrack?.addRenderer(surface)
            val detach = {
                localTrack?.removeSink(surface)
                remoteTrack?.removeRenderer(surface)
                Unit
            }
            renderers.add(surface to detach)

            val closeButton = Button(activity).apply {
                text = "Stop watching this stream"
                setOnClickListener {
                    detach()
                    surface.release()
                    renderers.removeAll { it.first == surface }
                    onStopWatching(id)
                    list.removeView(holder)
                }
            }
            holder.addView(closeButton, FrameLayout.LayoutParams(-2, -2, Gravity.TOP or Gravity.END))
            list.addView(holder, LinearLayout.LayoutParams(-1, 0, 1f))
        }

        val backButton = Button(activity).apply {
            text = "Back to conversation"
            setOnClickListener { close() }
        }
        overlay.addView(backButton, FrameLayout.LayoutParams(-2, -2, Gravity.TOP or Gravity.START))
        (activity.window.decorView as ViewGroup).addView(overlay, ViewGroup.LayoutParams(-1, -1))
        viewer = overlay
    }

    fun close() {
        renderers.forEach { (surface, detach) ->
            detach()
            surface.release()
        }
        renderers.clear()
        viewer?.let { (it.parent as? ViewGroup)?.removeView(it) }
        viewer = null
    }
}
