import { Capacitor, registerPlugin } from '@capacitor/core';
import { useEffect, useRef } from 'react';
import type { Socket } from 'socket.io-client';
import type { VoiceRoom } from '@dorham/contracts';
import type { VoiceTts, VoiceTtsProgress } from '../../../packages/contracts/src/tts';
import { acceptTtsProgress, clearTtsProgress } from './TtsProgress';
import { speechAudio } from './api';
import { mediaCongested } from '../../../packages/media/src/network-pressure';
import { storageSettings } from './offline-storage';
import { readAudioChoices } from './audio-choices';
import { currentLanguage, t } from './i18n';
import { onDemandDesktopAudio } from './notifications';
import loadingEnglish from '../../../assets/tts-loading/tts-loading-en.wav?url';
import loadingPersian from '../../../assets/tts-loading/tts-loading-fa.wav?url';
declare const __APP_VERSION__: string;
interface DorhamMediaSpeechPlugin {
  stopSpeech(): Promise<void>;
  playSpeech(options: { wav: string; channelId: string; epoch?: string; volume: number }): Promise<void>;
}
const nativeSpeech = registerPlugin<DorhamMediaSpeechPlugin>('DorhamMedia');
const androidSpeech = Capacitor.getPlatform() === 'android';
type Playback = VoiceTts & { voiceEpoch?: string; loadingLanguage?: 'en' | 'fa' };
export function useVoiceTts(socket: React.RefObject<Socket | null>, room: VoiceRoom | null, blocked: boolean, enabled: boolean, userId: string | undefined, notice: (text: string) => void) {
  const voiceEpoch = room?.members.find(member => member.user.id === userId)?.epoch;
  const current = useRef({ room, voiceEpoch, blocked, enabled, notice }); current.current = { room, voiceEpoch, blocked, enabled, notice };
  const stop = useRef<() => void>(() => {});
  useEffect(() => { if (!room || blocked || !enabled) stop.current(); }, [room?.channelId, blocked, enabled]);
  useEffect(() => () => stop.current(), [room?.channelId, voiceEpoch]);
  useEffect(() => {
    if (!userId) return;
    const onDemand = onDemandDesktopAudio();
    let context: AudioContext | undefined, source: AudioBufferSourceNode | undefined, processing = false, disposed = false, generation = 0;
    let transfer: AbortController | undefined, loadingTransfer: AbortController | undefined;
    const queue: Playback[] = [], seen = new Set<string>();
    const allowed = (event: VoiceTts) => !disposed && current.current.enabled && !current.current.blocked && current.current.room?.channelId === event.channelId && event.expiresAt > Date.now();
    stop.current = () => {
      if (androidSpeech) void nativeSpeech.stopSpeech().catch(() => {});
      generation++;
      queue.length = 0;
      transfer?.abort();
      source?.stop();
      source = undefined;
      if (onDemand && context) {
        void context.close().catch(() => {});
        context = undefined;
      }
      clearTtsProgress();
    };
    async function pump() {
      if (processing || !queue.length || (!androidSpeech && context?.state !== 'running')) return;
      processing = true; const event = queue.shift()!, epoch = generation;
      const mayPlay = () => allowed(event) && epoch === generation && current.current.voiceEpoch === event.voiceEpoch;
      const controller = new AbortController();
      transfer = controller;
      try {
        if (!mayPlay() || (event.loadingLanguage && (mediaCongested() || storageSettings().dataSaver))) return;
        let audio: ArrayBuffer;
        if (event.loadingLanguage) {
          loadingTransfer = controller;
          const asset = event.loadingLanguage === 'fa' ? loadingPersian : loadingEnglish;
          const response = await fetch(`${asset}?v=${__APP_VERSION__}`, { priority: 'low', signal: AbortSignal.any([controller.signal, AbortSignal.timeout(10000)]) });
          if (!response.ok) throw Error('Loading announcement is unavailable.');
          audio = await response.arrayBuffer();
          loadingTransfer = undefined;
        } else audio = await speechAudio(event.id, event.expiresAt, controller.signal);
        if (!mayPlay()) return;
        if (androidSpeech) {
          const bytes = new Uint8Array(audio); let binary = ''; for (let offset = 0; offset < bytes.length; offset += 8192) binary += String.fromCharCode(...bytes.subarray(offset, offset + 8192));
          await nativeSpeech.playSpeech({ wav: btoa(binary), channelId: event.channelId, epoch: event.voiceEpoch, volume: Math.min(1, (readAudioChoices(userId!).levels[event.userId] ?? 100) / 100) }); return;
        }
        const buffer = await context!.decodeAudioData(audio);
        if (!mayPlay()) return;
        const gain = context!.createGain(), choices = readAudioChoices(userId!);
        const routed = context as AudioContext & { setSinkId?: (id: string) => Promise<void> };
        if (routed.setSinkId) await routed.setSinkId(choices.output || '').catch(() => {});
        if (!mayPlay()) { gain.disconnect(); return; }
        gain.gain.value = Math.min(2, (choices.levels[event.userId] ?? 100) / 100);
        const playing = context!.createBufferSource(); source = playing; playing.buffer = buffer; playing.connect(gain).connect(context!.destination);
        await new Promise<void>(resolve => { playing.onended = () => { playing.disconnect(); gain.disconnect(); resolve(); }; playing.start(); });
        if (source === playing) source = undefined;
      } catch { /* Expired or no longer authorized audio is discarded. */ }
      finally { transfer = loadingTransfer = undefined; processing = false; if (!disposed) void pump(); }
    }
    const unlock = () => {
      if (androidSpeech) { void pump(); return; }
      if (onDemand && !queue.length) return;
      try { context ||= new AudioContext(); if (context.state === 'suspended') void context.resume().then(pump).catch(() => {}); else void pump(); } catch { /* no playback device */ }
    };
    const enqueue = (event: VoiceTts, loading = false) => {
      const key = `${loading ? 'loading' : 'speech'}:${event?.id}`;
      if (!event || !allowed(event) || seen.has(key)) return;
      if (seen.size > 128) seen.clear(); seen.add(key);
      if (!loading) {
        loadingTransfer?.abort();
        const announcement = queue.findIndex(item => item.loadingLanguage && item.id === (event.messageId || event.id));
        if (announcement !== -1) queue.splice(announcement, 1);
      }
      if (queue.length < 12) queue.push({ ...event, voiceEpoch: current.current.voiceEpoch, loadingLanguage: loading ? currentLanguage() === 'fa-IR' ? 'fa' : 'en' : undefined });
      if (loading) current.current.notice(t('TTS is loading…'));
      unlock();
      if (!androidSpeech && context?.state !== 'running') current.current.notice('Click anywhere to enable voice TTS playback.');
    };
    const receive = (event: VoiceTts) => { if (event) clearTtsProgress(event.messageId || event.id); enqueue(event); }, loading = (event: VoiceTts) => enqueue(event, true);
    const progress = (event: VoiceTtsProgress) => { if (event && allowed(event)) acceptTtsProgress(event); };
    const notification = (event: { text: string }) => current.current.notice(t(event.text));
    const instance = socket.current;
    instance?.on('voice:tts', receive); instance?.on('voice:tts-loading', loading); instance?.on('voice:tts-notice', notification); instance?.on('voice:tts-progress', progress);
    window.addEventListener('pointerdown', unlock); window.addEventListener('keydown', unlock);
    return () => { disposed = true; stop.current(); instance?.off('voice:tts', receive); instance?.off('voice:tts-loading', loading); instance?.off('voice:tts-notice', notification); instance?.off('voice:tts-progress', progress); window.removeEventListener('pointerdown', unlock); window.removeEventListener('keydown', unlock); void context?.close(); };
  }, [userId]);
}
