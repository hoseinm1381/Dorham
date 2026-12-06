import { expect, it } from 'vitest';
import { VoicePriority, bufferMusic, outgoingScreenShare, receivingScreenFps, screenEncodingTarget } from '../packages/media/src/voice-priority';

it('reduces screen quality immediately and restores it after three stable samples', () => {
  const priority = new VoicePriority();
  expect(priority.observe('reduced', false)).toBe('reduced');
  expect(priority.observe('full', false)).toBe('reduced');
  expect(priority.observe('full', true)).toBe('reduced');
  expect(priority.observe('reduced', false)).toBe('reduced');
  expect(priority.observe('full', true)).toBe('reduced');
  expect(priority.observe('full', true)).toBe('reduced');
  expect(priority.observe('full', true)).toBe('full');
});

it('reduces frame rate to 5 and then 1 without requesting spatial downscaling', () => {
  const targets = [600000, 340000, 240000, 100000, 30000].map(available =>
    screenEncodingTarget(outgoingScreenShare(600000, available, false), 600000, 30));
  expect(targets[0]).toEqual({ bitrate: 600000, fps: 30 });
  for (let i = 1; i < targets.length; i++) {
    expect(targets[i].bitrate).toBeLessThan(targets[i - 1].bitrate);
    expect(targets[i].fps).toBeLessThan(targets[i - 1].fps);
  }
  expect(targets[3]).toEqual({ bitrate: 100000, fps: 5 });
  expect(screenEncodingTarget(0, 600000, 30)).toEqual({ bitrate: 32000, fps: 1 });
  expect(outgoingScreenShare(600000, undefined, true)).toBe(.55);
  expect(receivingScreenFps(.1, 1)).toBeLessThan(receivingScreenFps(.04, 1));
});

it('requests a music playout buffer only on receivers with the WebRTC control', () => {
  const supported = { jitterBufferTarget: null };
  const unsupported = {};
  bufferMusic(supported as unknown as RTCRtpReceiver);
  bufferMusic(unsupported as RTCRtpReceiver);
  expect(supported.jitterBufferTarget).toBe(1500);
  expect(unsupported).not.toHaveProperty('jitterBufferTarget');
});
