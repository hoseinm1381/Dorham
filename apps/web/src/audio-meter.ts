import { useEffect, useState } from 'react';
import type { MediaTransport } from '@dorham/media';

export const METER_SILENCE_DB = -76;
export const METER_MAX_DB = -10;
export const METER_INTERVAL_MS = 65;
export const METER_RETRY_BASE_MS = 250;
export const METER_RETRY_MAX_MS = 4000;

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
  now?: () => number;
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

function safeCloseContext(context: MeterAudioContextLike): void {
  try {
    void Promise.resolve(context.close()).catch(() => {
      /* Expected when context was already closed or torn down by the browser. */
    });
  } catch {
    /* Synchronous InvalidStateError on already-closed context. */
  }
}

/**
 * Tracks live microphone level in dB while stabilizing Web Audio resources by
 * underlying MediaStreamTrack identity rather than MediaStream wrapper identity.
 *
 * Resource invariants:
 * - Every successfully created AudioContext and audio node is registered for
 *   cleanup immediately upon creation so partial initialization failures never leak.
 * - Externally owned MediaStreamTracks are never stopped.
 * - Persistent initialization failures back off exponentially per track and
 *   reset immediately when the microphone track changes.
 */
export function createMicrophoneMeter(
  transport: Pick<MediaTransport, 'getLocalAudioStream'> | null,
  onDb: (db: number) => void,
  options: MicrophoneMeterOptions = {},
): MicrophoneMeterController {
  const intervalMs = options.intervalMs ?? METER_INTERVAL_MS;
  const makeContext =
    options.createAudioContext ?? (() => new AudioContext() as unknown as MeterAudioContextLike);
  const now = options.now ?? (() => Date.now());

  let stopped = false;
  let activeTrack: MediaStreamTrack | null = null;
  let activeTrackId = '';
  let ctx: MeterAudioContextLike | null = null;
  let source: MeterAudioNodeLike | null = null;
  let analyser: MeterAnalyserLike | null = null;
  let buf: Float32Array<ArrayBuffer> | null = null;
  let lastDb = METER_SILENCE_DB;

  let failedTrack: MediaStreamTrack | null = null;
  let failedTrackId = '';
  let failureCount = 0;
  let nextRetryAt = 0;

  const emitDb = (db: number) => {
    if (stopped || db === lastDb) return;
    lastDb = db;
    onDb(db);
  };

  const resetBackoff = () => {
    failedTrack = null;
    failedTrackId = '';
    failureCount = 0;
    nextRetryAt = 0;
  };

  const recordFailure = (track: MediaStreamTrack) => {
    if (failedTrack !== track || failedTrackId !== track.id) {
      failedTrack = track;
      failedTrackId = track.id;
      failureCount = 0;
    }
    failureCount++;
    const delay = Math.min(METER_RETRY_MAX_MS, METER_RETRY_BASE_MS * 2 ** (failureCount - 1));
    nextRetryAt = now() + delay;
  };

  const handleTrackEnded = () => {
    teardownAudio();
    resetBackoff();
    emitDb(METER_SILENCE_DB);
  };

  const teardownAudio = () => {
    if (activeTrack) {
      activeTrack.removeEventListener?.('ended', handleTrackEnded);
      activeTrack = null;
      activeTrackId = '';
    }
    const disconnectingSource = source;
    const disconnectingAnalyser = analyser;
    source = null;
    analyser = null;
    buf = null;
    if (disconnectingSource) {
      try {
        disconnectingSource.disconnect?.();
      } catch {
        /* Already disconnected. */
      }
    }
    if (disconnectingAnalyser) {
      try {
        disconnectingAnalyser.disconnect?.();
      } catch {
        /* Already disconnected. */
      }
    }
    if (ctx) {
      const closing = ctx;
      ctx = null;
      safeCloseContext(closing);
    }
  };

  const attachTrack = (stream: MediaStream, track: MediaStreamTrack) => {
    if (failedTrack === track && failedTrackId === track.id && now() < nextRetryAt) {
      return;
    }
    if (failedTrack !== track || failedTrackId !== track.id) {
      resetBackoff();
    }

    teardownAudio();
    try {
      // Assign each resource to module-managed ownership immediately after creation
      // so any subsequent throw triggers complete cleanup in teardownAudio().
      ctx = makeContext();
      source = ctx.createMediaStreamSource(stream);
      analyser = ctx.createAnalyser();
      analyser.fftSize = 512;
      source.connect?.(analyser);
      buf = new Float32Array(new ArrayBuffer(analyser.fftSize * Float32Array.BYTES_PER_ELEMENT));
      activeTrack = track;
      activeTrackId = track.id;
      track.addEventListener?.('ended', handleTrackEnded, { once: true });
      resetBackoff();
    } catch {
      teardownAudio();
      recordFailure(track);
    }
  };

  const sample = () => {
    if (stopped) return;
    const stream = transport?.getLocalAudioStream?.() ?? null;
    const track = getLiveAudioTrack(stream);
    if (!stream || !track) {
      if (activeTrack || ctx) teardownAudio();
      resetBackoff();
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
    try {
      analyser.getFloatTimeDomainData(buf);
    } catch {
      teardownAudio();
      recordFailure(track);
      emitDb(METER_SILENCE_DB);
      return;
    }
    let sum = 0;
    for (let i = 0; i < buf.length; i++) sum += buf[i] * buf[i];
    const rms = Math.sqrt(sum / buf.length);
    const db =
      rms > 1e-5
        ? Math.max(METER_SILENCE_DB, Math.min(METER_MAX_DB, Math.round(20 * Math.log10(rms))))
        : METER_SILENCE_DB;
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
      resetBackoff();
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
