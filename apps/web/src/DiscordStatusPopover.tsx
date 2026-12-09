import { useEffect, useRef, useState } from 'react';
import { Settings, History, Sparkles, Check } from 'lucide-react';
import type { PublicUser, Presence } from '@dorham/contracts';
import { Avatar } from './UserAvatar';
import { request } from './api';
import { t } from './i18n';
import { setUiMode, useUiMode } from './ui-mode';

const statuses: { id: Exclude<Presence, 'offline'>; label: string; desc: string; dot: string }[] = [
  { id: 'online', label: 'Online', desc: 'Visible as active', dot: 'online' },
  { id: 'idle', label: 'Idle', desc: 'Away for a moment', dot: 'idle' },
  { id: 'busy', label: 'Do not disturb', desc: 'Mute notification sounds', dot: 'busy' },
];

export function DiscordStatusPopover({
  me,
  open,
  close,
  openSettings,
  refresh,
  error,
}: {
  me: PublicUser;
  open: boolean;
  close: () => void;
  openSettings: () => void;
  refresh: () => Promise<void>;
  error: (err: unknown) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [saving, setSaving] = useState(false);
  const uiMode = useUiMode();

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') close();
    };
    document.addEventListener('mousedown', onDown);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('mousedown', onDown);
      document.removeEventListener('keydown', onKey);
    };
  }, [open, close]);

  if (!open) return null;

  async function pickStatus(status: Exclude<Presence, 'offline'>) {
    if (saving || me.status === status) return;
    setSaving(true);
    try {
      await request('/profile', { displayName: me.displayName, bio: me.bio, status }, 'PATCH');
      await refresh();
      close();
    } catch (e) {
      error(e);
    } finally {
      setSaving(false);
    }
  }

  return (
    <div ref={ref} className="discord-status-popover" role="dialog" aria-label={t('User status')}>
      <div
        className="discord-popout-banner"
        style={{ background: me.profileAccent || 'linear-gradient(135deg, #5865f2, #3b42a8)' }}
      />
      <div className="discord-popout-head">
        <div className="discord-popout-avatar-wrap">
          <Avatar user={me} online />
        </div>
        <div className="discord-popout-identity">
          <strong dir="auto">{me.displayName}</strong>
          <small dir="ltr">@{me.username}</small>
        </div>
      </div>

      <div className="discord-popout-section">
        <div className="discord-popout-label">{t('Status')}</div>
        <div className="discord-status-list">
          {statuses.map(item => (
            <button
              key={item.id}
              type="button"
              disabled={saving}
              className={`discord-status-item ${me.status === item.id ? 'active' : ''}`}
              onClick={() => { void pickStatus(item.id); }}
            >
              <span className={`discord-dot ${item.dot}`} />
              <span>
                <strong>{t(item.label)}</strong>
                <small>{t(item.desc)}</small>
              </span>
              {me.status === item.id && <Check size={14} className="discord-status-check" />}
            </button>
          ))}
        </div>
      </div>

      <div className="discord-popout-divider" />

      <div className="discord-popout-footer-actions">
        <button
          type="button"
          onClick={() => {
            close();
            openSettings();
          }}
        >
          <Settings size={15} /> {t('Edit profile & settings')}
        </button>
        <button
          type="button"
          onClick={() => {
            setUiMode(uiMode === 'discord' ? 'legacy' : 'discord');
            close();
          }}
        >
          {uiMode === 'discord' ? <History size={15} /> : <Sparkles size={15} />}
          {uiMode === 'discord' ? t('Switch to Legacy UI') : t('Switch to Discord UI')}
        </button>
      </div>
    </div>
  );
}
