import { applyShareCaptureLimit, captureScreen, captureDetails, stopScreenCapture, updateCaptureQuality, sharedSoundSupported } from './screen-capture';
import { microphoneBlock, listenOnlyNotice } from './microphone-access';
import type { NoiseRemoval } from './strong-denoiser';
import type { Signal, VoiceRoom, Share } from '@dorham/contracts';
import { ack } from './signaling';
import { VoiceRecovery } from './voice-recovery';
import type { MediaTransport, MediaOptions } from './index';
import { defaultAudioProcessing, browserAudioProcessing, processingMismatch, type AudioProcessing } from './audio-processing';
import { MicrophoneGain, clampMicrophoneGain } from './microphone-gain';
import { AudioActivityMeter } from './audio-activity';
import { clampScreenBandwidth, screenSettings, shareHeight, type ScreenQuality } from './screen-quality';
import { availableScreenBitrate, outgoingScreenShare, screenEncodingTarget } from './voice-priority';
type Peer = { pc: RTCPeerConnection; epoch: string; makingOffer: boolean; ignoreOffer: boolean; settingAnswer: boolean; pendingIce: RTCIceCandidateInit[]; streams: NonNullable<Signal['streams']>; received: Map<string, MediaStream>; audio?: { source: MediaStreamAudioSourceNode; element: HTMLAudioElement; gain: GainNode; analyser: AnalyserNode; meterSource: MediaStreamAudioSourceNode; meter: AudioActivityMeter }; screenSender?: RTCRtpSender; screenAudioSender?: RTCRtpSender; screenAudio?: { leaseId: string; track: MediaStreamTrack; source: MediaStreamAudioSourceNode; gain: GainNode; element: HTMLAudioElement }; screenSubscribed: boolean; restarts: number; connectionTimer?: ReturnType<typeof setTimeout>; timedOut: boolean; iceErrors: number[] };
export class MeshTransport implements MediaTransport {
  private screenBandwidth?:number;
  private shareAttempt: AbortController | null = null;
  private streamVolumes = new Map<string, number>();
  room: VoiceRoom | null = null;
  getCapabilities() { return { audio: typeof navigator.mediaDevices?.getUserMedia === 'function', screenCapture: typeof navigator.mediaDevices?.getDisplayMedia === 'function', switchShareSource: typeof navigator.mediaDevices?.getDisplayMedia === 'function' || Boolean(window.desktop?.captureNativeVideo), nativeVideo: false, amplification: true, microphoneGain: true, sharedAudio: sharedSoundSupported(), outputSelection: typeof (AudioContext.prototype as any).setSinkId === 'function' }; }
  async reconnect() { if (this.channelId && !this.joining && !this.recovery.request()) await this.rejoin(); }
  private recovery: VoiceRecovery;
  private heartbeatBusy = false;
  private leaving?: Promise<void>;
  protected peers = new Map<string, Peer>(); protected mic: MediaStream | null = null; protected screen: MediaStream | null = null;
  protected context: AudioContext | null = null; protected lease: Share | null = null; protected channelId: string | null = null;
  protected epoch = ''; protected iceServers: RTCIceServer[] = []; protected muted = false; protected deafened = false;
  private audioProcessing: AudioProcessing = { ...defaultAudioProcessing };
  private captureProcessing: AudioProcessing = { ...defaultAudioProcessing };
  private inputGain = new MicrophoneGain(); private gainValue = 1; private outgoing: MediaStream | null = null;
  private microphoneChange: Promise<void> = Promise.resolve();
  private heartbeat?: ReturnType<typeof setInterval>; private meter?: ReturnType<typeof setInterval>; private volumes = new Map<string, number>();
  private listenOnly = false; private joining = false; private destroyed = false; private signalQueue: Promise<unknown> = Promise.resolve();
  private earlySignals: Signal[] = []; private generation = 0;
  private hiddenShares = new Set<string>();
  private watchedShares = new Set<string>();
  private screenTarget = { bitrate: 1200000, fps: 15 };
  private micAnalyser: AnalyserNode | null = null; private micSource: MediaStreamAudioSourceNode | null = null;
  private micMeter: AudioActivityMeter | null = null;
  private onRoom = (room: VoiceRoom) => { void this.updateRoom(room).catch(e => this.error(e)); };
  private onSignal = (signal: Signal) => {
    // Room broadcasts precede the join acknowledgement. Preserve offers and
    // trickled ICE until the acknowledgement establishes our local epoch.
    if (signal.channelId === this.channelId && !this.epoch) { if (this.earlySignals.length < 128) this.earlySignals.push(signal); return; }
    this.signalQueue = this.signalQueue.then(() => this.receive(signal)).catch(e => this.error(e));
  };
  private onMoved = (move: { channelId: string }) => { void this.leave().then(() => this.join(move.channelId)).catch(e => this.options.emit('error', e.message)); };
  private onRemoved = (event?: { epoch?: string }) => { if (this.channelId && (!event?.epoch || event.epoch === this.epoch)) this.endRecovery(); };
  private onConnect = () => { if (this.channelId && !this.joining && !this.recovery.supported) void this.rejoin().catch(e => this.error(e)); };
  private onDisconnect = () => { if (this.channelId && !this.recovery.supported) this.options.emit('status', 'Reconnecting voice…'); };
  private endRecovery() {
    this.options.emit('notice', 'Voice disconnected. Rejoin to reconnect.');
    void this.leave(false);
  }
  private pulse(generation: number) {
    if (generation !== this.generation || !this.room || !this.options.socket.connected || this.recovery.pending || this.heartbeatBusy) return;
    this.heartbeatBusy = true;
    const eligible = this.peers.size === 0 || [...this.peers.values()].some(p => p.pc.connectionState === 'connected');
    for (const peer of this.peers.values()) {
      if (peer.screenSender?.track) void this.adjustScreenSender(peer).catch(() => {});
    }
    void ack(this.options.socket, 'voice:heartbeat', { eligible })
      .catch(error => { if (generation === this.generation && !this.recovery.request()) this.error(error); })
      .finally(() => { if (generation === this.generation) this.heartbeatBusy = false; });
  }
  constructor(protected options: MediaOptions) {
    this.recovery = new VoiceRecovery(options.socket, {
      waiting: () => options.emit('status', 'Reconnecting voice…'),
      restore: async ({ room }, current) => {
        await this.updateRoom(room);
        if (!current()) return;
        this.publishedState = '';
        await this.publishState();
        if (current()) this.connectionStatus();
      },
      ended: () => this.endRecovery(),
    });
    this.audioProcessing = { ...defaultAudioProcessing, ...options.audioProcessing };
    this.gainValue = clampMicrophoneGain(options.microphoneGain ?? 1); void this.inputGain.setNoiseRemoval(this.options.noiseRemoval ?? 'standard'); this.inputGain.setGain(this.gainValue); this.inputGain.setClarity(this.options.voiceClarity !== false); this.inputGain.setNoiseFilter(this.options.boostNoise?.enabled !== false, this.options.boostNoise?.threshold, this.options.boostNoise?.activationDb);
    const s = options.socket; s.on('voice:move', this.onMoved); s.on('voice:room', this.onRoom); s.on('voice:signal', this.onSignal); s.on('voice:removed', this.onRemoved); s.on('connect', this.onConnect); s.on('disconnect', this.onDisconnect);
  }
  protected error(e: any) { if (!this.destroyed) this.options.emit('error', e.message || String(e)); }
  async join(channelId: string, transferEpoch?: string) {
    if (this.leaving) await this.leaving;
    if (this.channelId) await this.leave();
    this.listenOnly = false; this.options.emit('listenOnly', false);
    const generation = ++this.generation; let acquired: MediaStream | undefined, context: AudioContext | undefined;
    const current = () => { if (this.destroyed || this.generation !== generation) throw new Error('Voice connection was cancelled.'); };
    this.joining = true;
    try {
      const processing = { ...this.audioProcessing };
      try {
        if (!navigator.mediaDevices?.getUserMedia) throw new DOMException('Microphone unavailable', 'MicrophoneUnsupportedError');
        acquired = await navigator.mediaDevices.getUserMedia({ audio: { ...processing }, video: false });
      } catch (error) {
        const reason = microphoneBlock(error);
        if (!reason) throw error;
        this.listenOnly = true; this.options.emit('listenOnly', reason); this.options.emit('notice', listenOnlyNotice);
      }
      current(); this.mic = acquired || null;
      for (const track of this.mic?.getAudioTracks() || []) track.enabled = !this.muted && !this.room?.members.find(member => member.user.id === this.options.userId)?.serverMuted && !this.room?.members.find(member => member.user.id === this.options.userId)?.serverDeafened;
      this.captureProcessing = processing;
      context = new AudioContext({ sampleRate: 48000 }); this.context = context; await context.resume(); current(); if (this.mic) await this.prepareMicrophone(this.mic); current(); this.channelId = channelId;
      await this.rejoin(transferEpoch); current();
      this.heartbeat = setInterval(() => this.pulse(generation), 5000);
      this.attachMicMeter();
      this.meter = setInterval(() => {
        this.options.emit('speaking', { userId: this.options.userId, speaking: this.micMeter?.speaking(!this.muted && !this.room?.members.find(m => m.user.id === this.options.userId)?.serverMuted && !this.room?.members.find(m => m.user.id === this.options.userId)?.serverDeafened) ?? false });
        for (const [userId, p] of this.peers) if (p.audio) {
          const member = this.room?.members.find(m => m.user.id === userId);
          this.options.emit('speaking', { userId, speaking: p.audio.meter.speaking(Boolean(member && !member.muted && !member.serverMuted && !member.serverDeafened)) });
        }
      }, 60);
    } catch (e) { if (generation === this.generation) await this.leave(); else { acquired?.getTracks().forEach(t => t.stop()); await context?.close().catch(() => {}); } throw e; } finally { if (generation === this.generation) this.joining = false; }
  }
  private async rejoin(transferEpoch?: string) {
    if (!this.channelId || !this.context) return;
    const generation = this.generation; this.epoch = ''; this.earlySignals = [];
    for (const userId of [...this.peers.keys()]) this.removePeer(userId);
    if (this.screen) await this.stopShare();
    const channelId = this.channelId;
    const result = await ack(this.options.socket, 'voice:join', { channelId, ...(transferEpoch ? { transferEpoch } : {}), eligible: Boolean(this.context && navigator.onLine), recoverable: true });
    if (this.destroyed || generation !== this.generation) throw new Error('Voice connection was cancelled.');
    this.epoch = result.epoch; this.iceServers = result.iceServers; await this.updateRoom(result.room);
    for (const signal of this.earlySignals.splice(0)) this.onSignal(signal);
    await this.publishState();
    if (generation !== this.generation) return;
    this.recovery.remember(channelId, result);
    this.connectionStatus();
    if (!this.options.socket.connected) this.recovery.request();
  }
  private connectionStatus() {
    const states = [...this.peers.values()].map(p => p.pc.connectionState);
    this.options.emit('status', !states.length ? 'Waiting for another participant' : states.every(s => s === 'connected') ? 'Voice connected' : states.some(s => s === 'failed') ? 'Media connection failed' : [...this.peers.values()].some(p => p.timedOut) ? 'Media connection is taking too long' : 'Connecting media…');
  }
  private metadata(): NonNullable<Signal['streams']> {
    const streams: NonNullable<Signal['streams']> = [];
    if (this.outgoing) streams.push({ streamId: this.outgoing.id, kind: 'audio' });
    if (this.screenSignalingStream && this.lease) streams.push({ streamId: this.screenSignalingStream.id, kind: 'screen', leaseId: this.lease.id }); return streams;
  }
  private async signal(userId: string, payload: Partial<Signal>) {
    if (!this.channelId || !this.epoch) return;
    await ack(this.options.socket, 'voice:signal', { channelId: this.channelId, epoch: this.epoch, to: userId, streams: this.metadata(), ...payload });
  }
  private createPeer(userId: string, epoch: string) {
    const pc = new RTCPeerConnection({ iceServers: this.iceServers, bundlePolicy: 'max-bundle' });
    const p: Peer = { pc, epoch, makingOffer: false, ignoreOffer: false, settingAnswer: false, pendingIce: [], streams: [], received: new Map(), screenSubscribed: false, restarts: 0, timedOut: false, iceErrors: [] };
    this.peers.set(userId, p);
    this.connectionStatus();
    p.connectionTimer = setTimeout(() => {
      if (this.destroyed || pc.connectionState === 'connected' || pc.connectionState === 'closed') return;
      p.timedOut = true; this.connectionStatus();
      this.error(new Error('No media connection was established. Try another network or ask the server owner to enable a media relay.'));
    }, 25000);
    pc.onicecandidateerror = event => { p.iceErrors = [...p.iceErrors.slice(-4), event.errorCode]; };
    for (const track of this.outgoing?.getTracks() || []) pc.addTrack(track, this.outgoing!);
    if (!this.outgoing?.getAudioTracks().length) pc.addTransceiver('audio', { direction: 'recvonly' });
    if (this.screenSignalingStream && this.lease) { const transceiver = pc.addTransceiver('video', { direction: 'sendrecv', streams: [this.screenSignalingStream] }); p.screenSender = transceiver.sender; if (this.lease.includeAudio) p.screenAudioSender = pc.addTransceiver('audio', { direction: 'sendrecv', streams: [this.screenSignalingStream] }).sender; }
    pc.onnegotiationneeded = async () => {
      // Elect one initial offerer. This avoids needless rollback/glare while
      // both peers are still gathering their first ICE candidates. Subsequent
      // changes retain the perfect-negotiation collision handling below.
      if (pc.signalingState !== 'stable' || (!pc.remoteDescription && this.options.userId.localeCompare(userId) > 0)) return;
      try { p.makingOffer = true; await pc.setLocalDescription(); await this.signal(userId, { description: pc.localDescription!.toJSON() }); } catch (e) { if (pc.connectionState !== 'closed') this.error(e); } finally { p.makingOffer = false; }
    };
    pc.onicecandidate = e => { if (e.candidate) void this.signal(userId, { candidate: e.candidate.toJSON() }).catch(err => this.error(err)); };
    pc.ontrack = e => {
      const announced = e.streams[0], streamId = announced?.id || e.track.id;
      // Renegotiation can empty the browser's old stream container while reusing
      // its video receiver. Keep playback attached to the live track itself.
      const existing = p.received.get(streamId);
      const tracks = [...(existing?.getTracks() || [])].filter(track => track.readyState !== 'ended' && track.id !== e.track.id);
      const stream = new MediaStream([...tracks, e.track]);
      p.received.set(streamId, stream); this.attachTracks(userId, p);
      e.track.onended = () => { if (e.track.kind === 'video') { const meta = p.streams.find(s => s.streamId === streamId); if (meta?.leaseId) this.options.emit('screenRemoved', meta.leaseId); } };
    };
    pc.onconnectionstatechange = () => {
      if (pc.connectionState === 'connected') { p.restarts = 0; p.timedOut = false; clearTimeout(p.connectionTimer); }
      this.connectionStatus();
      if (pc.connectionState === 'failed' && p.restarts++ < 3) { pc.restartIce(); this.options.emit('status', 'Repairing media connection…'); }
      else if (pc.connectionState === 'failed') this.error(new Error('Direct media connection failed. Configure TURN or select SFU mode.'));
      if (pc.connectionState === 'disconnected') setTimeout(() => { if (pc.connectionState === 'disconnected' && p.restarts++ < 3) pc.restartIce(); }, 3000);
    };
    return p;
  }
  private attachTracks(userId: string, p: Peer) {
    for (const [streamId, stream] of p.received) {
      const metadata = p.streams.find(s => s.streamId === streamId);
      if (!metadata) continue;
      if (metadata.kind === 'audio' && stream.getAudioTracks().length && !p.audio && this.context) {
        const element = document.createElement('audio'); element.autoplay = true; element.muted = true; element.volume = 0; element.srcObject = stream; element.style.display = 'none'; document.body.appendChild(element);
        const source = this.context.createMediaStreamSource(stream), gain = this.context.createGain(), analyser = this.context.createAnalyser();
        const meterSource = this.context.createMediaStreamSource(stream), meter = new AudioActivityMeter(analyser);
        meterSource.connect(analyser); source.connect(gain).connect(this.context.destination);
        p.audio = { source, element, gain, analyser, meterSource, meter }; this.applyVolume(userId);
        void element.play().catch(() => this.error(new Error('Audio playback was blocked. Rejoin voice to enable audio.')));
      }
      if (metadata.kind === 'screen' && metadata.leaseId) {
        const share = this.room?.shares.find(s => s.id === metadata.leaseId && s.userId === userId);
        const watching = Boolean(share && this.watchedShares.has(metadata.leaseId) && !this.hiddenShares.has(metadata.leaseId));
        const track = stream.getAudioTracks()[0];
        if (watching && share?.includeAudio && track && this.context && p.screenAudio?.track !== track) {
          this.detachScreenAudio(p);
          const element = document.createElement('audio'); element.autoplay = true; element.muted = true; element.srcObject = new MediaStream([track]); element.style.display = 'none'; document.body.appendChild(element);
          const source = this.context.createMediaStreamSource(new MediaStream([track])), gain = this.context.createGain();
          source.connect(gain).connect(this.context.destination);
          p.screenAudio = { leaseId: share.id, track, source, gain, element }; void element.play().catch(() => {});
        }
        this.applyStreamVolume(p);
        if (watching && stream.getVideoTracks().length) this.options.emit('screen', { userId, leaseId: metadata.leaseId, stream });
      }
    }
  }
  private async receive(v: Signal) {
    if (v.channelId !== this.channelId || !v.from || !this.epoch) return;
    let member = this.room?.members.find(m => m.user.id === v.from);
    if (!member || member.epoch !== v.epoch) { const room = await ack(this.options.socket, 'voice:heartbeat', {}); if (room.room) await this.updateRoom(room.room); member = this.room?.members.find(m => m.user.id === v.from); }
    if (!member || member.epoch !== v.epoch) return;
    const p = this.peers.get(v.from) || this.createPeer(v.from, v.epoch), pc = p.pc;
    if (v.streams) { p.streams = v.streams; this.attachTracks(v.from, p); }
    if (v.subscription) {
      if (this.lease?.id === v.subscription.leaseId) { p.screenSubscribed = v.subscription.enabled; if (p.screenSender) await p.screenSender.replaceTrack(v.subscription.enabled ? this.screen?.getVideoTracks()[0] || null : null); if (p.screenAudioSender) await p.screenAudioSender.replaceTrack(v.subscription.enabled ? this.screen?.getAudioTracks()[0] || null : null); }
      if (p.screenSubscribed) await this.limitShareSenders(p);
      return;
    }
    if (v.description) {
      const ready = !p.makingOffer && (pc.signalingState === 'stable' || p.settingAnswer), collision = v.description.type === 'offer' && !ready;
      const polite = this.options.userId.localeCompare(v.from) > 0;
      p.ignoreOffer = !polite && collision;
      if (p.ignoreOffer) return;
      p.settingAnswer = v.description.type === 'answer';
      try { await pc.setRemoteDescription(v.description); } finally { p.settingAnswer = false; }
      for (const candidate of p.pendingIce.splice(0)) await pc.addIceCandidate(candidate).catch(e => { if (!p.ignoreOffer) throw e; });
      if (v.description.type === 'offer') { await pc.setLocalDescription(); await this.signal(v.from, { description: pc.localDescription!.toJSON() }); }
    } else if (v.candidate) {
      if (!pc.remoteDescription) p.pendingIce.push(v.candidate);
      else try { await pc.addIceCandidate(v.candidate); } catch (e) { if (!p.ignoreOffer) throw e; }
    }
  }
  private async updateRoom(room: VoiceRoom) {
    if (room.channelId !== this.channelId) return;
    this.room = room;
    const own = room.shares.find(s => s.userId === this.options.userId);
    if (this.lease && own) { if (this.lease.tier === 'fallback' && own.tier === 'standard') this.options.emit('notice', '30fps is now available for your screen.'); const previous = this.lease; this.lease = own; if (!this.updatingScreenQuality && previous.maxHeight === 1080 && (own.maxHeight !== 1080 || own.maxBitrate !== previous.maxBitrate)) void this.applyScreenQuality(own.maxHeight === 1080 ? (own.requestedFrameRate === 30 ? '1080p30' : '1080p15') : (own.requestedFrameRate === 30 && (own.maxFrameRate ?? 15) >= 30 ? '720p30' : '720p15')).catch(e => this.options.emit('error', e.message)); }
    for (const [userId, p] of this.peers) if (!room.members.some(m => m.user.id === userId && m.epoch === p.epoch)) this.removePeer(userId);
    if (this.epoch) for (const m of room.members) if (m.user.id !== this.options.userId && !this.peers.has(m.user.id)) this.createPeer(m.user.id, m.epoch);
    for (const track of this.mic?.getAudioTracks() || []) track.enabled = !this.muted && !room.members.find(m => m.user.id === this.options.userId)?.serverMuted && !this.room?.members.find(m => m.user.id === this.options.userId)?.serverDeafened;
    for (const [userId, p] of this.peers) { if (p.screenAudio && !room.shares.some(share => share.id === p.screenAudio!.leaseId && share.includeAudio)) this.detachScreenAudio(p); this.applyVolume(userId); this.attachTracks(userId, p); }
    if (this.lease && !room.shares.some(s => s.id === this.lease!.id)) await this.stopShare();
    this.connectionStatus();
    this.options.emit('room', room);
  }
  private detachScreenAudio(peer: Peer) { if (!peer.screenAudio) return; peer.screenAudio.source.disconnect(); peer.screenAudio.gain.disconnect(); peer.screenAudio.element.pause(); peer.screenAudio.element.srcObject = null; peer.screenAudio.element.remove(); peer.screenAudio = undefined; }
  private async limitShareSenders(peer: Peer) {
    for (const [sender, bitrate, fps] of [[peer.screenSender, this.screenTarget.bitrate, this.screenTarget.fps], [peer.screenAudioSender, 48000, undefined]] as const) {
      if (!sender?.track) continue;
      const parameters = sender.getParameters(); if (!parameters.encodings?.length) parameters.encodings = [{}];
      if (fps) parameters.degradationPreference = 'maintain-resolution';
      for (const encoding of parameters.encodings) { encoding.maxBitrate = bitrate; if (fps) encoding.maxFramerate = fps; }
      await sender.setParameters(parameters);
    }
  }
  private async adjustScreenSender(peer: Peer) {
    const sender = peer.screenSender, track = sender?.track;
    if (!sender || !track || this.updatingScreenQuality) return;
    const stats = await peer.pc.getStats();
    if (sender.track !== track || this.updatingScreenQuality) return;
    const congested = [...stats.values()].some(row => row.type === 'remote-inbound-rtp' && (row.roundTripTime > .4 || row.fractionLost > .08));
    const { bitrate, fps } = this.screenTarget;
    const target = screenEncodingTarget(outgoingScreenShare(bitrate, availableScreenBitrate(stats), congested), bitrate, fps);
    const parameters = sender.getParameters();
    parameters.degradationPreference = 'maintain-resolution';
    for (const encoding of parameters.encodings) {
      encoding.maxBitrate = target.bitrate;
      encoding.maxFramerate = target.fps;
    }
    await sender.setParameters(parameters);
  }
  private applyStreamVolume(peer: Peer) {
    const sound = peer.screenAudio; if (!sound) return;
    const allowed = this.room?.shares.some(share => share.id === sound.leaseId && share.includeAudio);
    sound.gain.gain.value = !allowed || this.deafened || this.room?.members.find(member => member.user.id === this.options.userId)?.serverDeafened || !this.watchedShares.has(sound.leaseId) ? 0 : this.streamVolumes.get(sound.leaseId) ?? 1;
  }
  setStreamVolume(leaseId: string, value: number) { this.streamVolumes.set(leaseId, Math.max(0, Math.min(2, value))); for (const peer of this.peers.values()) this.applyStreamVolume(peer); if (value > 0 && this.context?.state === 'suspended') void this.context.resume().catch(e => this.error(e)); }
  private applyVolume(userId: string) {
    const p = this.peers.get(userId); if (!p) return; this.applyStreamVolume(p); if (!p.audio) return;
    const member = this.room?.members.find(m => m.user.id === userId);
    p.audio.gain.gain.value = this.deafened || this.room?.members.find(m => m.user.id === this.options.userId)?.serverDeafened || member?.serverMuted || member?.muted ? 0 : (this.volumes.get(userId) ?? 1);
  }
  private attachMicMeter() { this.micSource?.disconnect(); if (!this.context || !this.mic) return; this.micSource = this.context.createMediaStreamSource(this.outgoing ?? this.mic); this.micAnalyser = this.context.createAnalyser(); this.micAnalyser.fftSize = 512; this.micSource.connect(this.micAnalyser); this.micMeter = new AudioActivityMeter(this.micAnalyser); }
  private removePeer(userId: string) { const p = this.peers.get(userId); if (p) { this.detachScreenAudio(p); clearTimeout(p.connectionTimer); p.pc.onconnectionstatechange = null; p.pc.onicecandidateerror = null; p.pc.onnegotiationneeded = null; p.pc.onicecandidate = null; p.pc.close(); p.audio?.source.disconnect(); p.audio?.gain.disconnect(); p.audio?.meterSource.disconnect(); p.audio?.analyser.disconnect(); this.options.emit('speaking', { userId, speaking: false }); if (p.audio) { p.audio.element.pause(); p.audio.element.srcObject = null; p.audio.element.remove(); } for (const s of p.streams) if (s.leaseId) this.options.emit('screenRemoved', s.leaseId); this.peers.delete(userId); } }
  private publishedState = ''; private stateTask: Promise<void> | null = null;
  private publishState(): Promise<void> {
    if (!this.room) { this.publishedState = ''; return Promise.resolve(); }
    if (!this.stateTask) this.stateTask = Promise.resolve().then(async () => {
      while (this.room && this.options.socket.connected) {
        const key = JSON.stringify([this.room.channelId, this.epoch, this.generation, this.muted || this.listenOnly, this.deafened]);
        if (key === this.publishedState) break;
        await ack(this.options.socket, 'voice:state', { muted: this.muted || this.listenOnly, deafened: this.deafened, requestId: crypto.randomUUID() }); this.publishedState = key;
      }
    }).finally(() => { this.stateTask = null; });
    return this.stateTask;
  }
  async setMuted(value: boolean) { this.muted = value; for (const t of this.mic?.getAudioTracks() || []) t.enabled = !value && !this.room?.members.find(m => m.user.id === this.options.userId)?.serverMuted && !this.room?.members.find(m => m.user.id === this.options.userId)?.serverDeafened; await this.publishState(); }
  async setDeafened(value: boolean) { this.deafened = value; for (const userId of this.peers.keys()) this.applyVolume(userId); await this.setMuted(this.muted); }
  setVolume(userId: string, value: number) {
    this.volumes.set(userId, Math.max(0, Math.min(2, value))); this.applyVolume(userId);
    if (value > 0 && this.context?.state === 'suspended') void this.context.resume().catch(error => this.error(error));
  }
  async setDevice(deviceId: string) { await this.replaceMicrophone(deviceId, this.captureProcessing); }
  async setOutputDevice(deviceId: string) { if (!this.context || typeof (this.context as any).setSinkId !== 'function') throw new Error('Speaker selection is not supported in this browser.'); await (this.context as any).setSinkId(deviceId); }
  getLocalAudioStream() { return this.outgoing; }
  getNoiseRemoval() { return this.inputGain.getNoiseRemoval(); }
  async setNoiseRemoval(mode: NoiseRemoval) { this.options.noiseRemoval = mode; await this.inputGain.setNoiseRemoval(mode); await this.inputGain.resume(); }
  async setBoostNoise(value: { enabled: boolean; threshold: number; activationDb?: number }) { this.options.boostNoise = value; this.inputGain.setNoiseFilter(value.enabled, value.threshold, value.activationDb); await this.inputGain.resume(); }
  async setVoiceClarity(enabled: boolean) { this.options.voiceClarity = enabled; this.inputGain.setClarity(enabled); await this.inputGain.resume(); }
  async setMicrophoneGain(value: number) {
    this.gainValue = clampMicrophoneGain(value); this.inputGain.setGain(this.gainValue); await this.inputGain.resume();
  }
  private async prepareMicrophone(stream: MediaStream) {
    await this.inputGain.restart({ track: stream.getAudioTracks()[0], audioContext: this.context! });
    const track = this.inputGain.processedTrack!;
    if (!this.outgoing) this.outgoing = new MediaStream();
    for (const old of this.outgoing.getTracks()) this.outgoing.removeTrack(old);
    this.outgoing.addTrack(track); return track;
  }
  private replaceMicrophone(deviceId: string, processing: AudioProcessing): Promise<void> {
    const epoch = this.epoch;
    const next = this.microphoneChange.catch(() => {}).then(async () => { if (this.channelId && epoch === this.epoch) await this.replaceMicrophoneNow(deviceId, processing); });
    this.microphoneChange = next; return next;
  }
  private async replaceMicrophoneNow(deviceId: string, processing: AudioProcessing) {
    const old = this.mic, epoch = this.epoch, previousDevice = old?.getAudioTracks()[0]?.getSettings().deviceId;
    const acquire = (device: string, settings: AudioProcessing) => navigator.mediaDevices.getUserMedia({ audio: { ...(device ? { deviceId: { exact: device } } : {}), ...settings } });
    const restorePrevious = async () => {
      try {
        const restored = await acquire(previousDevice || '', this.captureProcessing);
        restored.getAudioTracks()[0].enabled = false;
        if (epoch !== this.epoch || !this.channelId) restored.getTracks().forEach(t => t.stop());
        else { const output = await this.prepareMicrophone(restored); this.mic = restored; await Promise.allSettled([...this.peers.values()].map(async p => { const sender = p.pc.getSenders().find(s => s.track?.kind === 'audio' && s !== p.screenAudioSender); if (sender) await sender.replaceTrack(output); })); this.attachMicMeter(); await this.setMuted(this.muted); }
      } catch { /* Original capture error is reported; no unmuted fallback. */ }
    };
    // Chromium shares preprocessing with a still-open capture of the same
    // device. Release it first, as the SFU SDK's restartTrack does as well.
    old?.getTracks().forEach(t => t.stop());
    let next: MediaStream;
    try { next = await acquire(deviceId, processing); }
    catch (error) {
      // Attempt to restore the previous device/settings if reacquisition fails.
      await restorePrevious();
      throw error;
    }
    if (epoch !== this.epoch || !this.channelId) { next.getTracks().forEach(t => t.stop()); return; }
    const track = next.getAudioTracks()[0];
    // A released talk key while replaceTrack awaits must not leak the new mic.
    // Enable only after installation, using the latest mute/deafen state.
    track.enabled = false;
    try {
      const output = await this.prepareMicrophone(next);
      for (const p of this.peers.values()) { const sender = p.pc.getSenders().find(s => s.track?.kind === 'audio' && s !== p.screenAudioSender); if (sender) await sender.replaceTrack(output); }
    } catch (error) {
      next.getTracks().forEach(t => t.stop()); await restorePrevious(); throw error;
    }
    this.mic = next; old?.getTracks().forEach(t => t.stop()); this.attachMicMeter(); await this.setMuted(this.muted);
  }
  getAudioProcessing() { return browserAudioProcessing(this.audioProcessing, this.mic?.getAudioTracks()[0], this.captureProcessing); }
  async setAudioProcessing(settings: AudioProcessing) {
    const track = this.mic?.getAudioTracks()[0];
    if (track?.readyState === 'live') {
      await track.applyConstraints({ ...track.getConstraints(), ...settings });
      if (processingMismatch(track, settings)) await this.replaceMicrophone(track.getSettings().deviceId || '', settings);
    }
    this.audioProcessing = { ...settings };
    this.captureProcessing = { ...settings };
  }
  private screenSignalingStream: MediaStream | null = null;
  private screenQuality: ScreenQuality = '720p15';
  async startShare(quality: ScreenQuality = '720p15', options:{includeAudio?: boolean; bandwidth?:number}={}) {
    if (!this.channelId) throw new Error('Join a voice channel first.');
    if (this.screen || this.shareAttempt) return;
    const wantAudio = Boolean(options.includeAudio && this.getCapabilities().sharedAudio);
    const requested = screenSettings(quality, this.options.screenPolicy, { maxHeight: 1080, includeAudio: wantAudio }, options.bandwidth);
    const generation = this.generation, attempt = new AbortController();
    this.shareAttempt = attempt;
    let screen: MediaStream | undefined;
    const releaseCapture = () => { if (screen !== this.screen) stopScreenCapture(screen); };
    const current = () => {
      if (attempt.signal.aborted || generation !== this.generation) throw Error('Screen sharing was cancelled.');
    };
    try {
      screen = await captureScreen(requested, wantAudio);
      current();
      attempt.signal.addEventListener('abort', releaseCapture, { once: true });
      const video = screen.getVideoTracks()[0];
      if (!video) throw Error('No screen video was captured.');
      video.onended = () => {
        if (this.screen === screen) void this.stopShare();
        else attempt.abort();
      };
      const includeAudio = wantAudio && screen.getAudioTracks().length > 0;
      const result = await ack(this.options.socket, 'share:start', { protocolVersion: 2, includeAudio, ...shareHeight(quality) });
      if (attempt.signal.aborted && generation === this.generation && this.options.socket.connected) {
        await ack(this.options.socket, 'share:stop', {}).catch(() => {});
      }
      current();
      this.lease = result.lease;
      if (quality.endsWith('30') && (this.lease!.maxFrameRate ?? 15) >= 30) {
        const updated = await ack(this.options.socket, 'share:update', { leaseId: this.lease!.id, expectedRevision: this.lease!.policyRevision, frameRate: 30 });
        current();
        this.lease = updated.lease;
      }
      const settings = screenSettings(quality, this.options.screenPolicy, this.lease!, options.bandwidth);
      await applyShareCaptureLimit(screen, requested, settings);
      current();
      this.screenBandwidth = options.bandwidth === undefined ? undefined : clampScreenBandwidth(options.bandwidth);
      this.screenTarget = { bitrate: settings.bitrate, fps: settings.fps };
      this.screen = screen;
      this.screenSignalingStream = screen;
      this.screenQuality = quality;
      for (const [userId, p] of this.peers) {
        if (p.screenSender) { p.screenSender.setStreams(screen); await p.screenSender.replaceTrack(p.screenSubscribed ? screen.getVideoTracks()[0] : null); } else { p.screenSender = p.pc.addTransceiver('video', { direction: 'sendrecv', streams: [screen] }).sender; if (p.screenSubscribed) await p.screenSender.replaceTrack(screen.getVideoTracks()[0]); }
        await this.limitShareSenders(p).catch(() => {});
        const sound = screen.getAudioTracks()[0];
        if (sound) {
          if (!p.screenAudioSender) p.screenAudioSender = p.pc.addTransceiver('audio', { direction: 'sendrecv', streams: [screen] }).sender;
          p.screenAudioSender.setStreams(screen); await p.screenAudioSender.replaceTrack(p.screenSubscribed ? sound : null);
          const audioParameters = p.screenAudioSender.getParameters(); if (!audioParameters.encodings?.length) audioParameters.encodings = [{}];
          for (const encoding of audioParameters.encodings) encoding.maxBitrate = settings.audioBitrate;
          await p.screenAudioSender.setParameters(audioParameters);
        }
        await this.signal(userId, {});
        current();
      }
      this.options.emit('localScreen', { userId: this.options.userId, leaseId: this.lease!.id, stream: screen, sourceName: captureDetails(screen).sourceName, audioScope: captureDetails(screen).audioScope });
      if (wantAudio && !includeAudio) {
        if (globalThis.window?.desktop) this.options.emit('notice', 'No sound was selected. Video sharing is active; restart sharing to change the sound source.');
        else this.options.emit('browserShareWithoutAudio', undefined);
      }
    } catch (error) {
      releaseCapture();
      if (generation === this.generation && this.lease) await this.stopShare().catch(() => {});
      throw error;
    } finally {
      attempt.signal.removeEventListener('abort', releaseCapture);
      if (this.shareAttempt === attempt) this.shareAttempt = null;
    }
  }
  async switchShareSource() {
    const lease = this.lease, previous = this.screen;
    if (!lease || !previous || this.shareAttempt) throw new Error('Screen sharing is not active.');
    const attempt = new AbortController();
    this.shareAttempt = attempt;
    const active = () => this.screen === previous && this.lease?.id === lease.id;
    const current = () => !attempt.signal.aborted && active();
    let screen: MediaStream | undefined;
    const changed = new Map<RTCRtpSender, MediaStreamTrack | null>();
    try {
      screen = await captureScreen(screenSettings(this.screenQuality, this.options.screenPolicy, lease, this.screenBandwidth), Boolean(lease.includeAudio), true);
      const video = screen.getVideoTracks()[0], audio = screen.getAudioTracks()[0];
      if (!current() || video?.readyState !== 'live') throw new Error('Screen sharing was cancelled.');
      video.addEventListener('ended', () => {
        if (this.screen === screen) void this.stopShare();
        else attempt.abort();
      }, { once: true });
      // Keep the original stream ID so viewers stay subscribed to this lease.
      for (const peer of this.peers.values()) {
        for (const [sender, track] of [[peer.screenSender, video], [peer.screenAudioSender, audio]] as const) {
          if (!sender || !peer.screenSubscribed) continue;
          if (!current()) throw new Error('Screen sharing was cancelled.');
          changed.set(sender, sender.track);
          await sender.replaceTrack(track ?? null);
        }
      }
      if (!current()) throw new Error('Screen sharing was cancelled.');
      this.screen = screen;
      stopScreenCapture(previous);
      const details = captureDetails(screen);
      this.options.emit('localScreen', { userId: this.options.userId, leaseId: lease.id, stream: screen, sourceName: details.sourceName, audioScope: audio ? details.audioScope : 'none' });
    } catch (error) {
      if (active()) await Promise.allSettled([...changed].map(([sender, track]) => sender.replaceTrack(track)));
      stopScreenCapture(screen);
      throw error;
    } finally {
      if (this.shareAttempt === attempt) this.shareAttempt = null;
    }
  }
  private updatingScreenQuality = false;
  async setShareQuality(quality: ScreenQuality, bandwidth?:number) {
    if (!this.lease) return;
    this.updatingScreenQuality = true;
    try {
    const result = await ack(this.options.socket, 'share:update', { requestId: crypto.randomUUID(), leaseId: this.lease.id, expectedRevision: this.lease.policyRevision, frameRate: quality.endsWith('30') ? 30 : 15, ...shareHeight(quality, this.lease.maxHeight) }); this.lease = result.lease;
    await this.applyScreenQuality(quality, bandwidth);
    } finally { this.updatingScreenQuality = false; }
  }
  private async applyScreenQuality(quality: ScreenQuality, bandwidth?:number) {
    const settings = screenSettings(quality, this.options.screenPolicy, this.lease!, bandwidth??this.screenBandwidth);
    await updateCaptureQuality(this.screen ?? null, settings);
    this.screenTarget = { bitrate: settings.bitrate, fps: settings.fps }; this.screenBandwidth=bandwidth??this.screenBandwidth;
    this.screenQuality = quality;
    for (const p of this.peers.values()) if (p.screenSender?.track) {
      const params = p.screenSender.getParameters();
      params.degradationPreference = 'maintain-resolution';
      for (const encoding of params.encodings) { encoding.maxBitrate = settings.bitrate; encoding.maxFramerate = settings.fps; }
      await p.screenSender.setParameters(params);
    }
  }
  async stopShare() {
    this.shareAttempt?.abort();
    const screen = this.screen, lease = this.lease; this.screen = null; this.screenSignalingStream = null; this.lease = null;
    this.options.emit('localScreen', null);
    if (screen) { for (const track of screen.getTracks()) track.onended = null; stopScreenCapture(screen); }
    for (const p of this.peers.values()) { p.screenSubscribed = false; if (p.screenSender) await p.screenSender.replaceTrack(null).catch(() => {}); if (p.screenAudioSender) await p.screenAudioSender.replaceTrack(null).catch(() => {}); }
    if (lease && this.options.socket.connected && this.channelId) await ack(this.options.socket, 'share:stop', { requestId: crypto.randomUUID() }).catch(() => {});
  }
  async subscribe(share: Share, enabled: boolean) {
    if (enabled) { this.hiddenShares.delete(share.id); this.watchedShares.add(share.id); } else { this.hiddenShares.add(share.id); this.watchedShares.delete(share.id); }
    const p = this.peers.get(share.userId);
    if (!p) throw new Error('Publisher is no longer connected.');
    for (const s of p.streams) if (s.leaseId === share.id) for (const t of p.received.get(s.streamId)?.getTracks() || []) t.enabled = enabled;
    await this.signal(share.userId, { subscription: { leaseId: share.id, enabled } });
    if (!enabled) { this.detachScreenAudio(p); this.options.emit('screenRemoved', share.id); } else this.attachTracks(share.userId, p);
  }
  async getStats() {
    const result: Record<string, any> = { audioProcessing: this.getAudioProcessing(), connectivity: { relayConfigured: this.iceServers.some(server => (Array.isArray(server.urls) ? server.urls : [server.urls]).some(url => /^turns?:/i.test(url))), microphoneState: this.mic?.getAudioTracks()[0]?.readyState || 'absent', captureState: this.screen?.getVideoTracks()[0]?.readyState || 'absent' } };
    for (const [userId, p] of this.peers) {
      const stats = await p.pc.getStats(); const rows: any[] = [];
      stats.forEach(r => { if (['inbound-rtp', 'outbound-rtp', 'remote-inbound-rtp', 'candidate-pair'].includes(r.type)) rows.push({ ...r }); });
      result[userId] = { state: p.pc.connectionState, iceState: p.pc.iceConnectionState, signalingState: p.pc.signalingState, iceGatheringState: p.pc.iceGatheringState, iceErrors: p.iceErrors, restartAttempts: p.restarts, audioContext: this.context?.state, audioAttached: Boolean(p.audio), receivedStreams: [...p.received.keys()], describedStreams: p.streams, reports: rows };
    }
    this.options.emit('stats', result); return result;
  }
  leave(notifyServer = true) {
    this.leaving ??= this.finishLeave(notifyServer).finally(() => { this.leaving = undefined; });
    return this.leaving;
  }
  private async finishLeave(notifyServer: boolean) {
    this.generation++; this.joining = false; this.earlySignals = [];
    const previous = this.channelId, ticket = this.recovery.cancel(); this.channelId = null; clearInterval(this.heartbeat); clearInterval(this.meter);
    this.heartbeatBusy = false;
    const notify = notifyServer && previous && this.options.socket.connected ? ack(this.options.socket, 'voice:leave', ticket ?? {}).catch(() => {}) : undefined;
    this.watchedShares.clear(); this.hiddenShares.clear(); this.streamVolumes.clear();
    await this.stopShare(); for (const userId of [...this.peers.keys()]) this.removePeer(userId);
    await this.microphoneChange.catch(() => {});
    this.mic?.getTracks().forEach(t => t.stop()); this.mic = null; await this.inputGain.destroy(); this.outgoing = null; this.micSource?.disconnect(); this.micSource = null; this.micAnalyser = null; this.micMeter = null; await this.context?.close().catch(() => {}); this.context = null; this.room = null; this.epoch = ''; this.listenOnly = false; this.options.emit('listenOnly', false);
    this.options.emit('room', null); this.options.emit('status', '');
    await notify;
  }
  async destroy() {
    this.destroyed = true; this.options.socket.off('voice:move', this.onMoved); await this.leave(); this.recovery.destroy(); const s = this.options.socket;
    s.off('voice:room', this.onRoom); s.off('voice:signal', this.onSignal); s.off('voice:removed', this.onRemoved); s.off('connect', this.onConnect); s.off('disconnect', this.onDisconnect);
  }
}
