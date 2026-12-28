package com.dorham.chat

import android.content.Context
import android.os.Handler
import android.os.SystemClock
import android.util.Log
import livekit.org.webrtc.*
import livekit.org.webrtc.audio.JavaAudioDeviceModule
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

/**
 * Legacy peer-to-peer WebRTC mesh voice/screen controller used when a room does not use LiveKit SFU.
 */
internal class MeshVoiceController(
    private val context: Context,
    private val main: Handler,
    private val audioGate: AudioGate,
    private val callbacks: Callbacks,
) {
    companion object {
        private const val TAG = "DorhamMeshVoice"
    }

    interface Callbacks {
        fun selfId(): String
        fun members(): List<JSONObject>
        fun isMuted(): Boolean
        fun isDeafened(): Boolean
        fun isSelfMuted(): Boolean
        fun isSelfDeafened(): Boolean
        fun userVolume(userId: String): Double
        fun streamVolume(leaseId: String): Double
        fun shareFor(userId: String): JSONObject?
        fun isWatched(leaseId: String): Boolean
        fun screenLease(): String?
        fun screenStream(): String
        fun screenTrack(): VideoTrack?
        fun screenBitrate(): Int
        fun screenFps(): Int
        fun emitSignal(peerId: String, payload: JSONObject)
        fun emitError(message: String)
        fun emitVideo(userId: String)
        fun onSpeaking(userId: String, speaking: Boolean)
        fun refreshVideoViews()
        fun setScreenEncoding(sender: RtpSender, encoding: Pair<Int, Int>): Boolean
    }

    internal data class Peer(
        val id: String,
        val epoch: String,
        val pc: PeerConnection,
        var makingOffer: Boolean = false,
        var ignoreOffer: Boolean = false,
        var metadata: JSONArray = JSONArray(),
        val pendingIce: MutableList<IceCandidate> = mutableListOf(),
        var audio: AudioTrack? = null,
        val screenAudios: MutableMap<String, AudioTrack> = mutableMapOf(),
        var video: VideoTrack? = null,
        var screenSender: RtpSender? = null,
        var subscribed: Boolean = true,
    )

    var egl: EglBase? = null
        private set
    var factory: PeerConnectionFactory? = null
        private set

    private var audioSource: AudioSource? = null
    private var microphone: AudioTrack? = null
    private var ice: List<PeerConnection.IceServer> = emptyList()
    private var micStream = UUID.randomUUID().toString()
    private var nextAdaptation = 0L
    private var meshGeneration = 0L
    private val peers = mutableMapOf<String, Peer>()

    val isActive: Boolean
        get() = factory != null

    val hasPeers: Boolean
        get() = peers.isNotEmpty()

    fun micStreamId(): String = micStream

    fun videoTrackFor(userId: String): VideoTrack? = peers[userId]?.video

    fun peerIdsWithVideo(): Set<String> = peers.filterValues { it.video != null }.keys

    fun setIceServers(servers: List<PeerConnection.IceServer>) {
        ice = servers
    }

    fun start(
        microphoneAvailable: Boolean,
        configureCapture: (JavaAudioDeviceModule.Builder) -> Unit,
    ) {
        meshGeneration++
        micStream = UUID.randomUUID().toString()
        PeerConnectionFactory.initialize(
            PeerConnectionFactory.InitializationOptions.builder(context).createInitializationOptions()
        )
        val shared = EglBase.create()
        egl = shared
        val adm = JavaAudioDeviceModule.builder(context)
            .also(configureCapture)
            .setUseHardwareAcousticEchoCanceler(true)
            .setUseHardwareNoiseSuppressor(true)
            .createAudioDeviceModule()
        factory = PeerConnectionFactory.builder()
            .setAudioDeviceModule(adm)
            .setVideoEncoderFactory(DefaultVideoEncoderFactory(shared.eglBaseContext, true, true))
            .setVideoDecoderFactory(DefaultVideoDecoderFactory(shared.eglBaseContext))
            .createPeerConnectionFactory()
        adm.release()

        val constraints = MediaConstraints().apply {
            optional.add(MediaConstraints.KeyValuePair("googEchoCancellation", "true"))
            optional.add(MediaConstraints.KeyValuePair("googNoiseSuppression", "true"))
            optional.add(MediaConstraints.KeyValuePair("googAutoGainControl", "true"))
        }
        if (microphoneAvailable) {
            audioSource = factory!!.createAudioSource(constraints)
            microphone = factory!!.createAudioTrack(UUID.randomUUID().toString(), audioSource)
        }
        updatePeers()
        main.postDelayed(meter, 1000L)
    }

    fun restartIce() {
        peers.values.forEach { it.pc.restartIce() }
    }

    fun setPeerVideoEnabled(userId: String, enabled: Boolean) {
        peers[userId]?.video?.setEnabled(enabled)
    }

    fun applyVolumeForUser(userId: String) {
        peers[userId]?.let(::applyVolume)
    }

    fun attachScreenTrack(track: VideoTrack, streamId: String, bitrate: Int, fps: Int) {
        peers.values.forEach { peer ->
            peer.subscribed = true
            if (peer.screenSender == null) {
                peer.screenSender = peer.pc.addTrack(track, listOf(streamId))
            } else {
                peer.screenSender!!.setStreams(listOf(streamId))
                peer.screenSender!!.setTrack(track, false)
            }
            callbacks.setScreenEncoding(peer.screenSender!!, bitrate to fps)
            callbacks.emitSignal(peer.id, JSONObject())
        }
    }

    fun updateScreenEncoding(bitrate: Int, fps: Int) {
        peers.values.forEach { peer ->
            peer.screenSender?.let { sender ->
                callbacks.setScreenEncoding(sender, bitrate to fps)
            }
        }
    }

    fun detachScreenTracks() {
        peers.values.forEach { it.screenSender?.setTrack(null, false) }
    }

    fun signal(payload: JSONObject) {
        val from = payload.getString("from") ?: throw IllegalArgumentException("Signal sender required")
        val member = callbacks.members().firstOrNull {
            it.optJSONObject("user")?.optString("id") == from &&
                it.optString("epoch") == payload.optString("epoch")
        }
        if (member == null || factory == null) return

        val peer = peers[from] ?: newPeer(from, member.getString("epoch"))
        peer.metadata = payload.optJSONArray("streams") ?: peer.metadata

        payload.optJSONObject("subscription")?.let { sub ->
            if (sub.optString("leaseId") == callbacks.screenLease()) {
                peer.subscribed = sub.getBoolean("enabled")
                peer.screenSender?.setTrack(if (peer.subscribed) callbacks.screenTrack() else null, false)
            }
            return
        }

        val description = payload.optJSONObject("description")
        if (description != null) {
            val isOffer = description.getString("type") == "offer"
            val collision = isOffer &&
                (peer.makingOffer || peer.pc.signalingState() != PeerConnection.SignalingState.STABLE)
            peer.ignoreOffer = collision && callbacks.selfId() < from
            if (!peer.ignoreOffer) {
                val setRemote = {
                    val sdpDesc = SessionDescription(
                        SessionDescription.Type.fromCanonicalForm(description.getString("type")),
                        description.optString("sdp"),
                    )
                    peer.pc.setRemoteDescription(sdp({
                        peer.pendingIce.forEach { peer.pc.addIceCandidate(it) }
                        peer.pendingIce.clear()
                        if (isOffer) {
                            peer.pc.createAnswer(sdp({ answer ->
                                if (answer != null) {
                                    peer.pc.setLocalDescription(sdp({
                                        callbacks.emitSignal(
                                            from,
                                            JSONObject().put(
                                                "description",
                                                JSONObject()
                                                    .put("type", "answer")
                                                    .put("sdp", answer.description)
                                            )
                                        )
                                    }), answer)
                                }
                            }), MediaConstraints())
                        }
                    }), sdpDesc)
                }
                if (collision) {
                    peer.pc.setLocalDescription(
                        sdp({
                            peer.makingOffer = false
                            setRemote()
                        }),
                        SessionDescription(SessionDescription.Type.ROLLBACK, ""),
                    )
                } else {
                    setRemote()
                }
            }
        } else {
            payload.optJSONObject("candidate")?.let { candidateJson ->
                if (!peer.ignoreOffer) {
                    val candidate = IceCandidate(
                        candidateJson.optString("sdpMid"),
                        candidateJson.optInt("sdpMLineIndex"),
                        candidateJson.optString("candidate"),
                    )
                    if (peer.pc.remoteDescription == null) {
                        peer.pendingIce.add(candidate)
                    } else {
                        peer.pc.addIceCandidate(candidate)
                    }
                }
            }
        }
    }

    fun updatePeers() {
        val selfId = callbacks.selfId()
        val ids = callbacks.members()
            .filter { it.getJSONObject("user").getString("id") != selfId }
            .associateBy { it.getJSONObject("user").getString("id") }

        for (id in peers.keys.toList()) {
            val peer = peers[id] ?: continue
            if (ids[id]?.optString("epoch") != peer.epoch) {
                peer.pc.close()
                peer.pc.dispose()
                peers.remove(id)
            }
        }

        if (factory != null) {
            ids.forEach { (id, member) ->
                if (!peers.containsKey(id)) {
                    newPeer(id, member.getString("epoch"))
                }
            }
        }

        microphone?.setEnabled(!callbacks.isMuted() && !callbacks.isSelfMuted() && !callbacks.isSelfDeafened())
        peers.values.forEach(::applyVolume)
    }

    fun collectStats(baseOutput: JSONObject, onComplete: (JSONObject) -> Unit) {
        val snapshot = peers.values.toList()
        if (snapshot.isEmpty()) {
            onComplete(baseOutput)
            return
        }
        val expectedGeneration = meshGeneration
        var received = 0
        var finished = false
        for (peer in snapshot) {
            peer.pc.getStats { reports ->
                main.post {
                    if (finished) return@post
                    if (meshGeneration != expectedGeneration) {
                        finished = true
                        onComplete(baseOutput)
                        return@post
                    }
                    val list = JSONArray()
                    reports.statsMap.values.forEach { stat ->
                        list.put(
                            JSONObject()
                                .put("type", stat.type)
                                .put("timestampUs", stat.timestampUs)
                                .put("values", JSONObject(stat.members))
                        )
                    }
                    baseOutput.put(peer.id, list)
                    if (++received == snapshot.size) {
                        finished = true
                        onComplete(baseOutput)
                    }
                }
            }
        }
    }

    fun release() {
        meshGeneration++
        main.removeCallbacks(meter)
        peers.values.forEach { peer ->
            runCatching {
                peer.pc.close()
                peer.pc.dispose()
            }.onFailure { Log.w(TAG, "Peer disposal failed: ${it.message}") }
        }
        peers.clear()
        microphone?.dispose()
        microphone = null
        audioSource?.dispose()
        audioSource = null
        factory?.dispose()
        factory = null
        egl?.release()
        egl = null
    }

    private fun applyVolume(peer: Peer) {
        val deafened = callbacks.isDeafened() || callbacks.isSelfDeafened()
        peer.screenAudios.forEach { (lease, track) ->
            val mutedStream = deafened ||
                !callbacks.isWatched(lease) ||
                callbacks.shareFor(peer.id)?.optString("id") != lease
            track.setVolume(if (mutedStream) 0.0 else callbacks.streamVolume(lease))
        }
        val member = callbacks.members()
            .firstOrNull { it.getJSONObject("user").getString("id") == peer.id }
        val mutedAudio = deafened ||
            member?.optBoolean("serverMuted") == true ||
            member?.optBoolean("muted") == true
        peer.audio?.setVolume(if (mutedAudio) 0.0 else callbacks.userVolume(peer.id))
    }

    private fun newPeer(userId: String, epoch: String): Peer {
        val config = PeerConnection.RTCConfiguration(ice).apply {
            sdpSemantics = PeerConnection.SdpSemantics.UNIFIED_PLAN
            continualGatheringPolicy = PeerConnection.ContinualGatheringPolicy.GATHER_CONTINUALLY
        }
        val pc = factory!!.createPeerConnection(config, observer(userId))
            ?: throw IllegalStateException("Could not create media connection")
        val peer = Peer(userId, epoch, pc)
        peers[userId] = peer
        if (microphone != null) {
            pc.addTrack(microphone!!, listOf(micStream))
        } else {
            pc.addTransceiver(
                MediaStreamTrack.MediaType.MEDIA_TYPE_AUDIO,
                RtpTransceiver.RtpTransceiverInit(RtpTransceiver.RtpTransceiverDirection.RECV_ONLY),
            )
        }
        callbacks.screenTrack()?.let { track ->
            peer.screenSender = pc.addTrack(track, listOf(callbacks.screenStream())).also { sender ->
                callbacks.setScreenEncoding(sender, callbacks.screenBitrate() to callbacks.screenFps())
            }
        }
        return peer
    }

    private fun observer(peerId: String): PeerConnection.Observer = object : PeerConnection.Observer {
        override fun onSignalingChange(state: PeerConnection.SignalingState) = Unit
        override fun onIceConnectionChange(state: PeerConnection.IceConnectionState) {
            if (state == PeerConnection.IceConnectionState.FAILED) {
                main.post { peers[peerId]?.pc?.restartIce() }
            }
        }
        override fun onIceConnectionReceivingChange(receiving: Boolean) = Unit
        override fun onIceGatheringChange(state: PeerConnection.IceGatheringState) = Unit
        override fun onIceCandidate(candidate: IceCandidate) {
            main.post {
                callbacks.emitSignal(
                    peerId,
                    JSONObject().put(
                        "candidate",
                        JSONObject()
                            .put("candidate", candidate.sdp)
                            .put("sdpMid", candidate.sdpMid)
                            .put("sdpMLineIndex", candidate.sdpMLineIndex)
                    )
                )
            }
        }
        override fun onIceCandidatesRemoved(candidates: Array<out IceCandidate>) = Unit
        override fun onAddStream(stream: MediaStream) = Unit
        override fun onRemoveStream(stream: MediaStream) = Unit
        override fun onDataChannel(channel: DataChannel) = Unit
        override fun onRenegotiationNeeded() {
            main.post { peers[peerId]?.let(::offer) }
        }
        override fun onAddTrack(receiver: RtpReceiver, streams: Array<out MediaStream>) {
            main.post {
                val peer = peers[peerId] ?: return@post
                when (val track = receiver.track()) {
                    is AudioTrack -> {
                        val streamId = streams.firstOrNull()?.id
                        val metadata = (0 until peer.metadata.length())
                            .map { peer.metadata.getJSONObject(it) }
                            .firstOrNull { it.optString("streamId") == streamId }
                        if (metadata?.optString("kind") == "screen") {
                            peer.screenAudios[metadata.optString("leaseId")] = track
                        } else {
                            peer.audio = track
                        }
                        applyVolume(peer)
                    }
                    is VideoTrack -> {
                        peer.video = track
                        val share = callbacks.shareFor(peerId)
                        track.setEnabled(share != null && callbacks.isWatched(share.optString("id")))
                        callbacks.refreshVideoViews()
                        callbacks.emitVideo(peerId)
                    }
                }
            }
        }
    }

    private fun sdp(
        success: (SessionDescription?) -> Unit = {},
        failure: (String) -> Unit = { callbacks.emitError(it) },
    ): SdpObserver = object : SdpObserver {
        override fun onCreateSuccess(description: SessionDescription) {
            main.post { success(description) }
        }
        override fun onSetSuccess() {
            main.post { success(null) }
        }
        override fun onCreateFailure(message: String) {
            main.post { failure(message) }
        }
        override fun onSetFailure(message: String) {
            main.post { failure(message) }
        }
    }

    private fun offer(peer: Peer) {
        if (peer.makingOffer || peer.pc.signalingState() != PeerConnection.SignalingState.STABLE) return
        peer.makingOffer = true
        peer.pc.createOffer(
            sdp({ description ->
                if (description != null) {
                    peer.pc.setLocalDescription(
                        sdp({
                            peer.makingOffer = false
                            callbacks.emitSignal(
                                peer.id,
                                JSONObject().put(
                                    "description",
                                    JSONObject()
                                        .put("type", "offer")
                                        .put("sdp", description.description)
                                )
                            )
                        }, { message ->
                            peer.makingOffer = false
                            callbacks.emitError(message)
                        }),
                        description,
                    )
                }
            }, { message ->
                peer.makingOffer = false
                callbacks.emitError(message)
            }),
            MediaConstraints(),
        )
    }

    private val meter = object : Runnable {
        override fun run() {
            if (factory == null) return
            val now = SystemClock.elapsedRealtime()
            val localSpeaking = audioGate.isLocalHeard(now) &&
                !callbacks.isMuted() && !callbacks.isSelfMuted() && !callbacks.isSelfDeafened()
            callbacks.onSpeaking(callbacks.selfId(), localSpeaking)

            val adapt = now >= nextAdaptation
            if (adapt) nextAdaptation = now + 5000L

            peers.values.forEach { peer ->
                peer.pc.getStats { stats ->
                    val reports = stats.statsMap.values
                    val speaking = reports.any {
                        it.type == "inbound-rtp" &&
                            it.members["kind"] == "audio" &&
                            ((it.members["audioLevel"] as? Number)?.toDouble() ?: 0.0) > 0.0025
                    }
                    val congested = reports.any {
                        it.type == "remote-inbound-rtp" && (
                            ((it.members["roundTripTime"] as? Number)?.toDouble() ?: 0.0) > 0.4 ||
                                ((it.members["fractionLost"] as? Number)?.toDouble() ?: 0.0) > 0.08
                            )
                    }
                    main.post {
                        if (peers[peer.id] !== peer) return@post
                        callbacks.onSpeaking(peer.id, speaking && !callbacks.isDeafened() && !callbacks.isSelfDeafened())
                        if (adapt && callbacks.screenLease() != null) {
                            peer.screenSender?.let { sender ->
                                val pairId = reports.firstOrNull { it.type == "transport" }
                                    ?.members?.get("selectedCandidatePairId") as? String
                                val estimate = (stats.statsMap[pairId]?.members?.get("availableOutgoingBitrate") as? Number)?.toDouble()
                                val targetBitrate = callbacks.screenBitrate()
                                val available = estimate?.takeIf { it.isFinite() && it >= 0.0 }
                                    ?.let { maxOf(0.0, it - 100_000.0) }
                                    ?: targetBitrate.toDouble()
                                val ratio = (available / targetBitrate).coerceIn(0.0, if (congested) 0.55 else 1.0)
                                callbacks.setScreenEncoding(
                                    sender,
                                    AndroidMediaPolicy.screenEncoding(targetBitrate, callbacks.screenFps(), ratio),
                                )
                            }
                        }
                    }
                }
            }
            main.postDelayed(this, 1000L)
        }
    }
}
