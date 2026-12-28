import { useEffect, useRef, useState, type ReactNode } from 'react';
import type { MediaTransport } from '@dorham/media';
import { readAudioProcessingPreferences } from './AudioProcessingControls';
import { audioStorageKey, readAudioChoices, saveVoiceLevel, useAudioRouting } from './audio-choices';
import { NativeAudioRoutes } from './NativeAudioRoutes';
import { t } from './i18n';
import { MicrophoneVoiceTest } from './MicrophoneVoiceTest';

export { readAudioChoices, saveVoiceLevel, useAudioRouting };
const storageKey = audioStorageKey;

export function AudioDeviceSettings({
  account,
  transport,
  error,
  advancedControls,
}: {
  account: string;
  transport: MediaTransport | null;
  error: (e: unknown) => void;
  advancedControls?: ReactNode;
}) {
  const [devices, setDevices] = useState<MediaDeviceInfo[]>([]);
  const [choices, setChoices] = useState(() => readAudioChoices(account));
  const [testing, setTesting] = useState(false);
  const [level, setLevel] = useState(0);
  const [notice, setNotice] = useState('');
  const [voiceTestOpen, setVoiceTestOpen] = useState(false);
  const cleanup = useRef<() => void>(() => {});
  const speakerCleanup = useRef<() => void>(() => {});
  const generation = useRef(0);

  useEffect(() => {
    const refresh = () => {
      void navigator.mediaDevices?.enumerateDevices().then(setDevices).catch(error);
    };
    refresh();
    navigator.mediaDevices?.addEventListener('devicechange', refresh);
    return () => {
      generation.current++;
      cleanup.current();
      speakerCleanup.current();
      navigator.mediaDevices?.removeEventListener('devicechange', refresh);
    };
  }, []);

  function choose(kind: 'input' | 'output', value: string) {
    const next = { ...readAudioChoices(account), [kind]: value };
    setChoices(next);
    try {
      localStorage.setItem(storageKey(account), JSON.stringify(next));
    } catch {
      /* memory UI still reflects choice */
    }
    window.dispatchEvent(new Event('dorham-audio-devices'));
  }

  async function microphoneTest() {
    if (testing) {
      generation.current++;
      cleanup.current();
      setTesting(false);
      setLevel(0);
      return;
    }
    const epoch = ++generation.current;
    setTesting(true);
    let stream: MediaStream | null = null;
    let owned = false;
    let context: AudioContext | undefined;
    let release: (() => Promise<void>) | undefined;
    try {
      release = await transport?.beginAudioTest?.();
      if (generation.current !== epoch) {
        await release?.();
        return;
      }
      cleanup.current = () => {
        void release?.().catch(error);
      };
      stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          ...readAudioProcessingPreferences(),
          ...(choices.input ? { deviceId: { exact: choices.input } } : {}),
        },
      });
      owned = true;
      if (generation.current !== epoch) {
        if (owned) stream.getTracks().forEach(track => track.stop());
        await release?.();
        return;
      }
      context = new AudioContext();
      await context.resume();
      if (generation.current !== epoch) {
        if (owned) stream.getTracks().forEach(track => track.stop());
        void context.close();
        await release?.();
        return;
      }
      const analyser = context.createAnalyser();
      analyser.fftSize = 256;
      const source = context.createMediaStreamSource(stream);
      source.connect(analyser);
      const buffer = new Float32Array(256);
      const timer = setInterval(() => {
        if (document.hidden) return;
        analyser.getFloatTimeDomainData(buffer);
        const rms = Math.sqrt(buffer.reduce((sum, x) => sum + x * x, 0) / buffer.length);
        setLevel(Math.min(1, rms * 8));
      }, 100);
      cleanup.current = () => {
        void release?.().catch(error);
        clearInterval(timer);
        source.disconnect();
        analyser.disconnect();
        if (owned) stream?.getTracks().forEach(track => track.stop());
        void context?.close();
      };
    } catch (e) {
      await release?.().catch(error);
      if (owned) stream?.getTracks().forEach(track => track.stop());
      void context?.close();
      setTesting(false);
      error(e);
    }
  }

  async function speakerTest() {
    speakerCleanup.current();
    const context = new AudioContext();
    let cancelled = false;
    let release: (() => Promise<void>) | undefined;
    const finish = () => {
      cancelled = true;
      void release?.().catch(error);
      if (context.state !== 'closed') void context.close();
    };
    speakerCleanup.current = finish;
    try {
      release = await transport?.beginAudioTest?.();
      if (cancelled) {
        await release?.();
        return;
      }
      const routed = context as AudioContext & { setSinkId?: (id: string) => Promise<void> };
      if (choices.output && typeof routed.setSinkId === 'function') await routed.setSinkId(choices.output);
      if (cancelled) return;
      await context.resume();
      if (cancelled) return;
      const oscillator = context.createOscillator();
      const gain = context.createGain();
      oscillator.frequency.value = 520;
      gain.gain.value = 0.04;
      oscillator.connect(gain).connect(context.destination);
      oscillator.start();
      oscillator.stop(context.currentTime + 0.3);
      oscillator.onended = () => {
        oscillator.disconnect();
        gain.disconnect();
        finish();
      };
      setNotice('Test sound played.');
    } catch (e) {
      finish();
      error(e);
    }
  }

  if (transport?.getCapabilities().nativeVideo) {
    return (
      <section className="native-audio-settings">
        <NativeAudioRoutes />
        {advancedControls}
      </section>
    );
  }

  const outputSupported =
    transport?.getCapabilities().outputSelection ??
    typeof (AudioContext.prototype as AudioContext & { setSinkId?: unknown }).setSinkId === 'function';

  return (
    <section className="audio-device-settings">
      <details
        className="audio-voice-test"
        onToggle={e => {
          const open = e.currentTarget.open;
          setVoiceTestOpen(open);
          if (!open) {
            generation.current++;
            cleanup.current();
            speakerCleanup.current();
            setTesting(false);
            setLevel(0);
          }
        }}
      >
        <summary>{t('Test your voice')}</summary>
        {voiceTestOpen && (
          <MicrophoneVoiceTest input={choices.input} output={choices.output} transport={transport} error={error} />
        )}
      </details>
      <details
        className="audio-advanced"
        onToggle={e => {
          if (!e.currentTarget.open) {
            generation.current++;
            cleanup.current();
            speakerCleanup.current();
            setTesting(false);
            setLevel(0);
          }
        }}
      >
        <summary>{t('Advanced audio')}</summary>
        <div className="audio-advanced-body">
          <div className="audio-device-options">
            <label>
              {t('Microphone')}
              <select aria-label={t('Microphone')} value={choices.input} onChange={e => choose('input', e.target.value)}>
                <option value="">{t('System default')}</option>
                {devices
                  .filter(d => d.kind === 'audioinput' && d.deviceId !== 'default')
                  .map(d => (
                    <option key={d.deviceId} value={d.deviceId}>
                      {d.label || t('Microphone')}
                    </option>
                  ))}
              </select>
            </label>
            <label>
              {t('Speakers or headset')}
              <select
                aria-label={t('Speakers or headset')}
                disabled={!outputSupported}
                value={choices.output}
                onChange={e => choose('output', e.target.value)}
              >
                <option value="">{t('System default')}</option>
                {devices
                  .filter(d => d.kind === 'audiooutput' && d.deviceId !== 'default')
                  .map(d => (
                    <option key={d.deviceId} value={d.deviceId}>
                      {d.label || t('Speaker')}
                    </option>
                  ))}
              </select>
            </label>
          </div>
          {!outputSupported && <p>{t('Speaker selection is not supported in this browser.')}</p>}
          {advancedControls}
          <details className="audio-device-checks">
            <summary>{t('Device checks')}</summary>
            <div className="audio-test-actions">
              <button type="button" className="secondary" onClick={() => { void microphoneTest(); }}>
                {t(testing ? 'Stop microphone test' : 'Test microphone')}
              </button>
              <button type="button" className="secondary" onClick={() => { void speakerTest(); }}>
                {t('Test speakers')}
              </button>
            </div>
            {testing && <meter aria-label={t('Microphone level')} min={0} max={1} value={level} />}
            <p role="status">{t(notice)}</p>
          </details>
        </div>
      </details>
    </section>
  );
}
