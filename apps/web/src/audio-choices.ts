import { useEffect, useRef, type RefObject } from 'react';
import type { MediaTransport } from '@dorham/media';
import { serverUrl } from './api';

export function audioStorageKey(account: string) {
  return `dorham-audio:${serverUrl() || location.origin}:${account}`;
}

export function readAudioChoices(account: string): {
  input: string;
  output: string;
  levels: Record<string, number>;
} {
  try {
    const value = JSON.parse(localStorage.getItem(audioStorageKey(account)) || '{}');
    return {
      input: typeof value.input === 'string' ? value.input : '',
      output: typeof value.output === 'string' ? value.output : '',
      levels: Object.fromEntries(
        Object.entries(value.levels || {})
          .filter(([, v]) => Number.isFinite(v) && Number(v) >= 0 && Number(v) <= 200)
          .slice(-100),
      ) as Record<string, number>,
    };
  } catch {
    return { input: '', output: '', levels: {} };
  }
}

export function saveVoiceLevel(account: string, user: string, volume: number) {
  const value = readAudioChoices(account);
  value.levels[user] = volume;
  try {
    localStorage.setItem(audioStorageKey(account), JSON.stringify(value));
  } catch {
    /* session fallback */
  }
}

export function useAudioRouting(
  transport: RefObject<MediaTransport | null>,
  active: boolean,
  account: string | undefined,
  error: (e: unknown) => void,
) {
  const onError = useRef(error);
  onError.current = error;
  useEffect(() => {
    if (
      !active ||
      !account ||
      !navigator.mediaDevices ||
      transport.current?.getCapabilities().nativeVideo
    ) {
      return;
    }
    const media = transport.current;
    let stopped = false;
    let serial = Promise.resolve();
    let appliedInput: string | undefined;
    let appliedOutput: string | undefined;
    const refresh = () => {
      serial = serial
        .then(async () => {
          const devices = await navigator.mediaDevices.enumerateDevices();
          if (stopped || transport.current !== media) return;
          const wanted = readAudioChoices(account);
          const input = devices.some(d => d.kind === 'audioinput' && d.deviceId === wanted.input)
            ? wanted.input
            : '';
          const output = devices.some(d => d.kind === 'audiooutput' && d.deviceId === wanted.output)
            ? wanted.output
            : '';
          if (input !== appliedInput && (input || appliedInput !== undefined)) {
            await media?.setDevice(input);
            if (stopped) return;
          }
          appliedInput = input;
          if (
            output !== appliedOutput &&
            media?.getCapabilities().outputSelection &&
            media.setOutputDevice
          ) {
            await media.setOutputDevice(output);
            if (stopped) return;
          }
          appliedOutput = output;
        })
        .catch(e => {
          if (!stopped) onError.current(e);
        });
    };
    refresh();
    navigator.mediaDevices.addEventListener('devicechange', refresh);
    window.addEventListener('dorham-audio-devices', refresh);
    return () => {
      stopped = true;
      navigator.mediaDevices.removeEventListener('devicechange', refresh);
      window.removeEventListener('dorham-audio-devices', refresh);
    };
  }, [active, account]);
}
