package com.dorham.chat

import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import org.junit.Assert.*
import org.junit.Test

class AudioGateTest {
    private fun pcmBuffer(sampleValue: Short, sampleCount: Int = 160): ByteBuffer {
        val buf = ByteBuffer.allocateDirect(sampleCount * 2).order(ByteOrder.LITTLE_ENDIAN)
        for (i in 0 until sampleCount) {
            buf.putShort(sampleValue)
        }
        buf.position(0)
        return buf
    }

    @Test
    fun muteAndReleaseSuppressCaptureEvenDuringSpeechHold() {
        val gate = AudioGate()
        gate.setThresholdDb(-30)
        gate.processCapturePcm16(pcmBuffer(8000), 320, 1000)
        gate.muted = true
        val loud = pcmBuffer(8000)
        gate.processCapturePcm16(loud, 320, 1010)
        assertEquals(0.0, AudioGate.rms(loud, 320), 0.0)
        assertFalse(gate.isLocalHeard(1010))
        gate.muted = false
        gate.reset()
        val stale = pcmBuffer(8000)
        gate.processCapturePcm16(stale, 320, 1020)
        assertEquals(0.0, AudioGate.rms(stale, 320), 0.0)
    }

    @Test
    fun gatesQuietAudioAndHoldsOpenAfterSpeech() {
        val gate = AudioGate()
        gate.setThresholdDb(-30) // cutoff ~ 1036

        // Quiet audio below cutoff is erased and does not trigger speaking.
        val quiet = pcmBuffer(200)
        gate.processCapturePcm16(quiet, quiet.capacity(), nowMs = 1000L)
        assertEquals(0, quiet.getShort(0).toInt())
        assertFalse(gate.isLocalHeard(1000L))

        // Loud audio above cutoff opens the gate and marks local speaking.
        val loud = pcmBuffer(4000)
        gate.processCapturePcm16(loud, loud.capacity(), nowMs = 1100L)
        assertEquals(4000, loud.getShort(0).toInt())
        assertTrue(gate.isLocalHeard(1100L))
        assertTrue(gate.isLocalHeard(1449L))
        assertFalse(gate.isLocalHeard(1450L))

        // Within 160ms hold window, quiet trailing tail is preserved.
        val tail = pcmBuffer(200)
        gate.processCapturePcm16(tail, tail.capacity(), nowMs = 1200L)
        assertEquals(200, tail.getShort(0).toInt())

        // After 160ms hold expires, quiet audio is erased again.
        val afterHold = pcmBuffer(200)
        gate.processCapturePcm16(afterHold, afterHold.capacity(), nowMs = 1260L)
        assertEquals(0, afterHold.getShort(0).toInt())
    }

    @Test
    fun outOfRangeThresholdDisablesGateAndPreservesCapture() {
        val gate = AudioGate()
        gate.setThresholdDb(-76)

        val quiet = pcmBuffer(150)
        gate.processCapturePcm16(quiet, quiet.capacity(), nowMs = 500L)
        assertEquals(150, quiet.getShort(0).toInt())
        assertTrue(gate.isLocalHeard(500L))
    }

    @Test
    fun tracksRemoteSpeakingAndSurvivesConcurrentUpdatesAndReset() {
        val gate = AudioGate()
        val loud = pcmBuffer(1500)
        gate.recordRemotePcm16("alice", loud, loud.capacity(), nowMs = 2000L)
        assertTrue(gate.isRemoteHeard("alice", 2349L))
        assertFalse(gate.isRemoteHeard("alice", 2350L))

        val pool = Executors.newFixedThreadPool(4)
        val latch = CountDownLatch(4)
        try {
            repeat(4) { worker ->
                pool.execute {
                    try {
                        val buf = pcmBuffer(2000)
                        for (i in 0 until 200) {
                            gate.recordRemotePcm16("user-$worker", buf, buf.capacity(), nowMs = 3000L + i)
                            gate.isRemoteHeard("user-$worker", 3000L + i)
                            if (i % 50 == 0) gate.reset()
                        }
                    } finally {
                        latch.countDown()
                    }
                }
            }
            assertTrue(latch.await(5, TimeUnit.SECONDS))
        } finally {
            pool.shutdownNow()
        }
    }
}
