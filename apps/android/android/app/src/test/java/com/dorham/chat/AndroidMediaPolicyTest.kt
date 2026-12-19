package com.dorham.chat

import java.nio.ByteBuffer
import org.junit.Assert.*
import org.junit.Test

class AndroidMediaPolicyTest {
    @Test fun retryOnlyVisibleSharesWithoutAFirstFrame() {
        val join = ScreenJoin()
        assertFalse(join.retry(1, true, false))
        assertFalse(join.retry(6000, true, false))
        assertTrue(join.retry(6001, true, false))
        assertFalse(join.retry(12001, true, false))
        assertTrue(join.retry(18001, true, false))
        assertFalse(join.retry(60000, true, true))
        assertFalse(join.retry(90000, false, false))
        assertFalse(join.retry(95000, true, false))
        assertTrue(join.retry(101000, true, false))
    }
    @Test fun onlySelectedLiveScreenSourcesAreSubscribed() {
        val selected = setOf("live")
        assertTrue(AndroidMediaPolicy.shouldSubscribe("MICROPHONE", null, selected, false))
        assertTrue(AndroidMediaPolicy.shouldSubscribe("SCREEN_SHARE", "live", selected, false))
        assertTrue(AndroidMediaPolicy.shouldSubscribe("SCREEN_SHARE_AUDIO", "live", selected, true))
        assertFalse(AndroidMediaPolicy.shouldSubscribe("SCREEN_SHARE_AUDIO", "live", selected, false))
        assertFalse(AndroidMediaPolicy.shouldSubscribe("SCREEN_SHARE_AUDIO", "ended", selected, true))
        assertFalse(AndroidMediaPolicy.shouldSubscribe("SCREEN_SHARE", "live", emptySet(), true))
        assertFalse(AndroidMediaPolicy.shouldSubscribe("CAMERA", "live", selected, true))
    }
    @Test fun shortCaptureReadsCannotLeakMicrophoneOrPreviousAudio() {
        val bytes = ByteBuffer.allocateDirect(960)
        for (index in 0 until bytes.capacity()) bytes.put(index, 91)
        AndroidMediaPolicy.eraseInput(bytes, 960)
        // Model a short playback read after the privacy boundary erased the microphone buffer.
        bytes.put(0, 12); bytes.put(1, 34)
        assertEquals(12, bytes.get(0).toInt()); assertEquals(34, bytes.get(1).toInt())
        for (index in 2 until bytes.capacity()) assertEquals(0, bytes.get(index).toInt())
        AndroidMediaPolicy.eraseInput(bytes, 960)
        for (index in 0 until bytes.capacity()) assertEquals(0, bytes.get(index).toInt())
    }
    @Test fun capturePreservesPocoAspectAndEvenBoundedDimensions() {
        assertEquals(720 to 1280, AndroidMediaPolicy.captureSize(1280,720,1080,2400))
        assertEquals(1280 to 720, AndroidMediaPolicy.captureSize(1280,720,2400,1080))
        assertEquals(720 to 1280, AndroidMediaPolicy.captureSize(1280,720,1080,1920))
        assertEquals(854 to 480, AndroidMediaPolicy.captureSize(854,480,2400,1080))
        assertEquals(1080 to 1920, AndroidMediaPolicy.captureSize(1920,1080,1080,2400))
        assertEquals(100000 to 5, AndroidMediaPolicy.screenEncoding(600000, 30, 1.0 / 6))
        assertEquals(32000 to 1, AndroidMediaPolicy.screenEncoding(600000, 30, 0.0))
    }
}
