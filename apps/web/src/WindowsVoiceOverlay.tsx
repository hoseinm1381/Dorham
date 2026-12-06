import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { AlignLeft, LayoutGrid, List, Mic, MicOff } from 'lucide-react';
import type { VoiceRoom } from '@dorham/contracts';
import { t } from './i18n';
import { assetUrl } from './api';
import './windows-overlay.css';
import '../../desktop/overlay.css';
import { speakingStore } from './LiveStatus';
const layouts = [
  { value: 'classic', label: 'Classic', icon: List },
  { value: 'pills', label: 'Pills', icon: AlignLeft },
  { value: 'tiles', label: 'Tiles', icon: LayoutGrid },
] as const;
const positions = {
  'top-left': 'Top left', 'top-right': 'Top right',
  'bottom-left': 'Bottom left', 'bottom-right': 'Bottom right',
} as const;
type OverlayLayout = typeof layouts[number]['value'];
type OverlayAvatarShape = 'round' | 'rounded-square';
export type OverlayPreferences = {
  enabled: boolean;
  position: keyof typeof positions;
  opacity?: number;
  speakersOnly?: boolean;
  monitor?: number | null;
  monitors?: string[];
  layout?: OverlayLayout;
  avatarShape?: OverlayAvatarShape;
  scale?: number;
};
export type OverlayState = { channel: string; language: string; sharing?: boolean; members: { id?: string; name: string; avatar?: string | null; muted: boolean; deafened: boolean; serverMuted: boolean; speaking: boolean; watching?: boolean }[] } | null;
export function WindowsOverlayBridge({ room, name, language, musicMuted = false, streamViewers }: { room: VoiceRoom | null; name: string; language: string; musicMuted?: boolean; streamViewers?: string[] }) {
  const [enabled, setEnabled] = useState(false);
  useEffect(() => {
    let live = true;
    let receivedPreference = false;
    const remove = window.desktop?.onOverlayPreferences?.(value => {
      receivedPreference = true;
      setEnabled(value.enabled);
    });
    void window.desktop?.getOverlay?.().then(value => { if (live && !receivedPreference) setEnabled(value.enabled); }).catch(() => {});
    return () => { live = false; remove?.(); };
  }, []);
  const speaking = useSyncExternalStore(enabled && room ? speakingStore.subscribeAll : noSubscription, enabled && room ? speakingStore.snapshot : emptySnapshot);
  useWindowsVoiceOverlay(room, name, speaking, language, enabled, musicMuted, streamViewers);
  return null;
}
const emptySpeaking: Record<string, boolean> = {};
const emptySnapshot = () => emptySpeaking;
const noSubscription = () => () => {};
function thumbnailSource(avatar: string | null) {
  if (!avatar || !/^\/(?:avatars\/[A-Za-z0-9_-]+\.webp|catalog\/[A-Za-z0-9_-]{1,80}\/[a-f0-9]{64})$/.test(avatar)) return '';
  // Canvas reads need CORS. Keep them separate from display-only image cache entries.
  return `${assetUrl(avatar)}?overlay=1`;
}
export function useWindowsVoiceOverlay(room: VoiceRoom | null, name: string, speaking: Record<string, boolean>, language: string, enabled: boolean, musicMuted = false, streamViewers?: string[]) {
  const thumbnails = useRef(new Map<string, string>()), previous = useRef(new Map<string, string>());
  const [revision, setRevision] = useState(0);
  const pending = useRef<ReturnType<typeof setTimeout> | undefined>(undefined), latest = useRef({ room, name, language, speaking, musicMuted, streamViewers });
  latest.current = { room, name, language, speaking, musicMuted, streamViewers };
  const avatarSources = JSON.stringify([...new Set(enabled ? room?.members.map(m => thumbnailSource(m.user.avatar)).filter(Boolean) || [] : [])]);
  useEffect(() => {
    if (!window.desktop?.updateOverlay || !enabled) return;
    let active = true; const images: HTMLImageElement[] = [], wanted = new Set(JSON.parse(avatarSources) as string[]);
    for (const key of thumbnails.current.keys()) if (!wanted.has(key)) thumbnails.current.delete(key);
    for (const source of wanted) {
      if (thumbnails.current.has(source)) continue;
      const image = new Image(); images.push(image); image.crossOrigin = 'anonymous'; image.referrerPolicy = 'no-referrer';
      image.onload = () => {
        if (!active) return;
        try {
          const canvas = document.createElement('canvas'); canvas.width = canvas.height = 64;
          const context = canvas.getContext('2d');
          if (!context) return;
          const { naturalWidth, naturalHeight } = image;
          const size = Math.min(naturalWidth, naturalHeight);
          context.drawImage(image, (naturalWidth - size) / 2, (naturalHeight - size) / 2, size, size, 0, 0, 64, 64);
          const png = canvas.toDataURL('image/png');
          if (png.length <= 32768) { thumbnails.current.set(source, png); setRevision(value => value + 1); }
        } catch { /* Keep initials if an avatar cannot be read. */ }
      };
      image.src = source;
    }
    return () => { active = false; for (const image of images) { image.onload = null; image.removeAttribute('src'); } };
  }, [avatarSources, enabled]);
  useEffect(() => {
    if (!window.desktop?.updateOverlay) return;
    if (!enabled || !room) { if (pending.current) clearTimeout(pending.current); pending.current = undefined; previous.current.clear(); window.desktop.updateOverlay(null); return; }
    if (pending.current) return;
    // Coalesce bursts of speaking events without a persistent polling timer.
    pending.current = setTimeout(() => {
      pending.current = undefined;
      const { room, name, language, speaking, musicMuted, streamViewers } = latest.current;
      if (!room) return;
      const next = new Map<string, string>();
      const members = room.members.map(member => {
        const id = member.user.id, avatar = thumbnails.current.get(thumbnailSource(member.user.avatar)) || '';
        next.set(id, avatar);
                const bot = member.user.kind === 'music';
        return { id, name: bot ? t('Dorham Music') + ' · ' + t('BOT') : member.user.displayName, ...(previous.current.get(id) === avatar ? {} : { avatar: avatar || null }), muted: bot ? musicMuted : member.muted, deafened: member.deafened || member.serverDeafened === true, serverMuted: member.serverMuted, speaking: speaking[id] === true, watching: streamViewers?.includes(id) === true };
      });
      previous.current = next; window.desktop?.updateOverlay?.({ channel: name, language, members, sharing: Boolean(streamViewers) });
    }, 40);
  }, [room, name, language, speaking, enabled, revision, musicMuted, streamViewers]);
  useEffect(() => () => { if (pending.current) clearTimeout(pending.current); window.desktop?.updateOverlay?.(null); }, []);
}
const defaultAppearance = {
  layout: 'classic', avatarShape: 'round', scale: 100, opacity: 60, position: 'top-left', monitor: null,
} satisfies Partial<OverlayPreferences>;
type Appearance = Required<Pick<OverlayPreferences, keyof typeof defaultAppearance>>;

function appearanceFrom(prefs: OverlayPreferences): Appearance {
  return {
    layout: prefs.layout ?? defaultAppearance.layout,
    avatarShape: prefs.avatarShape ?? defaultAppearance.avatarShape,
    scale: prefs.scale ?? defaultAppearance.scale,
    opacity: prefs.opacity ?? defaultAppearance.opacity,
    position: prefs.position,
    monitor: prefs.monitor ?? null,
  };
}

function OverlayPreview({ appearance, speakersOnly }: { appearance: Appearance; speakersOnly: boolean }) {
  return <div className="overlay-preview" aria-hidden="true">
    <span className="overlay-preview-label">{t('Preview')}</span>
    <div className="overlay-preview-screen" data-position={appearance.position}>
      <div className="voice-art" data-layout={appearance.layout} data-avatar-shape={appearance.avatarShape}
        style={{ zoom: appearance.scale / 100, opacity: appearance.opacity / 100 }}>
        <div className="voice-art-members">
          <div className="member speaking">
            <span className="avatar">{t('Speaking').slice(0, 1)}</span>
            <bdi className="name">{t('Speaking')}</bdi>
            <span className="state"><Mic className="on"/></span>
          </div>
          {!speakersOnly && <div className="member muted">
            <span className="avatar">{t('Muted').slice(0, 1)}</span>
            <bdi className="name">{t('Muted')}</bdi>
            <span className="state"><MicOff className="off"/></span>
          </div>}
        </div>
      </div>
    </div>
  </div>;
}

export function WindowsVoiceOverlaySettings({ error }: { error: (error: unknown) => void }) {
  const [prefs, setPrefs] = useState<OverlayPreferences>();
  const [appearance, setAppearance] = useState<Appearance>(defaultAppearance);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  useEffect(() => {
    let active = true;
    void window.desktop?.getOverlay?.().then(value => {
      if (!active) return;
      setPrefs(value);
      setAppearance(appearanceFrom(value));
    }).catch(cause => { if (active) error(cause); });
    return () => { active = false; };
  }, []);
  const configure = window.desktop?.configureOverlay;
  if (!configure) return null;
  if (!prefs) return <p role="status">{t('Please wait…')}</p>;
  const custom = prefs.scale !== undefined;
  const dirty = JSON.stringify(appearance) !== JSON.stringify(appearanceFrom(prefs));

  async function save(next: OverlayPreferences, applied = false) {
    if (!configure || busy) return;
    setBusy(true);
    try {
      const current = await configure(next);
      setPrefs(current);
      if (applied) {
        setAppearance(appearanceFrom(current));
        setSaved(true);
      }
    } catch (cause) {
      error(cause);
    } finally {
      setBusy(false);
    }
  }
  function change(patch: Partial<Appearance>) {
    setSaved(false);
    setAppearance(previous => ({ ...previous, ...patch }));
  }

  return <fieldset className="game-overlay-settings" aria-label={t('Windows voice overlay')} disabled={busy}>
    <div className="overlay-toggles">
      <label className="check-row"><input type="checkbox" checked={prefs.enabled}
        onChange={event => { void save({ ...prefs, enabled: event.target.checked, opacity: prefs.opacity ?? 60 }); }}/>
        {t('Show voice overlay in games')}
      </label>
      {prefs.speakersOnly !== undefined && <label className="check-row">
        <input type="checkbox" checked={prefs.speakersOnly} onChange={event => { void save({ ...prefs, speakersOnly: event.target.checked }); }}/>
        {t('Show only people who are speaking')}
      </label>}
      <small>{t('Click-through voice status for windowed and borderless games.')}</small>
    </div>
    {custom && <>
      <OverlayPreview appearance={appearance} speakersOnly={prefs.speakersOnly === true}/>
      <fieldset className="overlay-layout-picker">
        <legend>{t('Overlay layout')}</legend>
        <div className="overlay-layout-options">{layouts.map(({ value, label, icon: Icon }) =>
          <label key={value} className="overlay-layout-choice">
            <input type="radio" name="overlay-layout" checked={appearance.layout === value}
              onChange={() => change({ layout: value })}/>
            <span><Icon size={18}/>{t(label)}</span>
          </label>
        )}</div>
      </fieldset>
    </>}
    <div className="overlay-control-grid">
      <label>{t('Overlay position')}
        <select value={appearance.position} onChange={event => change({ position: event.target.value as Appearance['position'] })}>
          {Object.entries(positions).map(([value, name]) => <option value={value} key={value}>{t(name)}</option>)}
        </select>
      </label>
      {Boolean(prefs.monitors?.length) && <label>{t('Overlay display')}
        <select value={appearance.monitor ?? ''} onChange={event => change({ monitor: event.target.value === '' ? null : Number(event.target.value) })}>
          <option value="">{t('Follow the Dorham window')}</option>
          {prefs.monitors?.map((name, index) => <option key={index} value={index}>{name}</option>)}
        </select>
      </label>}
      {custom && <label>{t('Avatar shape')}
        <select value={appearance.avatarShape} onChange={event => change({ avatarShape: event.target.value as OverlayAvatarShape })}>
          <option value="round">{t('Circle')}</option>
          <option value="rounded-square">{t('Rounded square')}</option>
        </select>
      </label>}
      {custom && <label className="overlay-range">
        <span>{t('Overlay size')} <output dir="ltr">{appearance.scale}%</output></span>
        <input type="range" aria-label={t('Overlay size')} min={75} max={150} step={5} value={appearance.scale}
          onChange={event => change({ scale: Number(event.target.value) })}/>
      </label>}
      {(custom || prefs.opacity !== undefined) && <label className="overlay-range">
        <span>{t('Overlay opacity')} <output dir="ltr">{appearance.opacity}%</output></span>
        <input type="range" aria-label={t('Overlay opacity')} min={10} max={100} value={appearance.opacity}
          onChange={event => change({ opacity: Number(event.target.value) })}/>
      </label>}
    </div>
    <div className="overlay-settings-actions">
      <button className="primary" type="button" disabled={!dirty}
        onClick={() => { void save({ ...prefs, ...appearance }, true); }}>{t('Apply changes')}</button>
      {custom && <button className="secondary" type="button" onClick={() => change(defaultAppearance)}>{t('Reset appearance')}</button>}
      <small role="status">{saved ? t('Saved') : ''}</small>
    </div>
  </fieldset>;
}
