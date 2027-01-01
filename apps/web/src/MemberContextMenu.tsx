import { useMenuBack } from './useMenuBack';
import { useEffect, useLayoutEffect, useRef, useState, type DragEvent, type MouseEvent } from 'react';
import { createPortal } from 'react-dom';
import type { Channel, PublicUser, Server, ServerMember, VoicePresence, VoiceRoom } from '@dorham/contracts';
import type { MediaTransport } from '@dorham/media';
import { MicrophoneGainControl } from './MicrophoneGainControl';
import { canMoveMember, type MemberModerationInfo } from '../../../packages/contracts/src/moderation';
import { request } from './api';
import { t, formatNumber } from './i18n';
import './member-moderation.css';

type Target = { user: PublicUser; serverId: string | null; x: number; y: number; trigger: HTMLElement; openRosterProfile?: () => void };
type LocalAudio = { level: number; restore: number; change: (level: number) => void };
type StreamAudio = { level: number; muted: boolean; change: (level: number, muted: boolean) => void };
type Options = {
  me?: PublicUser;
  serverId: string | null;
  servers: Server[];
  channels: Channel[];
  members: ServerMember[];
  presence: VoicePresence[];
  room: VoiceRoom | null;
  transport: MediaTransport | null;
  volumes: Record<string, number>;
  streamAudio?: (id: string) => StreamAudio | undefined;
  setVolume: (id: string, level: number) => void;
  profile: (user: PublicUser) => void;
  soundboard?: { mutedSenders: ReadonlySet<string>; toggleSender: (id: string) => void };
  error: (error: unknown) => void;
  changed: () => Promise<void>;
};

export function useMemberModeration(o: Options) {
  const [target, setTarget] = useState<Target | null>(null);
  const [drag, setDrag] = useState<{ userId: string; channelId: string; serverId: string } | null>(null);
  const [over, setOver] = useState('');
  const closeMenu = () => setTarget(null);
  const audible = useRef<Record<string, number>>({});
  useEffect(() => { audible.current = {}; }, [o.me?.id]);
  useEffect(() => { setTarget(null); setDrag(null); setOver(''); }, [o.serverId, o.me?.id]);

  function source(user: PublicUser) {
    return o.room?.members.some(m => m.user.id === user.id)
      ? o.room.channelId
      : o.presence.find(v => v.members.some(m => m.user.id === user.id))?.channelId;
  }

  function allowed(user: PublicUser, channelId?: string) {
    const ch = o.channels.find(c => c.id === channelId);
    const server = o.servers.find(s => s.id === ch?.serverId);
    const member = o.members.find(m => m.user.id === user.id);
    const actor = o.members.find(m => m.user.id === o.me?.id);
    return Boolean(
      ch?.permissions.moderate &&
        server?.id === o.serverId &&
        member &&
        user.id !== o.me?.id &&
        canMoveMember(actor?.authority || server!.role, member.authority || member.role),
    );
  }

  function openMenu(user: PublicUser, serverId: string | null, trigger: HTMLElement, x?: number, y?: number, openRosterProfile?: () => void) {
    const rect = trigger.getBoundingClientRect();
    setTarget({ user, serverId, x: x ?? rect.left + 10, y: y ?? rect.bottom, trigger, openRosterProfile });
  }

  function bind(user: PublicUser, channelId = source(user)) {
    return {
      onContextMenu: (e: MouseEvent<HTMLElement>) => {
        const serverId = o.channels.find(c => c.id === channelId)?.serverId || o.serverId;
        if (!serverId && user.id !== o.me?.id) return;
        e.preventDefault();
        e.stopPropagation();
        openMenu(
          user,
          serverId,
          e.currentTarget,
          e.type === 'contextmenu' ? e.clientX || undefined : undefined,
          e.type === 'contextmenu' ? e.clientY || undefined : undefined,
        );
      },
      draggable: allowed(user, channelId),
      onDragStart: (e: DragEvent<HTMLElement>) => {
        if (!channelId || !allowed(user, channelId) || (e.target as HTMLElement).closest('input,select,textarea')) {
          e.preventDefault();
          return;
        }
        const serverId = o.channels.find(c => c.id === channelId)!.serverId;
        const value = { userId: user.id, channelId, serverId };
        e.dataTransfer.setData('application/x-dorham-voice', JSON.stringify(value));
        e.dataTransfer.effectAllowed = 'move';
        setDrag(value);
        setTarget(null);
      },
      onDragEnd: () => {
        setDrag(null);
        setOver('');
      },
    };
  }

  function bindRoster(user: PublicUser, openProfile: () => void) {
    const { draggable, onDragStart, onDragEnd } = bind(user);
    return {
      draggable,
      onDragStart,
      onDragEnd,
      openMenu: (trigger: HTMLElement, x?: number, y?: number) => openMenu(user, o.serverId, trigger, x, y, openProfile),
    };
  }

  function drop(channel: Channel) {
    const enabled = Boolean(
      drag && channel.kind === 'voice' && channel.serverId === drag.serverId && channel.id !== drag.channelId && channel.permissions.moderate,
    );
    return {
      'data-voice-drop': enabled ? (over === channel.id ? 'active' : 'ready') : undefined,
      onDragOver: (e: DragEvent<HTMLElement>) => {
        if (enabled) {
          e.preventDefault();
          e.dataTransfer.dropEffect = 'move';
          setOver(channel.id);
        }
      },
      onDragLeave: (e: DragEvent<HTMLElement>) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node)) setOver('');
      },
      onDrop: (e: DragEvent<HTMLElement>) => {
        if (!enabled || !drag) return;
        e.preventDefault();
        const from = drag;
        setDrag(null);
        setOver('');
        void request(`/voice/${from.channelId}/move`, { userId: from.userId, channelId: channel.id }).then(o.changed).catch(o.error);
      },
    };
  }

  const audioId = target?.user.id;
  const audio: LocalAudio | undefined =
    audioId && audioId !== o.me?.id && o.room?.members.some(m => m.user.id === audioId)
      ? {
          level: o.volumes[audioId] ?? 100,
          restore: audible.current[audioId] || 100,
          change: value => {
            const level = Math.max(0, Math.min(200, value));
            const previous = o.volumes[audioId] ?? 100;
            if (level > 0) audible.current[audioId] = level;
            else if (previous > 0) audible.current[audioId] = previous;
            o.setVolume(audioId, level);
          },
        }
      : undefined;
  const soundboard =
    audioId && audioId !== o.me?.id && o.soundboard
      ? {
          muted: o.soundboard.mutedSenders.has(audioId),
          toggle: () => o.soundboard?.toggleSender(audioId),
        }
      : undefined;
  const rosterServer = target?.openRosterProfile && o.servers.find(server => server.id === target.serverId);
  const rosterMember =
    rosterServer && rosterServer.ownerId === o.me?.id && rosterServer.memberListRevision !== undefined
      ? o.members.find(member => member.user.id === audioId)
      : undefined;

  return {
    bind,
    bindRoster,
    drop,
    closeMenu,
    openProfileActions: (user: PublicUser, trigger: HTMLElement) =>
      openMenu(user, o.serverId, trigger, undefined, undefined, () => o.profile(user)),
    menuOpen: Boolean(target),
    menu: target && (
      <MemberContextMenu
        key={`${target.serverId}:${target.user.id}:${Boolean(target.openRosterProfile)}`}
        target={target}
        channels={o.channels}
        audio={audio}
        streamAudio={o.streamAudio?.(target.user.id)}
        soundboard={soundboard}
        microphone={target.user.id === o.me?.id ? { transport: o.transport, error: o.error } : undefined}
        rosterMember={rosterMember}
        close={closeMenu}
        profile={o.profile}
        changed={o.changed}
      />
    ),
  };
}

function MemberContextMenu({
  target,
  channels,
  audio,
  streamAudio,
  soundboard,
  microphone,
  rosterMember,
  close,
  profile,
  changed,
}: {
  target: Target;
  channels: Channel[];
  audio?: LocalAudio;
  streamAudio?: StreamAudio;
  soundboard?: { muted: boolean; toggle: () => void };
  microphone?: { transport: MediaTransport | null; error: (error: unknown) => void };
  rosterMember?: ServerMember;
  close: () => void;
  profile: (user: PublicUser) => void;
  changed: () => Promise<void>;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [info, setInfo] = useState<MemberModerationInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [moving, setMoving] = useState(false);
  const [confirm, setConfirm] = useState<'kick' | 'ban' | 'timeout' | null>(null);
  const [seconds, setSeconds] = useState(600);
  const [reason, setReason] = useState('');
  useMenuBack(ref, true, () => {
    if (confirm) {
      if (!busy) setConfirm(null);
    } else if (moving) {
      setMoving(false);
      ref.current?.querySelector<HTMLButtonElement>('button[aria-expanded=true]')?.focus();
    } else {
      close();
      target.trigger.focus();
    }
  });
  const [position, setPosition] = useState({ left: target.x, top: target.y });

  useEffect(() => {
    if (microphone || !target.serverId) return;
    let active = true;
    void request<MemberModerationInfo>(`/servers/${target.serverId}/members/${target.user.id}/moderation`)
      .then(value => {
        if (active) setInfo(value);
      })
      .catch(() => {
        if (active) setError('Member controls are unavailable.');
      });
    return () => {
      active = false;
    };
  }, []);

  useLayoutEffect(() => {
    const rect = ref.current?.getBoundingClientRect();
    if (rect) {
      setPosition({
        left: Math.max(8, Math.min(target.x, innerWidth - rect.width - 8)),
        top: Math.max(8, Math.min(target.y, innerHeight - rect.height - 8)),
      });
    }
  }, [info, moving, confirm, target.x, target.y, Boolean(streamAudio)]);

  useEffect(() => {
    const outside = (e: PointerEvent) => {
      if (!ref.current?.contains(e.target as Node)) close();
    };
    document.addEventListener('pointerdown', outside);
    window.addEventListener('resize', close);
    ref.current?.querySelector<HTMLButtonElement>('button')?.focus();
    return () => {
      document.removeEventListener('pointerdown', outside);
      window.removeEventListener('resize', close);
    };
  }, []);

  useEffect(() => {
    ref.current?.querySelector<HTMLElement>(confirm ? 'select,input,button' : '[role^=menuitem]')?.focus();
  }, [confirm]);

  async function action(route: string, body: unknown, method = 'POST') {
    setBusy(true);
    setError('');
    try {
      await request(route, body, method);
      await changed();
      close();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Action failed. Try again.');
      setBusy(false);
    }
  }

  const memberPath = `/servers/${target.serverId}/members/${target.user.id}`;
  const memberRoute = memberPath + '/moderate';
  const voiceAction = (actionName: string) => {
    if (info?.voice) void action(`/voice/${info.voice.channelId}/moderate`, { userId: target.user.id, action: actionName });
  };
  const destinations = channels.filter(
    c => c.serverId === target.serverId && c.kind === 'voice' && c.id !== info?.voice?.channelId && c.permissions.moderate,
  );

  return createPortal(
    <div
      ref={ref}
      className="member-context-menu"
      role={confirm ? 'dialog' : 'menu'}
      aria-label={t(confirm ? 'Confirm moderation action' : 'Member actions')}
      style={position}
      onContextMenu={e => e.preventDefault()}
      onKeyDown={e => {
        if (confirm || (e.target as HTMLElement).closest('input,select,textarea') || !['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) {
          return;
        }
        const buttons = Array.from(ref.current?.querySelectorAll<HTMLButtonElement>('[role^=menuitem]:not(:disabled)') || []);
        if (!buttons.length) return;
        e.preventDefault();
        const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
        const nextIndex =
          e.key === 'Home'
            ? 0
            : e.key === 'End'
              ? buttons.length - 1
              : (index + (e.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length;
        buttons[nextIndex].focus();
      }}
    >
      <strong className="context-person">
        <bdi>{target.user.displayName}</bdi>
      </strong>
      {confirm ? (
        <form
          onSubmit={e => {
            e.preventDefault();
            void action(memberRoute, { action: confirm, ...(confirm === 'timeout' ? { seconds } : {}), reason });
          }}
        >
          <h3>{t(confirm === 'ban' ? 'Ban from server' : confirm === 'kick' ? 'Kick from server' : 'Time out member')}</h3>
          <p>
            {t(
              confirm === 'ban'
                ? 'They cannot rejoin this server until unbanned.'
                : confirm === 'kick'
                  ? 'They will leave this server and voice. An invite lets them rejoin.'
                  : 'Temporarily blocks messages, reactions and voice in this server.',
            )}
          </p>
          {confirm === 'timeout' && (
            <label>
              {t('Timeout duration')}
              <select
                aria-label={t('Timeout duration')}
                value={seconds}
                disabled={busy}
                onChange={e => setSeconds(Number(e.target.value))}
              >
                {[
                  [60, '1 minute'],
                  [600, '10 minutes'],
                  [3600, '1 hour'],
                  [86400, '1 day'],
                  [604800, '1 week'],
                ].map(([value, label]) => (
                  <option key={value} value={value}>
                    {t(String(label))}
                  </option>
                ))}
              </select>
            </label>
          )}
          <label>
            {t('Reason (optional)')}
            <input maxLength={320} value={reason} disabled={busy} onChange={e => setReason(e.target.value)} />
          </label>
          <div className="context-confirm-buttons">
            <button type="button" disabled={busy} onClick={() => setConfirm(null)}>
              {t('Cancel')}
            </button>
            <button className="danger" type="submit" disabled={busy}>
              {t(confirm === 'ban' ? 'Confirm ban' : confirm === 'kick' ? 'Confirm kick' : 'Apply timeout')}
            </button>
          </div>
        </form>
      ) : (
        <>
          <button
            role="menuitem"
            disabled={busy}
            onClick={() => {
              close();
              if (target.openRosterProfile) target.openRosterProfile();
              else profile(target.user);
            }}
          >
            {t('View profile')}
          </button>
          {rosterMember && (
            <button
              role="menuitem"
              disabled={busy}
              onClick={() => {
                void action(memberPath + '/visibility', { hidden: !rosterMember.hiddenFromMemberList }, 'PATCH');
              }}
            >
              {t(rosterMember.hiddenFromMemberList ? 'Show in member list' : 'Hide from member list')}
            </button>
          )}
          {microphone && <MicrophoneGainControl transport={microphone.transport} onError={microphone.error} compact />}
          {streamAudio && (
            <div className="member-local-audio" role="group" aria-label={t('Stream audio')}>
              <label>
                <span>
                  {t('Stream volume')}
                  <output>{formatNumber(streamAudio.level)}%</output>
                </span>
                <input
                  type="range"
                  min={0}
                  max={200}
                  value={streamAudio.level}
                  onChange={event => streamAudio.change(Number(event.target.value), streamAudio.muted)}
                />
              </label>
              <button
                type="button"
                aria-pressed={streamAudio.muted}
                onClick={() => streamAudio.change(streamAudio.level, !streamAudio.muted)}
              >
                {t(streamAudio.muted ? 'Unmute stream sound' : 'Mute stream sound')}
              </button>
            </div>
          )}
          {audio && (
            <div className="member-local-audio" role="group" aria-label={t('Personal voice volume')}>
              <label>
                <span>
                  {t('Voice volume for {name}', { name: target.user.displayName })}
                  <output>{formatNumber(audio.level)}%</output>
                </span>
                <input
                  type="range"
                  min={0}
                  max={200}
                  step={1}
                  value={audio.level}
                  aria-label={t('Voice volume for {name}', { name: target.user.displayName })}
                  title={t('0% mutes this person; 100% is original volume; 200% doubles the audio signal.')}
                  onChange={e => audio.change(Number(e.target.value))}
                />
              </label>
              <small>{t('Only changes what you hear.')}</small>
              <button
                type="button"
                role="menuitemcheckbox"
                aria-checked={audio.level === 0}
                onClick={() => audio.change(audio.level === 0 ? audio.restore : 0)}
              >
                {t(audio.level === 0 ? 'Unmute for me' : 'Mute for me')}
              </button>
            </div>
          )}
          {soundboard && (
            <button type="button" role="menuitemcheckbox" aria-checked={soundboard.muted} onClick={soundboard.toggle}>
              {t(soundboard.muted ? 'Unmute their soundboard' : 'Mute their soundboard')}
            </button>
          )}
          {!microphone && !info && !error && <p role="status">{t('Please wait…')}</p>}
          {info?.voice && (
            <>
              {info.actions.move && destinations.length > 0 && (
                <>
                  <button role="menuitem" disabled={busy} aria-expanded={moving} onClick={() => setMoving(!moving)}>
                    {t('Move to voice channel')} <span aria-hidden="true">{moving ? "▾" : "▸"}</span>
                  </button>
                  {moving && (
                    <div className="context-destinations">
                      {destinations.map(c => (
                        <button
                          role="menuitem"
                          key={c.id}
                          disabled={busy}
                          onClick={() => {
                            void action(`/voice/${info.voice!.channelId}/move`, { userId: target.user.id, channelId: c.id });
                          }}
                        >
                          {c.name}
                        </button>
                      ))}
                    </div>
                  )}
                </>
              )}
              {info.actions.voice && (
                <>
                  <button role="menuitem" disabled={busy} onClick={() => voiceAction(info.voice!.serverMuted ? 'unmute' : 'mute')}>
                    {t(info.voice.serverMuted ? 'Allow microphone' : 'Server mute')}
                  </button>
                  <button role="menuitem" disabled={busy} onClick={() => voiceAction(info.voice!.serverDeafened ? 'undeafen' : 'deafen')}>
                    {t(info.voice.serverDeafened ? 'Allow listening' : 'Server deafen')}
                  </button>
                  <button role="menuitem" disabled={busy} onClick={() => voiceAction(info.voice!.sharingAllowed ? 'denyShare' : 'allowShare')}>
                    {t(info.voice.sharingAllowed ? 'Disallow screen sharing' : 'Allow screen sharing')}
                  </button>
                  <button role="menuitem" disabled={busy} onClick={() => voiceAction('stopShare')}>
                    {t('Stop screen share')}
                  </button>
                  <button className="danger" role="menuitem" disabled={busy} onClick={() => voiceAction('kick')}>
                    {t('Disconnect from voice')}
                  </button>
                </>
              )}
            </>
          )}
          {info?.actions.timeout &&
            (info.timeoutUntil > Date.now() ? (
              <button role="menuitem" disabled={busy} onClick={() => { void action(memberRoute, { action: 'untimeout' }); }}>
                {t('Remove timeout')}
              </button>
            ) : (
              <button role="menuitem" disabled={busy} onClick={() => setConfirm('timeout')}>
                {t('Time out member')}
              </button>
            ))}
          {info?.actions.kick && (
            <button className="danger" role="menuitem" disabled={busy} onClick={() => setConfirm('kick')}>
              {t('Kick from server')}
            </button>
          )}
          {info?.actions.ban && (
            <button className="danger" role="menuitem" disabled={busy} onClick={() => setConfirm('ban')}>
              {t('Ban from server')}
            </button>
          )}
        </>
      )}
      {error && <p role="alert">{t(error)}</p>}
    </div>,
    target.trigger.closest('dialog') || document.body,
  );
}

export function ServerBanList({ serverId, error, initiallyOpen = false }: { serverId: string; error: (error: unknown) => void; initiallyOpen?: boolean }) {
  const [open, setOpen] = useState(initiallyOpen);
  const [bans, setBans] = useState<{ userId: string; displayName: string; reason: string; canUnban: boolean }[]>([]);
  const [busy, setBusy] = useState(initiallyOpen);
  async function load() {
    setBusy(true);
    try {
      setBans((await request<{ bans: typeof bans }>(`/servers/${serverId}/bans`)).bans);
    } catch (e) {
      error(e);
    } finally {
      setBusy(false);
    }
  }
  return (
    <details
      className="server-ban-list"
      open={open}
      onToggle={e => {
        const value = e.currentTarget.open;
        setOpen(value);
        if (value) void load();
      }}
    >
      <summary>{t('Server bans')}</summary>
      {open && (
        <>
          {bans.length === 0 && !busy && <p>{t('No banned members.')}</p>}
          {bans.map(b => (
            <div key={b.userId}>
              <span>
                <bdi>{b.displayName}</bdi>
                <small dir="auto">{b.reason}</small>
              </span>
              {b.canUnban && (
                <button
                  className="secondary"
                  disabled={busy}
                  onClick={() => {
                    setBusy(true);
                    void request(`/servers/${serverId}/members/${b.userId}/moderate`, { action: 'unban' })
                      .then(load)
                      .catch(e => {
                        error(e);
                        setBusy(false);
                      });
                  }}
                >
                  {t('Unban')}
                </button>
              )}
            </div>
          ))}
        </>
      )}
    </details>
  );
}
