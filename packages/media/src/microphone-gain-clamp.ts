export const maximumMicrophoneGain = 10 ** (45 / 20);

export function clampMicrophoneGain(value: number) {
  return Number.isFinite(value) ? Math.max(0, Math.min(maximumMicrophoneGain, value)) : 1;
}
