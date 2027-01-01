package com.dorham.chat

import android.Manifest
import android.app.PictureInPictureParams
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.projection.MediaProjectionManager
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import androidx.activity.result.ActivityResult
import com.getcapacitor.JSArray
import com.getcapacitor.JSObject
import com.getcapacitor.PermissionState
import com.getcapacitor.Plugin
import com.getcapacitor.PluginCall
import com.getcapacitor.PluginMethod
import com.getcapacitor.annotation.ActivityCallback
import com.getcapacitor.annotation.CapacitorPlugin
import com.getcapacitor.annotation.Permission
import com.getcapacitor.annotation.PermissionCallback
import io.livekit.android.AudioOptions
import io.livekit.android.ConnectOptions
import io.livekit.android.LiveKit
import io.livekit.android.LiveKitOverrides
import io.livekit.android.RoomOptions
import io.livekit.android.events.RoomEvent
import io.livekit.android.events.collect
import io.livekit.android.room.Room
import io.livekit.android.room.participant.ConnectionQuality
import io.livekit.android.room.track.RemoteAudioTrack
import io.livekit.android.room.track.RemoteTrackPublication
import io.livekit.android.room.track.VideoQuality
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import livekit.org.webrtc.PeerConnection
import livekit.org.webrtc.RtpSender
import livekit.org.webrtc.audio.JavaAudioDeviceModule
import org.json.JSONArray
import org.json.JSONObject
import io.livekit.android.room.track.Track as LiveTrack
import io.livekit.android.room.track.VideoTrack as LiveVideoTrack

@CapacitorPlugin(
    name = "DorhamMedia",
    permissions = [
        Permission(alias = "microphone", strings = [Manifest.permission.RECORD_AUDIO]),
        Permission(alias = "notifications", strings = [Manifest.permission.POST_NOTIFICATIONS]),
        Permission(alias = "bluetooth", strings = [Manifest.permission.BLUETOOTH_CONNECT]),
    ],
)
class DorhamMediaPlugin : Plugin() {
    companion object {
        private const val TAG = "DorhamMediaPlugin"
        var active: DorhamMediaPlugin? = null
    }

    private val main = Handler(Looper.getMainLooper())
    private val pluginScope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var sessionScope: CoroutineScope? = null

    private val voiceKeepalive = NativeVoiceKeepalive(pluginScope)
    private val audioGate = AudioGate()
    private val stats = MediaStatsTracker()
    private val microphoneLock = Mutex()

    private val audioRouter: AndroidAudioRouter by lazy {
        AndroidAudioRouter(context, main) { emitRoutes() }
    }

    private val fullscreenViewer: FullscreenStreamViewer by lazy {
        FullscreenStreamViewer(activity)
    }

    private var speechPlayerInitialized = false
    private val speechPlayer: NativeSpeechPlayer by lazy {
        speechPlayerInitialized = true
        NativeSpeechPlayer(context)
    }

    private var soundboardPlayerInitialized = false
    private val soundboardPlayer: NativeSpeechPlayer by lazy {
        soundboardPlayerInitialized = true
        NativeSpeechPlayer(context)
    }

    private var videoViewsInitialized = false
    private val videoViews: NativeVideoViews by lazy {
        videoViewsInitialized = true
        NativeVideoViews(
            activity,
            bridge.webView,
            { surface ->
                sfu?.initVideoRenderer(surface)
                    ?: surface.init(requireNotNull(mesh.egl).eglBaseContext, null)
            },
            { user, lease, local -> resolveVideoTrack(user, lease, local) },
            { id, ready, width, height ->
                emit(
                    "videoView",
                    JSONObject()
                        .put("id", id)
                        .put("ready", ready)
                        .put("width", width)
                        .put("height", height),
                )
            },
        )
    }

    private val screenShare: ScreenShareController by lazy {
        ScreenShareController(
            context = context,
            activity = activity,
            main = main,
            stats = stats,
            callbacks = object : ScreenShareController.Callbacks {
                override fun currentGeneration() = generation
                override fun isPluginActive() = active === this@DorhamMediaPlugin
                override fun isDataSaver() = dataSaver
                override fun currentSfu() = sfu
                override fun isSfuReady() = sfuReady
                override fun mesh() = mesh
                override fun activeScope() = sessionScope ?: pluginScope
                override fun refreshVideoViews() {
                    if (videoViewsInitialized) videoViews.refresh()
                }
                override fun onCaptureStopped() = emit("captureStopped", JSONObject())
            },
        )
    }

    private val mesh: MeshVoiceController by lazy {
        MeshVoiceController(
            context = context,
            main = main,
            audioGate = audioGate,
            callbacks = object : MeshVoiceController.Callbacks {
                override fun selfId() = selfId
                override fun members() = this@DorhamMediaPlugin.members()
                override fun isMuted() = muted
                override fun isDeafened() = deafened
                override fun isSelfMuted() = selfMuted()
                override fun isSelfDeafened() = selfDeafened()
                override fun userVolume(userId: String) = volumes[userId] ?: 1.0
                override fun streamVolume(leaseId: String) = streamVolumes[leaseId] ?: 1.0
                override fun shareFor(userId: String) = this@DorhamMediaPlugin.shareFor(userId)
                override fun isWatched(leaseId: String) = leaseId in watched
                override fun screenLease() = screenShare.activeLeaseId
                override fun screenStream() = screenShare.screenStream
                override fun screenTrack() = screenShare.screenTrack
                override fun screenBitrate() = screenShare.screenBitrate
                override fun screenFps() = screenShare.screenFps
                override fun emitSignal(peerId: String, payload: JSONObject) = signal(peerId, payload)
                override fun emitError(message: String) = error(message)
                override fun emitVideo(userId: String) = emit("video", JSONObject().put("userId", userId))
                override fun onSpeaking(userId: String, speaking: Boolean) = speaking(userId, speaking)
                override fun refreshVideoViews() {
                    if (videoViewsInitialized) videoViews.refresh()
                }
                override fun setScreenEncoding(sender: RtpSender, encoding: Pair<Int, Int>) =
                    screenShare.setScreenEncoding(sender, encoding)
            },
        )
    }

    private var generation = 0L
    private var selfId = ""
    private var room = JSONObject()
    private var muted = false
    private var deafened = false
    private var dataSaver = false
    private var microphoneAvailable = false
    private var language = "en-US"
    private var callName = "Dorham"

    private var sfu: Room? = null
    private var sfuReady = false
    private val sfuVideos = mutableMapOf<String, LiveVideoTrack>()

    private val volumes = mutableMapOf<String, Double>()
    private val streamVolumes = mutableMapOf<String, Double>()
    private val watched = mutableSetOf<String>()
    private val streamJoins = mutableMapOf<String, ScreenJoin>()
    private val speakingStates = mutableMapOf<String, Boolean>()
    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    private fun newSessionScope(): CoroutineScope {
        sessionScope?.cancel()
        val created = CoroutineScope(SupervisorJob(pluginScope.coroutineContext[Job]) + Dispatchers.Main)
        sessionScope = created
        return created
    }

    private fun emit(name: String, value: JSONObject) =
        notifyListeners(name, JSObject.fromJSONObject(value))

    private fun error(message: String) =
        emit("error", JSONObject().put("message", message))

    private fun ui(call: PluginCall, work: () -> Unit) {
        main.post {
            try {
                work()
            } catch (e: Exception) {
                call.reject(e.message ?: "Native media failed", e)
            }
        }
    }

    private fun canUseMicrophone(): Boolean =
        getPermissionState("microphone") == PermissionState.GRANTED && audioRouter.hasInputDevice()

    private fun prepared(call: PluginCall) {
        val mic = canUseMicrophone()
        call.resolve(
            JSObject()
                .put("microphoneAvailable", mic)
                .put("sharedAudio", mic && Build.VERSION.SDK_INT >= 29)
        )
    }

    private fun configureCapture(builder: JavaAudioDeviceModule.Builder) {
        builder.setAudioBufferCallback { buffer, encoding, _, _, count, timestamp ->
            if (encoding == AudioFormat.ENCODING_PCM_16BIT) {
                audioGate.processCapturePcm16(buffer, count, SystemClock.elapsedRealtime())
            }
            timestamp
        }
    }

    private fun resolveVideoTrack(user: String, lease: String, local: Boolean): Any? {
        val shares = room.optJSONArray("shares") ?: JSONArray()
        val allowed = (0 until shares.length()).any { index ->
            val share = shares.getJSONObject(index)
            share.optString("id") == lease && share.optString("userId") == user
        }
        if (!allowed || (!local && lease !in watched)) return null
        return if (local && user == selfId && lease == screenShare.activeLeaseId) {
            screenShare.localScreencastTrack()
        } else {
            sfuVideos[user] ?: mesh.videoTrackFor(user)
        }
    }

    private fun canTransmit() = microphoneAvailable && !muted && !selfMuted() && !selfDeafened()

    private suspend fun applySfuMicrophone(live: Room) = microphoneLock.withLock {
        if (sfu !== live || !sfuReady) return@withLock
        val enabled = canTransmit()
        if (!enabled) audioGate.muted = true
        try {
            val participant = live.localParticipant
            // Read the publication directly. The derived participant flow can
            // still report the previous value immediately after a toggle.
            fun transmitting() = participant.trackPublications.values.any {
                it.source == LiveTrack.Source.MICROPHONE && !it.muted && it.track != null
            }
            if (transmitting() != enabled) {
                check(participant.setMicrophoneEnabled(enabled)) { "Microphone state change failed" }
            }
            check(transmitting() == enabled) { "Microphone state was not applied" }
            if (sfu === live) audioGate.muted = !enabled || !canTransmit()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (e: Exception) {
            if (sfu !== live) throw e
            audioGate.muted = true
            if (!enabled) throw e
            Log.w(TAG, "Microphone enable failed, falling back to listen-only: ${e.message}")
            microphoneAvailable = false
            runCatching { live.localParticipant.setMicrophoneEnabled(false) }
            VoiceService.instance?.microphone(false)
            emit("listenOnly", JSONObject())
        }
    }

    @PluginMethod
    fun setActivation(call: PluginCall) {
        audioGate.setThresholdDb(call.getInt("db") ?: -76)
        call.resolve()
    }

    @PluginMethod
    fun prepare(call: PluginCall) {
        if (getPermissionState("microphone") != PermissionState.GRANTED) {
            requestPermissionForAlias("microphone", call, "microphoneResult")
        } else {
            prepareNotifications(call)
        }
    }

    @PermissionCallback
    private fun microphoneResult(call: PluginCall) = prepareNotifications(call)

    private fun prepareNotifications(call: PluginCall) {
        if (Build.VERSION.SDK_INT >= 33 && getPermissionState("notifications") != PermissionState.GRANTED) {
            requestPermissionForAlias("notifications", call, "notificationsResult")
        } else {
            prepared(call)
        }
    }

    @PermissionCallback
    private fun notificationsResult(call: PluginCall) = prepared(call)

    @PermissionCallback
    private fun bluetoothResult(call: PluginCall) {
        if (getPermissionState("bluetooth") == PermissionState.GRANTED) {
            setDevice(call)
        } else {
            call.reject("Bluetooth permission was denied. Select the speaker or earpiece instead.")
        }
    }

    @PluginMethod
    fun join(call: PluginCall) = ui(call) {
        val recovering = call.getBoolean("recovering") == true
        val runningService = if (recovering) VoiceService.instance else null
        release(stopService = runningService == null)

        val joinGeneration = ++generation
        val activeScope = newSessionScope()
        active = this
        language = call.getString("language") ?: "en-US"
        callName = call.getString("channelName") ?: "Dorham"
        selfId = call.getString("selfId") ?: run {
            error("Missing identity")
            ""
        }
        room = call.getObject("room") ?: JSONObject()
        volumes["dorham-music"] = call.getDouble("initialMusicVolume")?.coerceIn(0.0, 1.0) ?: 0.30
        microphoneAvailable = canUseMicrophone()
        muted = call.getBoolean("muted") ?: false
        deafened = call.getBoolean("deafened") ?: false
        audioGate.setThresholdDb(call.getInt("activationDb") ?: -76)
        dataSaver = call.getBoolean("dataSaver") == true

        if (runningService == null) {
            val intent = Intent(context, VoiceService::class.java)
                .putExtra("microphone", microphoneAvailable)
                .putExtra("language", language)
                .putExtra("channelName", callName)
            context.startForegroundService(intent)
        } else {
            runningService.microphone(microphoneAvailable)
        }

        val credentials = call.getObject("credentials")
        audioRouter.enterCall(requestFocus = credentials == null) {
            muted = true
            updatePeers()
            emit("nativeMuted", JSONObject().put("muted", true))
        }
        VoiceService.instance?.details(language, callName, muted, deafened)

        val servers = call.getArray("iceServers") ?: JSArray()
        val parsedIce = (0 until servers.length()).map { index ->
            val item = servers.getJSONObject(index)
            val urls = item.optJSONArray("urls") ?: JSONArray().put(item.optString("urls"))
            PeerConnection.IceServer.builder((0 until urls.length()).map { urls.getString(it) })
                .setUsername(item.optString("username"))
                .setPassword(item.optString("credential"))
                .createIceServer()
        }
        mesh.setIceServers(parsedIce)

        fun onConnected() {
            call.getObject("backgroundVoice")?.let { background ->
                voiceKeepalive.start(
                    origin = background.optString("origin"),
                    user = selfId,
                    channel = room.optString("channelId"),
                    epoch = call.getString("epoch") ?: "",
                    token = background.optString("token"),
                    sharing = { screenShare.activeLeaseId != null },
                ) {
                    release()
                    emit("voiceMediaDisconnected", JSONObject().put("terminal", true))
                }
            }
            call.resolve(JSObject().put("listenOnly", !microphoneAvailable))
        }

        if (credentials != null) {
            joinSfu(credentials, joinGeneration, activeScope, recovering, call, ::onConnected)
        } else {
            audioGate.muted = !canTransmit()
            mesh.start(microphoneAvailable, ::configureCapture)
            onConnected()
        }

        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                main.post { mesh.restartIce() }
            }
        }
        context.getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(callback)
        networkCallback = callback
    }

    private fun joinSfu(
        credentials: JSONObject,
        joinGeneration: Long,
        activeScope: CoroutineScope,
        recovering: Boolean,
        call: PluginCall,
        onConnected: () -> Unit,
    ) {
        val live = LiveKit.create(
            context,
            RoomOptions(dynacast = true),
            overrides = LiveKitOverrides(
                audioOptions = AudioOptions(javaAudioDeviceModuleCustomizer = ::configureCapture)
            ),
        )
        sfu = live

        activeScope.launch(start = CoroutineStart.UNDISPATCHED) {
            var joined = false
            try {
                launch { collectSfuEvents(live, joinGeneration) }
                launch { pollSpeakingIndicators(live, joinGeneration) }

                live.connect(
                    requireNotNull(credentials.getString("url")),
                    requireNotNull(credentials.getString("token")),
                    ConnectOptions(autoSubscribe = false),
                )
                require(sfu === live && generation == joinGeneration) { "Voice session changed" }
                sfuReady = true
                applySfuMicrophone(live)
                require(sfu === live && generation == joinGeneration) { "Voice session changed" }
                updateSubscriptions()
                emitRoutes()
                onConnected()
                joined = true

                launch {
                    while (sfu === live && generation == joinGeneration) {
                        delay(2000L)
                        if (sfu === live && generation == joinGeneration) {
                            updateSfuScreenPriority(live.localParticipant.connectionQuality, sampled = true)
                            screenShare.sampleOutgoingScreen(live, joinGeneration)
                            sampleIncomingScreen(live, joinGeneration)
                        }
                    }
                }
            } catch (cancelled: CancellationException) {
                if (!joined) call.reject("Voice connection was cancelled.")
                throw cancelled
            } catch (e: Exception) {
                Log.w(TAG, "SFU connection failed: ${e.message}")
                if (sfu === live && generation == joinGeneration) {
                    release(stopService = !recovering)
                }
                if (!joined) call.reject("SFU connection failed: ${e.message}")
                else emit("voiceMediaDisconnected", JSONObject().put("terminal", true))
            }
        }
    }

    private suspend fun collectSfuEvents(live: Room, joinGeneration: Long) {
        live.events.collect { event ->
            if (sfu !== live || generation != joinGeneration) return@collect
            when (event) {
                is RoomEvent.TrackSubscribed -> {
                    val userId = event.participant.identity?.value?.substringBefore(":") ?: ""
                    when (val track = event.track) {
                        is LiveVideoTrack -> {
                            val share = videoShare(
                                event.participant.identity?.value.orEmpty(),
                                event.publication.source,
                            )
                            val remotePub = event.publication as? RemoteTrackPublication
                            if (share != null && share.optString("id") in watched && remotePub?.subscribed == true) {
                                val owner = share.optString("userId")
                                sfuVideos[owner] = track
                                if (videoViewsInitialized) videoViews.refresh()
                                emit("video", JSONObject().put("userId", owner))
                            }
                        }
                        is RemoteAudioTrack -> {
                            track.setVolume(sfuVolume(userId, event.publication.source))
                            if (event.publication.source == LiveTrack.Source.MICROPHONE) {
                                track.addSink { data, bits, _, channels, frames, _ ->
                                    if (bits == 16) {
                                        audioGate.recordRemotePcm16(
                                            userId,
                                            data,
                                            frames * channels * 2,
                                            SystemClock.elapsedRealtime(),
                                        )
                                    }
                                }
                            }
                        }
                    }
                    (event.publication as? RemoteTrackPublication)?.let(::applySfuScreenPriority)
                }
                is RoomEvent.ConnectionQualityChanged -> {
                    if (event.participant === live.localParticipant) {
                        updateSfuScreenPriority(event.quality, sampled = false)
                    }
                }
                is RoomEvent.TrackUnsubscribed -> {
                    if (event.track is LiveVideoTrack && sfuVideos.entries.removeAll { it.value === event.track }) {
                        if (videoViewsInitialized) videoViews.refresh()
                    }
                }
                is RoomEvent.ActiveSpeakersChanged -> Unit
                is RoomEvent.Reconnecting -> emit("status", JSONObject().put("message", "Reconnecting voice…"))
                is RoomEvent.Reconnected -> {
                    emit("status", JSONObject().put("message", "Voice connected"))
                    updateSubscriptions()
                    emitRoutes()
                }
                is RoomEvent.Disconnected -> {
                    sfuReady = false
                    val terminal = event.reason.name in setOf(
                        "PARTICIPANT_REMOVED",
                        "DUPLICATE_IDENTITY",
                        "CLIENT_INITIATED",
                    )
                    if (terminal) voiceKeepalive.stop()
                    emit("voiceMediaDisconnected", JSONObject().put("terminal", terminal))
                }
                is RoomEvent.TrackPublished,
                is RoomEvent.TrackUnpublished,
                is RoomEvent.ParticipantDisconnected -> updateSubscriptions()
                is RoomEvent.TrackStreamStateChanged -> {
                    val publication = event.trackPublication as? RemoteTrackPublication
                    if (
                        publication?.source == LiveTrack.Source.SCREEN_SHARE &&
                        publication.subscribed &&
                        event.streamState == LiveTrack.StreamState.PAUSED
                    ) {
                        stats.markLowBandwidth(SystemClock.elapsedRealtime())
                        updateSubscriptions()
                    }
                }
                else -> Unit
            }
        }
    }

    private suspend fun pollSpeakingIndicators(live: Room, joinGeneration: Long) {
        while (sfu === live && generation == joinGeneration) {
            val now = SystemClock.elapsedRealtime()
            val activeSpeakers = live.activeSpeakers
                .mapNotNull { participant ->
                    participant.identity?.value
                        ?.takeUnless { name -> name.contains(":screen:") }
                        ?.substringBefore(":")
                }
                .toSet()

            members().forEach { member ->
                val id = member.getJSONObject("user").getString("id")
                val allowed = !member.optBoolean("muted") &&
                    !member.optBoolean("serverMuted") &&
                    !member.optBoolean("serverDeafened") &&
                    (id != selfId || !muted)
                val heard = if (id == selfId) audioGate.isLocalHeard(now) else audioGate.isRemoteHeard(id, now)
                speaking(id, allowed && (heard || id in activeSpeakers))
            }
            delay(80L)
        }
    }

    private fun members(): List<JSONObject> {
        val list = room.optJSONArray("members") ?: JSONArray()
        return (0 until list.length()).map { list.getJSONObject(it) }
    }

    private fun selfDeafened(): Boolean =
        members().firstOrNull { it.optJSONObject("user")?.optString("id") == selfId }
            ?.optBoolean("serverDeafened") == true

    private fun selfMuted(): Boolean =
        members().firstOrNull { it.optJSONObject("user")?.optString("id") == selfId }
            ?.optBoolean("serverMuted") == true

    private fun descriptions(): JSONArray = JSONArray().apply {
        put(JSONObject().put("streamId", mesh.micStreamId()).put("kind", "audio"))
        screenShare.activeLeaseId?.let { lease ->
            put(
                JSONObject()
                    .put("streamId", screenShare.screenStream)
                    .put("kind", "screen")
                    .put("leaseId", lease)
            )
        }
    }

    private fun signal(peer: String, payload: JSONObject) {
        payload.put("to", peer).put("streams", descriptions())
        emit("signal", payload)
    }

    @PluginMethod
    fun signal(call: PluginCall) = ui(call) {
        val payload = call.getObject("signal") ?: throw IllegalArgumentException("Signal required")
        mesh.signal(payload)
        call.resolve()
    }

    @PluginMethod
    fun updateRoom(call: PluginCall) = ui(call) {
        room = call.getObject("room") ?: room
        updatePeers()
        call.resolve()
    }

    private fun updatePeers(syncMicrophone: Boolean = true) {
        val transmit = canTransmit()
        if (sfu == null || !transmit) audioGate.muted = !transmit
        mesh.updatePeers()
        if (deafened || selfDeafened()) {
            if (speechPlayerInitialized) speechPlayer.stop()
            if (soundboardPlayerInitialized) soundboardPlayer.stop()
        }
        updateSubscriptions()
        VoiceService.instance?.details(language, callName, muted, deafened)
        sfu?.let { live ->
            if (!syncMicrophone) return
            sessionScope?.launch {
                try {
                    applySfuMicrophone(live)
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (e: Exception) {
                    error(e.message ?: "Microphone state failed")
                }
            }
        }
    }

    private fun shareFor(user: String): JSONObject? {
        val shares = room.optJSONArray("shares") ?: JSONArray()
        return (0 until shares.length())
            .map { shares.getJSONObject(it) }
            .firstOrNull { it.optString("userId") == user }
    }

    private fun videoShare(identity: String, source: LiveTrack.Source): JSONObject? = when {
        source == LiveTrack.Source.SCREEN_SHARE -> shareFor(identity.substringBefore(":"))
        source == LiveTrack.Source.CAMERA && identity.startsWith("dorham-screen:") -> {
            val lease = identity.removePrefix("dorham-screen:")
            val shares = room.optJSONArray("shares") ?: JSONArray()
            (0 until shares.length())
                .map { shares.getJSONObject(it) }
                .firstOrNull { it.optString("id") == lease }
        }
        else -> null
    }

    private fun sfuVolume(user: String, source: LiveTrack.Source): Double {
        if (deafened || selfDeafened()) return 0.0
        if (source != LiveTrack.Source.SCREEN_SHARE_AUDIO) {
            return volumes[user] ?: if (user == "dorham-music") 0.30 else 1.0
        }
        val share = shareFor(user) ?: return 0.0
        val lease = share.optString("id")
        return if (lease in watched && share.optBoolean("includeAudio")) {
            streamVolumes[lease] ?: 1.0
        } else {
            0.0
        }
    }

    private fun updateSubscriptions() {
        val shares = room.optJSONArray("shares") ?: JSONArray()
        watched.removeAll { lease ->
            !(0 until shares.length()).any { shares.getJSONObject(it).optString("id") == lease }
        }
        streamJoins.keys.retainAll(watched)

        val live = sfu ?: return
        val available = mutableMapOf<String, LiveVideoTrack>()
        val now = SystemClock.elapsedRealtime()
        val relayLeases = if (stats.isLowBandwidth(now)) {
            live.remoteParticipants.values.mapNotNull { participant ->
                if (participant.trackPublications.values.none { it.source == LiveTrack.Source.CAMERA && !it.muted }) {
                    null
                } else {
                    videoShare(participant.identity?.value.orEmpty(), LiveTrack.Source.CAMERA)?.optString("id")
                }
            }.toSet()
        } else {
            emptySet()
        }

        for (participant in live.remoteParticipants.values) {
            val userId = participant.identity?.value?.substringBefore(":") ?: ""
            val share = shareFor(userId)
            for (publication in participant.trackPublications.values.filterIsInstance<RemoteTrackPublication>()) {
                val video = videoShare(participant.identity?.value.orEmpty(), publication.source)
                val lease = video?.optString("id")
                val wanted = if (lease != null) {
                    lease in watched && (lease in relayLeases) == (publication.source == LiveTrack.Source.CAMERA)
                } else {
                    AndroidMediaPolicy.shouldSubscribe(
                        publication.source.name,
                        share?.optString("id"),
                        watched,
                        share?.optBoolean("includeAudio") == true,
                    )
                }

                if (wanted && lease != null) {
                    val track = publication.track as? LiveVideoTrack
                    val join = streamJoins.getOrPut(lease) { ScreenJoin() }
                    val showing = videoViewsInitialized && videoViews.showing(lease)
                    val rendered = videoViewsInitialized && videoViews.rendered(track)
                    if (join.retry(now, showing, rendered)) {
                        publication.setSubscribed(false)
                        val epoch = generation
                        main.postDelayed(
                            { if (sfu === live && generation == epoch) updateSubscriptions() },
                            350L,
                        )
                        continue
                    }
                    if (track != null && publication.subscribed) {
                        available[video.optString("userId")] = track
                    }
                }
                publication.setSubscribed(wanted)
                if (wanted) applySfuScreenPriority(publication)
                (publication.track as? RemoteAudioTrack)?.setVolume(sfuVolume(userId, publication.source))
            }
        }

        if (sfuVideos != available) {
            sfuVideos.clear()
            sfuVideos.putAll(available)
            if (videoViewsInitialized) videoViews.refresh()
        }
    }

    private fun updateSfuScreenPriority(quality: ConnectionQuality, sampled: Boolean) {
        val result = stats.updateScreenPriority(
            isLost = quality == ConnectionQuality.LOST,
            isPoor = quality == ConnectionQuality.POOR,
            dataSaver = dataSaver,
            hasWatchedShares = watched.isNotEmpty(),
            sampled = sampled,
            nowMs = SystemClock.elapsedRealtime(),
        )
        emit("networkPressure", JSONObject().put("poor", result.poorNetwork))
        if (result.subscriptionsChanged) {
            updateSubscriptions()
        }
    }

    private fun sampleIncomingScreen(live: Room, joinGeneration: Long) {
        live.getSubscriberRTCStats { report ->
            val allStats = report.statsMap.values
            val inbound = allStats.filter { it.type == "inbound-rtp" }
            val video = inbound.filter { it.members["kind"] == "video" }
            val audio = inbound.filter { it.members["kind"] == "audio" }

            val counters = video.mapNotNull { stat ->
                val received = (stat.members["packetsReceived"] as? Number)?.toDouble() ?: return@mapNotNull null
                val lost = (stat.members["packetsLost"] as? Number)?.toDouble() ?: return@mapNotNull null
                stat.id to (received to lost)
            }.toMap()

            val microphoneSamples = audio.mapNotNull { stat ->
                val total = (stat.members["totalSamplesReceived"] as? Number)?.toDouble() ?: return@mapNotNull null
                val concealed = (stat.members["concealedSamples"] as? Number)?.toDouble() ?: return@mapNotNull null
                stat.id to (total to concealed)
            }.toMap()

            val pair = allStats.firstOrNull { it.type == "transport" }
                ?.members?.get("selectedCandidatePairId") as? String
            val delay = pair?.let {
                (report.statsMap[it]?.members?.get("currentRoundTripTime") as? Number)?.toDouble()
            }
            val jitter = audio.maxOfOrNull { (it.members["jitter"] as? Number)?.toDouble() ?: 0.0 }
            val receivedAudio = audio.sumOf { (it.members["packetsReceived"] as? Number)?.toLong() ?: 0L }
            val lostAudio = audio.sumOf {
                ((it.members["packetsLost"] as? Number)?.toLong() ?: 0L).coerceAtLeast(0L)
            }
            val decodedFrames = video.sumOf { (it.members["framesDecoded"] as? Number)?.toLong() ?: 0L }
            val streamFreezes = video.sumOf { (it.members["freezeCount"] as? Number)?.toLong() ?: 0L }

            main.post {
                if (sfu !== live || generation != joinGeneration) return@post
                stats.recordSubscriberSamples(
                    microphoneSamples = microphoneSamples,
                    videoCounters = counters,
                    receivedAudio = receivedAudio,
                    lostAudio = lostAudio,
                    roundTripSeconds = delay,
                    jitterSeconds = jitter,
                    decodedFrames = decodedFrames,
                    streamFreezes = streamFreezes,
                )
                updateSfuScreenPriority(live.localParticipant.connectionQuality, sampled = false)
            }
        }
    }

    private fun applySfuScreenPriority(publication: RemoteTrackPublication) {
        if (!publication.subscribed) return
        when (publication.source) {
            LiveTrack.Source.SCREEN_SHARE, LiveTrack.Source.CAMERA -> {
                publication.setVideoQuality(VideoQuality.HIGH)
                publication.setVideoFps(stats.receiveScreenFps)
                publication.setEnabled(true)
            }
            LiveTrack.Source.SCREEN_SHARE_AUDIO -> publication.setEnabled(true)
            else -> Unit
        }
    }

    private fun speaking(id: String, value: Boolean) {
        if (speakingStates[id] != value) {
            speakingStates[id] = value
            emit("speaking", JSONObject().put("userId", id).put("speaking", value))
        }
    }

    @PluginMethod
    fun playSpeech(call: PluginCall) = ui(call) {
        require(active === this && !deafened && !selfDeafened()) { "Speech playback is unavailable" }
        val self = members().firstOrNull { it.optJSONObject("user")?.optString("id") == selfId }
        require(
            self?.optString("epoch") == call.getString("epoch") &&
                room.optString("channelId") == call.getString("channelId")
        ) { "Voice session changed" }
        speechPlayer.play(call)
    }

    @PluginMethod
    fun playSoundboard(call: PluginCall) = ui(call) {
        require(active === this && !deafened && !selfDeafened()) { "Soundboard playback is unavailable" }
        val self = members().firstOrNull { it.optJSONObject("user")?.optString("id") == selfId }
        require(
            self?.optString("epoch") == call.getString("epoch") &&
                room.optString("channelId") == call.getString("channelId")
        ) { "Voice session changed" }
        require((call.getString("wav")?.length ?: 0) in 1..87400) { "Soundboard clip is too large" }
        soundboardPlayer.play(call)
    }

    @PluginMethod
    fun stopSoundboard(call: PluginCall) = ui(call) {
        if (soundboardPlayerInitialized) soundboardPlayer.stop()
        call.resolve()
    }

    @PluginMethod
    fun stopSpeech(call: PluginCall) = ui(call) {
        if (speechPlayerInitialized) speechPlayer.stop()
        call.resolve()
    }

    @PluginMethod
    fun setState(call: PluginCall) = ui(call) {
        muted = call.getBoolean("muted") ?: false
        deafened = call.getBoolean("deafened") ?: false
        updatePeers(syncMicrophone = false)
        val live = sfu
        if (live == null) {
            call.resolve()
            return@ui
        }
        val requestedMute = muted
        val requestedDeafen = deafened
        checkNotNull(sessionScope).launch(start = CoroutineStart.UNDISPATCHED) {
            try {
                applySfuMicrophone(live)
                check(sfu === live && sfuReady && requestedMute == muted && requestedDeafen == deafened) {
                    "Voice state changed"
                }
                call.resolve()
            } catch (e: Exception) {
                call.reject(e.message ?: "Microphone state failed")
                if (e is CancellationException) throw e
            }
        }
    }

    @PluginMethod
    fun setVolume(call: PluginCall) = ui(call) {
        val id = requireNotNull(call.getString("userId"))
        val volume = (call.getDouble("volume") ?: 1.0).coerceIn(0.0, 2.0)
        volumes[id] = volume
        mesh.applyVolumeForUser(id)
        sfu?.remoteParticipants?.values
            ?.filter { it.identity?.value?.substringBefore(":") == id }
            ?.forEach { participant ->
                participant.trackPublications.values.forEach { pub ->
                    (pub.track as? RemoteAudioTrack)?.setVolume(sfuVolume(id, pub.source))
                }
            }
        call.resolve()
    }

    private fun emitRoutes() {
        runCatching { emit("audioRoutes", audioRouter.routes()) }
            .onFailure { Log.w(TAG, "Failed to emit audio routes: ${it.message}") }
    }

    @PluginMethod
    fun getAudioRoutes(call: PluginCall) = ui(call) {
        call.resolve(audioRouter.routes())
    }

    @PluginMethod
    fun setDevice(call: PluginCall) = ui(call) {
        val name = call.getString("deviceId") ?: "system"
        val hasBluetooth = getPermissionState("bluetooth") == PermissionState.GRANTED
        when (audioRouter.selectDevice(name, hasBluetooth)) {
            AndroidAudioRouter.RouteSelectionResult.NeedsBluetoothPermission -> {
                requestPermissionForAlias("bluetooth", call, "bluetoothResult")
            }
            AndroidAudioRouter.RouteSelectionResult.Applied -> {
                emitRoutes()
                call.resolve()
            }
        }
    }

    @PluginMethod
    fun setStreamVolume(call: PluginCall) = ui(call) {
        val lease = call.getString("leaseId") ?: ""
        streamVolumes[lease] = (call.getDouble("volume") ?: 1.0).coerceIn(0.0, 2.0)
        updatePeers()
        call.resolve()
    }

    @PluginMethod
    fun setDataSaver(call: PluginCall) = ui(call) {
        dataSaver = call.getBoolean("enabled") == true
        sfu?.let { updateSfuScreenPriority(it.localParticipant.connectionQuality, sampled = false) }
        call.resolve()
    }

    @PluginMethod
    fun setVideoView(call: PluginCall) = ui(call) {
        require(active === this) { "Join voice first" }
        videoViews.update(call.data)
        call.resolve()
    }

    @PluginMethod
    fun removeVideoView(call: PluginCall) = ui(call) {
        if (videoViewsInitialized) videoViews.remove(call.getString("id") ?: "")
        call.resolve()
    }

    @PluginMethod
    fun setVideoPointer(call: PluginCall) = ui(call) {
        if (videoViewsInitialized) {
            videoViews.marker(call.getString("id") ?: "", call.data.optJSONObject("marker"))
        }
        call.resolve()
    }

    @PluginMethod
    fun enterStreamMini(call: PluginCall) = ui(call) {
        require(
            Build.VERSION.SDK_INT >= 26 &&
                activity.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)
        ) { "Floating outside Dorham is unavailable on this device." }
        val ratio = videoViews.prepareMini(call.getString("id") ?: "")
        val params = PictureInPictureParams.Builder().setAspectRatio(ratio).build()
        try {
            require(activity.enterPictureInPictureMode(params)) {
                "Enable picture-in-picture for Dorham in Android settings."
            }
        } catch (error: Exception) {
            videoViews.miniChanged(false)
            throw error
        }
        call.resolve()
    }

    fun streamMiniChanged(active: Boolean) {
        if (videoViewsInitialized) videoViews.miniChanged(active)
    }

    fun visibility(visible: Boolean) {
        main.post {
            if (videoViewsInitialized) videoViews.visibility(visible)
        }
    }

    fun toggleMuteFromSystem() = main.post {
        if (muted && deafened) {
            emit("nativeMuted", JSONObject().put("muted", false))
        } else {
            muted = !muted
            updatePeers()
            emit("nativeMuted", JSONObject().put("muted", muted))
        }
    }

    fun stopShareFromSystem() {
        main.post {
            screenShare.stopCapture()
            emit("captureStopped", JSONObject())
        }
    }

    @PluginMethod
    fun setShareQuality(call: PluginCall) = ui(call) {
        screenShare.setShareQuality(call)
    }

    @PluginMethod
    fun captureSharePreview(call: PluginCall) = ui(call) {
        screenShare.capturePreview(call)
    }

    @PluginMethod
    fun startShare(call: PluginCall) = ui(call) {
        if (!screenShare.beginProjectionRequest()) {
            call.resolve()
            return@ui
        }
        val manager = context.getSystemService(MediaProjectionManager::class.java)
        startActivityForResult(call, manager.createScreenCaptureIntent(), "projectionResult")
    }

    @ActivityCallback
    private fun projectionResult(call: PluginCall, result: ActivityResult) = ui(call) {
        screenShare.handleProjectionResult(call, result.resultCode, result.data)
    }

    @PluginMethod
    fun stopShare(call: PluginCall) = ui(call) {
        screenShare.stopCapture()
        call.resolve()
    }

    @PluginMethod
    fun subscribe(call: PluginCall) = ui(call) {
        val id = requireNotNull(call.getString("userId"))
        val enabled = call.getBoolean("enabled") ?: true
        val lease = requireNotNull(call.getString("leaseId"))
        require(shareFor(id)?.optString("id") == lease) { "Stream has ended" }
        if (enabled) watched.add(lease) else watched.remove(lease)
        mesh.setPeerVideoEnabled(id, enabled)
        signal(id, JSONObject().put("subscription", JSONObject().put("leaseId", lease).put("enabled", enabled)))
        updateSubscriptions()
        mesh.applyVolumeForUser(id)
        call.resolve()
    }

    @PluginMethod
    fun showVideo(call: PluginCall) = ui(call) {
        val selected = requireNotNull(call.getString("userId"))
        val ids = (mesh.peerIdsWithVideo() + sfuVideos.keys).sortedBy { if (it == selected) 0 else 1 }
        fullscreenViewer.show(
            ids = ids,
            sfu = sfu,
            egl = mesh.egl,
            meshTrackFor = { mesh.videoTrackFor(it) },
            sfuTrackFor = { sfuVideos[it] },
            onStopWatching = { id ->
                mesh.setPeerVideoEnabled(id, false)
                val shares = room.optJSONArray("shares") ?: JSONArray()
                for (index in 0 until shares.length()) {
                    val share = shares.getJSONObject(index)
                    if (share.getString("userId") == id) {
                        signal(
                            id,
                            JSONObject().put(
                                "subscription",
                                JSONObject()
                                    .put("leaseId", share.getString("id"))
                                    .put("enabled", false),
                            ),
                        )
                    }
                }
            },
        )
        call.resolve()
    }

    @PluginMethod
    fun getStats(call: PluginCall) = ui(call) {
        val out = JSONObject()
            .put("publisherVideo", screenShare.publisherVideo)
            .put("screenAudioBytes", screenShare.screenAudioBytes)
            .put("screenAudioPeak", screenShare.screenAudioPeak)
        if (!mesh.hasPeers) {
            out.put("transport", if (sfu != null) "livekit" else "mesh")
            out.put("connectionQuality", stats.subscriberQuality?.toJson() ?: JSONObject())
            call.resolve(JSObject.fromJSONObject(out))
            return@ui
        }
        mesh.collectStats(out) { completed ->
            call.resolve(JSObject.fromJSONObject(completed))
        }
    }

    @PluginMethod
    fun leave(call: PluginCall) = ui(call) {
        release()
        call.resolve()
    }

    @PluginMethod
    fun voiceKeepaliveStatus(call: PluginCall) = ui(call) {
        call.resolve(JSObject().put("alive", voiceKeepalive.alive()))
    }

    fun pulse() {
        bridge.webView.evaluateJavascript("window.dispatchEvent(new Event('dorham-native-pulse'))", null)
    }

    fun stopFromSystem() {
        main.post {
            release()
            emit("error", JSONObject().put("message", "Android stopped the voice service. Rejoin to reconnect."))
            emit("voiceStopped", JSONObject())
        }
    }

    private fun release(stopService: Boolean = true) {
        generation++
        sessionScope?.cancel()
        sessionScope = null
        voiceKeepalive.stop()
        stats.resetAll()
        audioGate.reset()
        if (speechPlayerInitialized) speechPlayer.stop()
        if (soundboardPlayerInitialized) soundboardPlayer.stop()
        if (videoViewsInitialized) videoViews.clear()
        watched.clear()
        streamJoins.clear()
        volumes.clear()
        streamVolumes.clear()
        speakingStates.clear()
        fullscreenViewer.close()
        screenShare.stopCapture()
        mesh.release()

        sfuReady = false
        val currentSfu = sfu
        sfu = null
        runCatching {
            currentSfu?.disconnect()
            currentSfu?.release()
        }.onFailure { Log.w(TAG, "SFU release failed: ${it.message}") }
        sfuVideos.clear()

        networkCallback?.let { cb ->
            runCatching { context.getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(cb) }
                .onFailure { Log.w(TAG, "Network callback unregister failed: ${it.message}") }
        }
        networkCallback = null

        audioRouter.release(restoreMode = active === this)
        if (active === this && stopService) {
            active = null
        }
        if (stopService) {
            VoiceService.instance?.stopFromApp()
        }
    }

    override fun handleOnDestroy() {
        release()
        if (videoViewsInitialized) videoViews.destroy()
        if (speechPlayerInitialized) speechPlayer.close()
        if (soundboardPlayerInitialized) soundboardPlayer.close()
        pluginScope.cancel()
        super.handleOnDestroy()
    }
}
