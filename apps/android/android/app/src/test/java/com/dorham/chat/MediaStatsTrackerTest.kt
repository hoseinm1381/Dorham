package com.dorham.chat

import org.junit.Assert.*
import org.junit.Test

class MediaStatsTrackerTest {
    @Test
    fun escalatesImmediatelyAndRecoversAfterThreeCleanSamples() {
        val tracker = MediaStatsTracker()
        val degraded = tracker.updateScreenPriority(
            isLost = false,
            isPoor = true,
            dataSaver = false,
            hasWatchedShares = true,
            sampled = false,
            nowMs = 1000L,
        )
        assertTrue(degraded.poorNetwork)
        assertTrue(degraded.subscriptionsChanged)
        assertEquals(MediaStatsTracker.ScreenPlayback.REDUCED, tracker.sfuScreenPriority)
        assertNotNull(tracker.receiveScreenFps)

        // Two clean sampled ticks are not enough to recover.
        repeat(2) { tick ->
            tracker.updateScreenPriority(
                isLost = false,
                isPoor = false,
                dataSaver = false,
                hasWatchedShares = true,
                sampled = true,
                nowMs = 3000L + tick * 2000L,
            )
            assertEquals(MediaStatsTracker.ScreenPlayback.REDUCED, tracker.sfuScreenPriority)
        }

        // Third clean sampled tick restores FULL priority.
        tracker.updateScreenPriority(
            isLost = false,
            isPoor = false,
            dataSaver = false,
            hasWatchedShares = true,
            sampled = true,
            nowMs = 9000L,
        )
        assertEquals(MediaStatsTracker.ScreenPlayback.FULL, tracker.sfuScreenPriority)
        assertNull(tracker.receiveScreenFps)
    }

    @Test
    fun computesPacketLossDeltasAndTriggersLowBandwidthRelayWindow() {
        val tracker = MediaStatsTracker()
        // Baseline sample establishes previous counters.
        tracker.recordSubscriberSamples(
            microphoneSamples = mapOf("a1" to (1000.0 to 0.0)),
            videoCounters = mapOf("v1" to (100.0 to 0.0)),
            receivedAudio = 50,
            lostAudio = 0,
            roundTripSeconds = 0.04,
            jitterSeconds = 0.005,
            decodedFrames = 60,
            streamFreezes = 0,
        )
        assertEquals(0.0, tracker.speechLoss, 1e-6)
        assertEquals(0.0, tracker.incomingScreenLoss, 1e-6)

        // Second sample: 5% audio concealment, 25% video packet loss (25 lost / (75 received + 25 lost)).
        tracker.recordSubscriberSamples(
            microphoneSamples = mapOf("a1" to (2000.0 to 50.0)),
            videoCounters = mapOf("v1" to (175.0 to 25.0)),
            receivedAudio = 100,
            lostAudio = 2,
            roundTripSeconds = 0.08,
            jitterSeconds = 0.01,
            decodedFrames = 120,
            streamFreezes = 1,
        )
        assertEquals(0.05, tracker.speechLoss, 1e-6)
        assertEquals(0.25, tracker.incomingScreenLoss, 1e-6)

        tracker.updateScreenPriority(
            isLost = false,
            isPoor = false,
            dataSaver = false,
            hasWatchedShares = true,
            sampled = true,
            nowMs = 10_000L,
        )
        assertTrue(tracker.isLowBandwidth(39_999L))
        assertFalse(tracker.isLowBandwidth(40_000L))
    }

    @Test
    fun outgoingRatioRampsGraduallyAndRespectsPoorCap() {
        val tracker = MediaStatsTracker()
        assertEquals(0.48, tracker.nextOutgoingRatio(1_000_000, 2_000_000.0, poorOrDataSaver = false), 1e-6)
        assertEquals(0.78, tracker.nextOutgoingRatio(1_000_000, 2_000_000.0, poorOrDataSaver = false), 1e-6)
        assertEquals(0.55, tracker.nextOutgoingRatio(1_000_000, 2_000_000.0, poorOrDataSaver = true), 1e-6)
    }
}
