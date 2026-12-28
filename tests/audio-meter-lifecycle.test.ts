import { describe, expect, it, vi } from 'vitest';
import {
  createMicrophoneMeter,
  METER_SILENCE_DB,
  type MeterAudioContextLike,
} from '../apps/web/src/audio-meter';

class FakeTrack {
  readyState: 'live' | 'ended' = 'live';
  stopCalls = 0;
  private listeners = new Map<string, Set<() => void>>();
  constructor(public readonly id: string) {}
  stop() {
    this.stopCalls++;
    this.readyState = 'ended';
  }
  addEventListener(type: string, fn: () => void) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type)!.add(fn);
  }
  removeEventListener(type: string, fn: () => void) {
    this.listeners.get(type)?.delete(fn);
  }
  listenerCount(type = 'ended') {
    return this.listeners.get(type)?.size ?? 0;
  }
  emitEnded() {
    this.readyState = 'ended';
    for (const fn of [...(this.listeners.get('ended') ?? [])]) fn();
  }
}

function makeTransport(getTrack: () => FakeTrack | null, onWrap?: () => void) {
  return {
    getLocalAudioStream() {
      const track = getTrack();
      if (!track) return null;
      onWrap?.();
      return { getAudioTracks: () => [track] } as unknown as MediaStream;
    },
  };
}

describe('AudioSettings microphone meter lifecycle', () => {
  it('1-3 & 11: reuses a single AudioContext across changing MediaStream wrappers, handles track replacement, track end, and repeated stop()', () => {
    let currentTrack: FakeTrack | null = new FakeTrack('mic-1');
    let streamAllocations = 0;
    let ctxCreates = 0;
    let ctxCloses = 0;
    let sourceDisconnects = 0;
    let analyserDisconnects = 0;
    let amplitude = 0.25;
    const dbValues: number[] = [];

    const transport = makeTransport(
      () => currentTrack,
      () => streamAllocations++,
    );

    const createAudioContext = (): MeterAudioContextLike => {
      ctxCreates++;
      return {
        createMediaStreamSource: () => ({
          connect() {},
          disconnect() {
            sourceDisconnects++;
          },
        }),
        createAnalyser: () => ({
          fftSize: 512,
          disconnect() {
            analyserDisconnects++;
          },
          getFloatTimeDomainData(buf: Float32Array<ArrayBuffer>) {
            buf.fill(amplitude);
          },
        }),
        close: async () => {
          ctxCloses++;
        },
      };
    };

    const meter = createMicrophoneMeter(transport, db => dbValues.push(db), {
      intervalMs: 60000,
      createAudioContext,
    });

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
    expect(analyserDisconnects).toBe(1);
    expect(firstTrack.stopCalls).toBe(0);
    expect(firstTrack.listenerCount()).toBe(0);
    expect(secondTrack.stopCalls).toBe(0);

    // Ending the active track resets meter to silence and closes its AudioContext without stopping the track.
    secondTrack.emitEnded();
    expect(ctxCloses).toBe(2);
    expect(dbValues.at(-1)).toBe(METER_SILENCE_DB);
    expect(secondTrack.stopCalls).toBe(0);

    // Cleanup on unmount is idempotent.
    meter.stop();
    meter.stop();
    expect(ctxCloses).toBe(2);
    expect(firstTrack.stopCalls).toBe(0);
    expect(secondTrack.stopCalls).toBe(0);
  });

  it('4: handles missing stream cleanly without creating an AudioContext', () => {
    let ctxCreates = 0;
    const meter = createMicrophoneMeter({ getLocalAudioStream: () => null }, () => {}, {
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

  it('5: handles failed AudioContext construction safely with bounded retry', () => {
    vi.useFakeTimers();
    try {
      const track = new FakeTrack('mic-ctor-fail');
      let ctxCreates = 0;
      const values: number[] = [];
      const meter = createMicrophoneMeter(makeTransport(() => track), db => values.push(db), {
        intervalMs: 65,
        createAudioContext: () => {
          ctxCreates++;
          throw new Error('AudioContext blocked');
        },
      });
      // Advance through 10 sample ticks without backoff -> would have been 11 creates.
      for (let i = 0; i < 10; i++) {
        vi.advanceTimersByTime(65);
      }
      meter.stop();
      // With exponential backoff (250ms, 500ms, ...), 650ms only allows initial + at most 2 retries.
      expect(ctxCreates).toBeLessThanOrEqual(3);
      expect(track.stopCalls).toBe(0);
      expect(track.listenerCount()).toBe(0);
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('6 & 12: closes leaked AudioContext and applies backoff when createMediaStreamSource() throws persistently', () => {
    vi.useFakeTimers();
    try {
      const track = new FakeTrack('mic-src-fail');
      let ctxCreates = 0;
      let ctxCloses = 0;
      const meter = createMicrophoneMeter(makeTransport(() => track), () => {}, {
        intervalMs: 65,
        createAudioContext: () => {
          ctxCreates++;
          return {
            createMediaStreamSource: () => {
              throw new Error('createMediaStreamSource failed');
            },
            createAnalyser: () => {
              throw new Error('unreachable');
            },
            close: async () => {
              ctxCloses++;
            },
          };
        },
      });
      for (let i = 0; i < 9; i++) {
        vi.advanceTimersByTime(65);
      }
      meter.stop();
      // Every created context MUST have been closed immediately on partial init failure!
      expect(ctxCloses).toBe(ctxCreates);
      // Bounded backoff must prevent 10 spin-creations in 585ms!
      expect(ctxCreates).toBeLessThanOrEqual(3);
      expect(track.stopCalls).toBe(0);
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('7: closes AudioContext and disconnects source when createAnalyser() throws', () => {
    const track = new FakeTrack('mic-analyser-fail');
    let ctxCreates = 0;
    let ctxCloses = 0;
    let sourceDisconnects = 0;
    const meter = createMicrophoneMeter(makeTransport(() => track), () => {}, {
      intervalMs: 60000,
      createAudioContext: () => {
        ctxCreates++;
        return {
          createMediaStreamSource: () => ({
            connect() {},
            disconnect() {
              sourceDisconnects++;
            },
          }),
          createAnalyser: () => {
            throw new Error('createAnalyser failed');
          },
          close: async () => {
            ctxCloses++;
          },
        };
      },
    });
    meter.stop();
    expect(ctxCreates).toBe(1);
    expect(ctxCloses).toBe(1);
    expect(sourceDisconnects).toBe(1);
    expect(track.stopCalls).toBe(0);
  });

  it('8: closes AudioContext and disconnects source + analyser when connect() throws', () => {
    const track = new FakeTrack('mic-connect-fail');
    let ctxCloses = 0;
    let sourceDisconnects = 0;
    let analyserDisconnects = 0;
    const meter = createMicrophoneMeter(makeTransport(() => track), () => {}, {
      intervalMs: 60000,
      createAudioContext: () => ({
        createMediaStreamSource: () => ({
          connect() {
            throw new Error('connect failed');
          },
          disconnect() {
            sourceDisconnects++;
          },
        }),
        createAnalyser: () => ({
          fftSize: 512,
          disconnect() {
            analyserDisconnects++;
          },
          getFloatTimeDomainData() {},
        }),
        close: async () => {
          ctxCloses++;
        },
      }),
    });
    meter.stop();
    expect(ctxCloses).toBe(1);
    expect(sourceDisconnects).toBe(1);
    expect(analyserDisconnects).toBe(1);
    expect(track.stopCalls).toBe(0);
  });

  it('9: closes AudioContext and disconnects source + analyser when analyser configuration throws', () => {
    const track = new FakeTrack('mic-fft-fail');
    let ctxCloses = 0;
    let sourceDisconnects = 0;
    let analyserDisconnects = 0;
    const meter = createMicrophoneMeter(makeTransport(() => track), () => {}, {
      intervalMs: 60000,
      createAudioContext: () => ({
        createMediaStreamSource: () => ({
          connect() {},
          disconnect() {
            sourceDisconnects++;
          },
        }),
        createAnalyser: () => ({
          get fftSize() {
            return 512;
          },
          set fftSize(_value: number) {
            throw new Error('invalid fftSize');
          },
          disconnect() {
            analyserDisconnects++;
          },
          getFloatTimeDomainData() {},
        }),
        close: async () => {
          ctxCloses++;
        },
      }),
    });
    meter.stop();
    expect(ctxCloses).toBe(1);
    expect(sourceDisconnects).toBe(1);
    expect(analyserDisconnects).toBe(1);
  });

  it('10: handles rejected AudioContext.close() promise safely without unhandled rejection', async () => {
    const track = new FakeTrack('mic-close-reject');
    let closeAttempts = 0;
    const meter = createMicrophoneMeter(makeTransport(() => track), () => {}, {
      intervalMs: 60000,
      createAudioContext: () => ({
        createMediaStreamSource: () => ({ connect() {}, disconnect() {} }),
        createAnalyser: () => ({
          fftSize: 512,
          disconnect() {},
          getFloatTimeDomainData(buf: Float32Array<ArrayBuffer>) {
            buf.fill(0.2);
          },
        }),
        close: () => {
          closeAttempts++;
          return Promise.reject(new Error('InvalidStateError: already closed'));
        },
      }),
    });
    meter.stop();
    meter.stop();
    await Promise.resolve();
    expect(closeAttempts).toBe(1);
  });

  it('13: recovers cleanly after transient failure (via backoff retry or track replacement)', () => {
    vi.useFakeTimers();
    try {
      let track = new FakeTrack('mic-flaky');
      let attempt = 0;
      let ctxCloses = 0;
      const values: number[] = [];

      const meter = createMicrophoneMeter(makeTransport(() => track), db => values.push(db), {
        intervalMs: 65,
        createAudioContext: () => {
          attempt++;
          if (attempt === 1) {
            return {
              createMediaStreamSource: () => {
                throw new Error('transient failure');
              },
              createAnalyser: () => {
                throw new Error('unreachable');
              },
              close: async () => {
                ctxCloses++;
              },
            };
          }
          return {
            createMediaStreamSource: () => ({ connect() {}, disconnect() {} }),
            createAnalyser: () => ({
              fftSize: 512,
              disconnect() {},
              getFloatTimeDomainData(buf: Float32Array<ArrayBuffer>) {
                buf.fill(0.3);
              },
            }),
            close: async () => {
              ctxCloses++;
            },
          };
        },
      });

      // First attempt failed and closed its context.
      expect(attempt).toBe(1);
      expect(ctxCloses).toBe(1);

      // Before backoff expires (250ms), same track does not spin-retry.
      vi.advanceTimersByTime(130);
      expect(attempt).toBe(1);

      // After backoff expires, same track retries and recovers cleanly.
      vi.advanceTimersByTime(195);
      expect(attempt).toBe(2);
      expect(values.at(-1)).toBeGreaterThan(METER_SILENCE_DB);

      // Replacing track also attaches cleanly and closes previous context.
      track = new FakeTrack('mic-healthy');
      meter.sample();
      expect(attempt).toBe(3);
      expect(ctxCloses).toBe(2);

      meter.stop();
      expect(ctxCloses).toBe(3);
    } finally {
      vi.useRealTimers();
    }
  });

  it('14 & 15: handles repeated mount/unmount and React StrictMode double-effect lifecycle cleanly', () => {
    vi.useFakeTimers();
    try {
      const track = new FakeTrack('mic-strict');
      let creates = 0;
      let closes = 0;
      const createAudioContext = (): MeterAudioContextLike => {
        creates++;
        return {
          createMediaStreamSource: () => ({ connect() {}, disconnect() {} }),
          createAnalyser: () => ({
            fftSize: 512,
            disconnect() {},
            getFloatTimeDomainData(buf: Float32Array<ArrayBuffer>) {
              buf.fill(0.15);
            },
          }),
          close: async () => {
            closes++;
          },
        };
      };
      const transport = makeTransport(() => track);

      // Simulate 5 React StrictMode cycles: mount -> immediate cleanup -> remount -> run -> unmount.
      for (let cycle = 0; cycle < 5; cycle++) {
        const firstMount = createMicrophoneMeter(transport, () => {}, {
          intervalMs: 65,
          createAudioContext,
        });
        firstMount.stop();
        const secondMount = createMicrophoneMeter(transport, () => {}, {
          intervalMs: 65,
          createAudioContext,
        });
        vi.advanceTimersByTime(195);
        secondMount.stop();
      }

      expect(creates).toBe(10);
      expect(closes).toBe(10);
      expect(track.stopCalls).toBe(0);
      expect(track.listenerCount()).toBe(0);
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('16: preserves exponential backoff across 100 samples at 65ms when getFloatTimeDomainData() persistently throws', () => {
    vi.useFakeTimers();
    try {
      const track = new FakeTrack('mic-read-fail');
      let creates = 0;
      let closes = 0;
      const meter = createMicrophoneMeter(makeTransport(() => track), () => {}, {
        intervalMs: 65,
        createAudioContext: () => {
          creates++;
          return {
            createMediaStreamSource: () => ({ connect() {}, disconnect() {} }),
            createAnalyser: () => ({
              fftSize: 512,
              disconnect() {},
              getFloatTimeDomainData() {
                throw new Error('analyser read failed');
              },
            }),
            close: async () => {
              closes++;
            },
          };
        },
      });

      // 1 initial sample + 99 interval ticks = 100 samples across 6,435ms.
      // Exponential backoff (250, 500, 1000, 2000, 4000ms) allows exactly 5 attempts, not 25.
      for (let i = 0; i < 99; i++) {
        vi.advanceTimersByTime(65);
      }
      meter.stop();

      expect(creates).toBe(5);
      expect(closes).toBe(5);
      expect(track.stopCalls).toBe(0);
      expect(track.listenerCount()).toBe(0);
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('17: backs off across multiple read failures, resets only after a successful sample, then restarts backoff on a later failure', () => {
    vi.useFakeTimers();
    try {
      const track = new FakeTrack('mic-flaky-read');
      let creates = 0;
      let closes = 0;
      let shouldThrow = true;
      const values: number[] = [];

      const meter = createMicrophoneMeter(makeTransport(() => track), db => values.push(db), {
        intervalMs: 65,
        createAudioContext: () => {
          creates++;
          return {
            createMediaStreamSource: () => ({ connect() {}, disconnect() {} }),
            createAnalyser: () => ({
              fftSize: 512,
              disconnect() {},
              getFloatTimeDomainData(buf: Float32Array<ArrayBuffer>) {
                if (shouldThrow) throw new Error('transient read error');
                buf.fill(0.25);
              },
            }),
            close: async () => {
              closes++;
            },
          };
        },
      });

      // Attempt 1 failed at t=0 -> nextRetryAt = 250ms.
      expect(creates).toBe(1);
      expect(closes).toBe(1);

      // Advance 260ms (4 * 65ms): Attempt 2 fails -> nextRetryAt = 260 + 500 = 760ms.
      vi.advanceTimersByTime(260);
      expect(creates).toBe(2);
      expect(closes).toBe(2);

      // Advance 390ms (to t=650ms): still inside 500ms backoff window -> no retry yet.
      vi.advanceTimersByTime(390);
      expect(creates).toBe(2);

      // Allow reads to succeed and advance 130ms (to t=780ms >= 760ms): Attempt 3 succeeds!
      shouldThrow = false;
      vi.advanceTimersByTime(130);
      expect(creates).toBe(3);
      expect(closes).toBe(2);
      expect(values.at(-1)).toBeGreaterThan(METER_SILENCE_DB);

      // Now fail again: because backoff reset after the successful sample, delay starts at 250ms (not 1000ms).
      shouldThrow = true;
      vi.advanceTimersByTime(65); // fails at t=845ms -> nextRetryAt = 1095ms
      expect(closes).toBe(3);
      vi.advanceTimersByTime(260); // t=1105ms >= 1095ms -> retries immediately at 250ms base delay
      expect(creates).toBe(4);
      expect(closes).toBe(4);

      meter.stop();
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('18: recovers immediately on track replacement during backoff and cleans up cleanly if stopped during backoff', () => {
    vi.useFakeTimers();
    try {
      let currentTrack: FakeTrack = new FakeTrack('mic-broken');
      let creates = 0;
      let closes = 0;
      const values: number[] = [];

      const meter = createMicrophoneMeter(makeTransport(() => currentTrack), db => values.push(db), {
        intervalMs: 65,
        createAudioContext: () => {
          creates++;
          const broken = currentTrack.id === 'mic-broken';
          return {
            createMediaStreamSource: () => ({ connect() {}, disconnect() {} }),
            createAnalyser: () => ({
              fftSize: 512,
              disconnect() {},
              getFloatTimeDomainData(buf: Float32Array<ArrayBuffer>) {
                if (broken) throw new Error('broken track');
                buf.fill(0.35);
              },
            }),
            close: async () => {
              closes++;
            },
          };
        },
      });

      // Broken track is now in 250ms backoff.
      expect(creates).toBe(1);
      expect(closes).toBe(1);

      // Replace with healthy track after only 65ms (well inside backoff) -> attaches immediately.
      currentTrack = new FakeTrack('mic-replaced');
      vi.advanceTimersByTime(65);
      expect(creates).toBe(2);
      expect(closes).toBe(1);
      expect(values.at(-1)).toBeGreaterThan(METER_SILENCE_DB);

      // Switch back to broken track -> enters backoff, then stop() while in backoff.
      currentTrack = new FakeTrack('mic-broken');
      vi.advanceTimersByTime(65);
      expect(creates).toBe(3);
      expect(closes).toBe(3);
      meter.stop();

      // Advancing time after stop() must never create another context.
      vi.advanceTimersByTime(5000);
      expect(creates).toBe(3);
      expect(closes).toBe(3);
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('19: maintains backoff across interleaved initialization and reading failures', () => {
    vi.useFakeTimers();
    try {
      const track = new FakeTrack('mic-interleaved');
      let creates = 0;
      let closes = 0;
      const meter = createMicrophoneMeter(makeTransport(() => track), () => {}, {
        intervalMs: 65,
        createAudioContext: () => {
          creates++;
          const initFail = creates % 2 === 1;
          return {
            createMediaStreamSource: () => {
              if (initFail) throw new Error('init fail');
              return { connect() {}, disconnect() {} };
            },
            createAnalyser: () => ({
              fftSize: 512,
              disconnect() {},
              getFloatTimeDomainData() {
                throw new Error('read fail');
              },
            }),
            close: async () => {
              closes++;
            },
          };
        },
      });

      for (let i = 0; i < 99; i++) {
        vi.advanceTimersByTime(65);
      }
      meter.stop();

      expect(creates).toBe(5);
      expect(closes).toBe(5);
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });
});
