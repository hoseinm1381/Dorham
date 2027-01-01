package com.dorham.chat

import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.pow
import kotlin.math.sqrt

/**
 * Voice activity gate and PCM-16 RMS level detector shared by LiveKit and mesh capture paths.
 *
 * Pure JVM logic with explicit timestamp injection so it can be deterministically unit-tested.
 */
internal class AudioGate {
    companion object {
        private const val MIN_THRESHOLD_DB = -75
        private const val MAX_THRESHOLD_DB = -10
        private const val GATE_HOLD_MS = 160L
        private const val SPEAKING_HOLD_MS = 350L
        private const val SPEAKING_RMS_FLOOR = 80.0

        fun rms(buffer: ByteBuffer, bytes: Int): Double {
            val samples = minOf(bytes, buffer.limit()) / 2
            if (samples <= 0) return 0.0
            var energy = 0.0
            for (index in 0 until samples) {
                val low = buffer.get(index * 2).toInt() and 0xff
                val high = buffer.get(index * 2 + 1).toInt() shl 8
                val sample = (low or high).toDouble()
                energy += sample * sample
            }
            return sqrt(energy / samples)
        }
    }

    @Volatile
    private var cutoff = 0.0

    @Volatile
    var muted = false

    @Volatile
    private var heardUntil = 0L

    private var gateUntil = 0L
    private val remoteHeard = ConcurrentHashMap<String, Long>()

    fun setThresholdDb(db: Int) {
        cutoff = if (db in MIN_THRESHOLD_DB..MAX_THRESHOLD_DB) {
            32768.0 * 10.0.pow(db / 20.0)
        } else {
            0.0
        }
    }

    fun processCapturePcm16(buffer: ByteBuffer, count: Int, nowMs: Long) {
        if (muted) {
            AndroidMediaPolicy.eraseInput(buffer, minOf(count, buffer.limit()))
            heardUntil = 0L
            gateUntil = 0L
            return
        }
        val level = rms(buffer, count)
        val limit = cutoff
        if (limit > 0.0 && level >= limit) {
            gateUntil = nowMs + GATE_HOLD_MS
        }
        if (limit > 0.0 && nowMs >= gateUntil) {
            AndroidMediaPolicy.eraseInput(buffer, minOf(count, buffer.capacity()))
        } else if (level >= SPEAKING_RMS_FLOOR) {
            heardUntil = nowMs + SPEAKING_HOLD_MS
        }
        buffer.position(0)
    }

    fun recordRemotePcm16(userId: String, buffer: ByteBuffer, bytes: Int, nowMs: Long) {
        if (rms(buffer, bytes) >= SPEAKING_RMS_FLOOR) {
            remoteHeard[userId] = nowMs + SPEAKING_HOLD_MS
        }
    }

    fun isLocalHeard(nowMs: Long): Boolean = nowMs < heardUntil

    fun isRemoteHeard(userId: String, nowMs: Long): Boolean = nowMs < (remoteHeard[userId] ?: 0L)

    fun reset() {
        muted = true
        remoteHeard.clear()
        heardUntil = 0L
        gateUntil = 0L
    }
}
