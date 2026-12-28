import { readBoostNoise, boostNoiseChanged } from './microphone-preferences';
import { useEffect, useRef, useState } from 'react';
import type { LocalAudioTrack, Room } from 'livekit-client';
import type { Socket } from 'socket.io-client';
import { ack } from '../../../packages/media/src/signaling';
import { reportMediaPressure } from '../../../packages/media/src/network-pressure';
import { readAudioChoices } from './audio-choices';
import { readVoiceInput } from './VoiceInput';
import { playCue } from './notifications';
import { t } from './i18n';
import { microphoneBlock, type MicrophoneBlock } from '../../../packages/media/src/microphone-access';
import { MicrophoneHelpButton, microphoneReason } from './MicrophoneHelp';

type Call = { id: string; conversationId: string; phase: 'incoming' | 'outgoing' | 'active' | 'ended'; peerName: string };

export function useDirectCall(error: (value: unknown) => void) {
  const [call, setCall] = useState<Call | null>(null);
  const [ready, setReady] = useState(false), [micBlock, setMicBlock] = useState<MicrophoneBlock>(), [audioBlocked, setAudioBlocked] = useState(false);
  const current = useRef<Call | null>(null), room = useRef<Room | null>(null), microphone = useRef<LocalAudioTrack | null>(null);
  const quiet = useRef(false);
  const muted = useRef(false), audioElements = useRef(new Set<HTMLMediaElement>());
  const onError = useRef(error);
  onError.current = error;

  const disposeAudio = useRef<() => void>(() => {});
  function clear() {
    disposeAudio.current(); disposeAudio.current = () => {};
    reportMediaPressure('call', false);
    current.current = null; quiet.current = false;
    setCall(null);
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
    if (current.current?.id === id) clear();
    if (socket.connected) await ack(socket, 'dm:call', { action: 'end', id });
  }

  async function join(socket: Socket, userId: string, next: Call) {
    const [{ Room, RoomEvent, ConnectionQuality, Track, createLocalAudioTrack }, { MicrophoneGain }] =
      await Promise.all([
        import('livekit-client'),
        import('../../../packages/media/src/microphone-gain'),
      ]);
    if (current.current?.id !== next.id) return;
    const credentials = await ack<{ url: string; token: string }>(socket, 'dm:call', { action: 'credentials', id: next.id });
    if (current.current?.id !== next.id) return;
    const choices = readAudioChoices(userId);
    disposeAudio.current();
    const context = new AudioContext({ sampleRate: 48000 });
    const gate = new MicrophoneGain();
    const updateGate = () => gate.setNoiseFilter(false, -70, readBoostNoise().activationDb);
    updateGate();
    window.addEventListener(boostNoiseChanged, updateGate);
    disposeAudio.current = () => {
      window.removeEventListener(boostNoiseChanged, updateGate);
      void gate.destroy(); void context.close().catch(() => {});
    };
    const connection = new Room({ webAudioMix: { audioContext: context }, audioOutput: { deviceId: choices.output || 'default' }, publishDefaults: { audioPreset: { maxBitrate: 24000 }, dtx: true, forceStereo: false } });
    room.current = connection;
    connection.on(RoomEvent.ConnectionQualityChanged, quality => { if (room.current === connection) reportMediaPressure('call', quality === ConnectionQuality.Poor || quality === ConnectionQuality.Lost); });
    connection.on(RoomEvent.TrackSubscribed, (track, _publication, peer) => {
      if (room.current !== connection || track.kind !== Track.Kind.Audio) return;
      const audio = track.attach();
      if (quiet.current) peer.setVolume(0);
      audioElements.current.add(audio);
      document.body.append(audio);
    });
    connection.on(RoomEvent.TrackUnsubscribed, track => {
      for (const audio of track.detach()) { audio.remove(); audioElements.current.delete(audio); }
    });
    connection.on(RoomEvent.AudioPlaybackStatusChanged, () => {
      if (room.current === connection) setAudioBlocked(!connection.canPlaybackAudio);
    });
    connection.on(RoomEvent.Disconnected, () => {
      if (room.current === connection) void finish(socket, next.id).catch(onError.current);
    });
    await connection.connect(credentials.url, credentials.token);
    if (room.current !== connection) { await connection.disconnect(); return; }
    setReady(true);
    let track: LocalAudioTrack | undefined;
    try {
      track = await createLocalAudioTrack({ deviceId: choices.input || 'default', echoCancellation: true, noiseSuppression: true });
      if (room.current !== connection) { track.stop(); return; }
      await track.setAudioContext(context);
      await track.setProcessor(gate);
      if (room.current !== connection) { track.stop(); return; }
      microphone.current = track;
      if (muted.current) await track.mute();
      if (room.current === connection) await connection.localParticipant.publishTrack(track, { source: Track.Source.Microphone });
    } catch (e) {
      track?.stop();
      if (room.current === connection) {
        microphone.current = null;
        const reason = microphoneBlock(e);
        setMicBlock(reason || 'unknown');
        if (!reason) onError.current(e);
      }
    }
  }

  function attach(socket: Socket, userId: string) {
    const state = (next: Call) => {
      if (next.phase === 'ended') {
        if (current.current?.id === next.id) clear();
        return;
      }
      if (next.phase === 'active') {
        if (current.current?.id !== next.id || current.current.phase === 'active') return;
        muted.current = readVoiceInput().mode !== 'open';
        current.current = next;
        setCall(next);
        void join(socket, userId, next).catch(e => {
          if (current.current?.id !== next.id) return;
          void finish(socket, next.id).catch(onError.current);
          onError.current(e);
        });
        return;
      }
      if (current.current) return;
      current.current = next;
      setCall(next);
      if (next.phase === 'incoming') playCue('message');
    };
    socket.on('dm:call-state', state);
    socket.on('disconnect', clear);
    return () => { socket.off('dm:call-state', state); socket.off('disconnect', clear); clear(); };
  }

  useEffect(() => () => clear(), []);

  return {
    call, ready, micBlock, audioBlocked, attach,
    setDeafened: async (value: boolean) => { quiet.current = value; room.current?.remoteParticipants.forEach(peer => peer.setVolume(value ? 0 : 1)); },
    isActive: () => current.current?.phase === 'active',
    setMuted: async (value: boolean) => {
      muted.current = value;
      const track = microphone.current;
      if (!track) return;
      try { await (value ? track.mute() : track.unmute()); }
      catch (error) {
        const reason = microphoneBlock(error);
        if (value || !reason) throw error;
        if (track === microphone.current) setMicBlock(reason);
      }
    },
    start: (socket: Socket, conversationId: string) => ack(socket, 'dm:call', { action: 'start', conversationId }),
    accept: (socket: Socket, id: string) => ack(socket, 'dm:call', { action: 'accept', id }),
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
    <span>{t(text, { name: call.peerName })}</span>
    {call.phase === 'incoming' && <button type="button" className="primary" onClick={() => void run(() => direct.accept(socket, call.id))}>{t('Answer')}</button>}
    {call.phase === 'active' && <><button type="button" className="secondary" disabled={Boolean(micBlock)} onClick={toggle}>{micBlock ? microphoneReason(micBlock) : t(muted ? 'Unmute microphone' : 'Mute microphone')}</button>
      {micBlock && <MicrophoneHelpButton open={microphoneHelp}/>}</>}
    {audioBlocked && <button type="button" className="secondary" onClick={direct.enableAudio}>{t('Enable call audio')}</button>}
    <button type="button" className="danger-button" onClick={() => void run(() => direct.finish(socket, call.id))}>{t(call.phase === 'incoming' ? 'Decline' : call.phase === 'outgoing' ? 'Cancel call' : 'End call')}</button>
  </div>;
}
