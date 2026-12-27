import { expect, it } from 'vitest';
import { ttsMessage } from '../packages/contracts/src/tts';

it('recognizes /tts without treating similar words as commands', () => {
  expect(ttsMessage('/tts سلام hello')).toEqual({ requested: true, text: 'سلام hello' });
  expect(ttsMessage('/ttstuff hello').requested).toBe(false);
});
