import { Capacitor } from '@capacitor/core';
import { useState } from 'react';
import { MonitorUp } from 'lucide-react';
import type { Share } from '@dorham/contracts';
import type { ScreenPolicy } from '../../../packages/media/src';
import { screenBandwidths, screenSettings, type ScreenQuality } from '../../../packages/media/src/screen-quality';
import { effectiveScreenPreferences, screenSummary, type ScreenPreferences } from './ScreenShareSettings';
import { t } from './i18n';
import { useFeatures } from './Features';
import './screen-share-setup.css';
export const screenPresets = [
  { name: 'Save data', quality: '480p15', bandwidth: 300000, description: 'For slower connections and lower data use.' },
  { name: 'Balanced', quality: '720p15', bandwidth: 750000, description: 'Clear text and everyday screen sharing.' },
  { name: 'High quality', quality: '720p30', bandwidth: 1500000, description: 'Smoother motion with more bandwidth.' }
] as const;
export function ScreenShareSetup({
  value,
  policy,
  share,
  sourceName,
  switchSource,
  soundSupported,
  busy,
  still,
  setStill,
  submit,
}: {
  value: ScreenPreferences;
  policy?: ScreenPolicy;
  share?: Share;
  sourceName?: string;
  switchSource?: () => void;
  soundSupported: boolean;
  busy: boolean;
  still?: boolean;
  setStill: (value: boolean) => void;
  submit: (next: ScreenPreferences, sound: boolean) => Promise<void>;
}) {
  const { screen, grants } = useFeatures();
  const canUseHD = screen !== 'hidden' && grants.screen1080 !== undefined;
  const android = Capacitor.getPlatform() === 'android';
  const initial = effectiveScreenPreferences(value, share);
  const cap = policy?.maxBitrate ?? 450000;
  const hdFps = policy?.maxFrameRate ?? 30;
  const standardFps = Math.min(hdFps, share?.tier === 'fallback' ? 15 : 30);
  const [next, setNext] = useState(initial);
  const [sound, setSound] = useState(share?.includeAudio ?? !android);
  const [advanced, setAdvanced] = useState(false);
  const supported = !canUseHD && next.quality.startsWith('1080') ? { ...next, quality: '720p15' as const } : next;
  const maxFps = supported.quality.startsWith('1080') ? hdFps : standardFps;
  const selection = maxFps < 30 ? effectiveScreenPreferences(supported, { requestedFrameRate: 15 }) : supported;
  const height = selection.quality.startsWith('480') ? '480' : selection.quality.startsWith('1080') ? '1080' : '720';
  const fps = selection.quality.endsWith('30') ? '30' : '15';
  const fullHD: ScreenPreferences = { quality: hdFps >= 30 ? '1080p30' : '1080p15', bandwidth: Math.min(cap, 1500000) };

  return (
    <form
      className="screen-share-setup"
      onSubmit={e => {
        e.preventDefault();
        void submit(selection, soundSupported && sound);
      }}
    >
      {share && switchSource && (
        <div className="screen-share-source">
          <button className="secondary" type="button" disabled={busy} onClick={switchSource}>
            <MonitorUp size={18} />
            {t('Change shared screen')}
          </button>
          {sourceName && <bdi title={sourceName}>{sourceName}</bdi>}
        </div>
      )}
      <p>
        {t(
          share
            ? 'Adjust your current share without choosing a new screen.'
            : android
              ? 'Android 13 shares your entire phone screen, including other apps and notifications. Newer Android versions may offer a single-app choice. Use Stop sharing when finished.'
              : 'Choose how to share, then pick a screen or window.',
        )}
      </p>
      <div className="screen-presets">
        {screenPresets.map(preset => {
          const bounded = {
            quality: (standardFps < 30 ? preset.quality.replace('30', '15') : preset.quality) as ScreenQuality,
            bandwidth: Math.min(cap, preset.bandwidth),
          };
          return (
            <button
              type="button"
              key={preset.name}
              disabled={busy}
              aria-pressed={!advanced && next.quality === bounded.quality && next.bandwidth === bounded.bandwidth}
              onClick={() => {
                setAdvanced(false);
                setNext(bounded);
              }}
            >
              <strong>{t(preset.name)}</strong>
              <span>{t(preset.description)}</span>
              <small>{screenSummary(bounded, policy, share)}</small>
            </button>
          );
        })}
        {screen !== 'hidden' && (
          <button
            type="button"
            disabled={busy || !canUseHD}
            aria-pressed={!advanced && selection.quality.startsWith('1080')}
            onClick={() => {
              setAdvanced(false);
              setNext(fullHD);
            }}
          >
            <strong>1080p</strong>
            <span>{t(canUseHD ? 'Full HD for fine detail.' : 'Locked')}</span>
            <small>
              {screenSummary(fullHD, policy, {
                ...share,
                maxHeight: 1080,
                maxFrameRate: hdFps,
                requestedFrameRate: hdFps,
              })}
            </small>
          </button>
        )}
      </div>
      <div className="screen-share-options-row">
        {!share && (
          <label className="check-row">
            <input
              type="checkbox"
              checked={soundSupported && sound}
              disabled={busy || !soundSupported}
              onChange={e => setSound(e.target.checked)}
            />
            {t('Share sound')}
          </label>
        )}
        <button
          type="button"
          className="secondary"
          aria-expanded={advanced}
          disabled={busy}
          onClick={() => setAdvanced(!advanced)}
        >
          {t('Advanced')}
        </button>
      </div>
      {still !== undefined && (
        <label className="check-row screen-still-option">
          <input
            type="checkbox"
            checked={still}
            disabled={busy}
            onChange={event => setStill(event.target.checked)}
          />
          {t('Show a blurred snapshot to people in this call')}
        </label>
      )}
      {advanced && (
        <fieldset disabled={busy} className="screen-advanced">
          <legend>{t('Advanced screen settings')}</legend>
          <label>
            {t('Resolution')}
            <select
              aria-label={t('Screen resolution')}
              value={height}
              onChange={e => setNext({ ...next, quality: `${e.target.value}p${fps}` as ScreenQuality })}
            >
              <option value="480">480p</option>
              <option value="720">720p</option>
              {screen !== 'hidden' && (
                <option value="1080" disabled={!canUseHD}>
                  1080p{canUseHD ? '' : ' · ' + t('Locked')}
                </option>
              )}
            </select>
          </label>
          <label>
            {t('FPS')}
            <select
              aria-label={t('Screen FPS')}
              value={fps}
              onChange={e => setNext({ ...next, quality: `${height}p${e.target.value}` as ScreenQuality })}
            >
              <option value="15">15</option>
              <option value="30" disabled={maxFps < 30}>30</option>
            </select>
          </label>
          <label>
            {t('Bitrate')}
            <select
              aria-label={t('Screen bandwidth')}
              value={next.bandwidth}
              onChange={e => setNext({ ...next, bandwidth: Number(e.target.value) })}
            >
              {screenBandwidths.map(n => (
                <option key={n} value={n} disabled={n > cap}>
                  {n / 1000} {t('kbps')}
                </option>
              ))}
            </select>
          </label>
        </fieldset>
      )}
      {!share && sound && soundSupported && (
        <p>
          {t(
            android
              ? 'Shares supported game and media sound. Some apps block audio capture. Dorham call audio is excluded.'
              : window.desktop?.startCaptureAudio
                ? 'Choose the sound to share in the next picker. Available options depend on your Windows version. Check the description before sharing.'
                : 'Enable audio in your browser’s picker if the selected tab, window, or screen offers it.',
          )}
        </p>
      )}
      {!soundSupported && <p>{t('Shared sound is unavailable on this capture path.')}</p>}
      <div className="screen-share-summary">
        <p role="status">
          {screenSummary(selection, policy, {
            ...share,
            maxHeight: height === '1080' ? 1080 : undefined,
            maxFrameRate: maxFps,
            requestedFrameRate: Number(fps),
          })}{' '}
          · {t('Maximum for video and shared sound. Actual use adapts to your connection.')}
        </p>
        <p>{t('On weak connections, Dorham sends fewer frames to keep text readable.')}</p>
      </div>
      {maxFps < 30 && <p>{t('30fps is unavailable on this sharing slot.')}</p>}
      {screenSettings(next.quality, policy, share, next.bandwidth).bitrate < 300000 && (
        <p>{t('Shared sound uses part of the selected bandwidth.')}</p>
      )}
      <button className="primary" disabled={busy}>
        {t(busy ? 'Applying…' : share ? 'Apply sharing settings' : android ? 'Share phone screen' : 'Choose screen')}
      </button>
    </form>
  );
}
