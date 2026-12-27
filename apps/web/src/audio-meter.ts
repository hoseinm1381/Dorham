import { useEffect, useState } from 'react';
import type { MediaTransport } from '@dorham/media';

export const METER_SILENCE_DB = -76;
export const METER_MAX_DB = -10;
export const METER_INTERVAL_MS = 65;

export interface MeterAudioNodeLike {
  connect?(destination: unknown): void;
  disconnect?(): void;
}

export interface MeterAnalyserLike extends MeterAudioNodeLike {
  fftSize: number;
  getFloatTimeDomainData(array: Float32Array<ArrayBuffer>): void;
}

export interface MeterAudioContextLike {
  createMediaStreamSource(stream: MediaStream): MeterAudioNodeLike;
  createAnalyser(): MeterAnalyserLike;
  close(): Promise<void>;
}

export interface MicrophoneMeterOptions {
  intervalMs?: number;
  createAudioContext?: () => MeterAudioContextLike;
}

export interface MicrophoneMeterController {
  sample(): void;
  stop(): void;
}

function getLiveAudioTrack(stream: MediaStream | null | undefined): MediaStreamTrack | null {
  if (!stream) return null;
  const tracks = stream.getAudioTracks();
  for (let i = 0; i < tracks.length; i++) {
    const track = tracks[i];
    if (track && track.readyState !== 'ended') return track;
  }
  return null;
}

/**
 * Tracks live microphone level in dB while stabilizing Web Audio resources by
 * underlying MediaStreamTrack identity rather than MediaStream wrapper identity.
 * Never stops externally owned MediaStreamTracks.
 */
export function createMicrophoneMeter(
  transport: Pick<MediaTransport, 'getLocalAudioStream'> | null,
  onDb: (db: number) => void,
  options: MicrophoneMeterOptions = {},
): MicrophoneMeterController {
  const intervalMs = options.intervalMs ?? METER_INTERVAL_MS;
  const makeContext = options.createAudioContext ?? (() => new AudioContext() as unknown as MeterAudioContextLike);

  let stopped = false;
  let activeTrack: MediaStreamTrack | null = null;
  let activeTrackId = '';
  let ctx: MeterAudioContextLike | null = null;
  let source: MeterAudioNodeLike | null = null;
  let analyser: MeterAnalyserLike | null = null;
  let buf: Float32Array<ArrayBuffer> | null = null;
  let lastDb = METER_SILENCE_DB;

  const emitDb = (db: number) => {
    if (stopped || db === lastDb) return;
    lastDb = db;
    onDb(db);
  };

  const handleTrackEnded = () => {
    teardownAudio();
    emitDb(METER_SILENCE_DB);
  };

  const teardownAudio = () => {
    if (activeTrack) {
      activeTrack.removeEventListener?.('ended', handleTrackEnded);
      activeTrack = null;
      activeTrackId = '';
    }
    try { source?.disconnect?.(); } catch { /* Already disconnected. */ }
    try { analyser?.disconnect?.(); } catch { /* Already disconnected. */ }
    source = null;
    analyser = null;
    buf = null;
    if (ctx) {
      const closing = ctx;
      ctx = null;
      void closing.close().catch(() => {});
    }
  };

  const attachTrack = (stream: MediaStream, track: MediaStreamTrack) => {
    teardownAudio();
    try {
      const nextCtx = makeContext();
      const nextSource = nextCtx.createMediaStreamSource(stream);
      const nextAnalyser = nextCtx.createAnalyser();
      nextAnalyser.fftSize = 512;
      nextSource.connect?.(nextAnalyser);
      activeTrack = track;
      activeTrackId = track.id;
      ctx = nextCtx;
      source = nextSource;
      analyser = nextAnalyser;
      buf = new Float32Array(new ArrayBuffer(nextAnalyser.fftSize * Float32Array.BYTES_PER_ELEMENT));
      track.addEventListener?.('ended', handleTrackEnded, { once: true });
    } catch {
      teardownAudio();
    }
  };

  const sample = () => {
    if (stopped) return;
    const stream = transport?.getLocalAudioStream?.() ?? null;
    const track = getLiveAudioTrack(stream);
    if (!stream || !track) {
      if (activeTrack || ctx) teardownAudio();
      emitDb(METER_SILENCE_DB);
      return;
    }
    if (track !== activeTrack || track.id !== activeTrackId || !analyser || !buf) {
      attachTrack(stream, track);
    }
    if (!analyser || !buf) {
      emitDb(METER_SILENCE_DB);
      return;
    }
    analyser.getFloatTimeDomainData(buf);
    let sum = 0;
    for (let i = 0; i < buf.length; i++) sum += buf[i] * buf[i];
    const rms = Math.sqrt(sum / buf.length);
    const db = rms > 1e-5 ? Math.max(METER_SILENCE_DB, Math.min(METER_MAX_DB, Math.round(20 * Math.log10(rms)))) : METER_SILENCE_DB;
    emitDb(db);
  };

  sample();
  const timer = transport ? setInterval(sample, intervalMs) : undefined;

  return {
    sample,
    stop() {
      if (stopped) return;
      stopped = true;
      if (timer !== undefined) clearInterval(timer);
      teardownAudio();
    },
  };
}

export function useMicrophoneMeter(transport: MediaTransport | null): number {
  const [liveDb, setLiveDb] = useState(METER_SILENCE_DB);
  useEffect(() => {
    if (!transport) {
      setLiveDb(METER_SILENCE_DB);
      return;
    }
    const meter = createMicrophoneMeter(transport, setLiveDb);
    return () => meter.stop();
  }, [transport]);
  return liveDb;
}
