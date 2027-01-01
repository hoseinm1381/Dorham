package com.dorham.chat

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.util.Log
import com.getcapacitor.JSArray
import com.getcapacitor.JSObject

/**
 * Manages Android communication audio mode, focus, and output device routing for active voice sessions.
 */
internal class AndroidAudioRouter(
    private val context: Context,
    private val mainHandler: Handler,
    private val onRoutesChanged: () -> Unit,
) {
    companion object {
        private const val TAG = "DorhamAudioRouter"

        private val SUPPORTED_OUTPUT_TYPES = setOf(
            AudioDeviceInfo.TYPE_BUILTIN_SPEAKER,
            AudioDeviceInfo.TYPE_BUILTIN_EARPIECE,
            AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
            AudioDeviceInfo.TYPE_BLE_HEADSET,
            AudioDeviceInfo.TYPE_WIRED_HEADSET,
            AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
            AudioDeviceInfo.TYPE_USB_HEADSET,
            AudioDeviceInfo.TYPE_USB_DEVICE,
        )
    }

    sealed class RouteSelectionResult {
        data object Applied : RouteSelectionResult()
        data object NeedsBluetoothPermission : RouteSelectionResult()
    }

    private var previousAudioMode = AudioManager.MODE_NORMAL
    private var previousSpeaker = false
    private var audioFocus: AudioFocusRequest? = null
    private var routesRegistered = false
    private var legacyRouteId: Int? = null

    private val routesCallback = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(devices: Array<out AudioDeviceInfo>) {
            onRoutesChanged()
        }

        override fun onAudioDevicesRemoved(devices: Array<out AudioDeviceInfo>) {
            if (devices.any { it.id == legacyRouteId }) legacyRouteId = null
            onRoutesChanged()
        }
    }

    private fun audioManager(): AudioManager =
        context.getSystemService(AudioManager::class.java)

    fun hasInputDevice(): Boolean =
        audioManager().getDevices(AudioManager.GET_DEVICES_INPUTS).isNotEmpty()

    @Suppress("DEPRECATION")
    fun enterCall(requestFocus: Boolean, onFocusLost: () -> Unit) {
        val audio = audioManager()
        previousAudioMode = audio.mode
        previousSpeaker = audio.isSpeakerphoneOn
        audio.mode = AudioManager.MODE_IN_COMMUNICATION
        if (!routesRegistered) {
            audio.registerAudioDeviceCallback(routesCallback, mainHandler)
            routesRegistered = true
        }
        if (requestFocus) {
            val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                        .build()
                )
                .setOnAudioFocusChangeListener { change ->
                    if (
                        change == AudioManager.AUDIOFOCUS_LOSS ||
                        change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT
                    ) {
                        onFocusLost()
                    }
                }
                .build()
            if (audio.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
                throw IllegalStateException("Another call is using audio. Try again when it finishes.")
            }
            audioFocus = focus
        }
    }

    fun routes(): JSObject {
        val audio = audioManager()
        val devices = availableDevices(audio)
        val rows = JSArray()
        for (device in devices) {
            if (device.type in SUPPORTED_OUTPUT_TYPES) {
                rows.put(
                    JSObject()
                        .put("id", "route:${device.id}")
                        .put("name", routeName(device))
                )
            }
        }
        val selected = if (Build.VERSION.SDK_INT >= 31) {
            audio.communicationDevice?.let { "route:${it.id}" } ?: "system"
        } else {
            devices.firstOrNull { it.id == legacyRouteId }?.let { "route:${it.id}" } ?: "system"
        }
        return JSObject()
            .put("devices", rows)
            .put("selected", selected)
    }

    @Suppress("DEPRECATION")
    fun selectDevice(deviceId: String, hasBluetoothPermission: Boolean): RouteSelectionResult {
        val audio = audioManager()
        if (deviceId == "system" || deviceId.isEmpty()) {
            if (Build.VERSION.SDK_INT >= 31) {
                audio.clearCommunicationDevice()
            } else {
                audio.stopBluetoothSco()
                audio.isBluetoothScoOn = false
                audio.isSpeakerphoneOn = false
                legacyRouteId = null
            }
            return RouteSelectionResult.Applied
        }

        val devices = availableDevices(audio)
        val target = devices.firstOrNull { device ->
            "route:${device.id}" == deviceId ||
                (deviceId == "speaker" && device.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER) ||
                (deviceId == "earpiece" && device.type == AudioDeviceInfo.TYPE_BUILTIN_EARPIECE) ||
                (deviceId == "bluetooth" && device.type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO)
        } ?: throw IllegalArgumentException("Selected audio route is unavailable")

        val isBluetooth = target.type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO ||
            target.type == AudioDeviceInfo.TYPE_BLE_HEADSET
        if (isBluetooth && Build.VERSION.SDK_INT >= 31 && !hasBluetoothPermission) {
            return RouteSelectionResult.NeedsBluetoothPermission
        }

        if (Build.VERSION.SDK_INT >= 31) {
            require(audio.setCommunicationDevice(target)) { "Could not change audio route" }
        } else {
            audio.stopBluetoothSco()
            audio.isBluetoothScoOn = isBluetooth
            audio.isSpeakerphoneOn = target.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER
            if (isBluetooth) {
                audio.startBluetoothSco()
            }
            legacyRouteId = target.id
        }
        return RouteSelectionResult.Applied
    }

    @Suppress("DEPRECATION")
    fun release(restoreMode: Boolean) {
        legacyRouteId = null
        val audio = audioManager()
        if (routesRegistered) {
            runCatching { audio.unregisterAudioDeviceCallback(routesCallback) }
                .onFailure { Log.w(TAG, "Failed to unregister audio device callback: ${it.message}") }
            routesRegistered = false
        }
        audioFocus?.let { focus ->
            runCatching { audio.abandonAudioFocusRequest(focus) }
                .onFailure { Log.w(TAG, "Failed to abandon audio focus: ${it.message}") }
        }
        audioFocus = null
        if (Build.VERSION.SDK_INT >= 31) {
            runCatching { audio.clearCommunicationDevice() }
                .onFailure { Log.w(TAG, "Failed to clear communication device: ${it.message}") }
        } else {
            audio.stopBluetoothSco()
            audio.isBluetoothScoOn = false
            audio.isSpeakerphoneOn = previousSpeaker
        }
        if (restoreMode) {
            audio.mode = previousAudioMode
        }
    }

    private fun availableDevices(audio: AudioManager): List<AudioDeviceInfo> =
        if (Build.VERSION.SDK_INT >= 31) {
            audio.availableCommunicationDevices
        } else {
            audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).toList()
        }

    private fun routeName(device: AudioDeviceInfo): String = when (device.type) {
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> "Speaker"
        AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> "Earpiece"
        AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        AudioDeviceInfo.TYPE_BLE_HEADSET -> "Bluetooth"
        AudioDeviceInfo.TYPE_WIRED_HEADSET,
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES -> "Wired headset"
        AudioDeviceInfo.TYPE_USB_HEADSET,
        AudioDeviceInfo.TYPE_USB_DEVICE -> "USB headset"
        else -> device.productName.toString()
    }
}
