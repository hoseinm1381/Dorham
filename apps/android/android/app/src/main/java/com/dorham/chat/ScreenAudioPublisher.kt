package com.dorham.chat

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.projection.MediaProjection
import android.os.Process
import android.util.Log
import io.livekit.android.AudioOptions
import io.livekit.android.ConnectOptions
import io.livekit.android.LiveKit
import io.livekit.android.LiveKitOverrides
import io.livekit.android.audio.AudioHandler
import io.livekit.android.room.Room
import io.livekit.android.room.participant.AudioTrackPublishOptions
import io.livekit.android.room.track.LocalAudioTrackOptions
import io.livekit.android.room.track.Track
import livekit.org.webrtc.audio.JavaAudioDeviceModule
import org.json.JSONObject
import kotlin.math.abs

/** A separate, publish-only audio engine preserves microphone and stream independence. */
internal class ScreenAudioPublisher(private val context: Context) {
    companion object {
        private const val TAG = "DorhamScreenAudio"
        private const val SAMPLE_RATE = 48000
    }

    private var room: Room? = null
    private var recorder: AudioRecord? = null
    private var module: JavaAudioDeviceModule? = null

    @Volatile
    private var stopped = false

    @Volatile
    var bytes = 0L
        private set

    @Volatile
    var peak = 0
        private set

    suspend fun start(projection: MediaProjection, credentials: JSONObject, bitrate: Int) {
        try {
            check(!stopped) { "Screen audio publisher was closed" }
            if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                throw SecurityException("Audio permission required for playback capture")
            }

            val config = AudioPlaybackCaptureConfiguration.Builder(projection)
                .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
                .addMatchingUsage(AudioAttributes.USAGE_GAME)
                .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
                .excludeUid(Process.myUid())
                .build()
            val format = AudioFormat.Builder()
                .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                .setSampleRate(SAMPLE_RATE)
                .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
                .build()
            val minBuffer = AudioRecord.getMinBufferSize(
                SAMPLE_RATE,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
            )
            val bufferSize = maxOf(minBuffer * 2, 19200)
            val record = AudioRecord.Builder()
                .setAudioFormat(format)
                .setBufferSizeInBytes(bufferSize)
                .setAudioPlaybackCaptureConfig(config)
                .build()
            recorder = record
            record.startRecording()
            check(record.recordingState == AudioRecord.RECORDSTATE_RECORDING) {
                "Playback audio recorder failed to start"
            }

            val adm = JavaAudioDeviceModule.builder(context)
                .setSampleRate(SAMPLE_RATE)
                .setUseHardwareAcousticEchoCanceler(false)
                .setUseHardwareNoiseSuppressor(false)
                .setAudioBufferCallback { buffer, encoding, channels, rate, count, _ ->
                    val length = minOf(count, buffer.capacity())
                    // Always erase the original input. A short read must publish silence, never old PCM or microphone input.
                    AndroidMediaPolicy.eraseInput(buffer, length)
                    if (!stopped && encoding == AudioFormat.ENCODING_PCM_16BIT && channels == 1 && rate == SAMPLE_RATE) {
                        buffer.position(0)
                        val read = try {
                            record.read(buffer, length, AudioRecord.READ_NON_BLOCKING)
                        } catch (_: Exception) {
                            -1
                        }
                        if (read > 0) {
                            bytes += read
                            var maximum = 0
                            for (index in 0 until read / 2) {
                                val sample = (buffer.get(index * 2).toInt() and 0xff) or
                                    (buffer.get(index * 2 + 1).toInt() shl 8)
                                maximum = maxOf(maximum, abs(sample.toShort().toInt()))
                            }
                            peak = maxOf(peak, maximum)
                        }
                    }
                    buffer.position(0)
                    0L
                }
                .createAudioDeviceModule()
            module = adm
            // The auxiliary engine has no physical microphone input and never subscribes to call audio.
            adm.setAudioRecordEnabled(false)

            val noOpAudioHandler = object : AudioHandler {
                override fun start() = Unit
                override fun stop() = Unit
            }
            val live = LiveKit.create(
                context,
                overrides = LiveKitOverrides(
                    audioOptions = AudioOptions(
                        audioDeviceModule = adm,
                        audioHandler = noOpAudioHandler,
                        disableCommunicationModeWorkaround = true,
                        disableAudioPrewarming = true,
                    )
                ),
            )
            room = live
            live.connect(
                credentials.getString("url"),
                credentials.getString("token"),
                ConnectOptions(autoSubscribe = false),
            )
            check(!stopped) { "Screen audio publisher was closed" }

            val track = live.localParticipant.createAudioTrack(
                "Phone sound",
                LocalAudioTrackOptions(
                    noiseSuppression = false,
                    echoCancellation = false,
                    autoGainControl = false,
                    highPassFilter = false,
                ),
            )
            val published = live.localParticipant.publishAudioTrack(
                track,
                AudioTrackPublishOptions(
                    source = Track.Source.SCREEN_SHARE_AUDIO,
                    audioBitrate = bitrate.coerceIn(16000, 48000),
                    dtx = false,
                ),
            )
            check(published) { "Phone sound could not be published" }
            check(!stopped) { "Screen audio publisher was closed" }
        } catch (error: Throwable) {
            close()
            throw error
        }
    }

    fun close() {
        if (stopped) return
        stopped = true
        val live = room
        room = null
        runCatching {
            live?.disconnect()
            live?.release()
        }.onFailure { Log.w(TAG, "Failed to release screen audio room: ${it.message}") }

        val record = recorder
        recorder = null
        runCatching { record?.stop() }
            .onFailure { Log.w(TAG, "Failed to stop AudioRecord: ${it.message}") }
        runCatching { record?.release() }
            .onFailure { Log.w(TAG, "Failed to release AudioRecord: ${it.message}") }

        val adm = module
        module = null
        runCatching { adm?.release() }
            .onFailure { Log.w(TAG, "Failed to release audio device module: ${it.message}") }
    }
}
