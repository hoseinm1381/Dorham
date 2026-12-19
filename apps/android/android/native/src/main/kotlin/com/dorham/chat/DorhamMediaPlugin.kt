package com.dorham.chat

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.media.AudioDeviceCallback
import android.media.AudioFocusRequest
import android.media.AudioAttributes
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.activity.result.ActivityResult


import io.livekit.android.LiveKit
import io.livekit.android.RoomOptions
import io.livekit.android.events.RoomEvent
import io.livekit.android.events.collect
import io.livekit.android.room.participant.ConnectionQuality
import io.livekit.android.room.participant.VideoTrackPublishOptions
import io.livekit.android.room.track.Track as LiveTrack
import io.livekit.android.room.track.VideoQuality
import io.livekit.android.room.track.LocalVideoTrackOptions
import io.livekit.android.room.track.LocalScreencastVideoTrack
import io.livekit.android.room.track.VideoCaptureParameter
import io.livekit.android.room.track.VideoEncoding
import io.livekit.android.room.Room
import io.livekit.android.room.track.RemoteAudioTrack
import io.livekit.android.room.track.RemoteTrackPublication
import io.livekit.android.room.track.VideoTrack as LiveVideoTrack
import io.livekit.android.room.track.screencapture.ScreenCaptureParams
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import livekit.org.webrtc.*
import livekit.org.webrtc.audio.JavaAudioDeviceModule
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

internal class DorhamMediaPlugin(private val activity:MainActivity, private val event:(String,JSONObject)->Unit) {
    private val context = activity.applicationContext
    private var projectionRequest:MediaCommand?=null
    fun projectionResult(code:Int,data:Intent?) {
        val command=projectionRequest ?: return
        projectionRequest=null
        projectionResult(command,ActivityResult(code,data))
    }
    companion object {
        @Volatile private var current=java.lang.ref.WeakReference<DorhamMediaPlugin>(null)
        var active:DorhamMediaPlugin?
            get()=current.get()
            private set(value) { current=java.lang.ref.WeakReference<DorhamMediaPlugin>(value) }
    }
    private val main = Handler(Looper.getMainLooper())
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val voiceKeepalive = NativeVoiceKeepalive(scope)
    private var egl: EglBase? = null
    private var factory: PeerConnectionFactory? = null
    private var audioSource: AudioSource? = null
    private var microphone: AudioTrack? = null
    private var screenSource: VideoSource? = null
    private var screenTrack: VideoTrack? = null
    private var capturer: ScreenCapturerAndroid? = null
    private var texture: SurfaceTextureHelper? = null
    private var selfId = ""
    private var room = JSONObject()
    private var ice = emptyList<PeerConnection.IceServer>()
    private var muted = false
    private var deafened = false
    private val speechPlayer by lazy { NativeSpeechPlayer(context) }
    private val soundboardPlayer by lazy { NativeSpeechPlayer(context) }
    private var screenAudio: ScreenAudioPublisher? = null
    private var pendingProjectionGeneration = -1L
    private var screenLease: String? = null
    private var screenBitrate = 1200000
    private var screenFps = 15
    private var screenWidth = 1280
    private var screenHeight = 720
    private var nextAdaptation = 0L
    private var micStream = UUID.randomUUID().toString()
    private var screenStream = UUID.randomUUID().toString()
    private var sfu: Room? = null
    private var sfuReady = false
    private var sfuScreenPriority = ScreenPlayback.FULL
    private var dataSaver = false
    private var outgoingScreenRatio = .18
    private var appliedScreenEncoding: Pair<Int, Int>? = null
    private var appliedScreenSender: RtpSender? = null
    private var receiveScreenFps: Int? = null
    private var incomingScreenLoss = 0.0
    private var incomingScreenPackets = emptyMap<String, Pair<Double, Double>>()
    private var voiceSamples = emptyMap<String, Pair<Double, Double>>()
    private var speechLoss = 0.0
    private var publisherVideo = JSONObject()
    private var subscriberQuality = JSONObject()
    private var screenRecoverySamples = 0
    private var microphoneAvailable = false
    private val microphoneLock = Mutex()
    private var viewer: FrameLayout? = null
    private val renderers = mutableListOf<Pair<SurfaceViewRenderer, () -> Unit>>()
    private val volumes = mutableMapOf<String, Double>()
    private val peers = mutableMapOf<String, Peer>()
    private val sfuVideos = mutableMapOf<String, LiveVideoTrack>()
    private val watched = mutableSetOf<String>()
    private val streamVolumes = mutableMapOf<String, Double>()
    private val speakingStates = mutableMapOf<String, Boolean>()
    private var generation = 0L
    private var language = "en-US"
    private var callName = "Dorham"
    private var previousAudioMode = AudioManager.MODE_NORMAL
    private var previousSpeaker = false
    private var audioFocus: AudioFocusRequest? = null
    private val routesCallback = object : AudioDeviceCallback() { override fun onAudioDevicesAdded(devices: Array<out AudioDeviceInfo>) { emitRoutes() }; override fun onAudioDevicesRemoved(devices: Array<out AudioDeviceInfo>) { emitRoutes() } }
    private val videoViews by lazy { NativeVideoViews(activity, activity.screen, { surface -> sfu?.initVideoRenderer(surface) ?: surface.init(requireNotNull(egl).eglBaseContext, null) }, { user, lease, local ->
        val shares = room.optJSONArray("shares") ?: JSONArray()
        val allowed = (0 until shares.length()).any { shares.getJSONObject(it).let { share -> share.optString("id") == lease && share.optString("userId") == user } }
        if (!allowed || (!local && lease !in watched)) null else if (local && user == selfId && lease == screenLease) sfu?.localParticipant?.trackPublications?.values?.mapNotNull { it.track as? LocalScreencastVideoTrack }?.firstOrNull() ?: screenTrack else sfuVideos[user] ?: peers[user]?.video
    }, { id, value, width, height -> emit("videoView", JSONObject().put("id", id).put("ready", value).put("width", width).put("height", height)) }) }
    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    private data class Peer(val id: String, val epoch: String, val pc: PeerConnection, var makingOffer: Boolean = false, var ignoreOffer: Boolean = false, var metadata: JSONArray = JSONArray(), val pendingIce: MutableList<IceCandidate> = mutableListOf(), var audio: AudioTrack? = null, val screenAudios: MutableMap<String, AudioTrack> = mutableMapOf(), var video: VideoTrack? = null, var screenSender: RtpSender? = null, var subscribed: Boolean = true)
    private fun emit(name:String,value:JSONObject) { main.post { event(name,value) } }
    private fun error(message: String) = emit("error", JSONObject().put("message", message))
    private fun ui(call: MediaCommand, work: () -> Unit) { main.post { try { work() } catch (e: Exception) { call.reject(e.message ?: "Native media failed", e) } } }
    private fun canUseMicrophone() = activity.checkSelfPermission(Manifest.permission.RECORD_AUDIO)==android.content.pm.PackageManager.PERMISSION_GRANTED && context.getSystemService(AudioManager::class.java).getDevices(AudioManager.GET_DEVICES_INPUTS).isNotEmpty()
    private suspend fun applySfuMicrophone(live: Room) = microphoneLock.withLock {
        if (sfu !== live || !sfuReady) return@withLock
        val enabled = microphoneAvailable && !muted && !selfMuted() && !selfDeafened()
        try { live.localParticipant.setMicrophoneEnabled(enabled) }
        catch (e: Exception) {
            if (!enabled) throw e
            microphoneAvailable = false
            try { live.localParticipant.setMicrophoneEnabled(false) } catch (_: Exception) {}
            VoiceService.instance?.microphone(false)
            emit("listenOnly", JSONObject())
        }
    }
    fun join(call: MediaCommand) = ui(call) {
        val recovering = call.getBoolean("recovering") == true
        val runningService = if (recovering) VoiceService.instance else null
        release(stopService = runningService == null); generation++; active = this; language = call.getString("language") ?: "en-US"; callName = call.getString("channelName") ?: "Dorham"; selfId = call.getString("selfId") ?: error("Missing identity").let { "" }; room = call.getObject("room") ?: JSONObject()
        volumes["dorham-music"] = call.getDouble("initialMusicVolume")?.coerceIn(0.0, 1.0) ?: 0.30; microphoneAvailable = canUseMicrophone(); muted = call.getBoolean("muted") ?: false; deafened = call.getBoolean("deafened") ?: false
        dataSaver = call.getBoolean("dataSaver") == true
        if (runningService == null) {
            context.startForegroundService(Intent(context, VoiceService::class.java).putExtra("microphone", microphoneAvailable).putExtra("language", language).putExtra("channelName", callName))
        } else {
            runningService.microphone(microphoneAvailable)
        }
        val audioManager = context.getSystemService(AudioManager::class.java); previousAudioMode = audioManager.mode; previousSpeaker = audioManager.isSpeakerphoneOn; audioManager.mode = AudioManager.MODE_IN_COMMUNICATION
        audioManager.registerAudioDeviceCallback(routesCallback, main)
        VoiceService.instance?.details(language, callName, muted, deafened)
        if (call.getObject("credentials") == null) {
            val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT).setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build()).setOnAudioFocusChangeListener { change -> if (change == AudioManager.AUDIOFOCUS_LOSS || change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) { muted = true; updatePeers(); emit("nativeMuted", JSONObject().put("muted", true)) } }.build()
            if (audioManager.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) throw IllegalStateException("Another call is using audio. Try again when it finishes.")
            audioFocus = focus
        }
        val servers = call.getArray("iceServers") ?: JSONArray(); ice = (0 until servers.length()).map { n -> val item = servers.getJSONObject(n); val urls = item.optJSONArray("urls") ?: JSONArray().put(item.optString("urls")); PeerConnection.IceServer.builder((0 until urls.length()).map { urls.getString(it) }).setUsername(item.optString("username")).setPassword(item.optString("credential")).createIceServer() }
        val credentials = call.getObject("credentials")
        fun connected() {
            call.getObject("backgroundVoice")?.let { background ->
                voiceKeepalive.start(background.optString("origin"), selfId, room.optString("channelId"),
                    call.getString("epoch") ?: "", background.optString("token"), { screenLease != null }) {
                    release()
                    emit("voiceMediaDisconnected", JSONObject().put("terminal", true))
                }
            }
            call.resolve(JSONObject().put("listenOnly", !microphoneAvailable))
        }
        if (credentials != null) {
            val joinGeneration = generation; val live = LiveKit.create(context, RoomOptions(dynacast = true)); sfu = live
            scope.launch {
                try {
                    launch { live.events.collect { event ->
                        if (sfu !== live || generation != joinGeneration) return@collect
                        when (event) {
                            is RoomEvent.TrackSubscribed -> {
                                val id = event.participant.identity?.value?.substringBefore(":") ?: ""
                                when (val track = event.track) {
                                    is LiveVideoTrack -> {
                                        val share = videoShare(event.participant.identity?.value.orEmpty(), event.publication.source)
                                        if (share != null && share.optString("id") in watched && (event.publication as? RemoteTrackPublication)?.subscribed == true) {
                                            val owner = share.optString("userId")
                                            sfuVideos[owner] = track
                                            videoViews.refresh()
                                            emit("video", JSONObject().put("userId", owner))
                                        }
                                    }
                                    is RemoteAudioTrack -> track.setVolume(sfuVolume(id, event.publication.source))
                                }
                                (event.publication as? RemoteTrackPublication)?.let(::applySfuScreenPriority)
                            }
                            is RoomEvent.ConnectionQualityChanged -> {
                                if (event.participant === live.localParticipant) updateSfuScreenPriority(event.quality, sampled = false)
                            }
                            is RoomEvent.TrackUnsubscribed -> {
                                if (event.track is LiveVideoTrack && sfuVideos.entries.removeAll { it.value === event.track }) videoViews.refresh()
                            }
                            is RoomEvent.ActiveSpeakersChanged -> members().forEach { member -> val id = member.getJSONObject("user").getString("id"); speaking(id, event.speakers.any { it.identity?.value?.substringBefore(":") == id && !it.identity!!.value.contains(":screen:") }) }
                            is RoomEvent.Reconnecting -> emit("status", JSONObject().put("message", "Reconnecting voice…"))
                            is RoomEvent.Reconnected -> { emit("status", JSONObject().put("message", "Voice connected")); updateSubscriptions(); emitRoutes() }
                            is RoomEvent.Disconnected -> {
                                sfuReady = false
                                val terminal = event.reason.name in setOf("PARTICIPANT_REMOVED", "DUPLICATE_IDENTITY", "CLIENT_INITIATED")
                                if (terminal) voiceKeepalive.stop()
                                emit("voiceMediaDisconnected", JSONObject().put("terminal", terminal))
                            }
                            is RoomEvent.TrackPublished -> updateSubscriptions()
                            is RoomEvent.TrackUnpublished -> updateSubscriptions()
                            is RoomEvent.ParticipantDisconnected -> updateSubscriptions()
                            is RoomEvent.TrackStreamStateChanged -> {
                                val publication = event.trackPublication as? RemoteTrackPublication
                                if (publication?.source == LiveTrack.Source.SCREEN_SHARE && publication.subscribed && event.streamState == LiveTrack.StreamState.PAUSED) {
                                    lowBandwidthUntil = SystemClock.elapsedRealtime() + 30000
                                    updateSubscriptions()
                                }
                            }
                            else -> {}
                        }
                    } }
                    live.connect(requireNotNull(credentials.getString("url")), requireNotNull(credentials.getString("token")), io.livekit.android.ConnectOptions(autoSubscribe = false)); require(sfu === live && generation == joinGeneration) { "Voice session changed" }; sfuReady = true; applySfuMicrophone(live); require(sfu === live && generation == joinGeneration) { "Voice session changed" }; updateSubscriptions(); emitRoutes(); connected()
                    launch {
                        while (sfu === live && generation == joinGeneration) {
                            delay(2000)
                            if (sfu === live && generation == joinGeneration) {
                                updateSfuScreenPriority(live.localParticipant.connectionQuality, sampled = true)
                                sampleOutgoingScreen(live, joinGeneration)
                                sampleIncomingScreen(live, joinGeneration)
                            }
                        }
                    }
                } catch (e: Exception) { if (sfu === live && generation == joinGeneration) release(stopService = !recovering); call.reject("SFU connection failed: ${e.message}") }
            }
        } else {
            PeerConnectionFactory.initialize(PeerConnectionFactory.InitializationOptions.builder(context).createInitializationOptions())
            val shared = EglBase.create(); egl = shared
            val adm = JavaAudioDeviceModule.builder(context).setUseHardwareAcousticEchoCanceler(true).setUseHardwareNoiseSuppressor(true).createAudioDeviceModule()
            factory = PeerConnectionFactory.builder().setAudioDeviceModule(adm).setVideoEncoderFactory(DefaultVideoEncoderFactory(shared.eglBaseContext, true, true)).setVideoDecoderFactory(DefaultVideoDecoderFactory(shared.eglBaseContext)).createPeerConnectionFactory(); adm.release()
            val constraints = MediaConstraints().apply { optional.add(MediaConstraints.KeyValuePair("googEchoCancellation", "true")); optional.add(MediaConstraints.KeyValuePair("googNoiseSuppression", "true")); optional.add(MediaConstraints.KeyValuePair("googAutoGainControl", "true")) }
            if (microphoneAvailable) { audioSource = factory!!.createAudioSource(constraints); microphone = factory!!.createAudioTrack(UUID.randomUUID().toString(), audioSource) }
            updatePeers(); main.postDelayed(meter, 1000); connected()
        }
        val callback = object : ConnectivityManager.NetworkCallback() { override fun onAvailable(network: Network) { main.post { peers.values.forEach { it.pc.restartIce() } } } }
        context.getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(callback); networkCallback = callback
    }
    private fun members(): List<JSONObject> { val list = room.optJSONArray("members") ?: JSONArray(); return (0 until list.length()).map { list.getJSONObject(it) } }
    private fun selfDeafened() = members().firstOrNull { it.optJSONObject("user")?.optString("id") == selfId }?.optBoolean("serverDeafened") == true
    private fun selfMuted() = members().firstOrNull { it.optJSONObject("user")?.optString("id") == selfId }?.optBoolean("serverMuted") == true
    private fun descriptions(): JSONArray = JSONArray().apply { put(JSONObject().put("streamId", micStream).put("kind", "audio")); if (screenLease != null) put(JSONObject().put("streamId", screenStream).put("kind", "screen").put("leaseId", screenLease)) }
    private fun signal(peer: String, payload: JSONObject) { payload.put("to", peer).put("streams", descriptions()); emit("signal", payload) }
    private fun observer(peerId: String): PeerConnection.Observer = object : PeerConnection.Observer {
        override fun onSignalingChange(state: PeerConnection.SignalingState) {}
        override fun onIceConnectionChange(state: PeerConnection.IceConnectionState) { if (state == PeerConnection.IceConnectionState.FAILED) main.post { peers[peerId]?.pc?.restartIce() } }
        override fun onIceConnectionReceivingChange(receiving: Boolean) {}
        override fun onIceGatheringChange(state: PeerConnection.IceGatheringState) {}
        override fun onIceCandidate(candidate: IceCandidate) { main.post { signal(peerId, JSONObject().put("candidate", JSONObject().put("candidate", candidate.sdp).put("sdpMid", candidate.sdpMid).put("sdpMLineIndex", candidate.sdpMLineIndex))) } }
        override fun onIceCandidatesRemoved(candidates: Array<out IceCandidate>) {}
        override fun onAddStream(stream: MediaStream) {}
        override fun onRemoveStream(stream: MediaStream) {}
        override fun onDataChannel(channel: DataChannel) {}
        override fun onRenegotiationNeeded() { main.post { peers[peerId]?.let { offer(it) } } }
        override fun onAddTrack(receiver: RtpReceiver, streams: Array<out MediaStream>) { main.post { val p = peers[peerId] ?: return@post; when (val track = receiver.track()) { is AudioTrack -> { val streamId = streams.firstOrNull()?.id; val metadata = (0 until p.metadata.length()).map { p.metadata.getJSONObject(it) }.firstOrNull { it.optString("streamId") == streamId }; if (metadata?.optString("kind") == "screen") p.screenAudios[metadata.optString("leaseId")] = track else p.audio = track; applyVolume(p) }; is VideoTrack -> { p.video = track; val share = shareFor(peerId); track.setEnabled(share != null && share.optString("id") in watched); videoViews.refresh(); emit("video", JSONObject().put("userId", peerId)) } } } }
    }
    private fun newPeer(userId: String, epoch: String): Peer {
        val config = PeerConnection.RTCConfiguration(ice).apply { sdpSemantics = PeerConnection.SdpSemantics.UNIFIED_PLAN; continualGatheringPolicy = PeerConnection.ContinualGatheringPolicy.GATHER_CONTINUALLY }
        val pc = factory!!.createPeerConnection(config, observer(userId)) ?: throw IllegalStateException("Could not create media connection")
        val peer = Peer(userId, epoch, pc); peers[userId] = peer
        if (microphone != null) pc.addTrack(microphone!!, listOf(micStream)) else pc.addTransceiver(MediaStreamTrack.MediaType.MEDIA_TYPE_AUDIO, RtpTransceiver.RtpTransceiverInit(RtpTransceiver.RtpTransceiverDirection.RECV_ONLY)); screenTrack?.let { peer.screenSender = pc.addTrack(it, listOf(screenStream)).also { sender -> setScreenEncoding(sender, screenBitrate to screenFps) } }; return peer
    }
    private fun sdp(success: (SessionDescription?) -> Unit = {}, failure: (String) -> Unit = { error(it) }): SdpObserver = object : SdpObserver {
        override fun onCreateSuccess(description: SessionDescription) { main.post { success(description) } }
        override fun onSetSuccess() { main.post { success(null) } }
        override fun onCreateFailure(message: String) { main.post { failure(message) } }
        override fun onSetFailure(message: String) { main.post { failure(message) } }
    }
    private fun offer(p: Peer) {
        if (p.makingOffer || p.pc.signalingState() != PeerConnection.SignalingState.STABLE) return
        p.makingOffer = true
        p.pc.createOffer(sdp({ description -> if (description != null) p.pc.setLocalDescription(sdp({ p.makingOffer = false; signal(p.id, JSONObject().put("description", JSONObject().put("type", "offer").put("sdp", description.description))) }, { p.makingOffer = false; error(it) }), description) }, { p.makingOffer = false; error(it) }), MediaConstraints())
    }
    fun signal(call: MediaCommand) = ui(call) {
        val v = call.getObject("signal") ?: throw IllegalArgumentException("Signal required"); val from = v.getString("from") ?: throw IllegalArgumentException("Signal sender required"); val member = members().firstOrNull { it.optJSONObject("user")?.optString("id") == from && it.optString("epoch") == v.optString("epoch") }
        if (member == null || factory == null) { call.resolve(); return@ui }
        val p = peers[from] ?: newPeer(from, member.getString("epoch")); p.metadata = v.optJSONArray("streams") ?: p.metadata
        v.optJSONObject("subscription")?.let { sub -> if (sub.optString("leaseId") == screenLease) { p.subscribed = sub.getBoolean("enabled"); p.screenSender?.setTrack(if (p.subscribed) screenTrack else null, false) }; call.resolve(); return@ui }
        val description = v.optJSONObject("description")
        if (description != null) {
            val isOffer = description.getString("type") == "offer"; val collision = isOffer && (p.makingOffer || p.pc.signalingState() != PeerConnection.SignalingState.STABLE)
            p.ignoreOffer = collision && selfId < from
            if (!p.ignoreOffer) {
                val setRemote = {
                    p.pc.setRemoteDescription(sdp({
                        p.pendingIce.forEach { p.pc.addIceCandidate(it) }; p.pendingIce.clear()
                        if (isOffer) p.pc.createAnswer(sdp({ answer -> if (answer != null) p.pc.setLocalDescription(sdp({ signal(from, JSONObject().put("description", JSONObject().put("type", "answer").put("sdp", answer.description))) }), answer) }), MediaConstraints())
                    }), SessionDescription(SessionDescription.Type.fromCanonicalForm(description.getString("type")), description.optString("sdp")))
                }
                if (collision) p.pc.setLocalDescription(sdp({ p.makingOffer = false; setRemote() }), SessionDescription(SessionDescription.Type.ROLLBACK, "")) else setRemote()
            }
        } else v.optJSONObject("candidate")?.let { c -> if (!p.ignoreOffer) { val candidate = IceCandidate(c.optString("sdpMid"), c.optInt("sdpMLineIndex"), c.optString("candidate")); if (p.pc.remoteDescription == null) p.pendingIce.add(candidate) else p.pc.addIceCandidate(candidate) } }
        call.resolve()
    }
    fun updateRoom(call: MediaCommand) = ui(call) {
        room = call.getObject("room") ?: room
        currentStream?.let { if(shareFor(it)?.optString("id") !in watched)closeViewer() }
        updatePeers()
        call.resolve()
    }
    private fun updatePeers() {
        val ids = members().filter { it.getJSONObject("user").getString("id") != selfId }.associateBy { it.getJSONObject("user").getString("id") }
        peers.keys.toList().forEach { id -> val p = peers[id]!!; if (ids[id]?.optString("epoch") != p.epoch) { p.pc.close(); p.pc.dispose(); peers.remove(id) } }
        if (factory != null) ids.forEach { (id, member) -> if (!peers.containsKey(id)) newPeer(id, member.getString("epoch")) }
        if(congestedPeers.retainAll(peers.keys))
            emit("networkPressure",JSONObject().put("poor",congestedPeers.isNotEmpty()))
        microphone?.setEnabled(!muted && !selfMuted() && !selfDeafened()); peers.values.forEach { applyVolume(it) }
        if (deafened || selfDeafened()) { speechPlayer.stop(); soundboardPlayer.stop() }
        updateSubscriptions(); VoiceService.instance?.details(language, callName, muted, deafened)
        sfu?.let { live -> scope.launch { try { applySfuMicrophone(live) } catch (e: Exception) { error(e.message ?: "Microphone state failed") }; live.remoteParticipants.values.forEach { p -> p.trackPublications.values.forEach { pub -> (pub.track as? RemoteAudioTrack)?.setVolume(sfuVolume(p.identity?.value?.substringBefore(":") ?: "", pub.source)) } } } }
    }
    private fun shareFor(user: String): JSONObject? { val shares = room.optJSONArray("shares") ?: JSONArray(); return (0 until shares.length()).map { shares.getJSONObject(it) }.firstOrNull { it.optString("userId") == user } }
    private fun videoShare(identity: String, source: LiveTrack.Source): JSONObject? = when {
        source == LiveTrack.Source.SCREEN_SHARE -> shareFor(identity.substringBefore(":"))
        source == LiveTrack.Source.CAMERA && identity.startsWith("dorham-screen:") -> {
            val lease = identity.removePrefix("dorham-screen:")
            val shares = room.optJSONArray("shares") ?: JSONArray()
            (0 until shares.length()).map { shares.getJSONObject(it) }.firstOrNull { it.optString("id") == lease }
        }
        else -> null
    }
    private fun sfuVolume(user: String, source: io.livekit.android.room.track.Track.Source): Double { if (deafened || selfDeafened()) return 0.0; if (source != io.livekit.android.room.track.Track.Source.SCREEN_SHARE_AUDIO) return volumes[user] ?: if (user == "dorham-music") 0.30 else 1.0; val share = shareFor(user) ?: return 0.0; return if (share.optString("id") in watched && share.optBoolean("includeAudio")) streamVolumes[share.optString("id")] ?: 1.0 else 0.0 }
    private fun updateSubscriptions() {
        watched.removeAll { lease ->
            val shares = room.optJSONArray("shares") ?: JSONArray()
            !(0 until shares.length()).any { shares.getJSONObject(it).optString("id") == lease }
        }
        val live = sfu ?: return
        val relayLeases = if (SystemClock.elapsedRealtime() < lowBandwidthUntil) {
            live.remoteParticipants.values.mapNotNull { participant ->
                if (participant.trackPublications.values.none { it.source == LiveTrack.Source.CAMERA && !it.muted }) null
                else videoShare(participant.identity?.value.orEmpty(), LiveTrack.Source.CAMERA)?.optString("id")
            }.toSet()
        } else emptySet()
        for (participant in live.remoteParticipants.values) {
            val id = participant.identity?.value?.substringBefore(":") ?: ""
            val share = shareFor(id)
            for (publication in participant.trackPublications.values.filterIsInstance<RemoteTrackPublication>()) {
                val video = videoShare(participant.identity?.value.orEmpty(), publication.source)
                val lease = video?.optString("id")
                val wanted = if (lease != null) lease in watched && (lease in relayLeases) == (publication.source == LiveTrack.Source.CAMERA)
                    else AndroidMediaPolicy.shouldSubscribe(publication.source.name, share?.optString("id"), watched, share?.optBoolean("includeAudio") == true)
                publication.setSubscribed(wanted)
                if (wanted) applySfuScreenPriority(publication)
                (publication.track as? RemoteAudioTrack)?.setVolume(sfuVolume(id, publication.source))
            }
        }
    }

    private enum class ScreenPlayback { FULL, REDUCED }
    private var lowBandwidthUntil = 0L

    private fun updateSfuScreenPriority(quality: ConnectionQuality, sampled: Boolean) {
        val poor = quality == ConnectionQuality.LOST || quality == ConnectionQuality.POOR
        val constrained = poor || speechLoss >= .035 || dataSaver || incomingScreenLoss >= .035
        if (incomingScreenLoss >= .18 && watched.isNotEmpty()) lowBandwidthUntil = SystemClock.elapsedRealtime() + 30000
        if (watched.isEmpty()) lowBandwidthUntil = 0L
        emit("networkPressure", JSONObject().put("poor", poor || speechLoss >= .035))
        val pressure = when {
            watched.isEmpty() -> ScreenPlayback.FULL
            constrained -> ScreenPlayback.REDUCED
            else -> ScreenPlayback.FULL
        }
        val previous = sfuScreenPriority
        when {
            watched.isEmpty() || pressure > previous -> {
                sfuScreenPriority = pressure
                screenRecoverySamples = 0
            }
            pressure == previous -> screenRecoverySamples = 0
            sampled && ++screenRecoverySamples == 3 -> {
                sfuScreenPriority = ScreenPlayback.FULL
                screenRecoverySamples = 0
            }
        }
        val previousFps = receiveScreenFps
        val connectionFactor = when {
            quality == ConnectionQuality.LOST -> .25
            poor || speechLoss >= .035 || dataSaver -> .55
            else -> 1.0
        }
        val receiveFactor = minOf(connectionFactor, maxOf(0.0, 1 - incomingScreenLoss * 8))
        receiveScreenFps = if (sfuScreenPriority == ScreenPlayback.FULL) null else maxOf(1, (16 * receiveFactor).toInt())
        if (previous != sfuScreenPriority || previousFps != receiveScreenFps || sampled) updateSubscriptions()
    }

    private fun sampleIncomingScreen(live: io.livekit.android.room.Room, joinGeneration: Long) {
        live.getSubscriberRTCStats { report ->
            val stats = report.statsMap.values
            val inbound = stats.filter { it.type == "inbound-rtp" }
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
            val pair = stats.firstOrNull { it.type == "transport" }?.members?.get("selectedCandidatePairId") as? String
            val delay = pair?.let { (report.statsMap[it]?.members?.get("currentRoundTripTime") as? Number)?.toDouble() }
            val jitter = audio.maxOfOrNull { (it.members["jitter"] as? Number)?.toDouble() ?: 0.0 }
            main.post {
                if (sfu !== live || generation != joinGeneration) return@post
                speechLoss = microphoneSamples.maxOfOrNull { (id, current) ->
                    val previous = voiceSamples[id]
                    val total = current.first - (previous?.first ?: current.first)
                    val concealed = current.second - (previous?.second ?: current.second)
                    if (total > 0 && concealed >= 0) (concealed / total).coerceIn(0.0, 1.0) else 0.0
                } ?: 0.0
                voiceSamples = microphoneSamples
                incomingScreenLoss = counters.maxOfOrNull { (id, current) ->
                    val previous = incomingScreenPackets[id]
                    if (previous == null) 0.0 else {
                        val received = current.first - previous.first
                        val lost = current.second - previous.second
                        if (received >= 0 && lost > 0) lost / (received + lost) else 0.0
                    }
                } ?: 0.0
                incomingScreenPackets = counters
                val receivedAudio = audio.sumOf { (it.members["packetsReceived"] as? Number)?.toLong() ?: 0L }
                val lostAudio = audio.sumOf { ((it.members["packetsLost"] as? Number)?.toLong() ?: 0L).coerceAtLeast(0L) }
                subscriberQuality = JSONObject()
                    .put("audioPacketsReceived", receivedAudio)
                    .put("audioPacketsLost", lostAudio)
                    .put("speechLoss", speechLoss)
                    .put("screenLoss", incomingScreenLoss)
                    .put("roundTripMs", delay?.let { it * 1000 })
                    .put("jitterMs", jitter?.let { it * 1000 })
                    .put("decodedFrames", video.sumOf { (it.members["framesDecoded"] as? Number)?.toLong() ?: 0 })
                    .put("streamFreezes", video.sumOf { (it.members["freezeCount"] as? Number)?.toLong() ?: 0 })
                updateSfuScreenPriority(live.localParticipant.connectionQuality, sampled = false)
            }
        }
    }

    private fun sampleOutgoingScreen(live: io.livekit.android.room.Room, joinGeneration: Long) {
        val lease = screenLease ?: return
        live.getPublisherRTCStats { report ->
            val stats = report.statsMap
            val transport = stats.values.firstOrNull { it.type == "transport" && it.members["selectedCandidatePairId"] is String }
            val pair = transport?.members?.get("selectedCandidatePairId") as? String
            val estimate = pair?.let { (stats[it]?.members?.get("availableOutgoingBitrate") as? Number)?.toDouble() }
            main.post {
                if (sfu === live && generation == joinGeneration && screenLease == lease) {
                    val video = stats.values.firstOrNull { it.type == "outbound-rtp" && it.members["kind"] == "video" && it.members["frameWidth"] != null }
                    publisherVideo = JSONObject()
                    for (field in listOf("frameWidth", "frameHeight", "framesPerSecond")) {
                        val value = video?.members?.get(field) as? Number ?: continue
                        if (value.toDouble().isFinite()) publisherVideo.put(field, value)
                    }
                    applyOutgoingScreen(live, estimate?.takeIf { it.isFinite() && it >= 0 }?.let { maxOf(0.0, it - 100_000) })
                }
            }
        }
    }

    @Suppress("INVISIBLE_REFERENCE", "INVISIBLE_MEMBER")
    private fun applyOutgoingScreen(live: io.livekit.android.room.Room, available: Double?) {
        val quality = live.localParticipant.connectionQuality
        val poor = dataSaver || quality == ConnectionQuality.POOR || quality == ConnectionQuality.LOST
        val ratio = ((available ?: screenBitrate.toDouble()) / screenBitrate).coerceIn(0.0, if (poor) .55 else 1.0)
        outgoingScreenRatio = minOf(ratio, outgoingScreenRatio + .30)
        val track = live.localParticipant.getTrackPublication(LiveTrack.Source.SCREEN_SHARE)?.track as? LocalScreencastVideoTrack
        val sender = track?.sender ?: return
        val encoding = AndroidMediaPolicy.screenEncoding(screenBitrate, screenFps, outgoingScreenRatio)
        if (sender === appliedScreenSender && encoding == appliedScreenEncoding) return
        if (setScreenEncoding(sender, encoding)) {
            appliedScreenSender = sender
            appliedScreenEncoding = encoding
        }
    }

    private fun setScreenEncoding(sender: RtpSender, encoding: Pair<Int, Int>): Boolean {
        val parameters = sender.parameters
        parameters.degradationPreference = RtpParameters.DegradationPreference.MAINTAIN_RESOLUTION
        for (layer in parameters.encodings) {
            layer.maxBitrateBps = encoding.first
            layer.maxFramerate = encoding.second
            layer.scaleResolutionDownBy = 1.0
        }
        return parameters.encodings.isNotEmpty() && sender.setParameters(parameters)
    }


    private fun applySfuScreenPriority(publication: RemoteTrackPublication) {
        if (!publication.subscribed) return
        val full = sfuScreenPriority == ScreenPlayback.FULL
        when (publication.source) {
            LiveTrack.Source.SCREEN_SHARE, LiveTrack.Source.CAMERA -> {
                publication.setVideoQuality(VideoQuality.HIGH)
                publication.setVideoFps(receiveScreenFps)
                publication.setEnabled(true)
            }
            LiveTrack.Source.SCREEN_SHARE_AUDIO -> publication.setEnabled(full)
            else -> {}
        }
    }
    private fun speaking(id: String, value: Boolean) { if (speakingStates[id] != value) { speakingStates[id] = value; emit("speaking", JSONObject().put("userId", id).put("speaking", value)) } }
    private fun applyVolume(p: Peer) { p.screenAudios.forEach { (lease, track) -> track.setVolume(if (deafened || selfDeafened() || lease !in watched || shareFor(p.id)?.optString("id") != lease) 0.0 else streamVolumes[lease] ?: 1.0) }; val m = members().firstOrNull { it.getJSONObject("user").getString("id") == p.id }; p.audio?.setVolume(if (deafened || selfDeafened() || m?.optBoolean("serverMuted") == true || m?.optBoolean("muted") == true) 0.0 else volumes[p.id] ?: 1.0) }
    fun playSpeech(call: MediaCommand) = ui(call) { require(active === this && !deafened && !selfDeafened()) { "Speech playback is unavailable" }; val self = members().firstOrNull { it.optJSONObject("user")?.optString("id") == selfId }; require(self?.optString("epoch") == call.getString("epoch") && room.optString("channelId") == call.getString("channelId")) { "Voice session changed" }; speechPlayer.play(call) }
    fun playSoundboard(call: MediaCommand) = ui(call) {
        require(active === this && !deafened && !selfDeafened()) { "Soundboard playback is unavailable" }
        val self = members().firstOrNull { it.optJSONObject("user")?.optString("id") == selfId }
        require(self?.optString("epoch") == call.getString("epoch") && room.optString("channelId") == call.getString("channelId")) { "Voice session changed" }
        require((call.getString("wav")?.length ?: 0) in 1..87400) { "Soundboard clip is too large" }
        soundboardPlayer.play(call)
    }
    fun stopSoundboard(call: MediaCommand) = ui(call) { soundboardPlayer.stop(); call.resolve() }
    fun stopSpeech(call: MediaCommand) = ui(call) { speechPlayer.stop(); call.resolve() }
    fun setState(call: MediaCommand) = ui(call) { muted = call.getBoolean("muted") ?: false; deafened = call.getBoolean("deafened") ?: false; updatePeers(); sfu?.remoteParticipants?.values?.forEach { p -> p.trackPublications.values.forEach { pub -> (pub.track as? RemoteAudioTrack)?.setVolume(sfuVolume(p.identity?.value?.substringBefore(":") ?: "", pub.source)) } }; call.resolve() }
    fun setVolume(call: MediaCommand) = ui(call) { val id = call.getString("userId")!!; val volume = (call.getDouble("volume") ?: 1.0).coerceIn(0.0, 2.0); volumes[id] = volume; peers[id]?.let { applyVolume(it) }; sfu?.remoteParticipants?.values?.filter { it.identity?.value?.substringBefore(":") == id }?.forEach { p -> p.trackPublications.values.forEach { pub -> (pub.track as? RemoteAudioTrack)?.setVolume(sfuVolume(id, pub.source)) } }; call.resolve() }
    private fun routeName(device: AudioDeviceInfo): String = when(device.type) { AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> "Speaker"; AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> "Earpiece"; AudioDeviceInfo.TYPE_BLUETOOTH_SCO, AudioDeviceInfo.TYPE_BLE_HEADSET -> "Bluetooth"; AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_WIRED_HEADPHONES -> "Wired headset"; AudioDeviceInfo.TYPE_USB_HEADSET, AudioDeviceInfo.TYPE_USB_DEVICE -> "USB headset"; else -> device.productName.toString() }
    private fun routes(): JSONObject { val audio = context.getSystemService(AudioManager::class.java); val list = if (Build.VERSION.SDK_INT >= 31) audio.availableCommunicationDevices else audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).toList(); val rows = JSONArray(); list.filter { it.type in listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_BUILTIN_EARPIECE, AudioDeviceInfo.TYPE_BLUETOOTH_SCO, AudioDeviceInfo.TYPE_BLE_HEADSET, AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_USB_HEADSET, AudioDeviceInfo.TYPE_USB_DEVICE) }.forEach { rows.put(JSONObject().put("id", "route:" + it.id).put("name", routeName(it))) }; return JSONObject().put("devices", rows).put("selected", if (Build.VERSION.SDK_INT >= 31) audio.communicationDevice?.let { "route:" + it.id } ?: "system" else "system") }
    private fun emitRoutes() { try { emit("audioRoutes", routes()) } catch (_: Exception) {} }
    fun getAudioRoutes(call: MediaCommand) = ui(call) { call.resolve(routes()) }
    @Suppress("DEPRECATION")
    fun setDevice(call: MediaCommand) = ui(call) {
        val audio = context.getSystemService(AudioManager::class.java); val name = call.getString("deviceId") ?: "system"
        if (name == "system" || name == "") { if (Build.VERSION.SDK_INT >= 31) audio.clearCommunicationDevice() else { audio.stopBluetoothSco(); audio.isBluetoothScoOn = false; audio.isSpeakerphoneOn = false }; emitRoutes(); call.resolve(); return@ui }
        val devices = if (Build.VERSION.SDK_INT >= 31) audio.availableCommunicationDevices else audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).toList()
        val target = devices.firstOrNull { "route:" + it.id == name || (name == "speaker" && it.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER) || (name == "earpiece" && it.type == AudioDeviceInfo.TYPE_BUILTIN_EARPIECE) || (name == "bluetooth" && it.type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO) } ?: throw IllegalArgumentException("Selected audio route is unavailable")
        val bluetooth = target.type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO || target.type == AudioDeviceInfo.TYPE_BLE_HEADSET
        if (bluetooth && Build.VERSION.SDK_INT >= 31 && activity.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT)!=android.content.pm.PackageManager.PERMISSION_GRANTED) { call.reject("Bluetooth permission required"); return@ui }
        if (Build.VERSION.SDK_INT >= 31) require(audio.setCommunicationDevice(target)) { "Could not change audio route" } else { audio.stopBluetoothSco(); audio.isBluetoothScoOn = bluetooth; audio.isSpeakerphoneOn = target.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER; if (bluetooth) audio.startBluetoothSco() }; emitRoutes(); call.resolve()
    }
    fun setStreamVolume(call: MediaCommand) = ui(call) { val lease = call.getString("leaseId") ?: ""; streamVolumes[lease] = (call.getDouble("volume") ?: 1.0).coerceIn(0.0, 2.0); updatePeers(); call.resolve() }
    fun setDataSaver(call: MediaCommand) = ui(call) { dataSaver = call.getBoolean("enabled") == true; sfu?.let { updateSfuScreenPriority(it.localParticipant.connectionQuality, sampled = false) }; call.resolve() }
    fun setVideoView(call: MediaCommand) = ui(call) { require(active === this) { "Join voice first" }; videoViews.update(call.data); call.resolve() }
    fun removeVideoView(call: MediaCommand) = ui(call) { videoViews.remove(call.getString("id") ?: ""); call.resolve() }
    fun setVideoPointer(call: MediaCommand) = ui(call) {
        videoViews.marker(call.getString("id") ?: "", call.data.optJSONObject("marker"))
        call.resolve()
    }
    fun enterStreamMini(call: MediaCommand) = ui(call) {
        require(android.os.Build.VERSION.SDK_INT >= 26 && activity.packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_PICTURE_IN_PICTURE)) { "Floating outside Dorham is unavailable on this device." }
        val ratio = videoViews.prepareMini(call.getString("id") ?: "")
        val params = android.app.PictureInPictureParams.Builder().setAspectRatio(ratio).build()
        try {
            require(activity.enterPictureInPictureMode(params)) { "Enable picture-in-picture for Dorham in Android settings." }
        } catch (error: Exception) {
            videoViews.miniChanged(false)
            throw error
        }
        call.resolve()
    }
    fun streamMiniChanged(active:Boolean) {
        miniLayout?.invoke(active)
        viewerBar?.visibility=if(active)android.view.View.GONE else android.view.View.VISIBLE
        viewerTools?.visibility=if(active)View.GONE else View.VISIBLE
        videoViews.miniChanged(active)
    }
    fun visibility(visible: Boolean) { main.post { videoViews.visibility(visible) } }
    fun toggleMuteFromSystem() = main.post {
        if (muted && deafened) {
            emit("nativeMuted", JSONObject().put("muted", false))
        } else {
            muted = !muted
            updatePeers()
            emit("nativeMuted", JSONObject().put("muted", muted))
        }
    }
    fun stopShareFromSystem() { main.post { stopCapture(); emit("captureStopped", JSONObject()) } }
    private fun shareSettings(call: MediaCommand) {
        val quality = call.getString("quality") ?: "720p15"
        require(quality in listOf("480p15", "480p30", "720p15", "720p30", "1080p15", "1080p30")) { "Unsupported screen quality" }
        val width = when (quality) { "1080p15", "1080p30" -> 1920; "480p15", "480p30" -> 854; else -> 1280 }
        val height = when (width) { 1920 -> 1080; 854 -> 480; else -> 720 }
        screenWidth = (call.getInt("width") ?: width).coerceIn(160, width)
        screenHeight = (call.getInt("height") ?: height).coerceIn(90, height)
        val display = activity.resources.displayMetrics
        val dimensions = AndroidMediaPolicy.captureSize(maxOf(screenWidth, screenHeight), screenHeight, display.widthPixels, display.heightPixels)
        screenWidth = dimensions.first; screenHeight = dimensions.second
        screenFps = (call.getInt("fps") ?: if (quality.endsWith("15")) 15 else 30).coerceIn(1, if (quality.endsWith("15")) 15 else 30)
        appliedScreenEncoding = null
        screenBitrate = (call.getInt("bitrate") ?: 800000).coerceIn(64000, 1500000)
        sfu?.localParticipant?.let { participant ->
            participant.screenShareTrackCaptureDefaults = LocalVideoTrackOptions(isScreencast = true, captureParams = VideoCaptureParameter(screenWidth, screenHeight, screenFps))
            val options = sfuShareOptions()
            participant.screenShareTrackPublishDefaults = participant.screenShareTrackPublishDefaults.copy(
                videoEncoding = options.videoEncoding, simulcast = options.simulcast, videoCodec = options.videoCodec,
                backupCodec = null, simulcastLayers = emptyList(), degradationPreference = options.degradationPreference,
            )
        }
    }
    private fun sfuShareOptions(): VideoTrackPublishOptions {
        val (bitrate, fps) = AndroidMediaPolicy.screenEncoding(screenBitrate, screenFps, outgoingScreenRatio)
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
    fun setShareQuality(call: MediaCommand) = ui(call) {
        shareSettings(call)
        val live = sfu
        if (live != null && screenLease != null) {
            val track = live.localParticipant.trackPublications.values.mapNotNull { it.track as? LocalScreencastVideoTrack }.firstOrNull()
            if (track == null) { call.reject("Screen capture is not active"); return@ui }
            try {
                track.options = track.options.copy(captureParams = VideoCaptureParameter(screenWidth, screenHeight, screenFps))
                track.capturer.changeCaptureFormat(screenWidth, screenHeight, screenFps)
                val sender = checkNotNull(track.sender) { "Screen capture is reconnecting. Try again shortly." }
                val encoding = AndroidMediaPolicy.screenEncoding(screenBitrate, screenFps, outgoingScreenRatio)
                check(setScreenEncoding(sender, encoding)) { "Screen quality could not be applied. Try again." }
                appliedScreenSender = sender
                appliedScreenEncoding = encoding
                call.resolve()
            } catch (e: Exception) { call.reject(e.message) }
        } else {
            capturer?.changeCaptureFormat(screenWidth, screenHeight, screenFps)
            peers.values.forEach { it.screenSender?.let { sender -> setScreenEncoding(sender, screenBitrate to screenFps) } }
            call.resolve()
        }
    }
    fun captureSharePreview(call: MediaCommand) = ui(call) {
        val lease = requireNotNull(call.getString("leaseId"))
        require(lease == screenLease)
        val track = sfu?.localParticipant?.trackPublications?.values
            ?.firstNotNullOfOrNull { it.track as? LocalScreencastVideoTrack } ?: screenTrack
        scope.launch {
            try {
                val image = captureShareStill(requireNotNull(track))
                require(lease == screenLease)
                call.resolve(JSONObject().put("image", image))
            } catch (error: Exception) { call.reject("Screen preview is unavailable.", error) }
        }
    }
    fun startShare(call: MediaCommand) = ui(call) { if (screenLease != null) { call.resolve(); return@ui }; require(pendingProjectionGeneration < 0) { "A screen capture request is already open" }; pendingProjectionGeneration = generation; val manager = context.getSystemService(MediaProjectionManager::class.java); projectionRequest=call; activity.startActivityForResult(manager.createScreenCaptureIntent(),42) }
    private fun projectionResult(call: MediaCommand, result: ActivityResult) = ui(call) {
        val expectedGeneration = pendingProjectionGeneration; pendingProjectionGeneration = -1; require(expectedGeneration == generation && active === this) { "Voice session changed. Retry sharing." }; val data = result.data; if (result.resultCode != Activity.RESULT_OK || data == null) { call.reject("Screen capture was cancelled"); return@ui }
        require(VoiceService.instance != null) { "Voice service is not ready. Retry sharing." }; require(active === this && (sfuReady || factory != null)) { "Voice session changed. Retry sharing." }; shareSettings(call); screenLease = call.getString("leaseId"); screenStream = UUID.randomUUID().toString(); val callbackLease = screenLease; VoiceService.instance?.projection(true)
        val live = sfu
        if (live != null) { scope.launch { try { live.localParticipant.setScreenShareEnabled(true, ScreenCaptureParams(data, onStop = { main.post { if (generation == expectedGeneration && screenLease == callbackLease) { stopCapture(); emit("captureStopped", JSONObject()) } } })); require(expectedGeneration == generation && sfu === live && screenLease == call.getString("leaseId")) { "Screen capture was cancelled" };
            if (call.getBoolean("includeAudio") == true) {
                val credentials = requireNotNull(call.getObject("audioCredentials")) { "Sound sharing requires the updated server" }
                val video = live.localParticipant.trackPublications.values.mapNotNull { it.track as? LocalScreencastVideoTrack }.firstOrNull() ?: throw IllegalStateException("Screen capture is not active")
                val projection = (video.capturer as? ScreenCapturerAndroid)?.mediaProjection ?: throw IllegalStateException("Screen permission is unavailable")
                val publisher = ScreenAudioPublisher(context); screenAudio = publisher
                publisher.start(projection, credentials, call.getInt("audioBitrate") ?: 48000)
                require(expectedGeneration == generation && screenAudio === publisher) { "Screen capture was cancelled" }
            }; videoViews.refresh(); call.resolve() } catch (e: Exception) { stopCapture(); call.reject(e.message) } }; return@ui }
        val shared = egl ?: throw IllegalStateException("Join voice first"); val fac = factory ?: throw IllegalStateException("Join voice first")
        val videoSource = fac.createVideoSource(true); screenSource = videoSource
        val capture = ScreenCapturerAndroid(data, object : MediaProjection.Callback() { override fun onStop() { main.post { if (generation == expectedGeneration && screenLease == callbackLease) { stopCapture(); emit("captureStopped", JSONObject()) } } } }); capturer = capture
        val helper = SurfaceTextureHelper.create("DorhamScreen", shared.eglBaseContext); texture = helper; capture.initialize(helper, context, videoSource.capturerObserver)
        capture.startCapture(screenWidth, screenHeight, screenFps)
        val track = fac.createVideoTrack(UUID.randomUUID().toString(), videoSource); screenTrack = track
        peers.values.forEach { p -> p.subscribed = true; if (p.screenSender == null) p.screenSender = p.pc.addTrack(track, listOf(screenStream)) else { p.screenSender!!.setStreams(listOf(screenStream)); p.screenSender!!.setTrack(track, false) }; setScreenEncoding(p.screenSender!!, screenBitrate to screenFps); signal(p.id, JSONObject()) }
        call.resolve()
    }
    fun silenceScreen() { screenAudio?.close();screenAudio=null }
    fun stopShare(call: MediaCommand) = ui(call) { stopCapture(); call.resolve() }
    private fun stopCapture() {
        pendingProjectionGeneration = -1
        outgoingScreenRatio = .18
        appliedScreenEncoding = null
        appliedScreenSender = null
        screenAudio?.close(); screenAudio = null
        if (screenLease == null && capturer == null) return
        publisherVideo = JSONObject(); screenLease = null; peers.values.forEach { it.screenSender?.setTrack(null, false) }; screenTrack?.dispose(); screenTrack = null
        val old = capturer; capturer = null; try { old?.stopCapture(); old?.dispose() } catch (_: Exception) {}; screenSource?.dispose(); screenSource = null; texture?.dispose(); texture = null
        sfu?.let { live -> live.localParticipant.getTrackPublication(io.livekit.android.room.track.Track.Source.SCREEN_SHARE)?.track?.let { live.localParticipant.unpublishTrack(it) } }; videoViews.refresh(); VoiceService.instance?.projection(false)
    }
    fun subscribe(call: MediaCommand) = ui(call) {
        val id = call.getString("userId")!!; val enabled = call.getBoolean("enabled") ?: true; val lease = call.getString("leaseId")!!; require(shareFor(id)?.optString("id") == lease) { "Stream has ended" }; if (enabled) watched.add(lease) else watched.remove(lease)
        peers[id]?.video?.setEnabled(enabled); signal(id, JSONObject().put("subscription", JSONObject().put("leaseId", lease).put("enabled", enabled)))
        updateSubscriptions(); peers[id]?.let { applyVolume(it) }; call.resolve()
    }
    private var placePointer:((Obj)->Unit)?=null
    fun pointer(event:Obj) { placePointer?.invoke(event) }
    private var currentStream:String?=null
    private var viewerBar:LinearLayout?=null
    private var miniLayout:((Boolean)->Unit)?=null
    fun backFromViewer():Boolean {
        if(viewer==null)return false
        closeViewer()
        return true
    }
    private fun stopViewing(id:String) {
        val lease=shareFor(id)?.optString("id") ?: return
        watched.remove(lease)
        peers[id]?.video?.setEnabled(false)
        signal(id, JSONObject().put("subscription",JSONObject().put("leaseId",lease).put("enabled",false)))
        updateSubscriptions()
        peers[id]?.let { applyVolume(it) }
        emit("stoppedViewing",JSONObject().put("userId",id))
    }
    fun showVideo(call:MediaCommand):Unit=ui(call) {
        val selected=requireNotNull(call.getString("userId"))
        val lease=shareFor(selected)?.optString("id")
        require(lease in watched) { "Stream has ended" }
        val localTrack=peers[selected]?.video
        val remoteTrack=sfuVideos[selected]
        require(localTrack!=null || remoteTrack!=null) { "Connecting" }
        closeViewer()
        val overlay=FrameLayout(activity).apply { setBackgroundColor(0xff11151d.toInt()) }
        val surface=SurfaceViewRenderer(activity)
        sfu?.initVideoRenderer(surface) ?: surface.init(egl!!.eglBaseContext,null)
        surface.setScalingType(RendererCommon.ScalingType.SCALE_ASPECT_FIT)
        val videoList=LinearLayout(activity).apply { orientation=LinearLayout.VERTICAL }
        overlay.addView(videoList,FrameLayout.LayoutParams(-1,-1))
        videoList.addView(surface,LinearLayout.LayoutParams(-1,0,1f))
        localTrack?.addSink(surface)
        remoteTrack?.addRenderer(surface)
        renderers.add(surface to { localTrack?.removeSink(surface); remoteTrack?.removeRenderer(surface); Unit })
        val frameSize=java.util.concurrent.atomic.AtomicReference(android.util.Size(0,0))
        val bar=activity.row()
        activity.add(bar,activity.button(activity.t("Back","بازگشت")) { closeViewer() },true)
        if(activity.packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_PICTURE_IN_PICTURE)) {
            activity.add(bar,activity.button(activity.t("Float","شناور")) {
                val size=frameSize.get()
                val ratio=if(size.height<=0)android.util.Rational(16,9) else
                    android.util.Rational((1000.0*size.width/size.height).toInt().coerceIn(430,2320),1000)
                val params=android.app.PictureInPictureParams.Builder().setAspectRatio(ratio).build()
                if(!runCatching { activity.enterPictureInPictureMode(params) }.getOrDefault(false))
                    activity.notice(activity.t("Allow picture-in-picture in Settings","نمایش شناور را در تنظیمات فعال کنید"))
            },true)
        }
        activity.add(bar,activity.button(activity.t("Stop","توقف")) { closeViewer();stopViewing(selected) },true)
        overlay.addView(bar,FrameLayout.LayoutParams(-1,-2,Gravity.TOP).apply { topMargin=activity.screen.paddingTop })
        val second=(peers.keys+sfuVideos.keys).filter {
            it!=selected && shareFor(it)?.optString("id") in watched && (peers[it]?.video!=null || sfuVideos[it]!=null)
        }
        for(second in second.take(2)) {
            val other=SurfaceViewRenderer(activity)
            sfu?.initVideoRenderer(other) ?: other.init(egl!!.eglBaseContext,null)
            other.setScalingType(RendererCommon.ScalingType.SCALE_ASPECT_FIT)
            other.contentDescription=activity.t("Focus stream","تمرکز روی پخش")
            other.setOnClickListener {
                if(!activity.isInPictureInPictureMode && shareFor(second)?.optString("id") in watched)
                    showVideo(MediaCommand(obj("userId" to second)))
            }
            videoList.addView(other,LinearLayout.LayoutParams(-1,0,1f))
            val local=peers[second]?.video
            val remote=sfuVideos[second]
            local?.addSink(other)
            remote?.addRenderer(other)
            renderers.add(other to { local?.removeSink(other);remote?.removeRenderer(other);Unit })
        }
        val marker=android.widget.TextView(activity).apply {
            textSize=15f;setTextColor(android.graphics.Color.WHITE);background=activity.round(ALERT,15)
            setPadding(10,4,10,4);visibility=View.GONE
        }
        overlay.addView(marker,FrameLayout.LayoutParams(-2,-2))
        val probe=livekit.org.webrtc.VideoSink { frame->
            val old=frameSize.get()
            if(old.width!=frame.rotatedWidth || old.height!=frame.rotatedHeight)
                frameSize.set(android.util.Size(frame.rotatedWidth,frame.rotatedHeight))
        }
        localTrack?.addSink(probe);remoteTrack?.addRenderer(probe)
        removeProbe={ localTrack?.removeSink(probe);remoteTrack?.removeRenderer(probe) }
        fun bounds():android.graphics.RectF {
            val size=frameSize.get()
            val scale=minOf(surface.width.toFloat()/maxOf(1,size.width),surface.height.toFloat()/maxOf(1,size.height))
            val w=size.width*scale;val h=size.height*scale
            return android.graphics.RectF((surface.width-w)/2,(surface.height-h)/2,(surface.width+w)/2,(surface.height+h)/2)
        }
        var stamp=0
        placePointer={ point->
            if(point.str("leaseId")==lease) {
                val rect=bounds()
                val serial=++stamp
                val px=(point.str("x").toFloatOrNull()?:0f)/10000f
                val py=(point.str("y").toFloatOrNull()?:0f)/10000f
                marker.x=rect.left+px*rect.width()
                marker.y=rect.top+py*rect.height()
                marker.text="● "+point.str("name").take(20)
                marker.visibility=View.VISIBLE
                marker.postDelayed({ if(stamp==serial)marker.visibility=View.GONE },2000)
            }
        }
        val tools=activity.row()
        overlay.addView(tools,FrameLayout.LayoutParams(-1,-2,Gravity.BOTTOM).apply { bottomMargin=activity.screen.paddingBottom })
        var pointing=false
        val point=activity.button(activity.t("Point","اشاره")) {}
        point.setOnClickListener {
            pointing=!pointing
            point.text=if(pointing)"●" else activity.t("Point","اشاره")
            surface.scaleX=1f;surface.scaleY=1f
        }
        activity.add(tools,point,true)
        activity.add(tools,activity.button(activity.t("Zoom","زوم")) {
            if(!pointing) { surface.scaleX=if(surface.scaleX>=2f)1f else surface.scaleX+.5f;surface.scaleY=surface.scaleX }
        },true)
        var compact=false
        fun arrange(mini:Boolean) {
            for(i in 1 until videoList.childCount)videoList.getChildAt(i).visibility=if(mini)View.GONE else View.VISIBLE
            val height=if(compact && !mini)(activity.window.decorView.height*.36f).toInt() else 0
            val params=overlay.layoutParams as FrameLayout.LayoutParams
            params.gravity=Gravity.TOP
            params.height=if(compact && !mini)height else -1
            overlay.layoutParams=params
            (activity.screen.layoutParams as? ViewGroup.MarginLayoutParams)?.let {
                it.topMargin=height;activity.screen.layoutParams=it
            }
        }
        miniLayout=::arrange
        activity.add(tools,activity.button(activity.t("Chat","چت")) {
            compact=!compact
            arrange(false)
        },true)
        surface.setOnTouchListener { _,e->
            if(pointing && e.action==android.view.MotionEvent.ACTION_UP) {
                val rect=bounds()
                if(rect.contains(e.x,e.y))emit("pointer",JSONObject().put("leaseId",lease)
                    .put("x",((e.x-rect.left)*10000/rect.width()).toInt()).put("y",((e.y-rect.top)*10000/rect.height()).toInt()))
            }
            pointing
        }
        viewerTools=tools
        videoList.setOnClickListener {
            if(!activity.isInPictureInPictureMode)bar.visibility=if(bar.visibility==View.VISIBLE)View.GONE else View.VISIBLE
            tools.visibility=bar.visibility
        }
        (activity.window.decorView as ViewGroup).addView(overlay,ViewGroup.LayoutParams(-1,-1))
        currentStream=selected
        viewerBar=bar
        viewer=overlay
        if(activity.isInPictureInPictureMode)streamMiniChanged(true)
        call.resolve()
    }
    private var removeProbe:(()->Unit)?=null
    private var viewerTools:LinearLayout?=null
    private fun closeViewer() {
        if(viewer!=null)(activity.screen.layoutParams as? ViewGroup.MarginLayoutParams)?.let {
            it.topMargin=0;activity.screen.layoutParams=it
        }
        removeProbe?.invoke();removeProbe=null;placePointer=null;viewerTools=null
        currentStream=null
        miniLayout=null
        viewerBar=null
        renderers.forEach { (surface,detach) -> detach();surface.release() }
        renderers.clear()
        viewer?.let { (it.parent as? ViewGroup)?.removeView(it) }
        viewer=null
    }
    private val congestedPeers=mutableSetOf<String>()
    private val meter = object : Runnable {
        override fun run() {
            if (factory == null) return
            val now = android.os.SystemClock.elapsedRealtime(); val adapt = now >= nextAdaptation
            if (adapt) nextAdaptation = now + 5000
            peers.values.forEach { p -> p.pc.getStats { stats ->
                val reports = stats.statsMap.values
                val speaking = reports.any { it.type == "inbound-rtp" && it.members["kind"] == "audio" && ((it.members["audioLevel"] as? Number)?.toDouble() ?: 0.0) > 0.018 }
                val congested = reports.any { it.type == "remote-inbound-rtp" && (((it.members["roundTripTime"] as? Number)?.toDouble() ?: 0.0) > 0.4 || ((it.members["fractionLost"] as? Number)?.toDouble() ?: 0.0) > 0.08) }
                main.post {
                    if (peers[p.id] !== p) return@post
                    if(congested)congestedPeers.add(p.id) else congestedPeers.remove(p.id)
                    emit("networkPressure",JSONObject().put("poor",congestedPeers.isNotEmpty()))
                    speaking(p.id, speaking && !deafened && !selfDeafened())
                    if (adapt && screenLease != null) p.screenSender?.let { sender ->
                        val pairId = reports.firstOrNull { it.type == "transport" }?.members?.get("selectedCandidatePairId") as? String
                        val estimate = (stats.statsMap[pairId]?.members?.get("availableOutgoingBitrate") as? Number)?.toDouble()
                        val available = estimate?.takeIf { it.isFinite() && it >= 0 }?.let { maxOf(0.0, it - 100_000) } ?: screenBitrate.toDouble()
                        val ratio = (available / screenBitrate).coerceIn(0.0, if (congested) .55 else 1.0)
                        setScreenEncoding(sender, AndroidMediaPolicy.screenEncoding(screenBitrate, screenFps, ratio))
                    }
                }
            } }
            main.postDelayed(this, 1000)
        }
    }
    fun getStats(call: MediaCommand) = ui(call) {
        val out=JSONObject().put("publisherVideo",publisherVideo)
            .put("screenAudioBytes",screenAudio?.bytes ?: 0L).put("screenAudioPeak",screenAudio?.peak ?: 0)
        if(peers.isEmpty()) {
            call.resolve(out.put("transport",if(sfu!=null)"livekit" else "mesh").put("connectionQuality",subscriberQuality))
            return@ui
        }
        // Use the worst media RTT/jitter and aggregate inbound counters. Never copy ICE candidates or addresses.
        var remaining=peers.size
        val metrics=MeshMetrics()
        peers.values.forEach { peer->
            peer.pc.getStats { report->main.post {
                if(peers[peer.id]===peer) {
                    val reports=report.statsMap
                    val pair=reports.values.firstOrNull { it.type=="transport" }?.members?.get("selectedCandidatePairId") as? String
                    metrics.pair((reports[pair]?.members?.get("currentRoundTripTime") as? Number)?.toDouble())
                    for(item in reports.values)if(item.type=="inbound-rtp")metrics.receive(item.members)
                }
                if(--remaining==0)call.resolve(out.put("transport","mesh").put("connectionQuality",JSONObject(metrics.summary().toString())))
            } }
        }
    }
    fun leave(call: MediaCommand) = ui(call) { release(); call.resolve() }
    fun voiceKeepaliveStatus(call: MediaCommand) = ui(call) { call.resolve(JSONObject().put("alive", voiceKeepalive.alive())) }
    fun pulse() { emit("pulse",JSONObject()) }
    fun stopFromSystem() { main.post { release(); emit("error", JSONObject().put("message", "Android stopped the voice service. Rejoin to reconnect.")); emit("voiceStopped", JSONObject()) } }
    private fun release(stopService: Boolean = true) {
        voiceKeepalive.stop()
        sfuScreenPriority = ScreenPlayback.FULL
        lowBandwidthUntil = 0L
        screenRecoverySamples = 0
        receiveScreenFps = null
        incomingScreenLoss = 0.0
        incomingScreenPackets = emptyMap()
        voiceSamples = emptyMap()
        volumes.clear();congestedPeers.clear()
        speechLoss = 0.0
        subscriberQuality = JSONObject()
        speechPlayer.stop(); soundboardPlayer.stop(); generation++; videoViews.clear(); watched.clear(); streamVolumes.clear(); speakingStates.clear(); closeViewer(); main.removeCallbacks(meter); stopCapture(); peers.values.forEach { it.pc.close(); it.pc.dispose() }; peers.clear(); microphone?.dispose(); microphone = null; audioSource?.dispose(); audioSource = null; factory?.dispose(); factory = null; egl?.release(); egl = null; sfuReady = false; sfu?.disconnect(); sfu?.release(); sfu = null; sfuVideos.clear()
        networkCallback?.let { try { context.getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(it) } catch (_: Exception) {} }; networkCallback = null
        val audio = context.getSystemService(AudioManager::class.java); audio.unregisterAudioDeviceCallback(routesCallback); audioFocus?.let { audio.abandonAudioFocusRequest(it) }; audioFocus = null; if (Build.VERSION.SDK_INT >= 31) audio.clearCommunicationDevice() else { audio.stopBluetoothSco(); audio.isBluetoothScoOn = false; audio.isSpeakerphoneOn = previousSpeaker }; if (active === this) audio.mode = previousAudioMode
        if (active === this && stopService) active = null
        if (stopService) VoiceService.instance?.stopFromApp()
    }
    fun destroy() { release();scope.cancel() }
}
