package com.dorham.chat

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.media.projection.MediaProjection
import android.os.Handler
import android.util.Log
import com.getcapacitor.JSObject
import com.getcapacitor.PluginCall
import io.livekit.android.room.Room
import io.livekit.android.room.participant.ConnectionQuality
import io.livekit.android.room.participant.VideoTrackPublishOptions
import io.livekit.android.room.track.LocalScreencastVideoTrack
import io.livekit.android.room.track.LocalVideoTrackOptions
import io.livekit.android.room.track.Track as LiveTrack
import io.livekit.android.room.track.VideoCaptureParameter
import io.livekit.android.room.track.VideoEncoding
import io.livekit.android.room.track.screencapture.ScreenCaptureParams
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import livekit.org.webrtc.RtpParameters
import livekit.org.webrtc.RtpSender
import livekit.org.webrtc.ScreenCapturerAndroid
import livekit.org.webrtc.SurfaceTextureHelper
import livekit.org.webrtc.VideoSource
import livekit.org.webrtc.VideoTrack
import org.json.JSONObject
import java.util.UUID

/**
 * Owns Android MediaProjection screen capture, quality encoding, preview capture,
 * and optional auxiliary ScreenAudioPublisher lifecycle for both LiveKit SFU and mesh modes.
 */
internal class ScreenShareController(
    private val context: Context,
    private val activity: Activity,
    private val main: Handler,
    private val stats: MediaStatsTracker,
    private val callbacks: Callbacks,
) {
    companion object {
        private const val TAG = "DorhamScreenShare"
        private val SUPPORTED_QUALITIES = setOf("480p15", "480p30", "720p15", "720p30", "1080p15", "1080p30")
    }

    interface Callbacks {
        fun currentGeneration(): Long
        fun isPluginActive(): Boolean
        fun isDataSaver(): Boolean
        fun currentSfu(): Room?
        fun isSfuReady(): Boolean
        fun mesh(): MeshVoiceController
        fun activeScope(): CoroutineScope
        fun refreshVideoViews()
        fun onCaptureStopped()
    }

    val guard = ScreenShareGuard()

    var screenTrack: VideoTrack? = null
        private set
    var screenStream: String = UUID.randomUUID().toString()
        private set
    var screenBitrate: Int = 1200000
        private set
    var screenFps: Int = 15
        private set
    var publisherVideo: JSONObject = JSONObject()
        private set

    private var screenSource: VideoSource? = null
    private var capturer: ScreenCapturerAndroid? = null
    private var texture: SurfaceTextureHelper? = null
    private var screenAudio: ScreenAudioPublisher? = null
    private var screenWidth: Int = 1280
    private var screenHeight: Int = 720
    private var appliedScreenEncoding: Pair<Int, Int>? = null
    private var appliedScreenSender: RtpSender? = null

    val activeLeaseId: String?
        get() = guard.activeLeaseId

    val screenAudioBytes: Long
        get() = screenAudio?.bytes ?: 0L

    val screenAudioPeak: Int
        get() = screenAudio?.peak ?: 0

    fun beginProjectionRequest(): Boolean =
        guard.beginProjectionRequest(callbacks.currentGeneration())

    fun localScreencastTrack(): Any? =
        callbacks.currentSfu()?.localParticipant?.trackPublications?.values
            ?.firstNotNullOfOrNull { it.track as? LocalScreencastVideoTrack }
            ?: screenTrack

    fun setScreenEncoding(sender: RtpSender, encoding: Pair<Int, Int>): Boolean {
        val parameters = sender.parameters
        parameters.degradationPreference = RtpParameters.DegradationPreference.MAINTAIN_RESOLUTION
        for (layer in parameters.encodings) {
            layer.maxBitrateBps = encoding.first
            layer.maxFramerate = encoding.second
            layer.scaleResolutionDownBy = 1.0
        }
        return parameters.encodings.isNotEmpty() && sender.setParameters(parameters)
    }

    fun applyShareSettings(call: PluginCall) {
        val quality = call.getString("quality") ?: "720p15"
        require(quality in SUPPORTED_QUALITIES) { "Unsupported screen quality" }
        val maxWidth = when (quality) {
            "1080p15", "1080p30" -> 1920
            "480p15", "480p30" -> 854
            else -> 1280
        }
        val maxHeight = when (maxWidth) {
            1920 -> 1080
            854 -> 480
            else -> 720
        }
        val requestedWidth = (call.getInt("width") ?: maxWidth).coerceIn(160, maxWidth)
        val requestedHeight = (call.getInt("height") ?: maxHeight).coerceIn(90, maxHeight)
        val display = activity.resources.displayMetrics
        val dimensions = AndroidMediaPolicy.captureSize(
            maxOf(requestedWidth, requestedHeight),
            requestedHeight,
            display.widthPixels,
            display.heightPixels,
        )
        screenWidth = dimensions.first
        screenHeight = dimensions.second
        val maxFps = if (quality.endsWith("15")) 15 else 30
        screenFps = (call.getInt("fps") ?: maxFps).coerceIn(1, maxFps)
        appliedScreenEncoding = null
        screenBitrate = (call.getInt("bitrate") ?: 800000).coerceIn(64000, 1500000)

        callbacks.currentSfu()?.localParticipant?.let { participant ->
            participant.screenShareTrackCaptureDefaults = LocalVideoTrackOptions(
                isScreencast = true,
                captureParams = VideoCaptureParameter(screenWidth, screenHeight, screenFps),
            )
            val options = sfuShareOptions()
            participant.screenShareTrackPublishDefaults = participant.screenShareTrackPublishDefaults.copy(
                videoEncoding = options.videoEncoding,
                simulcast = options.simulcast,
                videoCodec = options.videoCodec,
                backupCodec = null,
                simulcastLayers = emptyList(),
                degradationPreference = options.degradationPreference,
            )
        }
    }

    @Suppress("INVISIBLE_REFERENCE", "INVISIBLE_MEMBER")
    fun setShareQuality(call: PluginCall) {
        applyShareSettings(call)
        val live = callbacks.currentSfu()
        if (live != null && guard.activeLeaseId != null) {
            val track = live.localParticipant.trackPublications.values
                .firstNotNullOfOrNull { it.track as? LocalScreencastVideoTrack }
            if (track == null) {
                call.reject("Screen capture is not active")
                return
            }
            try {
                track.options = track.options.copy(
                    captureParams = VideoCaptureParameter(screenWidth, screenHeight, screenFps)
                )
                track.capturer.changeCaptureFormat(screenWidth, screenHeight, screenFps)
                val sender = checkNotNull(track.sender) {
                    "Screen capture is reconnecting. Try again shortly."
                }
                val encoding = AndroidMediaPolicy.screenEncoding(screenBitrate, screenFps, stats.outgoingScreenRatio)
                check(setScreenEncoding(sender, encoding)) {
                    "Screen quality could not be applied. Try again."
                }
                appliedScreenSender = sender
                appliedScreenEncoding = encoding
                call.resolve()
            } catch (e: Exception) {
                call.reject(e.message)
            }
        } else {
            capturer?.changeCaptureFormat(screenWidth, screenHeight, screenFps)
            callbacks.mesh().updateScreenEncoding(screenBitrate, screenFps)
            call.resolve()
        }
    }

    fun capturePreview(call: PluginCall) {
        val lease = requireNotNull(call.getString("leaseId"))
        require(lease == guard.activeLeaseId) { "Screen capture is not active" }
        val track = localScreencastTrack()
        callbacks.activeScope().launch {
            try {
                val image = captureShareStill(requireNotNull(track))
                require(lease == guard.activeLeaseId) { "Screen capture ended" }
                call.resolve(JSObject().put("image", image))
            } catch (cancelled: CancellationException) {
                call.reject("Screen preview was cancelled.")
                throw cancelled
            } catch (error: Exception) {
                call.reject("Screen preview is unavailable.", error)
            }
        }
    }

    fun handleProjectionResult(call: PluginCall, resultCode: Int, data: Intent?) {
        val expectedGeneration = guard.consumeProjectionResult(callbacks.currentGeneration())
        require(callbacks.isPluginActive()) { "Voice session changed. Retry sharing." }
        if (resultCode != Activity.RESULT_OK || data == null) {
            call.reject("Screen capture was cancelled")
            return
        }
        require(VoiceService.instance != null) { "Voice service is not ready. Retry sharing." }
        val mesh = callbacks.mesh()
        require(callbacks.isPluginActive() && (callbacks.isSfuReady() || mesh.isActive)) {
            "Voice session changed. Retry sharing."
        }

        applyShareSettings(call)
        val leaseId = call.getString("leaseId") ?: ""
        val attempt = guard.activate(expectedGeneration, leaseId)
        screenStream = UUID.randomUUID().toString()
        VoiceService.instance?.projection(true)

        val live = callbacks.currentSfu()
        if (live != null) {
            startSfuShare(live, data, call, attempt)
            return
        }

        val shared = mesh.egl ?: throw IllegalStateException("Join voice first")
        val fac = mesh.factory ?: throw IllegalStateException("Join voice first")
        val videoSource = fac.createVideoSource(true)
        screenSource = videoSource
        val capture = ScreenCapturerAndroid(
            data,
            object : MediaProjection.Callback() {
                override fun onStop() {
                    main.post {
                        if (guard.isCurrent(attempt, callbacks.currentGeneration())) {
                            stopCapture()
                            callbacks.onCaptureStopped()
                        }
                    }
                }
            },
        )
        capturer = capture
        val helper = SurfaceTextureHelper.create("DorhamScreen", shared.eglBaseContext)
        texture = helper
        capture.initialize(helper, context, videoSource.capturerObserver)
        capture.startCapture(screenWidth, screenHeight, screenFps)
        val track = fac.createVideoTrack(UUID.randomUUID().toString(), videoSource)
        screenTrack = track
        mesh.attachScreenTrack(track, screenStream, screenBitrate, screenFps)
        call.resolve()
    }

    fun sampleOutgoingScreen(live: Room, joinGeneration: Long) {
        val lease = guard.activeLeaseId ?: return
        live.getPublisherRTCStats { report ->
            val statsMap = report.statsMap
            val transport = statsMap.values.firstOrNull {
                it.type == "transport" && it.members["selectedCandidatePairId"] is String
            }
            val pair = transport?.members?.get("selectedCandidatePairId") as? String
            val estimate = pair?.let {
                (statsMap[it]?.members?.get("availableOutgoingBitrate") as? Number)?.toDouble()
            }
            main.post {
                if (
                    callbacks.currentSfu() === live &&
                    callbacks.currentGeneration() == joinGeneration &&
                    guard.activeLeaseId == lease
                ) {
                    val video = statsMap.values.firstOrNull {
                        it.type == "outbound-rtp" &&
                            it.members["kind"] == "video" &&
                            it.members["frameWidth"] != null
                    }
                    val nextVideo = JSONObject()
                    for (field in listOf("frameWidth", "frameHeight", "framesPerSecond")) {
                        val value = video?.members?.get(field) as? Number ?: continue
                        if (value.toDouble().isFinite()) {
                            nextVideo.put(field, value)
                        }
                    }
                    publisherVideo = nextVideo
                    val available = estimate?.takeIf { it.isFinite() && it >= 0.0 }
                        ?.let { maxOf(0.0, it - 100_000.0) }
                    applyOutgoingScreen(live, available)
                }
            }
        }
    }

    fun stopCapture() {
        val hadActiveShare = guard.activeLeaseId != null || capturer != null
        guard.reset()
        stats.resetOutgoing()
        publisherVideo = JSONObject()
        appliedScreenEncoding = null
        appliedScreenSender = null
        screenAudio?.close()
        screenAudio = null
        if (!hadActiveShare) return

        callbacks.mesh().detachScreenTracks()
        screenTrack?.dispose()
        screenTrack = null
        val oldCapturer = capturer
        capturer = null
        runCatching {
            oldCapturer?.stopCapture()
            oldCapturer?.dispose()
        }.onFailure { Log.w(TAG, "Screen capturer stop failed: ${it.message}") }
        screenSource?.dispose()
        screenSource = null
        texture?.dispose()
        texture = null

        callbacks.currentSfu()?.let { live ->
            live.localParticipant.getTrackPublication(LiveTrack.Source.SCREEN_SHARE)?.track?.let { track ->
                live.localParticipant.unpublishTrack(track)
            }
        }
        callbacks.refreshVideoViews()
        VoiceService.instance?.projection(false)
    }

    private fun startSfuShare(
        live: Room,
        data: Intent,
        call: PluginCall,
        attempt: ScreenShareGuard.Attempt,
    ) {
        callbacks.activeScope().launch {
            var startedAudio: ScreenAudioPublisher? = null
            try {
                val params = ScreenCaptureParams(
                    data,
                    onStop = {
                        main.post {
                            if (guard.isCurrent(attempt, callbacks.currentGeneration())) {
                                stopCapture()
                                callbacks.onCaptureStopped()
                            }
                        }
                    },
                )
                live.localParticipant.setScreenShareEnabled(true, params)
                require(callbacks.currentSfu() === live && guard.isCurrent(attempt, callbacks.currentGeneration())) {
                    "Screen capture was cancelled"
                }

                if (call.getBoolean("includeAudio") == true) {
                    val credentials = requireNotNull(call.getObject("audioCredentials")) {
                        "Sound sharing requires the updated server"
                    }
                    val video = live.localParticipant.trackPublications.values
                        .firstNotNullOfOrNull { it.track as? LocalScreencastVideoTrack }
                        ?: throw IllegalStateException("Screen capture is not active")
                    val projection = (video.capturer as? ScreenCapturerAndroid)?.mediaProjection
                        ?: throw IllegalStateException("Screen permission is unavailable")
                    val publisher = ScreenAudioPublisher(context)
                    startedAudio = publisher
                    screenAudio = publisher
                    publisher.start(projection, credentials, call.getInt("audioBitrate") ?: 48000)
                    require(guard.isCurrent(attempt, callbacks.currentGeneration()) && screenAudio === publisher) {
                        "Screen capture was cancelled"
                    }
                }

                callbacks.refreshVideoViews()
                call.resolve()
            } catch (e: Exception) {
                if (startedAudio != null && screenAudio !== startedAudio) {
                    startedAudio.close()
                }
                // Only tear down active capture if this attempt is still the current share;
                // a stale coroutine must never kill a newer screen share.
                if (guard.isCurrent(attempt, callbacks.currentGeneration())) {
                    stopCapture()
                }
                call.reject(e.message ?: "Screen capture failed")
            }
        }
    }

    private fun sfuShareOptions(): VideoTrackPublishOptions {
        val (bitrate, fps) = AndroidMediaPolicy.screenEncoding(screenBitrate, screenFps, stats.outgoingScreenRatio)
        return VideoTrackPublishOptions(
            videoEncoding = VideoEncoding(bitrate, fps),
            simulcast = false,
            videoCodec = "vp8",
            backupCodec = null,
            source = LiveTrack.Source.SCREEN_SHARE,
            degradationPreference = RtpParameters.DegradationPreference.MAINTAIN_RESOLUTION,
        )
    }

    @Suppress("INVISIBLE_REFERENCE", "INVISIBLE_MEMBER")
    private fun applyOutgoingScreen(live: Room, available: Double?) {
        val quality = live.localParticipant.connectionQuality
        val poor = callbacks.isDataSaver() || quality == ConnectionQuality.POOR || quality == ConnectionQuality.LOST
        val ratio = stats.nextOutgoingRatio(screenBitrate, available, poor)
        val track = live.localParticipant.getTrackPublication(LiveTrack.Source.SCREEN_SHARE)
            ?.track as? LocalScreencastVideoTrack
        val sender = track?.sender ?: return
        val encoding = AndroidMediaPolicy.screenEncoding(screenBitrate, screenFps, ratio)
        if (sender === appliedScreenSender && encoding == appliedScreenEncoding) return
        if (setScreenEncoding(sender, encoding)) {
            appliedScreenSender = sender
            appliedScreenEncoding = encoding
        }
    }
}
