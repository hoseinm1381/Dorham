import { AudioActivityMeter } from './audio-activity';
import { microphoneBlock, listenOnlyNotice } from './microphone-access';
import { applyShareCaptureLimit, captureScreen, captureDetails, sharedSoundSupported, stopScreenAudio, stopScreenCapture, updateCaptureQuality } from './screen-capture';
import type { NoiseRemoval } from './strong-denoiser';
import { clampScreenBandwidth, screenSettings, shareHeight, type ScreenQuality } from './screen-quality';
import { Room, RoomEvent, ConnectionQuality, DisconnectReason, ParticipantEvent, Track, VideoQuality, supportsVP9, type LocalAudioTrack, type RemoteTrack, type RemoteParticipant, type RemoteTrackPublication } from 'livekit-client';
import { MicrophoneGain, clampMicrophoneGain } from './microphone-gain';
import { waitForCondition } from './wait-condition';
import type { VoiceRoom, Share } from '@dorham/contracts';
import { ack } from './signaling';
import { VoiceRecovery } from './voice-recovery';
import type { MediaOptions, MediaTransport } from './index';
import { defaultAudioProcessing, browserAudioProcessing, processingMismatch, type AudioProcessing } from './audio-processing';
import { VoicePriority, availableScreenBitrate, bufferMusic, initialScreenRatio, outgoingScreenShare, receivingScreenFps, screenEncodingTarget, screenRatioStep, type ScreenPlayback } from './voice-priority';
import { reportMediaPressure, speechTransferWaiting } from './network-pressure';

const screenRelayPrefix = 'dorham-screen:';

export class LiveKitTransport implements MediaTransport {
  getCapabilities() { return { audio: typeof navigator.mediaDevices?.getUserMedia === 'function', screenCapture: typeof navigator.mediaDevices?.getDisplayMedia === 'function', switchShareSource: typeof navigator.mediaDevices?.getDisplayMedia === 'function' || Boolean(window.desktop?.captureNativeVideo), nativeVideo: false, amplification: true, microphoneGain: true, sharedAudio: sharedSoundSupported(), outputSelection: typeof (AudioContext.prototype as any).setSinkId === 'function' || (typeof HTMLMediaElement !== 'undefined' && typeof HTMLMediaElement.prototype.setSinkId === 'function') }; }
  async reconnect() { const channel = this.channelId; if (channel && !this.recovery.request()) { await this.leave(); await this.join(channel); } }
  private recovery: VoiceRecovery;
  private heartbeatBusy = false;
  private mediaDeadline?: ReturnType<typeof setTimeout>;
  private controlPaused = false;
  private pendingStop?: { requestId: string; epoch: string; leaseId?: string };
  private stopping?: Promise<void>;
  private epoch = '';
  private leaving?: Promise<void>;
  private screenBandwidth?:number;
  private playbackContext = new AudioContext({ sampleRate: 48000 });
  room: VoiceRoom | null = null; private media = new Room({ webAudioMix: { audioContext: this.playbackContext }, adaptiveStream: true, dynacast: true, publishDefaults: { audioPreset: { maxBitrate: 24000 }, dtx: true, forceStereo: false } });
  private meterTimer?: ReturnType<typeof setInterval>;
  private meters = new Map<string, { track: MediaStreamTrack; source: MediaStreamAudioSourceNode; meter: AudioActivityMeter }>();
  private reported = new Set<string>();
  private sampleSpeakers() {
    if (!this.room || !this.channelId) return;
    if (this.playbackContext.state === 'suspended') {
      void this.playbackContext.resume().catch(() => {});
    }
    const tracks = new Map<string, MediaStreamTrack>();
    const local = this.inputGain.processedTrack;
    if (local) tracks.set(this.options.userId, local);
    for (const p of this.media.remoteParticipants.values()) {
      if (p.identity.includes(':screen:')) continue;
      const mic = p.getTrackPublication?.(Track.Source.Microphone)?.audioTrack?.mediaStreamTrack;
      if (mic) tracks.set(p.identity.split(':')[0], mic);
    }
    for (const [id, entry] of this.meters) if (tracks.get(id) !== entry.track || entry.track.readyState === 'ended') {
      entry.source.disconnect(); this.meters.delete(id);
    }
    for (const member of this.room.members) {
      const userId = member.user.id;
      const track = tracks.get(userId);
      if (track?.readyState === 'live' && !this.meters.has(userId)) {
        const source = this.playbackContext.createMediaStreamSource(new MediaStream([track]));
        const analyser = this.playbackContext.createAnalyser();
        source.connect(analyser);
        this.meters.set(userId, { track, source, meter: new AudioActivityMeter(analyser) });
      }
      const allowed = !member.muted && !member.serverMuted && !member.serverDeafened && !(userId === this.options.userId && this.muted);
      const heard = this.meters.get(userId)?.meter.speaking(allowed && !!track?.enabled && !track.muted);
      this.options.emit('speaking', { userId, speaking: allowed && (!!heard || this.reported.has(userId)) });
    }
  }
  private heartbeat?: ReturnType<typeof setInterval>; private channelId: string | null = null; private muted = false; private deafened = false;
  private volumes = new Map<string, number>(); private elements = new Map<string, HTMLMediaElement>(); private lease: Share | null = null;
  private playbackTask: Promise<void> | null = null;
  private inputGain = new MicrophoneGain(); private gainValue = 1;
  private microphoneTask: Promise<void> | null = null; private appliedMicrophone: boolean | undefined;
  private deliveredScreens = new Map<string, RemoteTrack>(); private hiddenScreens = new Set<string>();
  private lowBandwidthUntil = 0;
  private watchedShares = new Set<string>(); private streamVolumes = new Map<string, number>();
  private videoRetries = new WeakMap<RemoteTrackPublication, { at: number; delay: number }>();
  private voicePriority = new VoicePriority();
  private voiceStatsTimer?: ReturnType<typeof setInterval>;
  private voiceStatsBusy = false;
  private speechLoss = 0;
  private screenLoss = 0;
  private screenStalled = false;
  private screenPackets = new Map<string, { received: number; lost: number; freezes: number }>();
  private streamFreezes = 0;
  private outgoingRatio = initialScreenRatio;
  private appliedScreenTarget?: string;
  private receiveFps = 0;
  private availableScreenBits?: number;
  private outboundScreenBusy = false;
  private voiceCounters = new Map<string, { total: number; concealed: number }>();
  private sharePermissionWait: AbortController | null = null;
  private updatingScreenQuality = false;
  private screenCapture: MediaStream | null = null;
  private screenQuality: ScreenQuality = '720p15';
  private screenCaptureDetails: ReturnType<typeof captureDetails> | null = null;
  private listenOnly = false; private joining = false; private generation = 0;
  private audioProcessing: AudioProcessing = { ...defaultAudioProcessing };
  private captureProcessing: AudioProcessing = { ...defaultAudioProcessing };
  private onRoom = (r: VoiceRoom) => {
    if (r.channelId !== this.channelId) return; this.room = r; this.options.emit('room', r); this.applyVolumes();
    const own = r.shares.find(s => s.userId === this.options.userId);
    if (this.lease && own) { if (this.lease.tier === 'fallback' && own.tier === 'standard') this.options.emit('notice', '30fps is now available for your screen.'); const previous = this.lease; this.lease = own; if (previous.maxHeight === 1080 && (own.maxHeight !== 1080 || own.maxBitrate !== previous.maxBitrate) && !this.updatingScreenQuality) void this.applyScreenQuality(own.maxHeight === 1080 ? (own.requestedFrameRate === 30 ? '1080p30' : '1080p15') : (own.requestedFrameRate === 30 && (own.maxFrameRate ?? 15) >= 30 ? '720p30' : '720p15')).catch(e => this.options.emit('error', e.message)); }
    for (const id of this.watchedShares) if (!r.shares.some(s => s.id === id)) this.watchedShares.delete(id);
    for (const id of this.deliveredScreens.keys()) if (!r.shares.some(s => s.id === id)) this.deliveredScreens.delete(id);
    for (const id of this.hiddenScreens) if (!r.shares.some(s => s.id === id)) this.hiddenScreens.delete(id);
    this.updateSubscriptions();
    const self = r.members.find(m => m.user.id === this.options.userId);
    if (self && this.media.state === 'connected') void this.applyMicrophone().catch(e => this.options.emit('error', e.message));
    if (this.lease && !r.shares.some(s => s.id === this.lease!.id)) void this.stopShare();
  };
  private onMoved = (move: { channelId: string }) => { void this.leave().then(() => this.join(move.channelId)).catch(e => this.options.emit('error', e.message)); };
  private onRemoved = (event?: { epoch?: string }) => { if (this.channelId && (!event?.epoch || event.epoch === this.epoch)) void this.leave(false); };
  private onConnect = () => { if (this.channelId && !this.joining && !this.recovery.supported) void this.reconnect().catch(e => this.options.emit('error', e.message)); };
  private onDisconnect = () => {
    // A second outage can interrupt restore after voice:resume has succeeded.
    if (!this.channelId) return;
    this.controlPaused = true;
    this.silenceInput();
  };
  private endRecovery() {
    this.options.emit('notice', 'Voice disconnected. Rejoin to reconnect.');
    void this.leave(false);
  }
  private silenceInput() {
    this.appliedMicrophone = undefined;
    this.inputGain.setEnabled(false);
    const mic = this.media.localParticipant.getTrackPublication(Track.Source.Microphone)?.audioTrack;
    if (mic?.mediaStreamTrack) mic.mediaStreamTrack.enabled = false;
  }
  private async restoreVoice(room: VoiceRoom, current: () => boolean) {
    if (this.media.state === 'disconnected') {
      if (!current()) return;
      const credentials = await ack(this.options.socket, 'voice:sfu', { channelId: room.channelId });
      if (!current()) return;
      this.appliedMicrophone = undefined;
      await this.media.connect(credentials.url, credentials.token, { autoSubscribe: false });
      if (!current()) return;
      await this.media.startAudio();
    }
    if (!current()) return;
    this.controlPaused = false;
    this.onRoom(room);
    void this.flushStop();
    if (this.media.state === 'connected' && this.lease && !this.sharePermissionWait && !this.media.localParticipant.getTrackPublication(Track.Source.ScreenShare)) {
      const capture = this.screenCapture, lease = this.lease;
      const canPublish = () => current() && this.lease?.id === lease.id;
      if (capture?.getVideoTracks()[0]?.readyState === 'live' && canPublish()) {
        try {
          await this.publishScreenCapture(capture, screenSettings(this.screenQuality, this.options.screenPolicy, lease, this.screenBandwidth), Boolean(lease.includeAudio), () => {
            if (!canPublish()) throw new Error('Screen sharing was cancelled.');
          });
          this.emitLocalScreen();
          this.resetOutgoingScreen();
        } catch {
          if (canPublish()) {
            await this.stopShare().catch(() => {});
            this.options.emit('notice', 'Your screen share stopped while reconnecting. Start it again to continue.');
          }
        }
      } else if (canPublish()) {
        await this.stopShare().catch(() => {});
        this.options.emit('notice', 'Your screen share stopped while reconnecting. Start it again to continue.');
      }
    }
    this.publishedState = '';
    await this.state();
    if (current() && this.media.state === 'disconnected') throw new Error('Voice media disconnected during recovery.');
    if (current() && this.media.state === 'connected') this.options.emit('status', 'Voice connected through SFU');
  }
  private pulse(generation: number) {
    if (generation !== this.generation || !this.options.socket.connected || this.recovery.pending || this.heartbeatBusy) return;
    this.heartbeatBusy = true;
    const socket = this.options.socket;
    const transport = socket.io?.engine?.transport;
    void ack(socket, 'voice:heartbeat', {
      eligible: true, epoch: this.epoch, muted: this.muted || this.listenOnly, deafened: this.deafened,
      sharing: Boolean(this.lease || (this.sharePermissionWait && !this.sharePermissionWait.signal.aborted)),
    })
      .then(result => {
        if (generation !== this.generation) return;
        if (result?.removed) { this.endRecovery(); return; }
        if (this.recovery.pending || !socket.connected) return;
        void this.flushStop();
        if (!this.joining && this.media.state === 'connected' && this.stateKey() !== this.publishedState) {
          void this.state().catch(e => this.options.emit('error', e.message));
        }
      })
      .catch(error => {
        if (generation !== this.generation) return;
        if (!this.recovery.request()) { this.options.emit('error', error.message); return; }
        // Drop only the silent Engine.IO transport. A namespace disconnect
        // would tell the server that the user intentionally left the room.
        if (error.code === 'TIMEOUT' && socket.connected && transport && socket.io.engine.transport === transport) transport.close();
      })
      .finally(() => { if (generation === this.generation) this.heartbeatBusy = false; });
  }
  constructor(private options: MediaOptions) {
    this.recovery = new VoiceRecovery(options.socket, {
      waiting: () => {
        this.controlPaused = true;
        this.silenceInput();
        options.emit('status', 'Reconnecting voice…');
      },
      restore: ({ room }, current) => this.restoreVoice(room, current),
      ended: () => this.endRecovery(),
    });
    this.audioProcessing = { ...defaultAudioProcessing, ...options.audioProcessing };
    this.gainValue = clampMicrophoneGain(options.microphoneGain ?? 1); void this.inputGain.setNoiseRemoval(this.options.noiseRemoval ?? 'standard'); this.inputGain.setGain(this.gainValue); this.inputGain.setClarity(this.options.voiceClarity !== false); this.inputGain.setNoiseFilter(this.options.boostNoise?.enabled !== false, this.options.boostNoise?.threshold, this.options.boostNoise?.activationDb);
    options.socket.on('voice:move', this.onMoved); options.socket.on('voice:room', this.onRoom); options.socket.on('voice:removed', this.onRemoved); options.socket.on('connect', this.onConnect);
    options.socket.on('disconnect', this.onDisconnect);
    this.media.on(RoomEvent.TrackPublished, () => this.updateSubscriptions());
    this.media.on(RoomEvent.TrackUnpublished, () => this.updateSubscriptions());
    this.media.on(RoomEvent.ParticipantDisconnected, () => this.updateSubscriptions());
    this.media.on(RoomEvent.TrackSubscribed, (track: RemoteTrack, publication: RemoteTrackPublication, participant: RemoteParticipant) => {
      if (track.kind === Track.Kind.Audio) {
        if (participant.identity.startsWith('dorham-music:')) bufferMusic(track.receiver);
        // The SDK owns the only audible graph. Wrapping a MediaStream-backed
        // element in createMediaElementSource can leave Chromium playback
        // outside that graph, bypassing our gain and deafen controls.
        this.applyVolumes(); const element = track.attach(); element.hidden = true; document.body.appendChild(element);
        this.elements.set(publication.trackSid, element);
        this.applyVolumes();
        void element.play().catch(e => this.options.emit('error', e.message));
      }
      if (publication.isDesired && track.kind === Track.Kind.Video) this.deliverScreen(participant, track);
      this.applyScreenPriority(publication);
    });
    this.media.on(RoomEvent.ConnectionQualityChanged, (_, participant) => {
      if (participant === this.media.localParticipant && this.channelId) this.updateVoicePriority(false);
    });
    this.media.on(RoomEvent.TrackStreamStateChanged, (publication, state) => {
      if (publication.isDesired && publication.source === Track.Source.ScreenShare && state === Track.StreamState.Paused) {
        this.screenStalled = true;
        this.updateVoicePriority(false);
      }
    });
    this.media.on(RoomEvent.TrackUnsubscribed, (track, pub, participant) => {
      track.detach().forEach(element => { if (track.kind === Track.Kind.Audio) element.remove(); });
      this.elements.delete(pub.trackSid);
      const share = this.videoShare(participant.identity, track.source);
      if (share && this.deliveredScreens.get(share.id) === track) {
        this.deliveredScreens.delete(share.id);
        this.options.emit('screenRemoved', share.id);
      }
    });
    this.media.on(RoomEvent.ActiveSpeakersChanged, speakers => {
      this.reported = new Set(speakers.filter(p => !p.identity.includes(':screen:')).map(p => p.identity.split(':')[0]));
      this.sampleSpeakers();
    });
    this.media.on(RoomEvent.LocalTrackPublished, publication => { if (publication.source === Track.Source.ScreenShare) this.emitLocalScreen(); });
    this.media.on(RoomEvent.LocalTrackUnpublished, publication => {
      if (publication.source !== Track.Source.ScreenShare || !this.lease) return;
      const leaseId = this.lease.id;
      // Full SDK reconnects unpublish all tracks before republishing them.
      // A real capture end is also handled by the browser's ended listener.
      queueMicrotask(() => {
        if (this.media.state === 'connected' && this.lease?.id === leaseId) {
          void this.stopShare().catch(e => options.emit('error', e.message));
        }
      });
    });
    this.media.on(RoomEvent.Reconnecting, () => {
      options.emit('status', 'Reconnecting SFU…');
      if (this.mediaDeadline || !this.channelId) return;
      const generation = this.generation;
      this.mediaDeadline = setTimeout(() => {
        this.mediaDeadline = undefined;
        if (generation !== this.generation || this.media.state !== 'reconnecting') return;
        this.silenceInput();
        void this.media.disconnect().then(() => {
          if (generation === this.generation && !this.recovery.request()) this.endRecovery();
        }).catch(() => { if (generation === this.generation) this.endRecovery(); });
      }, 15000);
    });
    this.media.on(RoomEvent.Reconnected, () => {
      clearTimeout(this.mediaDeadline);
      this.mediaDeadline = undefined;
      if (!this.channelId) return;
      if (this.lease && !this.sharePermissionWait && !this.media.localParticipant.getTrackPublication(Track.Source.ScreenShare)) {
        if (!this.recovery.request()) {
          void this.stopShare().catch(e => options.emit('error', e.message));
          options.emit('notice', 'Your screen share stopped while reconnecting. Start it again to continue.');
        }
      }
      this.appliedMicrophone = undefined;
      this.applyVolumes();
      this.updateSubscriptions();
      void this.state().catch(e => options.emit('error', e.message));
      if (!this.recovery.pending) options.emit('status', 'Voice connected through SFU');
    });
    this.media.on(RoomEvent.Disconnected, reason => {
      clearTimeout(this.mediaDeadline);
      this.mediaDeadline = undefined;
      if (!this.channelId || this.joining) return;
      if (reason === DisconnectReason.PARTICIPANT_REMOVED || reason === DisconnectReason.DUPLICATE_IDENTITY || !this.recovery.request()) this.endRecovery();
    });
  }
  async join(channelId: string, transferEpoch?: string) {
    if (this.leaving) await this.leaving;
    if (this.channelId) await this.leave(); this.channelId = channelId; this.captureProcessing = { ...this.audioProcessing }; this.joining = true; this.listenOnly = false; this.options.emit('listenOnly', false);
    const generation = ++this.generation, current = () => { if (generation !== this.generation) throw new Error('Voice connection was cancelled.'); };
    try {
      const result = await ack(this.options.socket, 'voice:join', { channelId, ...(transferEpoch ? { transferEpoch } : {}), eligible: navigator.onLine, recoverable: true }); current(); this.room = result.room; this.epoch = result.epoch;
      // Renew membership during slow ICE/signaling, before connect() completes.
      this.meterTimer = setInterval(() => this.sampleSpeakers(), 60);
      this.heartbeat = setInterval(() => this.pulse(generation), 5000);
      const credentials = await ack(this.options.socket, 'voice:sfu', { channelId }); current(); await this.media.connect(credentials.url, credentials.token, { autoSubscribe: false }); current(); this.updateSubscriptions();
      await this.media.startAudio(); await this.state(); current();
      this.recovery.remember(channelId, result);
      this.options.emit('room', this.room); this.options.emit('status', 'Voice connected through SFU');
      if (!this.options.socket.connected || this.controlPaused) this.recovery.request();
    } catch (e) { if (generation === this.generation) await this.leave(); throw e; } finally { if (generation === this.generation) this.joining = false; }
  }
  private microphoneEnabled() { const self = this.room?.members.find(m => m.user.id === this.options.userId); return Boolean(this.channelId && !this.controlPaused && this.options.socket.connected && !this.listenOnly && !this.muted && !self?.serverMuted && !self?.serverDeafened); }
  private reportMicrophoneBlock(error: unknown) {
    const reason = microphoneBlock(error);
    if (!reason) throw error;
    this.listenOnly = true;
    this.options.emit('listenOnly', reason);
    this.options.emit('notice', listenOnlyNotice);
  }
  private async createMicrophone() {
    const generation = this.generation;
    if (!navigator.mediaDevices?.getUserMedia) throw new DOMException('Microphone unavailable', 'MicrophoneUnsupportedError');
    const [track] = await this.media.localParticipant.createTracks({ audio: { ...this.captureProcessing }, video: false }) as LocalAudioTrack[];
    if (generation !== this.generation || !this.channelId) { track.stop(); throw new Error('Voice connection was cancelled.'); }
    const gain = new MicrophoneGain(this.gainValue); void gain.setNoiseRemoval(this.options.noiseRemoval ?? 'standard'); gain.setClarity(this.options.voiceClarity !== false); gain.setNoiseFilter(this.options.boostNoise?.enabled !== false, this.options.boostNoise?.threshold, this.options.boostNoise?.activationDb); gain.setEnabled(false); this.inputGain = gain;
    try {
      await track.mute(); await track.setProcessor(gain);
      if (generation !== this.generation || !this.channelId) throw new Error('Voice connection was cancelled.');
      await this.media.localParticipant.publishTrack(track, { source: Track.Source.Microphone });
    } catch (error) { track.stop(); await gain.destroy(); throw error; }
  }
  getNoiseRemoval() { return this.inputGain.getNoiseRemoval(); }
  async setNoiseRemoval(mode: NoiseRemoval) { this.options.noiseRemoval = mode; await this.inputGain.setNoiseRemoval(mode); await this.inputGain.resume(); }
  async setBoostNoise(value: { enabled: boolean; threshold: number; activationDb?: number }) { this.options.boostNoise = value; this.inputGain.setNoiseFilter(value.enabled, value.threshold, value.activationDb); await this.inputGain.resume(); }
  async setVoiceClarity(enabled: boolean) { this.options.voiceClarity = enabled; this.inputGain.setClarity(enabled); await this.inputGain.resume(); }
  async setMicrophoneGain(value: number) {
    this.gainValue = clampMicrophoneGain(value); this.inputGain.setGain(this.gainValue); this.inputGain.setClarity(this.options.voiceClarity !== false); this.inputGain.setNoiseFilter(this.options.boostNoise?.enabled !== false, this.options.boostNoise?.threshold, this.options.boostNoise?.activationDb);
    if (this.channelId && this.media.state === 'connected') await this.applyMicrophone();
    this.inputGain.setGain(this.gainValue); this.inputGain.setClarity(this.options.voiceClarity !== false); this.inputGain.setNoiseFilter(this.options.boostNoise?.enabled !== false, this.options.boostNoise?.threshold, this.options.boostNoise?.activationDb);
    await this.inputGain.resume();
  }
  private gainProcessorMissing() {
    const track = this.media.localParticipant.getTrackPublication(Track.Source.Microphone)?.audioTrack;
    return Boolean(track?.getProcessor && (!track.getProcessor()?.processedTrack || track.getProcessor() !== this.inputGain));
  }
  private applyMicrophone(): Promise<void> {
    const track = this.media.localParticipant.getTrackPublication(Track.Source.Microphone)?.audioTrack;
    const enabledNow = this.microphoneEnabled();
    this.inputGain.setEnabled(enabledNow);
    if (track && (!enabledNow || track.getProcessor?.()?.processedTrack)) track.mediaStreamTrack.enabled = enabledNow;
    if (!this.microphoneTask) this.microphoneTask = Promise.resolve().then(async () => {
      while (this.appliedMicrophone !== this.microphoneEnabled() || this.gainProcessorMissing()) {
        const self = this.room?.members.find(m => m.user.id === this.options.userId);
        if (!this.listenOnly && !self?.serverMuted && !self?.serverDeafened && !this.media.localParticipant.getTrackPublication(Track.Source.Microphone)?.audioTrack) {
          try { await this.createMicrophone(); }
          catch (error) { this.reportMicrophoneBlock(error); }
        }
        const existing = this.media.localParticipant.getTrackPublication(Track.Source.Microphone)?.audioTrack;
        if (existing?.getProcessor && (!existing.getProcessor()?.processedTrack || existing.getProcessor() !== this.inputGain)) {
          const gain = new MicrophoneGain(this.gainValue); void gain.setNoiseRemoval(this.options.noiseRemoval ?? 'standard'); gain.setClarity(this.options.voiceClarity !== false); gain.setNoiseFilter(this.options.boostNoise?.enabled !== false, this.options.boostNoise?.threshold, this.options.boostNoise?.activationDb); gain.setEnabled(false); this.inputGain = gain; await existing.setProcessor(gain);
        }
        const enabled = this.microphoneEnabled();
        let applied = enabled;
        try { await this.media.localParticipant.setMicrophoneEnabled(enabled, { ...this.captureProcessing }); }
        catch (error) {
          if (!enabled) throw error;
          this.reportMicrophoneBlock(error);
          applied = false;
        }
        this.inputGain.setEnabled(this.microphoneEnabled());
        const current = this.media.localParticipant.getTrackPublication(Track.Source.Microphone)?.audioTrack;
        if (current) current.mediaStreamTrack.enabled = this.microphoneEnabled();
        this.appliedMicrophone = applied;
      }
    }).finally(() => { this.microphoneTask = null; });
    return this.microphoneTask;
  }
  private videoShare(identity: string, source: Track.Source) {
    if (source === Track.Source.Camera && identity.startsWith(screenRelayPrefix)) {
      return this.room?.shares.find(share => share.id === identity.slice(screenRelayPrefix.length));
    }
    if (source === Track.Source.ScreenShare) return this.room?.shares.find(share => share.userId === identity.split(':')[0]);
  }
  private deliverScreen(participant: RemoteParticipant, track: RemoteTrack) {
    const share = this.videoShare(participant.identity, track.source);
    if (share && this.watchedShares.has(share.id) && this.deliveredScreens.get(share.id) !== track && !this.hiddenScreens.has(share.id)) {
      this.deliveredScreens.set(share.id, track);
      this.options.emit('screen', {
        userId: share.userId, leaseId: share.id, stream: new MediaStream([track.mediaStreamTrack]),
        attach: element => { track.attach(element); return () => { track.detach(element); }; },
        retryVideo: () => {
          if (!this.watchedShares.has(share.id) || this.deliveredScreens.get(share.id) !== track) return;
          const publication = participant.getTrackPublication(track.source);
          if (publication?.track === track) this.retryVideo(publication);
        },
      });
    }
  }
  private retryVideo(publication: RemoteTrackPublication) {
    if (!publication.isDesired || publication.isMuted || this.media.state !== 'connected') return;
    const now = Date.now();
    const prior = this.videoRetries.get(publication);
    if (prior && prior.at > now) return;
    const delay = Math.min(32000, (prior?.delay ?? 4000) * 2);
    this.videoRetries.set(publication, { at: now + delay, delay });
    publication.setSubscribed(false);
    publication.setSubscribed(true);
    this.applyScreenPriority(publication);
  }
  private publishedState = ''; private stateTask: Promise<void> | null = null;
  private stateKey() {
    return JSON.stringify([this.channelId, this.generation, this.muted || this.listenOnly, this.deafened]);
  }
  private async state() {
    const generation = this.generation;
    await this.applyMicrophone();
    if (generation !== this.generation) return;
    if (!this.stateTask) this.stateTask = Promise.resolve().then(async () => {
      while (this.channelId && this.media.state === 'connected' && this.options.socket.connected) {
        const key = this.stateKey();
        if (key === this.publishedState) break;
        // The service may commit a write whose reply gets lost.
        this.publishedState = '';
        const result = await ack(this.options.socket, 'voice:state', { epoch: this.epoch, muted: this.muted || this.listenOnly, deafened: this.deafened, requestId: crypto.randomUUID() });
        if (generation !== this.generation) return;
        if (result?.removed) { this.endRecovery(); break; }
        this.publishedState = key;
      }
    }).finally(() => { if (generation === this.generation) this.stateTask = null; });
    await this.stateTask;
  }
  async setMuted(value: boolean) {
    if (value) this.silenceInput();
    if (this.muted === value) return;
    this.muted = value;
    if (this.channelId && this.media.state === 'connected') await this.state();
  }
  private applyVolumes() {
    const silent = this.deafened || this.room?.members.find(m => m.user.id === this.options.userId)?.serverDeafened;
    for (const p of this.media.remoteParticipants.values()) {
      const userId = p.identity.split(':')[0];
      const volume = silent ? 0 : this.volumes.get(userId) ?? (userId === 'dorham-music' ? this.options.initialMusicVolume?.() ?? .30 : 1);
      p.setVolume(volume, Track.Source.Microphone);
      const share = this.room?.shares.find(s => s.userId === p.identity.split(':')[0]);
      p.setVolume(silent || !share || !this.watchedShares.has(share.id) ? 0 : this.streamVolumes.get(share.id) ?? 1, Track.Source.ScreenShareAudio);
    }
  }
  async setDeafened(value: boolean) { this.deafened = value; this.applyVolumes(); if (this.channelId && this.media.state === 'connected') await this.state(); }
  private resumePlayback() {
    if (this.media.state !== 'connected' || this.playbackTask) return;
    // A volume gesture must also wake Chrome's suspended playback context.
    // Invoke the SDK immediately while the browser still has user activation.
    this.playbackTask = this.media.startAudio().then(() => this.applyVolumes())
      .catch(error => this.options.emit('error', error.message))
      .finally(() => { this.playbackTask = null; });
  }
  setVolume(userId: string, value: number) {
    this.volumes.set(userId, Math.max(0, Math.min(2, value))); this.applyVolumes();
    if (value > 0) this.resumePlayback();
  }
  setStreamVolume(leaseId: string, value: number) { this.streamVolumes.set(leaseId, Math.max(0, Math.min(2, value))); this.applyVolumes(); if (value > 0) this.resumePlayback(); }
  async setOutputDevice(deviceId: string) { await this.media.switchActiveDevice('audiooutput', deviceId || 'default'); }
  private localAudioTrack: MediaStreamTrack | null = null;
  private localAudioStream: MediaStream | null = null;
  getLocalAudioStream() {
    const track = this.media.localParticipant.getTrackPublication(Track.Source.Microphone)?.audioTrack?.mediaStreamTrack ?? null;
    if (!track) { this.localAudioTrack = null; this.localAudioStream = null; return null; }
    if (track === this.localAudioTrack && this.localAudioStream) return this.localAudioStream;
    this.localAudioTrack = track;
    this.localAudioStream = new MediaStream([track]);
    return this.localAudioStream;
  }
  async setDevice(deviceId: string) { await this.media.switchActiveDevice('audioinput', deviceId || 'default'); await this.setAudioProcessing(this.audioProcessing); }
  getAudioProcessing() { const track = this.media.localParticipant.getTrackPublication(Track.Source.Microphone)?.audioTrack; return browserAudioProcessing(this.audioProcessing, track?.mediaStreamTrack, this.captureProcessing, track?.getSourceTrackSettings()); }
  async setAudioProcessing(settings: AudioProcessing) {
    const track = this.media.localParticipant.getTrackPublication(Track.Source.Microphone)?.audioTrack;
    // Use the SDK's locked operation so its saved capture constraints also
    // survive device switches, track restarts and reconnects.
    if (track?.mediaStreamTrack.readyState === 'live') {
      await track.applyConstraints(settings);
      // Chromium can resolve applyConstraints while leaving processing active.
      // Restart only in that reported mismatch case; the SDK preserves isMuted.
      if (processingMismatch(track.mediaStreamTrack, settings, track.getSourceTrackSettings?.())) {
        if (!this.microphoneEnabled()) await track.mute();
        await track.restartTrack({ ...track.constraints, ...settings });
        if (!this.microphoneEnabled()) await track.mute();
      }
    }
    this.audioProcessing = { ...settings };
    this.captureProcessing = { ...settings };
  }
  private emitLocalScreen() {
    const track = this.media.localParticipant.getTrackPublication(Track.Source.ScreenShare)?.videoTrack;
    if (track && this.lease) this.options.emit('localScreen', {
      userId: this.options.userId, leaseId: this.lease.id, stream: new MediaStream([track.mediaStreamTrack]),
      sourceName: this.screenCaptureDetails?.sourceName,
      audioScope: this.screenCaptureDetails?.audioTracks.length ? this.screenCaptureDetails.audioScope : 'none',
      includesDorhamAudio: this.screenCaptureDetails?.includesDorhamAudio,
    });
  }
  private async publishScreenCapture(stream: MediaStream, settings: ReturnType<typeof screenSettings>, includeAudio: boolean, check: () => void) {
    const participant = this.media.localParticipant;
    const source = stream.getVideoTracks()[0];
    if (!source || source.readyState !== 'live') throw new Error('No screen video was captured.');
    // The SDK owns the published tracks. Keep the authorized capture alive if
    // the SDK discards its publications during a full transport reconnect.
    const video = source.clone();
    video.contentHint = source.contentHint;
    const audio = includeAudio ? stream.getAudioTracks()[0]?.clone() : undefined;
    try {
      this.resetOutgoingScreen();
      const initial = screenEncodingTarget(initialScreenRatio, settings.bitrate, settings.fps);
      const publication = await participant.publishTrack(video, {
        source: Track.Source.ScreenShare,
        videoCodec: typeof RTCRtpSender !== 'undefined' && supportsVP9() ? 'vp9' : 'vp8',
        simulcast: false,
        backupCodec: false,
        degradationPreference: 'maintain-resolution',
        screenShareEncoding: { maxBitrate: initial.bitrate, maxFramerate: initial.fps, priority: 'low' },
      });
      check();
      if (publication.options) publication.options.screenShareEncoding = { maxBitrate: settings.bitrate, maxFramerate: settings.fps, priority: 'low' };
      if (audio) {
        const bitrate = settings.audioBitrate || 48000;
        const publication = await participant.publishTrack(audio, { source: Track.Source.ScreenShareAudio, audioPreset: { maxBitrate: bitrate, priority: 'low' }, forceStereo: true, dtx: false });
        check();
        const sender = publication.audioTrack?.sender;
        if (sender) {
          const parameters = sender.getParameters();
          for (const encoding of parameters.encodings || []) encoding.maxBitrate = bitrate;
          await sender.setParameters(parameters);
        }
      }
    } catch (error) {
      video.stop(); audio?.stop();
      await participant.unpublishTrack(video).catch(() => {});
      if (audio) await participant.unpublishTrack(audio).catch(() => {});
      throw error;
    }
  }
  async startShare(quality: ScreenQuality = '720p15', options: { includeAudio?: boolean; bandwidth?:number } = {}) {
    if (!this.channelId) throw new Error('Join a voice channel first.');
    if (this.lease || this.sharePermissionWait) return;
    if (this.pendingStop || this.stopping || !this.options.socket.connected || this.recovery.pending) {
      void this.flushStop();
      throw new Error('Wait for the current share change to finish.');
    }
    const wantAudio = Boolean(options.includeAudio && this.getCapabilities().sharedAudio);
    const requested = screenSettings(quality, this.options.screenPolicy, { maxHeight: 1080, includeAudio: wantAudio }, options.bandwidth);
    const generation = this.generation, wait = new AbortController();
    this.sharePermissionWait = wait;
    let stream: MediaStream | undefined;
    const releaseCapture = () => { if (stream !== this.screenCapture) stopScreenCapture(stream); };
    const current = () => {
      if (wait.signal.aborted || generation !== this.generation) throw new Error('Screen sharing was cancelled.');
    };
    try {
      // Choose a source on the user gesture. The server still authorizes publication.
      stream = await captureScreen(requested, wantAudio);
      current();
      wait.signal.addEventListener('abort', releaseCapture, { once: true });
      const video = stream.getVideoTracks()[0];
      if (!video) throw new Error('No screen video was captured.');
      video.addEventListener?.('ended', () => {
        if (this.screenCapture === stream) void this.stopShare();
        else wait.abort();
      }, { once: true });
      const includeAudio = wantAudio && stream.getAudioTracks().length > 0;
      if (!this.options.socket.connected || this.recovery.pending) throw new Error('Reconnecting voice…');
      const result = await ack(this.options.socket, 'share:start', { protocolVersion: 2, includeAudio, ...shareHeight(quality) })
        .catch(error => {
          if (error.code === 'TIMEOUT' && generation === this.generation) this.queueStop();
          throw error;
        });
      if (wait.signal.aborted && generation === this.generation) {
        this.queueStop(result.lease.id);
      }
      current();
      this.lease = result.lease;
      if (quality.endsWith('30') && (this.lease!.maxFrameRate ?? 15) >= 30) {
        const updated = await ack(this.options.socket, 'share:update', { leaseId: this.lease!.id, expectedRevision: this.lease!.policyRevision, frameRate: 30 });
        current();
        this.lease = updated.lease;
      }
      this.screenBandwidth = options.bandwidth === undefined ? undefined : clampScreenBandwidth(options.bandwidth);
      const participant = this.media.localParticipant;
      // The socket lease and the SFU grant are delivered independently.
      await waitForCondition(() => {
        const permissions = participant.permissions;
        const sources = permissions?.canPublishSources ?? [];
        return Boolean(permissions?.canPublish && (!sources.length || (
          sources.includes(Track.sourceToProto(Track.Source.ScreenShare)) &&
          (!includeAudio || sources.includes(Track.sourceToProto(Track.Source.ScreenShareAudio)))
        )));
      }, check => {
        participant.on(ParticipantEvent.ParticipantPermissionsChanged, check);
        return () => participant.off(ParticipantEvent.ParticipantPermissionsChanged, check);
      }, wait.signal);
      current();
      const settings = screenSettings(quality, this.options.screenPolicy, this.lease!, options.bandwidth);
      await applyShareCaptureLimit(stream, requested, settings);
      current();
      this.screenCapture = stream;
      this.screenQuality = quality;
      this.screenCaptureDetails = captureDetails(stream);
      await this.publishScreenCapture(stream, settings, includeAudio, current);
      this.emitLocalScreen();
      if (wantAudio && !includeAudio) {
        if (globalThis.window?.desktop) this.options.emit('notice', 'No sound was selected. Video sharing is active; restart sharing to change the sound source.');
        else this.options.emit('browserShareWithoutAudio', undefined);
      }
      this.resetOutgoingScreen();
      this.updateVoicePriority(false);
    } catch (error) {
      releaseCapture();
      if (generation === this.generation && this.lease) await this.stopShare().catch(() => {});
      throw error;
    } finally {
      wait.signal.removeEventListener('abort', releaseCapture);
      if (this.sharePermissionWait === wait) this.sharePermissionWait = null;
    }
  }
  async switchShareSource() {
    const lease = this.lease, previous = this.screenCapture;
    const participant = this.media.localParticipant;
    const video = participant.getTrackPublication(Track.Source.ScreenShare)?.videoTrack;
    const audio = participant.getTrackPublication(Track.Source.ScreenShareAudio)?.audioTrack;
    if (!lease || !previous || !video?.sender || this.sharePermissionWait) throw new Error('Screen sharing is not active.');
    const wait = new AbortController();
    this.sharePermissionWait = wait;
    const active = () => this.screenCapture === previous && this.lease?.id === lease.id
      && participant.getTrackPublication(Track.Source.ScreenShare)?.videoTrack === video;
    const current = () => !wait.signal.aborted && active();
    const oldVideo = video.mediaStreamTrack, oldAudio = audio?.mediaStreamTrack, audioWasMuted = audio?.isMuted;
    let stream: MediaStream | undefined, nextVideo: MediaStreamTrack | undefined, nextAudio: MediaStreamTrack | undefined;
    try {
      const settings = screenSettings(this.screenQuality, this.options.screenPolicy, lease, this.screenBandwidth);
      stream = await captureScreen(settings, Boolean(lease.includeAudio && audio), true);
      const source = stream.getVideoTracks()[0];
      if (!current() || source?.readyState !== 'live') throw new Error('Screen sharing was cancelled.');
      source.addEventListener('ended', () => {
        if (this.screenCapture === stream) void this.stopShare();
        else wait.abort();
      }, { once: true });
      nextVideo = source.clone();
      nextVideo.contentHint = source.contentHint;
      nextAudio = audio && stream.getAudioTracks()[0]?.clone();
      if (audio) await audio.mute();
      if (!current()) throw new Error('Screen sharing was cancelled.');
      await video.replaceTrack(nextVideo);
      if (audio && nextAudio && current()) {
        await audio.replaceTrack(nextAudio);
        await audio.unmute();
      }
      if (!current()) throw new Error('Screen sharing was cancelled.');
      this.screenCapture = stream;
      this.screenCaptureDetails = captureDetails(stream);
      oldVideo.stop();
      if (oldAudio && nextAudio) oldAudio.stop();
      stopScreenCapture(previous);
      this.appliedScreenTarget = undefined;
      this.emitLocalScreen();
      this.updateVoicePriority(false);
    } catch (error) {
      if (active()) {
        if (video.mediaStreamTrack !== oldVideo) await video.replaceTrack(oldVideo).catch(() => {});
        if (audio && oldAudio) {
          if (audio.mediaStreamTrack !== oldAudio) await audio.replaceTrack(oldAudio).catch(() => {});
          if (!audioWasMuted) await audio.unmute().catch(() => {});
        }
      }
      nextVideo?.stop();
      nextAudio?.stop();
      stopScreenCapture(stream);
      throw error;
    } finally {
      if (this.sharePermissionWait === wait) this.sharePermissionWait = null;
    }
  }
  async setShareQuality(quality: ScreenQuality, bandwidth?:number) {
    if (!this.lease) return;
    const frameRate = quality.endsWith('30') ? 30 : 15;
    this.updatingScreenQuality = true;
    try {
      const leaseId = this.lease.id;
      const result = await ack(this.options.socket, 'share:update', { leaseId, expectedRevision: this.lease.policyRevision, frameRate, ...shareHeight(quality, this.lease.maxHeight) });
      if (this.lease?.id !== leaseId) return;
      this.lease = result.lease;
      await this.applyScreenQuality(quality, bandwidth);
    } finally { this.updatingScreenQuality = false; }
  }
  private async applyScreenQuality(quality: ScreenQuality, bandwidth?: number) {
    const settings = screenSettings(quality, this.options.screenPolicy, this.lease!, bandwidth??this.screenBandwidth), track = this.media.localParticipant.getTrackPublication(Track.Source.ScreenShare)?.videoTrack;
    if (!track) return;
    await updateCaptureQuality(this.screenCapture, settings);
    const target = screenEncodingTarget(Math.min(this.outgoingRatio, outgoingScreenShare(settings.bitrate, this.availableScreenBits, false)), settings.bitrate, settings.fps);
    if (track.sender) {
      const params = track.sender.getParameters(), encodings = params.encodings || [];
      for (const encoding of encodings) {
        encoding.maxBitrate = target.bitrate;
        encoding.maxFramerate = target.fps;
        encoding.scaleResolutionDownBy = 1;
      }
      await track.sender.setParameters(params);
    }
    this.screenBandwidth=bandwidth??this.screenBandwidth;
    this.screenQuality = quality;
    const publication=this.media.localParticipant.getTrackPublication(Track.Source.ScreenShare);
    if (publication?.options) {
      publication.options.screenShareEncoding = { maxBitrate: settings.bitrate, maxFramerate: settings.fps, priority: 'low' };
    }
    this.appliedScreenTarget = undefined;
  }
  private queueStop(leaseId?: string) {
    this.pendingStop = { requestId: crypto.randomUUID(), epoch: this.epoch, leaseId };
    void this.flushStop();
  }
  private flushStop() {
    const pending = this.pendingStop;
    if (!pending || this.stopping || !this.options.socket.connected) return this.stopping;
    const task = ack(this.options.socket, 'share:stop', pending).then(() => {
      if (this.pendingStop === pending) this.pendingStop = undefined;
    }).catch(() => {
      // Resume or the next healthy heartbeat replays this exact receipt.
    }).finally(() => { if (this.stopping === task) this.stopping = undefined; });
    this.stopping = task;
    return task;
  }
  async stopShare() {
    this.sharePermissionWait?.abort();
    stopScreenCapture(this.screenCapture);
    this.screenCapture = null;
    const lease = this.lease;
    this.lease = null;
    this.options.emit('localScreen', null);
    if (lease && this.channelId) this.queueStop(lease.id);
    await this.media.localParticipant.setScreenShareEnabled(false);
    await this.stopping;
  }
  async stopShareAudio() {
    const lease = this.lease, capture = this.screenCapture;
    if (!capture || !lease) return;
    stopScreenAudio(capture);
    const participant = this.media.localParticipant;
    const track = participant.getTrackPublication(Track.Source.ScreenShareAudio)?.audioTrack;
    if (track) {
      track.mediaStreamTrack.stop();
      await participant.unpublishTrack(track);
    }
    this.screenCaptureDetails = captureDetails(capture);
    this.emitLocalScreen();
    if (this.options.socket.connected && this.lease?.id === lease.id && this.lease.includeAudio) {
      const result = await ack(this.options.socket, 'share:update', { requestId: crypto.randomUUID(), leaseId: lease.id, expectedRevision: this.lease.policyRevision, includeAudio: false });
      if (this.lease?.id === lease.id) this.lease = result.lease;
    }
  }
  private updateSubscriptions() {
    const relayShares = new Set<string>();
    if (Date.now() < this.lowBandwidthUntil) {
      for (const participant of this.media.remoteParticipants.values()) {
        if ([...participant.videoTrackPublications.values()].some(publication => publication.source === Track.Source.Camera && !publication.isMuted)) {
          const share = this.videoShare(participant.identity, Track.Source.Camera);
          if (share) relayShares.add(share.id);
        }
      }
    }
    for (const participant of this.media.remoteParticipants.values()) {
      const share = this.room?.shares.find(s => s.userId === participant.identity.split(':')[0]);
      for (const publication of participant.trackPublications.values()) {
        const video = this.videoShare(participant.identity, publication.source);
        const wanted = publication.source === Track.Source.Microphone ||
          Boolean(share && this.watchedShares.has(share.id) && publication.source === Track.Source.ScreenShareAudio && share.includeAudio) ||
          Boolean(video && this.watchedShares.has(video.id) && relayShares.has(video.id) === (publication.source === Track.Source.Camera));
        if (publication.isDesired !== wanted) publication.setSubscribed(wanted);
        if (wanted) {
          this.applyScreenPriority(publication);
          if (publication.track?.kind === Track.Kind.Video) this.deliverScreen(participant, publication.track);
        }
      }
    }
    if (this.channelId && !this.voiceStatsTimer) {
      this.voiceStatsTimer = setInterval(() => void this.sampleVoicePriority(), 2000);
      this.updateVoicePriority(false);
    } else if (!this.channelId) {
      this.resetVoicePriority();
    }
  }
  private applyScreenPriority(publication: RemoteTrackPublication) {
    if (!publication.isDesired) return;
    const level = this.voicePriority.level;
    if (publication.source === Track.Source.ScreenShare || publication.source === Track.Source.Camera) {
      // Keep the full spatial layer and request fewer frames under pressure.
      publication.setVideoQuality(VideoQuality.HIGH);
      publication.setVideoFPS(this.receiveFps);
      // Explicitly watched screens should keep receiving video even while
      // the player is mounting or adaptive stream reports it as invisible.
      publication.setEnabled(true);
    } else if (publication.source === Track.Source.ScreenShareAudio) {
      publication.setEnabled(level === 'full');
    }
  }
  private updateVoicePriority(sampled: boolean) {
    const quality = this.media.localParticipant.connectionQuality;
    const saver = this.options.dataSaver?.() === true;
    const uplinkPoor = quality === ConnectionQuality.Lost || quality === ConnectionQuality.Poor;
    const prioritizeSpeech = speechTransferWaiting();
    reportMediaPressure('voice', Boolean(this.channelId && (uplinkPoor || this.speechLoss >= .035)));
    void this.limitOutgoingScreen(uplinkPoor || saver, sampled);
    const receiveLoss = Math.max(this.speechLoss, this.screenLoss);
    const pressure: ScreenPlayback = uplinkPoor || receiveLoss >= .035 || saver || prioritizeSpeech || this.screenStalled ? 'reduced' : 'full';
    if (this.screenStalled || this.screenLoss >= .18) this.lowBandwidthUntil = Date.now() + 30000;
    const previous = this.voicePriority.level;
    const next = this.voicePriority.observe(pressure, sampled);
    const fps = next === 'full' ? 0 : receivingScreenFps(receiveLoss,
      quality === ConnectionQuality.Lost ? .25 : uplinkPoor || saver || prioritizeSpeech ? .55 : 1);
    if (next === previous && fps === this.receiveFps && !sampled) return;
    this.receiveFps = fps;
    this.updateSubscriptions();
  }
  private async limitOutgoingScreen(poor: boolean, sampled: boolean) {
    if (!this.lease || this.outboundScreenBusy || this.updatingScreenQuality) return;
    const publication = this.media.localParticipant.getTrackPublication(Track.Source.ScreenShare);
    const sender = publication?.videoTrack?.sender, full = publication?.options?.screenShareEncoding;
    if (!sender || !full) return;
    const target = outgoingScreenShare(full.maxBitrate, this.availableScreenBits, poor);
    if (target < this.outgoingRatio) this.outgoingRatio = target;
    else if (sampled) this.outgoingRatio = Math.min(target, this.outgoingRatio + screenRatioStep);
    const encodingTarget = screenEncodingTarget(this.outgoingRatio, full.maxBitrate, full.maxFramerate ?? 30);
    const signature = JSON.stringify(encodingTarget);
    if (this.appliedScreenTarget === signature) return;
    this.outboundScreenBusy = true;
    try {
      const parameters = sender.getParameters();
      for (const encoding of parameters.encodings) {
        encoding.maxFramerate = encodingTarget.fps;
        encoding.maxBitrate = encodingTarget.bitrate;
        encoding.scaleResolutionDownBy = 1;
      }
      if (parameters.encodings.length) {
        await sender.setParameters(parameters);
        if (this.media.localParticipant.getTrackPublication(Track.Source.ScreenShare) === publication) this.appliedScreenTarget = signature;
      }
    } catch { /* The transport will try again on its next connection sample. */ }
    finally { this.outboundScreenBusy = false; }
  }
  private async sampleVoicePriority() {
    if (this.voiceStatsBusy || !this.channelId || this.media.state !== 'connected') return;
    this.voiceStatsBusy = true;
    const generation = this.generation;
    try {
      const microphones = [...this.media.remoteParticipants.values()]
        .filter(participant => !participant.identity.startsWith('dorham-music:'))
        .flatMap(participant => [...participant.audioTrackPublications.values()].filter(publication => publication.source === Track.Source.Microphone && !publication.isMuted));
      const video = this.media.localParticipant.getTrackPublication(Track.Source.ScreenShare)?.videoTrack;
      const screens = [...this.media.remoteParticipants.values()].flatMap(participant =>
        [...participant.videoTrackPublications.values()].filter(publication =>
          this.videoShare(participant.identity, publication.source) && publication.isDesired && !publication.isMuted));
      for (const publication of screens) {
        if (publication.track) continue;
        if (!this.videoRetries.has(publication)) this.videoRetries.set(publication, { at: Date.now() + 5000, delay: 4000 });
        else this.retryVideo(publication);
      }
      const [reports, outbound, inbound] = await Promise.all([Promise.all(microphones.map(async publication => ({
        sid: publication.trackSid,
        stats: await publication.track?.getRTCStatsReport().catch(() => undefined)
      }))), video?.getRTCStatsReport().catch(() => undefined), Promise.all(screens.map(async publication => ({
        sid: publication.trackSid,
        stats: await publication.track?.getRTCStatsReport().catch(() => undefined)
      })))]);
      if (generation !== this.generation || !this.channelId) return;
      const counters = new Map<string, { total: number; concealed: number }>();
      let fraction = 0;
      for (const { sid, stats } of reports) for (const item of stats?.values() ?? []) {
        if (item.type !== 'inbound-rtp' || item.kind !== 'audio') continue;
        const key = sid + ':' + item.id;
        const sample = { total: item.totalSamplesReceived ?? 0, concealed: item.concealedSamples ?? 0 };
        const previous = this.voiceCounters.get(key);
        counters.set(key, sample);
        if (previous && sample.total > previous.total && sample.concealed >= previous.concealed) {
          fraction = Math.max(fraction, (sample.concealed - previous.concealed) / (sample.total - previous.total));
        }
      }
      this.voiceCounters = counters;
      this.speechLoss = fraction;
      const packets = new Map<string, { received: number; lost: number; freezes: number }>();
      this.screenLoss = 0;
      this.screenStalled = screens.some(publication => publication.source === Track.Source.ScreenShare && publication.track?.streamState === Track.StreamState.Paused);
      for (const { sid, stats } of inbound) for (const item of stats?.values() ?? []) {
        if (item.type !== 'inbound-rtp' || item.kind !== 'video') continue;
        const key = sid + ':' + item.id;
        const current = { received: item.packetsReceived ?? 0, lost: item.packetsLost ?? 0, freezes: item.freezeCount ?? 0 };
        packets.set(key, current);
        const prior = this.screenPackets.get(key);
        if (!prior) continue;
        this.streamFreezes += Math.max(0, current.freezes - prior.freezes);
        const received = current.received - prior.received, lost = current.lost - prior.lost;
        if (received >= 0 && lost > 0) this.screenLoss = Math.max(this.screenLoss, lost / (received + lost));
      }
      this.screenPackets = packets;
      if (video === this.media.localParticipant.getTrackPublication(Track.Source.ScreenShare)?.videoTrack) {
        this.availableScreenBits = availableScreenBitrate(outbound);
      }
      this.updateVoicePriority(true);
    } finally { this.voiceStatsBusy = false; }
  }
  private resetVoicePriority() {
    clearInterval(this.voiceStatsTimer);
    this.voiceStatsTimer = undefined;
    this.voicePriority = new VoicePriority();
    this.lowBandwidthUntil = 0;
    this.speechLoss = 0;
    this.screenLoss = 0;
    this.screenStalled = false;
    this.screenPackets.clear();
    this.streamFreezes = 0;
    this.receiveFps = 0;
    this.resetOutgoingScreen();
    reportMediaPressure('voice', false);
    this.voiceCounters.clear();
  }
  private resetOutgoingScreen() {
    this.outgoingRatio = initialScreenRatio;
    this.appliedScreenTarget = undefined;
    this.availableScreenBits = undefined;
  }
  async subscribe(share: Share, enabled: boolean) { if (enabled) { this.resumePlayback(); this.hiddenScreens.delete(share.id); this.watchedShares.add(share.id); } else { this.hiddenScreens.add(share.id); this.watchedShares.delete(share.id); } this.updateSubscriptions(); this.applyVolumes(); if (!enabled) { this.deliveredScreens.delete(share.id); this.options.emit('screenRemoved', share.id); } }
  async getStats() {
    const track = this.media.localParticipant.getTrackPublication(Track.Source.ScreenShare)?.videoTrack;
    const outgoing = await track?.getRTCStatsReport().catch(() => undefined);
    const participants: Record<string, any> = {
      connectionQuality: {
        speechLoss: this.voiceCounters.size ? this.speechLoss : undefined,
        screenLoss: this.screenPackets.size ? this.screenLoss : undefined,
        streamFreezes: this.streamFreezes,
      },
      screenCapture: this.screenCaptureDetails, reports: outgoing ? Array.from(outgoing.values()).filter(row => row.type === "outbound-rtp") : [], audioProcessing: this.getAudioProcessing(), noiseRemoval: this.getNoiseRemoval() }; for (const p of this.media.remoteParticipants.values()) { const tracks = []; for (const t of p.trackPublications.values()) if (t.track) tracks.push(await t.track.getRTCStatsReport()); participants[p.identity] = { quality: p.connectionQuality, tracks }; } return participants; }
  async getConnectionQuality() { return { concealment: this.speechLoss, streamFreezes: this.streamFreezes }; }
  leave(notifyServer = true) {
    this.leaving ??= this.finishLeave(notifyServer).finally(() => { this.leaving = undefined; });
    return this.leaving;
  }
  private async finishLeave(notifyServer: boolean) {
    const ticket = this.recovery.cancel(), was = this.channelId;
    this.generation++;
    this.joining = false;
    this.channelId = null;
    clearTimeout(this.mediaDeadline);
    this.mediaDeadline = undefined;
    this.controlPaused = false;
    this.silenceInput();
    this.pendingStop = undefined;
    this.stopping = undefined;
    this.stateTask = null;
    this.epoch = '';
    clearInterval(this.heartbeat);
    clearInterval(this.meterTimer); this.reported.clear();
    for (const entry of this.meters.values()) entry.source.disconnect();
    this.meters.clear();
    this.heartbeatBusy = false;
    const notify = notifyServer && was && this.options.socket.connected ? ack(this.options.socket, 'voice:leave', ticket ?? {}).catch(() => {}) : undefined;
    await this.stopShare().catch(() => {});
    await this.microphoneTask?.catch(() => {});
    await this.media.disconnect();
    await this.inputGain.destroy();
    this.localAudioTrack = null;
    this.localAudioStream = null;
    this.appliedMicrophone = undefined;
    this.deliveredScreens.clear();
    this.watchedShares.clear();
    this.resetVoicePriority();
    this.hiddenScreens.clear();
    this.streamVolumes.clear();
    for (const element of this.elements.values()) element.remove();
    this.elements.clear();
    this.room = null;
    this.listenOnly = false;
    this.options.emit('listenOnly', false);
    this.options.emit('room', null);
    await notify;
  }
  async destroy() { await this.leave(); this.recovery.destroy(); if (this.playbackContext.state !== 'closed') await this.playbackContext.close(); this.options.socket.off('voice:move', this.onMoved); this.options.socket.off('voice:room', this.onRoom); this.options.socket.off('voice:removed', this.onRemoved); this.options.socket.off('connect', this.onConnect); this.options.socket.off('disconnect', this.onDisconnect); }
}
