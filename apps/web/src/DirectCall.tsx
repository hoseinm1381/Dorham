import { readBoostNoise, boostNoiseChanged, readMicrophoneGain, microphoneGainChanged } from './microphone-preferences';
import { readVoiceClarity, voiceClarityChanged } from './voice-clarity-preferences';
import { readNoiseRemoval, noiseRemovalChanged } from './noise-removal-preferences';
import { readAudioProcessingPreferences } from './AudioProcessingControls';
import { browserAudioProcessing, type AudioProcessing } from '../../../packages/media/src/audio-processing';
import type { MicrophoneGain } from '../../../packages/media/src/microphone-gain';
import { useEffect, useRef, useState } from 'react';
import type { LocalAudioTrack, Room } from 'livekit-client';
import type { Socket } from 'socket.io-client';
import { ack } from '../../../packages/media/src/signaling';
import { reportMediaPressure } from '../../../packages/media/src/network-pressure';
import { readAudioChoices } from './audio-choices';
import { playCue } from './notifications';
import { t } from './i18n';
import { microphoneBlock, type MicrophoneBlock } from '../../../packages/media/src/microphone-access';
import { MicrophoneHelpButton, microphoneReason } from './MicrophoneHelp';

type Call = { id: string; conversationId: string; phase: 'incoming' | 'outgoing' | 'active' | 'ended'; peerName: string; resumeToken?: string };
const terminal = new Set(['CALL_ENDED', 'CALL_UNAVAILABLE', 'DM_BLOCKED', 'UNAUTHENTICATED', 'FORBIDDEN', 'VALIDATION']);

export function useDirectCall(error: (value: unknown) => void, inputMuted: () => boolean) {
  const [call, setCall] = useState<Call | null>(null);
  const [recovering, setRecovering] = useState(false);
  const [mediaReconnecting, setMediaReconnecting] = useState(false);
  const suspended = useRef(false);
  const cancelRecovery = useRef(() => {});
  const pendingEnd = useRef<{ id: string; resumeToken: string } | null>(null);
  const [ready, setReady] = useState(false), [micBlock, setMicBlock] = useState<MicrophoneBlock>(), [audioBlocked, setAudioBlocked] = useState(false);
  const current = useRef<Call | null>(null), room = useRef<Room | null>(null), microphone = useRef<LocalAudioTrack | null>(null);
  const quiet = useRef(false);
  const testing = useRef(false);
  const processor = useRef<MicrophoneGain | null>(null);
  const inputState = useRef(inputMuted);
  inputState.current = inputMuted;
  const muted = useRef(false), audioElements = useRef(new Set<HTMLMediaElement>());
  const onError = useRef(error);
  onError.current = error;

  const disposeAudio = useRef<() => void>(() => {});
  function applyOutput() {
    room.current?.remoteParticipants.forEach(peer => peer.setVolume(quiet.current || testing.current ? 0 : 1));
  }
  async function applyInput() {
    const silent = muted.current || testing.current || suspended.current;
    processor.current?.setEnabled(!silent);
    const track = microphone.current;
    if (track) await (silent ? track.mute() : track.unmute());
  }
  function clear() {
    cancelRecovery.current();
    current.current = null; quiet.current = false;
    setCall(null);
    releaseMedia();
  }
  function releaseMedia() {
    disposeAudio.current(); disposeAudio.current = () => {};
    reportMediaPressure('call', false);
    setMediaReconnecting(false);
    setReady(false);
    setMicBlock(undefined);
    setAudioBlocked(false);
    microphone.current?.stop();
    microphone.current = null;
    const previous = room.current;
    room.current = null;
    void previous?.disconnect().catch(() => {});
    for (const audio of audioElements.current) {
      audio.srcObject = null;
      audio.remove();
    }
    audioElements.current.clear();
  }

  async function finish(socket: Socket, id: string) {
    if (current.current?.id !== id) return;
    const { resumeToken } = current.current;
    clear();
    if (socket.connected) await ack(socket, 'dm:call', { action: 'end', id, resumeToken });
    else if (resumeToken) pendingEnd.current = { id, resumeToken };
  }

  async function join(socket: Socket, userId: string, next: Call, valid: () => boolean, recover: () => void) {
    const [{ Room, RoomEvent, DisconnectReason, ConnectionQuality, Track, createLocalAudioTrack }, { MicrophoneGain }] =
      await Promise.all([
        import('livekit-client'),
        import('../../../packages/media/src/microphone-gain'),
      ]);
    if (!valid()) return;
    const credentials = await ack<{ url: string; token: string }>(socket, 'dm:call', { action: 'credentials', id: next.id });
    if (!valid()) return;
    const choices = readAudioChoices(userId);
    disposeAudio.current();
    const context = new AudioContext({ sampleRate: 48000 });
    const gate = new MicrophoneGain(readMicrophoneGain());
    processor.current = gate;
    gate.setEnabled(!muted.current && !testing.current && !suspended.current);
    const updateGate = () => {
      const noise = readBoostNoise();
      gate.setNoiseFilter(noise.enabled, noise.threshold, noise.activationDb);
    };
    const gainChanged = (event: Event) => gate.setGain((event as CustomEvent<number>).detail);
    const clarityChanged = () => gate.setClarity(readVoiceClarity());
    const noiseChanged = () => { void gate.setNoiseRemoval(readNoiseRemoval()).catch(onError.current); };
    updateGate();
    clarityChanged();
    noiseChanged();
    window.addEventListener(boostNoiseChanged, updateGate);
    window.addEventListener(microphoneGainChanged, gainChanged);
    window.addEventListener(voiceClarityChanged, clarityChanged);
    window.addEventListener(noiseRemovalChanged, noiseChanged);
    disposeAudio.current = () => {
      processor.current = null;
      window.removeEventListener(boostNoiseChanged, updateGate);
      window.removeEventListener(microphoneGainChanged, gainChanged);
      window.removeEventListener(voiceClarityChanged, clarityChanged);
      window.removeEventListener(noiseRemovalChanged, noiseChanged);
      void gate.destroy(); void context.close().catch(() => {});
    };
    const connection = new Room({ webAudioMix: { audioContext: context }, audioOutput: { deviceId: choices.output || 'default' }, publishDefaults: { audioPreset: { maxBitrate: 24000 }, dtx: true, forceStereo: false } });
    room.current = connection;
    connection.on(RoomEvent.ConnectionQualityChanged, quality => { if (room.current === connection) reportMediaPressure('call', quality === ConnectionQuality.Poor || quality === ConnectionQuality.Lost); });
    connection.on(RoomEvent.TrackSubscribed, (track, _publication, peer) => {
      if (room.current !== connection || track.kind !== Track.Kind.Audio) return;
      const audio = track.attach();
      if (quiet.current || testing.current) peer.setVolume(0);
      audioElements.current.add(audio);
      document.body.append(audio);
    });
    connection.on(RoomEvent.TrackUnsubscribed, track => {
      for (const audio of track.detach()) { audio.remove(); audioElements.current.delete(audio); }
    });
    connection.on(RoomEvent.AudioPlaybackStatusChanged, () => {
      if (room.current === connection) setAudioBlocked(!connection.canPlaybackAudio);
    });
    connection.on(RoomEvent.Reconnecting, () => {
      if (room.current === connection) setMediaReconnecting(true);
    });
    connection.on(RoomEvent.Reconnected, () => {
      if (room.current === connection) setMediaReconnecting(false);
    });
    connection.on(RoomEvent.Disconnected, reason => {
      if (room.current !== connection) return;
      if (next.resumeToken && (reason == null || [
        DisconnectReason.UNKNOWN_REASON, DisconnectReason.SERVER_SHUTDOWN, DisconnectReason.STATE_MISMATCH,
        DisconnectReason.JOIN_FAILURE, DisconnectReason.MIGRATION, DisconnectReason.SIGNAL_CLOSE,
        DisconnectReason.CONNECTION_TIMEOUT, DisconnectReason.MEDIA_FAILURE,
      ].includes(reason))) {
        releaseMedia();
        recover();
      } else void finish(socket, next.id).catch(onError.current);
    });
    try { await connection.connect(credentials.url, credentials.token); }
    catch (error) {
      if (room.current === connection) releaseMedia();
      throw error;
    }
    if (room.current !== connection) { await connection.disconnect(); return; }
    let track: LocalAudioTrack | undefined;
    try {
      track = await createLocalAudioTrack({ deviceId: choices.input || 'default', ...readAudioProcessingPreferences() });
      if (room.current !== connection) { track.stop(); return; }
      await track.setAudioContext(context);
      await track.setProcessor(gate);
      if (room.current !== connection) { track.stop(); return; }
      microphone.current = track;
      await applyInput();
      if (room.current === connection) await connection.localParticipant.publishTrack(track, { source: Track.Source.Microphone });
    } catch (e) {
      track?.stop();
      if (room.current === connection) {
        microphone.current = null;
        const reason = microphoneBlock(e);
        setMicBlock(reason || 'unknown');
        if (!reason) onError.current(e);
      }
    } finally {
      if (room.current === connection) setReady(true);
    }
  }

  function attach(socket: Socket, userId: string) {
    testing.current = false;
    let revision = 0, retries = 0, until = 0;
    let deadline: ReturnType<typeof setTimeout> | undefined, retry: ReturnType<typeof setTimeout> | undefined;
    cancelRecovery.current = () => {
      revision++;
      clearTimeout(deadline);
      clearTimeout(retry);
      until = retries = 0;
      suspended.current = false;
      setRecovering(false);
    };
    const fail = (next: Call, error: unknown) => {
      if (current.current !== next) return;
      void finish(socket, next.id).catch(onError.current);
      onError.current(error);
    };
    const resume = async () => {
      const next = current.current;
      if (!next?.resumeToken || !until || !socket.connected) return;
      if (Date.now() >= until) return fail(next, new Error('Voice disconnected. Rejoin to reconnect.'));
      const attempt = ++revision;
      const valid = () => revision === attempt && current.current === next;
      try {
        const restored = await ack<Call>(socket, 'dm:call', { action: 'resume', id: next.id, resumeToken: next.resumeToken });
        if (!valid()) return;
        if (restored?.id !== next.id || restored.phase !== 'active') throw new Error('Invalid call response.');
        if (!room.current) await join(socket, userId, next, valid, recover);
        if (!valid()) return;
        // A background tab may deliver a late ACK before its overdue timer.
        if (Date.now() >= until) return fail(next, new Error('Voice disconnected. Rejoin to reconnect.'));
        cancelRecovery.current();
        void applyInput().catch(onError.current);
      } catch (error) {
        if (!valid()) return;
        if (terminal.has((error as {code?: string})?.code ?? '')) return fail(next, error);
        retry = setTimeout(resume, Math.min(4000, 500 * 2 ** retries++));
      }
    };
    function recover() {
      const next = current.current;
      if (next?.phase !== 'active' || !next.resumeToken) return clear();
      revision++;
      clearTimeout(retry);
      if (!until) {
        suspended.current = true;
        setRecovering(true);
        void applyInput().catch(onError.current);
        until = Date.now() + 30000;
        deadline = setTimeout(() => fail(next, new Error('Voice disconnected. Rejoin to reconnect.')), 30000);
      }
      if (socket.connected) retry = setTimeout(resume, Math.min(4000, 500 * 2 ** retries++));
    }
    const disconnected = (reason: string) => {
      if (reason === 'io client disconnect' || reason === 'io server disconnect') clear();
      else recover();
    };
    const connected = () => {
      const end = pendingEnd.current;
      pendingEnd.current = null;
      if (end) void ack(socket, 'dm:call', { action: 'end', ...end }).catch(onError.current);
      clearTimeout(retry);
      void resume();
    };
    const state = (next: Call) => {
      if (next.phase === 'ended') {
        if (current.current?.id === next.id) clear();
        return;
      }
      if (next.phase === 'active') {
        if (current.current?.id !== next.id || current.current.phase === 'active') return;
        muted.current = inputState.current();
        current.current = next;
        setCall(next);
        const attempt = ++revision;
        const valid = () => revision === attempt && current.current === next;
        void join(socket, userId, next, valid, recover).catch(e => {
          if (!valid()) return;
          if (next.resumeToken && !terminal.has(e?.code)) recover();
          else fail(next, e);
        });
        return;
      }
      if (current.current) return;
      current.current = next;
      setCall(next);
      if (next.phase === 'incoming') playCue('message');
    };
    socket.on('dm:call-state', state);
    socket.on('disconnect', disconnected);
    socket.on('connect', connected);
    return () => {
      socket.off('dm:call-state', state);
      socket.off('disconnect', disconnected);
      socket.off('connect', connected);
      pendingEnd.current = null;
      clear();
    };
  }

  useEffect(() => () => clear(), []);

  return {
    call, ready, micBlock, audioBlocked, attach, reconnecting: recovering || mediaReconnecting,
    setDeafened: async (value: boolean) => { quiet.current = value; applyOutput(); },
    setTesting: async (value: boolean) => {
      if (testing.current === value) return;
      testing.current = value;
      applyOutput();
      await applyInput();
    },
    setDevice: async (id: string) => { await room.current?.switchActiveDevice('audioinput', id || 'default'); },
    setOutputDevice: async (id: string) => { await room.current?.switchActiveDevice('audiooutput', id || 'default'); },
    getLocalAudioStream: () => microphone.current ? new MediaStream([microphone.current.mediaStreamTrack]) : null,
    setAudioProcessing: async (value: AudioProcessing) => { await microphone.current?.applyConstraints(value); },
    getAudioProcessing: () => browserAudioProcessing(readAudioProcessingPreferences(), microphone.current?.mediaStreamTrack, undefined, microphone.current?.getSourceTrackSettings()),
    getNoiseRemoval: () => processor.current?.getNoiseRemoval() ?? { requested: readNoiseRemoval(), active: 'standard' as const, status: 'inactive' as const },
    isActive: () => current.current?.phase === 'active',
    setMuted: async (value: boolean) => {
      muted.current = value;
      const track = microphone.current;
      if (!track) return;
      try { await applyInput(); }
      catch (error) {
        const reason = microphoneBlock(error);
        if (value || !reason) throw error;
        if (track === microphone.current) setMicBlock(reason);
      }
    },
    start: (socket: Socket, conversationId: string) => ack(socket, 'dm:call', { action: 'start', conversationId, recoverable: true }),
    accept: (socket: Socket, id: string) => ack(socket, 'dm:call', { action: 'accept', id, recoverable: true }),
    finish,
    enableAudio: () => room.current?.startAudio().catch(onError.current),
  };
}

export function DirectCallBanner({ direct, socket, muted, toggle, run, microphoneHelp }: {
  direct: ReturnType<typeof useDirectCall>; socket: Socket | null; muted: boolean; toggle: () => void;
  run: (action: () => Promise<unknown>) => Promise<void>;
  microphoneHelp: () => void;
}) {
  const { call, ready, micBlock, audioBlocked } = direct;
  if (!call || !socket) return null;
  const text = call.phase === 'incoming' ? 'Incoming call from {name}' : call.phase === 'outgoing' ? 'Calling {name}…' : ready ? 'In a call with {name}' : 'Connecting to {name}…';
  return <div className="invite-voice-landing" role="status">
    <span>{direct.reconnecting ? t('Reconnecting voice…') : t(text, { name: call.peerName })}</span>
    {call.phase === 'incoming' && <button type="button" className="primary" onClick={() => void run(() => direct.accept(socket, call.id))}>{t('Answer')}</button>}
    {call.phase === 'active' && <><button type="button" className="secondary" disabled={Boolean(micBlock)} onClick={toggle}>{micBlock ? microphoneReason(micBlock) : t(muted ? 'Unmute microphone' : 'Mute microphone')}</button>
      {micBlock && <MicrophoneHelpButton open={microphoneHelp}/>}</>}
    {audioBlocked && <button type="button" className="secondary" onClick={direct.enableAudio}>{t('Enable call audio')}</button>}
    <button type="button" className="danger-button" onClick={() => void run(() => direct.finish(socket, call.id))}>{t(call.phase === 'incoming' ? 'Decline' : call.phase === 'outgoing' ? 'Cancel call' : 'End call')}</button>
  </div>;
}
