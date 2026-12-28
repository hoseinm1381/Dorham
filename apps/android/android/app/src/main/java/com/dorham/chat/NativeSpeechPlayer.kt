package com.dorham.chat

import android.content.Context
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.os.Handler
import android.os.Looper
import android.util.Base64
import android.util.Log
import com.getcapacitor.PluginCall
import java.io.File
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicLong

/**
 * Plays short WAV speech/soundboard clips without blocking the Android main thread on Base64 decoding
 * or temporary file I/O.
 */
internal class NativeSpeechPlayer(private val context: Context) {
    companion object {
        private const val TAG = "DorhamSpeechPlayer"
        private const val MAX_ENCODED_LENGTH = 6 * 1024 * 1024
        private const val MIN_WAV_BYTES = 44
        private const val MAX_WAV_BYTES = 4 * 1024 * 1024
    }

    private val main = Handler(Looper.getMainLooper())
    private val io = Executors.newSingleThreadExecutor()
    private val generation = AtomicLong(0L)
    private var player: MediaPlayer? = null
    private var pending: PluginCall? = null
    private var file: File? = null

    fun play(call: PluginCall) {
        stop()
        val encoded = requireNotNull(call.getString("wav")) { "Missing speech audio" }
        require(encoded.length <= MAX_ENCODED_LENGTH) { "Speech audio is too large" }
        val gain = (call.getDouble("volume") ?: 1.0).coerceIn(0.0, 1.0).toFloat()
        val playGeneration = generation.incrementAndGet()
        pending = call

        try {
            io.execute {
                var temporary: File? = null
                try {
                    val bytes = Base64.decode(encoded, Base64.DEFAULT)
                    require(
                        bytes.size in MIN_WAV_BYTES..MAX_WAV_BYTES &&
                            String(bytes, 0, 4, Charsets.US_ASCII) == "RIFF" &&
                            String(bytes, 8, 4, Charsets.US_ASCII) == "WAVE"
                    ) { "Unsupported speech audio" }

                    if (generation.get() != playGeneration) return@execute
                    val output = File(context.cacheDir, "speech-${UUID.randomUUID()}.wav")
                    temporary = output
                    output.writeBytes(bytes)

                    if (generation.get() != playGeneration) {
                        output.delete()
                        return@execute
                    }

                    main.post {
                        if (generation.get() != playGeneration) {
                            deleteAsync(output)
                            return@post
                        }
                        try {
                            file = output
                            val media = MediaPlayer()
                            player = media
                            media.setAudioAttributes(
                                AudioAttributes.Builder()
                                    .setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
                                    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                                    .build()
                            )
                            media.setDataSource(output.absolutePath)
                            media.setVolume(gain, gain)
                            media.setOnCompletionListener { if (player === media) stop() }
                            media.setOnErrorListener { _, what, extra ->
                                Log.w(TAG, "MediaPlayer error what=$what extra=$extra")
                                if (player === media) stop()
                                true
                            }
                            media.setOnPreparedListener { if (player === media) media.start() }
                            media.prepareAsync()
                        } catch (error: Exception) {
                            Log.w(TAG, "Failed to prepare speech playback: ${error.message}")
                            if (generation.get() == playGeneration) {
                                val current = pending
                                pending = null
                                releaseCurrentPlayer()
                                current?.reject(error.message ?: "Speech playback failed", error)
                            } else {
                                deleteAsync(output)
                            }
                        }
                    }
                } catch (error: Exception) {
                    temporary?.delete()
                    main.post {
                        if (generation.get() == playGeneration) {
                            val current = pending
                            pending = null
                            current?.reject(error.message ?: "Unsupported speech audio", error)
                        }
                    }
                }
            }
        } catch (error: Exception) {
            pending = null
            call.reject("Speech player is unavailable", error)
        }
    }

    fun stop() {
        generation.incrementAndGet()
        val previous = pending
        pending = null
        releaseCurrentPlayer()
        previous?.resolve()
    }

    fun close() {
        stop()
        io.shutdownNow()
    }

    private fun releaseCurrentPlayer() {
        val currentPlayer = player
        player = null
        runCatching { currentPlayer?.release() }
            .onFailure { Log.w(TAG, "MediaPlayer release failed: ${it.message}") }
        val currentFile = file
        file = null
        if (currentFile != null) {
            deleteAsync(currentFile)
        }
    }

    private fun deleteAsync(target: File) {
        if (!io.isShutdown) {
            runCatching { io.execute { target.delete() } }
                .onFailure { target.delete() }
        } else {
            target.delete()
        }
    }
}
