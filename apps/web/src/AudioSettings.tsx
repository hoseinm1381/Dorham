import { useEffect, useState } from 'react';
import type { MediaTransport, NoiseRemoval } from '@dorham/media';
import { AudioDeviceSettings } from './AudioDevices';
import { useMicrophoneMeter } from './audio-meter';
import { AudioProcessingControls, readAudioProcessingPreferences } from './AudioProcessingControls';
import { updateAudio } from './audio-updates';
import { t } from './i18n';
import { MicrophoneGainControl } from './MicrophoneGainControl';
import { readBoostNoise, saveBoostNoise } from './microphone-preferences';
import { readNoiseRemoval, saveNoiseRemoval } from './noise-removal-preferences';
import { VoiceInputSettings } from './VoiceInput';
import './audio-settings.css';

function pct(db: number) {
  return Math.max(0, Math.min(100, ((db + 76) / 66) * 100));
}

/**
 * Isolated so 65ms live microphone level updates only re-render the meter bar
 * and threshold badge rather than the entire AudioSettings tree.
 */
function SensitivityMeter({
  transport,
  autoSensitivity,
  cutoff,
  onThresholdChange,
}: {
  transport: MediaTransport | null;
  autoSensitivity: boolean;
  cutoff: number;
  onThresholdChange: (auto: boolean, db: number) => void;
}) {
  const liveDb = useMicrophoneMeter(transport);
  const threshPct = pct(cutoff);
  const livePct = pct(liveDb);
  const speakingNow = !autoSensitivity && liveDb >= cutoff;

  return (
    <section className="audio-card activation-group">
      <div className="audio-card-head">
        <h4 className="audio-card-eyebrow">{t('INPUT SENSITIVITY')}</h4>
        <output className={`threshold-badge ${speakingNow ? 'is-live' : ''}`} dir="ltr">
          {autoSensitivity ? t('Auto') : `${cutoff} dB`}
        </output>
      </div>
      <label className="check-row">
        <input
          type="checkbox"
          checked={autoSensitivity}
          onChange={e => onThresholdChange(e.target.checked, cutoff)}
        />
        <span>{t('Automatically determine input sensitivity')}</span>
      </label>
      <div className={`discord-threshold-meter ${autoSensitivity ? 'is-auto' : ''}`} dir="ltr">
        <div className="discord-threshold-track">
          <div className="discord-zone-blocked" style={{ width: `${threshPct}%` }} />
          <div
            className="discord-zone-active"
            style={{ left: `${threshPct}%`, width: `${100 - threshPct}%` }}
          />
          <div
            className={`discord-live-fill ${liveDb >= cutoff ? 'is-green' : 'is-orange'}`}
            style={{ width: `${livePct}%` }}
          />
        </div>
        <input
          type="range"
          dir="ltr"
          min="-76"
          max="-10"
          step="1"
          value={cutoff}
          aria-label={t('Voice activation threshold')}
          onChange={event => onThresholdChange(false, event.target.valueAsNumber)}
        />
      </div>
      <div className="discord-threshold-scale" dir="ltr">
        <span>-76 dB</span>
        <span>{t('Orange: blocked · Green: transmitted')}</span>
        <span>-10 dB</span>
      </div>
    </section>
  );
}

export function AudioSettings({
  account,
  transport,
  error,
}: {
  account: string;
  transport: MediaTransport | null;
  error: (e: unknown) => void;
}) {
  const [autoSensitivity, setAutoSensitivity] = useState(
    () => readBoostNoise().activationDb === undefined,
  );
  const [cutoff, setCutoff] = useState(() => readBoostNoise().activationDb ?? -45);
  const [mode, setMode] = useState(readNoiseRemoval);
  const [busy, setBusy] = useState(false);
  const [, refresh] = useState(0);

  const native = Boolean(transport && !transport.getCapabilities().microphoneGain);

  // Only poll Strong noise-removal initialization status when active on a non-native call.
  useEffect(() => {
    if (!transport || native || mode !== 'strong') return;
    const timer = setInterval(() => {
      if (!document.hidden) refresh(n => n + 1);
    }, 1000);
    return () => clearInterval(timer);
  }, [transport, native, mode]);

  const state = transport?.getNoiseRemoval?.();

  function applyThreshold(auto: boolean, db: number) {
    const value = { ...readBoostNoise(), activationDb: auto ? undefined : db };
    setAutoSensitivity(auto);
    setCutoff(db);
    saveBoostNoise(value);
    void transport?.setBoostNoise?.(value).catch(error);
  }

  async function choose(next: NoiseRemoval) {
    setBusy(true);
    try {
      await updateAudio(transport, async () => {
        const processing = {
          ...readAudioProcessingPreferences(),
          noiseSuppression: next === 'standard',
        };
        await transport?.setAudioProcessing?.(processing);
        await transport?.setNoiseRemoval?.(next);
        saveNoiseRemoval(next);
        setMode(next);
        saveBoostNoise({ ...readBoostNoise(), enabled: next !== 'off' });
        await transport?.setBoostNoise?.(readBoostNoise());
        try {
          localStorage.setItem('dorham.audioProcessing.v1', JSON.stringify(processing));
        } catch {
          /* Session still works. */
        }
      });
    } catch (e) {
      error(e);
    } finally {
      setBusy(false);
    }
  }

  const noiseHelp = native
    ? 'Android manages microphone noise and echo processing automatically.'
    : busy || state?.status === 'loading'
      ? 'Starting noise removal…'
      : state?.status === 'fallback'
        ? 'Strong noise removal is unavailable; Standard is active.'
        : mode === 'strong'
          ? 'Filters game sounds and other background noise more aggressively. Strong mode uses more CPU.'
          : mode === 'off'
            ? 'Background-noise removal is off. Echo settings stay unchanged.'
            : 'Everyday background-noise removal with low processing use.';

  return (
    <fieldset className="audio-settings discord-audio-settings" disabled={busy} aria-label={t('Audio')}>
      <section className="audio-card audio-input-card">
        <h4 className="audio-card-eyebrow">{t('INPUT MODE & GAIN')}</h4>
        <VoiceInputSettings />
        <MicrophoneGainControl transport={transport} onError={error} />
      </section>

      <SensitivityMeter
        transport={transport}
        autoSensitivity={autoSensitivity}
        cutoff={cutoff}
        onThresholdChange={applyThreshold}
      />

      <section className="audio-card noise-group">
        <h4 className="audio-card-eyebrow">{t('VOICE PROCESSING')}</h4>
        <label>
          {t('Noise removal')}
          <select
            aria-label={t('Noise removal')}
            disabled={busy || native}
            value={mode}
            onChange={e => {
              void choose(e.target.value as NoiseRemoval);
            }}
          >
            <option value="off">{t('Off')}</option>
            <option value="standard">{t('Standard')}</option>
            <option value="strong">{t('Strong')}</option>
          </select>
        </label>
        <p className="audio-noise-help" role="status">
          {t(noiseHelp)}
        </p>
      </section>

      <AudioDeviceSettings
        account={account}
        transport={transport}
        error={error}
        advancedControls={
          <>
            <MicrophoneGainControl transport={transport} onError={error} advanced />
            <AudioProcessingControls transport={transport} onError={error} onBusyChange={setBusy} />
          </>
        }
      />
    </fieldset>
  );
}
