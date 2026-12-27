import { describe, expect, it } from 'vitest';
import { createMicrophoneMeter, METER_SILENCE_DB, type MeterAudioContextLike } from '../apps/web/src/audio-meter';

class FakeTrack {
  readyState: 'live' | 'ended' = 'live';
  stopCalls = 0;
  private listeners = new Map<string, Set<() => void>>();
  constructor(public readonly id: string) {}
  stop() { this.stopCalls++; this.readyState = 'ended'; }
  addEventListener(type: string, fn: () => void) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type)!.add(fn);
  }
  removeEventListener(type: string, fn: () => void) {
    this.listeners.get(type)?.delete(fn);
  }
  emitEnded() {
    this.readyState = 'ended';
    for (const fn of [...(this.listeners.get('ended') ?? [])]) fn();
  }
}

describe('AudioSettings microphone meter lifecycle', () => {
  it('reuses a single AudioContext across repeated meter ticks even when getLocalAudioStream returns a fresh MediaStream each call', () => {
    let currentTrack: FakeTrack | null = new FakeTrack('mic-1');
    let streamAllocations = 0;
    let ctxCreates = 0;
    let ctxCloses = 0;
    let sourceDisconnects = 0;
    let amplitude = 0.25;
    const dbValues: number[] = [];

    const transport = {
      getLocalAudioStream() {
        if (!currentTrack) return null;
        streamAllocations++;
        // Deliberately return a fresh stream wrapper every call (reproducing LiveKit behavior).
        return { getAudioTracks: () => [currentTrack!] } as unknown as MediaStream;
      },
    };

    const createAudioContext = (): MeterAudioContextLike => {
      ctxCreates++;
      return {
        createMediaStreamSource: () => ({
          connect() {},
          disconnect() { sourceDisconnects++; },
        }),
        createAnalyser: () => ({
          fftSize: 512,
          disconnect() {},
          getFloatTimeDomainData(buf: Float32Array<ArrayBuffer>) {
            buf.fill(amplitude);
          },
        }),
        close: async () => { ctxCloses++; },
      };
    };

    const meter = createMicrophoneMeter(transport, db => dbValues.push(db), {
      intervalMs: 60000, // Drive ticks deterministically via meter.sample().
      createAudioContext,
    });

    // Simulate 20 consecutive 65ms meter samples with changing amplitude.
    for (let i = 0; i < 20; i++) {
      amplitude = 0.05 + (i % 5) * 0.1;
      meter.sample();
    }

    expect(streamAllocations).toBeGreaterThanOrEqual(21);
    expect(ctxCreates).toBe(1);
    expect(ctxCloses).toBe(0);
    expect(currentTrack.stopCalls).toBe(0);
    expect(dbValues.length).toBeGreaterThan(1);

    // Replace microphone track (device switch / reconnect).
    const firstTrack = currentTrack;
    const secondTrack = new FakeTrack('mic-2');
    currentTrack = secondTrack;
    meter.sample();

    expect(ctxCreates).toBe(2);
    expect(ctxCloses).toBe(1);
    expect(sourceDisconnects).toBe(1);
    expect(firstTrack.stopCalls).toBe(0);
    expect(secondTrack.stopCalls).toBe(0);

    // Ending the active track resets meter to silence and closes its AudioContext without stopping the track.
    secondTrack.emitEnded();
    expect(ctxCloses).toBe(2);
    expect(dbValues.at(-1)).toBe(METER_SILENCE_DB);
    expect(secondTrack.stopCalls).toBe(0);

    // Cleanup on unmount is idempotent and leaves zero leaked contexts.
    meter.stop();
    meter.stop();
    expect(ctxCloses).toBe(2);
    expect(firstTrack.stopCalls).toBe(0);
    expect(secondTrack.stopCalls).toBe(0);
  });

  it('handles missing or destroyed transport cleanly without creating an AudioContext', () => {
    let ctxCreates = 0;
    const values: number[] = [];
    const meter = createMicrophoneMeter({ getLocalAudioStream: () => null }, db => values.push(db), {
      intervalMs: 60000,
      createAudioContext: () => {
        ctxCreates++;
        throw new Error('should not construct AudioContext when no stream exists');
      },
    });
    meter.sample();
    meter.stop();
    expect(ctxCreates).toBe(0);
  });
});
