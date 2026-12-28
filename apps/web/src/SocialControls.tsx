import { AndroidNotificationSettings } from './AndroidNotifications';
import { useRelease } from './ReleaseProvider';
import { useEffect, useState } from 'react';
import { type Channel, type Server } from '@dorham/contracts';
import { request } from './api';
import { t as tr, currentLanguage } from './i18n';
import { soundPreferences, saveSoundPreferences, unlockSounds, playCue } from './notifications';
declare const __APP_VERSION__: string;
export function AppVersion() { const { info } = useRelease(); return <p className="app-version">Dorham · {tr('Version')} <strong>{info?.current || __APP_VERSION__}</strong></p>; }
export function NotificationSettings() {
  const [preferences, setPreferences] = useState(soundPreferences);
  function save(next: typeof preferences) { setPreferences(next); saveSoundPreferences(next); }
  return <section className="notification-settings">
    <AndroidNotificationSettings/>
    <h3>{tr('Notification sounds')}</h3>
    {(['messages', 'voice'] as const).map(key => <label className="check-row" key={key}>
      <input type="checkbox" checked={preferences[key]} onChange={e => save({ ...preferences, [key]: e.target.checked })}/>
      {tr(key === 'messages' ? 'Direct message and mention sounds' : 'Voice join, leave, mute and unmute sounds')}
    </label>)}
    <label>{tr('Notification volume')} <output>{preferences.volume}%</output>
      <input type="range" aria-label={tr('Notification volume')} min={0} max={100} value={preferences.volume} onChange={e => save({ ...preferences, volume: Number(e.target.value) })}/>
    </label>
    <button type="button" className="secondary" onClick={() => { unlockSounds(); playCue('message', false, true); }}>{tr('Preview notification sound')}</button>
    <small>{tr('Do not disturb silences incoming notifications. Your microphone feedback still plays. Sound starts after interacting with the app.')}</small>
  </section>;
}
type Invite = { code: string; url: string; expiresAt: number; remaining: number };
export function MemberInviteSetting({ server, refresh, error }: { server: Server; refresh: () => Promise<void>; error: (e: unknown) => void }) {
  const [enabled, setEnabled] = useState(server.allowMemberInvites !== false), [busy, setBusy] = useState(false);
  useEffect(() => { if (!busy) setEnabled(server.allowMemberInvites !== false); }, [server.id, server.allowMemberInvites, busy]);
  return <><label className="check-row"><input type="checkbox" checked={enabled} disabled={busy} onChange={event => {
    const previous = enabled, next = event.target.checked; setEnabled(next); setBusy(true);
    void request(`/servers/${server.id}`, { allowMemberInvites: next }, 'PATCH').then(refresh).catch(reason => { setEnabled(previous); error(reason); }).finally(() => setBusy(false));
  }}/>{tr('Allow members to create invite links')}</label><p>{tr('Members manage their own links. Turning this off stops new member invitations; existing links remain valid until revoked.')}</p></>;
}
export function InvitationManager({ serverId, channels = [], error }: { serverId: string; channels?: Channel[]; error: (e: unknown) => void }) {
  const [invites, setInvites] = useState<Invite[]>([]);
  const [hours, setHours] = useState(168);
  const [uses, setUses] = useState(10);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState('');
  const [channelId, setChannelId] = useState('');

  async function load() {
    setInvites((await request(`/servers/${serverId}/invites`)).invites);
  }
  useEffect(() => {
    void load().catch(error);
  }, [serverId]);

  return (
    <section className="invite-section">
      <h3>{tr('Good company starts with an invite.')}</h3>
      <p>{tr('Active links stay here until they expire, run out of joins, or are revoked.')}</p>
      <div className="invite-options">
        <label>
          {tr('Invitation destination')}
          <select
            aria-label={tr('Invitation destination')}
            value={channelId}
            onChange={e => setChannelId(e.target.value)}
          >
            <option value="">{tr('First available text channel')}</option>
            {channels.map(channel => (
              <option key={channel.id} value={channel.id}>
                {channel.kind === 'text' ? '#' : '♪'} {channel.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          {tr('Invite duration')}
          <select value={hours} onChange={e => setHours(Number(e.target.value))}>
            <option value={24}>{tr('1 day')}</option>
            <option value={168}>{tr('7 days')}</option>
          </select>
        </label>
        <label>
          {tr('Maximum joins')}
          <input type="number" min={1} max={100} value={uses} onChange={e => setUses(Number(e.target.value))} />
        </label>
      </div>
      <button
        className="secondary"
        disabled={busy || !Number.isInteger(uses) || uses < 1 || uses > 100}
        onClick={() => {
          setBusy(true);
          void request(`/servers/${serverId}/invites`, {
            hours,
            uses,
            ...(channelId ? { channelId } : {}),
          })
            .then(load)
            .catch(error)
            .finally(() => setBusy(false));
        }}
      >
        {tr('Create invite link')}
      </button>
      {invites
        .filter(i => i.expiresAt > Date.now())
        .map(invite => (
          <div className="saved-invite" key={invite.code}>
            <div className="invite-link">
              <input aria-label={tr('Invite link')} readOnly value={invite.url} />
              <button
                className="secondary"
                onClick={() => {
                  void navigator.clipboard
                    .writeText(invite.url)
                    .then(() => setCopied(invite.code))
                    .catch(error);
                }}
              >
                {tr(copied === invite.code ? 'Copied' : 'Copy invite')}
              </button>
            </div>
            <small>
              {tr('Expires')} {new Date(invite.expiresAt).toLocaleString(currentLanguage())} · {invite.remaining}{' '}
              {tr('joins remaining')}
            </small>
            <button
              className="danger-button"
              onClick={() => {
                void request(`/servers/${serverId}/invites/${encodeURIComponent(invite.code)}`, {}, 'DELETE')
                  .then(load)
                  .catch(error);
              }}
            >
              {tr('Revoke invite')}
            </button>
          </div>
        ))}
    </section>
  );
}

export function BlockedPeople({
  users,
  refresh,
  error,
}: {
  users: import('@dorham/contracts').PublicUser[];
  refresh: () => Promise<void>;
  error: (e: unknown) => void;
}) {
  return (
    <details className="blocked-people">
      <summary>
        {tr('Blocked people')} ({users.length})
      </summary>
      <p>{tr('Blocking stops direct messages in both directions. Shared server messages and voice are unaffected.')}</p>
      {users.map(user => (
        <div className="device-row" key={user.id}>
          <span>
            {user.displayName}
            <small>@{user.username}</small>
          </span>
          <button
            className="secondary"
            onClick={() => {
              void request(`/users/${user.id}/block`, { blocked: false }).then(refresh).catch(error);
            }}
          >
            {tr('Unblock person')}
          </button>
        </div>
      ))}
    </details>
  );
}
