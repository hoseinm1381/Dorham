import { describe, expect, it, vi } from 'vitest';
import type { Message } from '@dorham/contracts';
import { createMicrophoneMeter } from '../apps/web/src/audio-meter';
import {
  applyMessageUpdate,
  MAX_VISIBLE_MESSAGES,
  mergeOlderMessages,
} from '../apps/web/src/conversation-events';
import { latencyStore, speakingStore } from '../apps/web/src/LiveStatus';

function makeTrack(id: string) {
  const listeners = new Map<string, Set<() => void>>();
  let stopCalls = 0;
  const track = {
    id,
    readyState: 'live',
    stop() {
      stopCalls++;
    },
    addEventListener(type: string, fn: () => void) {
      let set = listeners.get(type);
      if (!set) {
        set = new Set();
        listeners.set(type, set);
      }
      set.add(fn);
    },
    removeEventListener(type: string, fn: () => void) {
      listeners.get(type)?.delete(fn);
    },
  } as unknown as MediaStreamTrack;
  return {
    track,
    get stopCalls() {
      return stopCalls;
    },
    get listenerCount() {
      return listeners.get('ended')?.size ?? 0;
    },
  };
}

describe('Phase 9 resource lifecycle & render isolation', () => {
  it('cleans up AudioContexts, nodes, timers, and listeners across 15 open/close cycles', () => {
    vi.useFakeTimers();
    let creates = 0;
    let closes = 0;
    let disconnects = 0;

    class CountingAudioContext {
      state = 'running';
      constructor() {
        creates++;
      }
      createMediaStreamSource() {
        return {
          connect() {},
          disconnect() {
            disconnects++;
          },
        };
      }
      createAnalyser() {
        return {
          fftSize: 256,
          getFloatTimeDomainData(arr: Float32Array) {
            arr.fill(0.05);
          },
          disconnect() {
            disconnects++;
          },
        };
      }
      close() {
        closes++;
        this.state = 'closed';
        return Promise.resolve();
      }
    }

    const prevCtx = globalThis.AudioContext;
    const prevStream = globalThis.MediaStream;
    globalThis.AudioContext = CountingAudioContext as unknown as typeof AudioContext;
    globalThis.MediaStream = class {
      constructor(private tracks: MediaStreamTrack[]) {}
      getAudioTracks() {
        return this.tracks;
      }
    } as unknown as typeof MediaStream;

    try {
      const mic = makeTrack('mic-cycle');
      const transport = {
        getLocalAudioStream: () => new MediaStream([mic.track]),
      };
      for (let i = 0; i < 15; i++) {
        const meter = createMicrophoneMeter(transport, () => {});
        vi.advanceTimersByTime(200);
        meter.stop();
      }
      expect(creates).toBe(15);
      expect(closes).toBe(15);
      expect(disconnects).toBe(30); // source + analyser per cycle
      expect(mic.stopCalls).toBe(0);
      expect(mic.listenerCount).toBe(0);
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      globalThis.AudioContext = prevCtx;
      globalThis.MediaStream = prevStream;
      vi.useRealTimers();
    }
  });

  it('bounds live message arrays strictly at MAX_VISIBLE_MESSAGES under heavy inflow', () => {
    let list: Message[] = [];
    for (let seq = 1; seq <= MAX_VISIBLE_MESSAGES + 350; seq++) {
      list = applyMessageUpdate(
        list,
        {
          id: `m-${seq}`,
          conversationId: 'cv-1',
          sequence: seq,
          author: {
            id: 'u-1',
            username: 'u1',
            displayName: 'User 1',
            bio: '',
            avatar: null,
            status: 'online',
          },
          content: `msg ${seq}`,
          replyTo: null,
          editedAt: null,
          deleted: false,
          createdAt: seq * 1000,
          reactions: [],
          attachments: [],
        },
        true,
      );
    }
    expect(list).toHaveLength(MAX_VISIBLE_MESSAGES);
    expect(list[0].sequence).toBe(351);
    expect(list.at(-1)?.sequence).toBe(MAX_VISIBLE_MESSAGES + 350);

    const older: Message[] = Array.from({ length: 100 }, (_, i) => ({
      ...list[0],
      id: `older-${i}`,
      sequence: i + 1,
    }));
    const merged = mergeOlderMessages(list, older);
    expect(merged).toHaveLength(MAX_VISIBLE_MESSAGES);
  });

  it('isolates keyed speakingStore and latencyStore updates to subscribed user keys only', () => {
    speakingStore.replace({});
    latencyStore.replace({});
    let aSpeaking = 0;
    let bSpeaking = 0;
    let bLatency = 0;

    const unsubA = speakingStore.subscribe('u-a', () => aSpeaking++);
    const unsubB = speakingStore.subscribe('u-b', () => bSpeaking++);
    const unsubBLat = latencyStore.subscribe('u-b', () => bLatency++);

    for (let i = 0; i < 100; i++) {
      speakingStore.replace(old => ({ ...old, 'u-a': i % 2 === 0 }));
      latencyStore.replace({ 'u-a': { userId: 'u-a', milliseconds: 20 + i, measuredAt: 1000 + i } });
    }
    expect(aSpeaking).toBe(100);
    expect(bSpeaking).toBe(0);
    expect(bLatency).toBe(0);

    unsubA();
    unsubB();
    unsubBLat();

    speakingStore.replace({ 'u-a': false, 'u-b': true });
    expect(aSpeaking).toBe(100);
    expect(bSpeaking).toBe(0);
  });
});
