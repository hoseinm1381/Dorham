package com.dorham.chat

import org.json.JSONObject

/**
 * Tracks LiveKit SFU voice/screen packet-loss deltas and computes adaptive screen playback priority
 * and outgoing bitrate ratios. Pure JVM logic with explicit timestamps for deterministic unit testing.
 */
internal class MediaStatsTracker {
    enum class ScreenPlayback { FULL, REDUCED }

    data class PriorityUpdate(
        val poorNetwork: Boolean,
        val subscriptionsChanged: Boolean,
    )

    data class SubscriberQuality(
        val audioPacketsReceived: Long = 0L,
        val audioPacketsLost: Long = 0L,
        val speechLoss: Double = 0.0,
        val screenLoss: Double = 0.0,
        val roundTripMs: Double? = null,
        val jitterMs: Double? = null,
        val decodedFrames: Long = 0L,
        val streamFreezes: Long = 0L,
    ) {
        fun toJson(): JSONObject = JSONObject()
            .put("audioPacketsReceived", audioPacketsReceived)
            .put("audioPacketsLost", audioPacketsLost)
            .put("speechLoss", speechLoss)
            .put("screenLoss", screenLoss)
            .put("roundTripMs", roundTripMs)
            .put("jitterMs", jitterMs)
            .put("decodedFrames", decodedFrames)
            .put("streamFreezes", streamFreezes)
    }

    var sfuScreenPriority: ScreenPlayback = ScreenPlayback.FULL
        private set
    var receiveScreenFps: Int? = null
        private set
    var lowBandwidthUntil: Long = 0L
        private set
    var outgoingScreenRatio: Double = INITIAL_OUTGOING_RATIO
        private set
    var speechLoss: Double = 0.0
        private set
    var incomingScreenLoss: Double = 0.0
        private set
    var subscriberQuality: SubscriberQuality? = null
        private set

    private var screenRecoverySamples = 0
    private var incomingScreenPackets: Map<String, Pair<Double, Double>> = emptyMap()
    private var voiceSamples: Map<String, Pair<Double, Double>> = emptyMap()

    fun markLowBandwidth(nowMs: Long) {
        lowBandwidthUntil = nowMs + LOW_BANDWIDTH_WINDOW_MS
    }

    fun isLowBandwidth(nowMs: Long): Boolean = nowMs < lowBandwidthUntil

    fun resetOutgoing() {
        outgoingScreenRatio = INITIAL_OUTGOING_RATIO
    }

    fun resetAll() {
        sfuScreenPriority = ScreenPlayback.FULL
        lowBandwidthUntil = 0L
        screenRecoverySamples = 0
        receiveScreenFps = null
        incomingScreenLoss = 0.0
        incomingScreenPackets = emptyMap()
        voiceSamples = emptyMap()
        speechLoss = 0.0
        outgoingScreenRatio = INITIAL_OUTGOING_RATIO
        subscriberQuality = null
    }

    fun updateScreenPriority(
        isLost: Boolean,
        isPoor: Boolean,
        dataSaver: Boolean,
        hasWatchedShares: Boolean,
        sampled: Boolean,
        nowMs: Long,
    ): PriorityUpdate {
        val poor = isLost || isPoor
        val constrained = poor || speechLoss >= LOSS_THRESHOLD || dataSaver || incomingScreenLoss >= LOSS_THRESHOLD
        if (incomingScreenLoss >= RELAY_LOSS_THRESHOLD && hasWatchedShares) {
            lowBandwidthUntil = nowMs + LOW_BANDWIDTH_WINDOW_MS
        }
        if (!hasWatchedShares) {
            lowBandwidthUntil = 0L
        }

        val pressure = when {
            !hasWatchedShares -> ScreenPlayback.FULL
            constrained -> ScreenPlayback.REDUCED
            else -> ScreenPlayback.FULL
        }

        val previousPriority = sfuScreenPriority
        when {
            !hasWatchedShares || pressure > previousPriority -> {
                sfuScreenPriority = pressure
                screenRecoverySamples = 0
            }
            pressure == previousPriority -> {
                screenRecoverySamples = 0
            }
            sampled && ++screenRecoverySamples == RECOVERY_SAMPLE_COUNT -> {
                sfuScreenPriority = ScreenPlayback.FULL
                screenRecoverySamples = 0
            }
        }

        val previousFps = receiveScreenFps
        val connectionFactor = when {
            isLost -> 0.25
            poor || speechLoss >= LOSS_THRESHOLD || dataSaver -> 0.55
            else -> 1.0
        }
        val receiveFactor = minOf(connectionFactor, maxOf(0.0, 1.0 - incomingScreenLoss * 8.0))
        receiveScreenFps = if (sfuScreenPriority == ScreenPlayback.FULL) {
            null
        } else {
            maxOf(1, (16 * receiveFactor).toInt())
        }

        return PriorityUpdate(
            poorNetwork = poor || speechLoss >= LOSS_THRESHOLD,
            subscriptionsChanged = previousPriority != sfuScreenPriority ||
                previousFps != receiveScreenFps ||
                sampled,
        )
    }

    fun recordSubscriberSamples(
        microphoneSamples: Map<String, Pair<Double, Double>>,
        videoCounters: Map<String, Pair<Double, Double>>,
        receivedAudio: Long,
        lostAudio: Long,
        roundTripSeconds: Double?,
        jitterSeconds: Double?,
        decodedFrames: Long,
        streamFreezes: Long,
    ) {
        speechLoss = microphoneSamples.maxOfOrNull { (id, current) ->
            val previous = voiceSamples[id]
            val total = current.first - (previous?.first ?: current.first)
            val concealed = current.second - (previous?.second ?: current.second)
            if (total > 0.0 && concealed >= 0.0) (concealed / total).coerceIn(0.0, 1.0) else 0.0
        } ?: 0.0
        voiceSamples = microphoneSamples

        incomingScreenLoss = videoCounters.maxOfOrNull { (id, current) ->
            val previous = incomingScreenPackets[id]
            if (previous == null) {
                0.0
            } else {
                val received = current.first - previous.first
                val lost = current.second - previous.second
                if (received >= 0.0 && lost > 0.0) lost / (received + lost) else 0.0
            }
        } ?: 0.0
        incomingScreenPackets = videoCounters

        subscriberQuality = SubscriberQuality(
            audioPacketsReceived = receivedAudio,
            audioPacketsLost = lostAudio,
            speechLoss = speechLoss,
            screenLoss = incomingScreenLoss,
            roundTripMs = roundTripSeconds?.let { it * 1000.0 },
            jitterMs = jitterSeconds?.let { it * 1000.0 },
            decodedFrames = decodedFrames,
            streamFreezes = streamFreezes,
        )
    }

    fun nextOutgoingRatio(
        targetBitrate: Int,
        availableBitrate: Double?,
        poorOrDataSaver: Boolean,
    ): Double {
        val raw = ((availableBitrate ?: targetBitrate.toDouble()) / targetBitrate)
            .coerceIn(0.0, if (poorOrDataSaver) 0.55 else 1.0)
        outgoingScreenRatio = minOf(raw, outgoingScreenRatio + MAX_RAMP_STEP)
        return outgoingScreenRatio
    }

    companion object {
        private const val INITIAL_OUTGOING_RATIO = 0.18
        private const val MAX_RAMP_STEP = 0.30
        private const val LOSS_THRESHOLD = 0.035
        private const val RELAY_LOSS_THRESHOLD = 0.18
        private const val LOW_BANDWIDTH_WINDOW_MS = 30_000L
        private const val RECOVERY_SAMPLE_COUNT = 3
    }
}
