import { useMemo, useState } from 'react';
import { MessageCircle, Phone, Search, ShieldOff, UserPlus, Users, Volume2, Radio } from 'lucide-react';
import type { Channel, PublicUser, Server, VoicePresence } from '@dorham/contracts';
import { normalizePeopleSearch } from '../../../packages/contracts/src/persian';
import { Avatar } from './UserAvatar';
import { t, formatNumber } from './i18n';

type FriendsTab = 'online' | 'all' | 'blocked';

export function DiscordHome({
  me,
  users,
  dms,
  blockedUsers,
  online,
  directCalls,
  connected,
  inCall,
  onStartDM,
  onStartCall,
  onUnblock,
  onDiscover,
  onOpenProfile,
}: {
  me: PublicUser;
  users: PublicUser[];
  dms: { id: string; user: PublicUser; lastMessageAt?: number; blocked?: boolean; blockedByMe?: boolean }[];
  blockedUsers: PublicUser[];
  online: Set<string>;
  directCalls?: boolean;
  connected: boolean;
  inCall: boolean;
  onStartDM: (user: PublicUser) => void;
  onStartCall: (dmId: string) => void;
  onUnblock: (user: PublicUser) => void;
  onDiscover: () => void;
  onOpenProfile: (user: PublicUser) => void;
}) {
  const [tab, setTab] = useState<FriendsTab>('online');
  const [query, setQuery] = useState('');

  const dmByUser = useMemo(() => new Map(dms.map(d => [d.user.id, d])), [dms]);
  const blockedIds = useMemo(() => new Set(blockedUsers.map(u => u.id)), [blockedUsers]);

  const people = useMemo(() => {
    const q = normalizePeopleSearch(query);
    const list =
      tab === 'blocked'
        ? blockedUsers
        : users.filter(u => u.id !== me.id && !u.deleted && !blockedIds.has(u.id) && (tab === 'all' || online.has(u.id)));
    return list
      .filter(u => !q || normalizePeopleSearch(`${u.displayName} ${u.username}`).includes(q))
      .sort((a, b) => {
        const aOn = online.has(a.id) ? 1 : 0;
        const bOn = online.has(b.id) ? 1 : 0;
        if (aOn !== bOn) return bOn - aOn;
        return a.displayName.localeCompare(b.displayName);
      });
  }, [tab, query, users, blockedUsers, me.id, blockedIds, online]);

  const onlineTotal = useMemo(
    () => users.filter(u => u.id !== me.id && !u.deleted && !blockedIds.has(u.id) && online.has(u.id)).length,
    [users, me.id, blockedIds, online]
  );

  return (
    <div className="discord-friends-page">
      <div className="discord-friends-toolbar">
        <div className="discord-friends-tabs" role="tablist" aria-label={t('People')}>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'online'}
            className={tab === 'online' ? 'active' : ''}
            onClick={() => setTab('online')}
          >
            {t('Online')}
            {onlineTotal > 0 && <span className="discord-tab-count">{formatNumber(onlineTotal)}</span>}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'all'}
            className={tab === 'all' ? 'active' : ''}
            onClick={() => setTab('all')}
          >
            {t('All')}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'blocked'}
            className={tab === 'blocked' ? 'active' : ''}
            onClick={() => setTab('blocked')}
          >
            {t('Blocked')}
            {blockedUsers.length > 0 && <span className="discord-tab-count">{formatNumber(blockedUsers.length)}</span>}
          </button>
        </div>
        <button type="button" className="discord-add-btn" aria-label={t('New direct message')} onClick={onDiscover}>
          <UserPlus size={15} />
          <span>{t('New direct message')}</span>
        </button>
      </div>

      <div className="discord-friends-search-wrap">
        <label className="discord-search-field">
          <input
            type="search"
            dir="auto"
            placeholder={t('Search')}
            aria-label={t('Search people')}
            value={query}
            onChange={e => setQuery(e.target.value)}
          />
          <Search size={16} />
        </label>
      </div>

      <div className="discord-friends-section-title">
        {tab === 'online'
          ? `${t('ONLINE')} — ${formatNumber(people.length)}`
          : tab === 'blocked'
            ? `${t('BLOCKED')} — ${formatNumber(people.length)}`
            : `${t('ALL PEOPLE')} — ${formatNumber(people.length)}`}
      </div>

      <div className="discord-friends-list">
        {people.length === 0 ? (
          <div className="discord-friends-empty">
            <Users size={44} />
            <h3>
              {tab === 'online'
                ? t('No one is online right now')
                : tab === 'blocked'
                  ? t('No blocked accounts')
                  : t('No matching people found')}
            </h3>
            <p>{t('Start a direct message or join a server to connect with your people.')}</p>
          </div>
        ) : (
          people.map(user => {
            const isOnline = online.has(user.id);
            const dm = dmByUser.get(user.id);
            const canCall = Boolean(directCalls && !me.guest && !user.guest && isOnline && connected && !inCall && dm && !dm.blocked);
            return (
              <div key={user.id} className="discord-friend-row">
                <button type="button" className="discord-friend-main" onClick={() => (tab === 'blocked' ? onOpenProfile(user) : onStartDM(user))}>
                  <Avatar user={user} online={isOnline} />
                  <span className="discord-friend-meta">
                    <span className="discord-friend-name-line">
                      <strong dir="auto">{user.displayName}</strong>
                      <small dir="ltr">@{user.username}</small>
                    </span>
                    <span className="discord-friend-status">
                      {tab === 'blocked'
                        ? t('Blocked')
                        : isOnline
                          ? t(user.status === 'busy' ? 'Do not disturb' : user.status === 'idle' ? 'Idle' : 'Online')
                          : t('Offline')}
                    </span>
                  </span>
                </button>
                <div className="discord-friend-actions">
                  {tab === 'blocked' ? (
                    <button type="button" className="discord-circle-btn danger" title={t('Unblock person')} onClick={() => onUnblock(user)}>
                      <ShieldOff size={17} />
                    </button>
                  ) : (
                    <>
                      <button type="button" className="discord-circle-btn" title={t('Direct message')} onClick={() => onStartDM(user)}>
                        <MessageCircle size={17} />
                      </button>
                      {canCall && dm && (
                        <button type="button" className="discord-circle-btn" title={t('Start voice call')} onClick={() => onStartCall(dm.id)}>
                          <Phone size={17} />
                        </button>
                      )}
                    </>
                  )}
                </div>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}

export function DiscordActiveNow({
  servers,
  channels,
  voicePresence,
  activeVoiceChannelId,
  onJoinVoice,
  onJoinServerModal,
}: {
  servers: Server[];
  channels: Channel[];
  voicePresence?: VoicePresence[];
  activeVoiceChannelId?: string;
  onJoinVoice: (channel: Channel) => void;
  onJoinServerModal: () => void;
}) {
  const activeRooms = useMemo(() => {
    const channelMap = new Map(channels.map(c => [c.id, c]));
    const serverMap = new Map(servers.map(s => [s.id, s]));
    return (voicePresence || [])
      .filter(v => v.members.length > 0)
      .map(v => {
        const channel = channelMap.get(v.channelId);
        const server = channel ? serverMap.get(channel.serverId) : undefined;
        return channel && server ? { presence: v, channel, server } : null;
      })
      .filter((x): x is NonNullable<typeof x> => Boolean(x));
  }, [channels, servers, voicePresence]);

  return (
    <div className="discord-active-now">
      <h3>{t('Active Now')}</h3>
      {activeRooms.length === 0 ? (
        <div className="discord-active-empty">
          <strong>{t('It’s quiet for now…')}</strong>
          <p>{t('When friends join a voice channel, you’ll see them here.')}</p>
          <button type="button" className="secondary" onClick={onJoinServerModal}>
            {t('Got an invite?')}
          </button>
        </div>
      ) : (
        <div className="discord-active-cards">
          {activeRooms.map(({ presence, channel, server }) => (
            <div key={channel.id} className="discord-active-card">
              <div className="discord-active-card-head">
                <div className="discord-active-avatars">
                  {presence.members.slice(0, 3).map(m => (
                    <Avatar key={m.user.id} user={m.user} small />
                  ))}
                </div>
                <div className="discord-active-meta">
                  <strong dir="auto">{server.name}</strong>
                  <span>
                    <Volume2 size={12} /> <bdi>{channel.name}</bdi>
                  </span>
                </div>
                {presence.shares > 0 && (
                  <span className="discord-live-pill">
                    <Radio size={11} /> LIVE
                  </span>
                )}
              </div>
              <div className="discord-active-card-footer">
                <span>{t('{count} in voice', { count: formatNumber(presence.members.length) })}</span>
                {activeVoiceChannelId !== channel.id && (
                  <button type="button" className="discord-join-mini" onClick={() => onJoinVoice(channel)}>
                    {t('Join voice')}
                  </button>
                )}
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
