import { expect, it, vi } from 'vitest';
import { AudioActivityMeter } from '../packages/media/src/audio-activity';
import { inboxMatch } from '../apps/web/src/inbox-match';
import { readBoostNoise } from '../apps/web/src/microphone-preferences';

it('detects quiet audio, holds across syllables and resets immediately on mute', () => {
  let amplitude = 0.003;
  const meter = new AudioActivityMeter({ getFloatTimeDomainData: (array: Float32Array) => array.fill(amplitude) } as unknown as AnalyserNode);
  expect(meter.speaking(true, 100)).toBe(true);
  amplitude = 0;
  expect(meter.speaking(true, 300)).toBe(true);
  expect(meter.speaking(true, 500)).toBe(false);
  amplitude = 0.02;
  expect(meter.speaking(true, 600)).toBe(true);
  expect(meter.speaking(false, 601)).toBe(false);
});

it('limits inbox to DMs and explicit pings to the reader', () => {
  const ping = { mentions: [{ userId: 'me' }] } as Parameters<typeof inboxMatch>[0];
  expect(inboxMatch({}, false, 'me', 'Unread')).toBe(false);
  expect(inboxMatch(ping, false, 'someone', 'Unread')).toBe(false);
  expect(inboxMatch(ping, false, 'me', 'Unread')).toBe(true);
  expect(inboxMatch(ping, false, 'me', 'Direct messages')).toBe(false);
  expect(inboxMatch({}, true, 'me', 'Unread')).toBe(true);
  expect(inboxMatch(ping, true, 'me', 'Mentions')).toBe(false);
});

it('keeps the explicit threshold independent of legacy boost settings', () => {
  try {
    for (const db of [-76, -75, -45, -10, -9]) {
      vi.stubGlobal('localStorage', { getItem: () => JSON.stringify({ enabled: false, threshold: -41, activationDb: db }) });
      expect(readBoostNoise().activationDb).toBe(db >= -75 && db <= -10 ? db : undefined);
    }
  } finally { vi.unstubAllGlobals(); }
});
