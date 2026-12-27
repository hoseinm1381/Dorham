import type { ComponentProps, ReactNode } from 'react';
import { ArrowRight, Headphones, MessageCircle, MonitorUp, Users, Volume2 } from 'lucide-react';
import type { Channel, PublicUser, Server, ServerMember, VoicePresence } from '@dorham/contracts';
import { DiscordActiveNow } from './DiscordHome';
import { formatNumber, t as tr } from './i18n';
import { MemberListRow } from './MemberListRow';

type RosterMenuBindings = ComponentProps<typeof MemberListRow>['menuBindings'];

export function MembersSidebar({
  serverId,
  isDiscord,
  roster,
  online,
  onlineCount,
  servers,
  channels,
  voicePresence,
  activeVoiceChannelId,
  onToggleMembers,
  onSelectProfile,
  onJoinVoice,
  onJoinServerModal,
  pingFor,
  bindRoster,
}: {
  serverId: string | null;
  isDiscord: boolean;
  roster: ServerMember[];
  online: Set<string>;
  onlineCount: number;
  servers: Server[];
  channels: Channel[];
  voicePresence: VoicePresence[] | undefined;
  activeVoiceChannelId: string | undefined;
  onToggleMembers: () => void;
  onSelectProfile: (user: PublicUser) => void;
  onJoinVoice: (channel: Channel) => void;
  onJoinServerModal: () => void;
  pingFor: (user: PublicUser) => ReactNode;
  bindRoster: (user: PublicUser, openProfile: () => void) => RosterMenuBindings;
}) {
  return (
    <aside className="members-sidebar">
      <button
        className="members-restore"
        aria-label={tr('Show members panel')}
        onClick={onToggleMembers}
      >
        <Users size={18} />
      </button>
      <div className="members-heading">
        <Users size={16} />
        {tr(serverId ? 'IN THIS SPACE' : 'YOUR LITTLE CORNER')}
      </div>

      {serverId ? (
        <>
          {(['online', 'offline'] as const).map(status => {
            const list = roster.filter(member => online.has(member.user.id) === (status === 'online'));
            return (
              <section key={status}>
                <h4>
                  {tr(status)} — {formatNumber(list.length)}
                </h4>
                {list.map(member => {
                  const openProfile = () => onSelectProfile(member.user);
                  return (
                    <MemberListRow
                      key={member.user.id}
                      member={member}
                      online={online.has(member.user.id)}
                      openProfile={openProfile}
                      menuBindings={bindRoster(member.user, openProfile)}
                      latency={pingFor(member.user)}
                    />
                  );
                })}
              </section>
            );
          })}
        </>
      ) : isDiscord ? (
        <DiscordActiveNow
          servers={servers}
          channels={channels}
          voicePresence={voicePresence}
          activeVoiceChannelId={activeVoiceChannelId}
          onJoinVoice={onJoinVoice}
          onJoinServerModal={onJoinServerModal}
        />
      ) : (
        <>
          <div className="corner-illustration">
            <div>
              <Headphones size={35} />
            </div>
            <span className="tiny-spark">✦</span>
          </div>
          <h3>
            {tr('Always room')}
            <br />
            {tr('for one more.')}
          </h3>
          <p>{tr('Catch up in text, drop into voice, or show everyone what you’re working on.')}</p>
          <div className="feature-line">
            <MessageCircle />
            <span>
              <strong>{tr('Keep the conversation going')}</strong>
              <small>{tr('Messages that stay with you.')}</small>
            </span>
          </div>
          <div className="feature-line">
            <Volume2 />
            <span>
              <strong>{tr('Just drop in')}</strong>
              <small>{tr('A familiar voice feels closer.')}</small>
            </span>
          </div>
          <div className="feature-line">
            <MonitorUp />
            <span>
              <strong>{tr('Show, don’t just tell')}</strong>
              <small>{tr('Share a little of your screen.')}</small>
            </span>
          </div>
          <button className="secondary" onClick={onJoinServerModal}>
            {tr('Got an invite?')} <ArrowRight size={15} />
          </button>
        </>
      )}

      <div className="members-footer">
        <span className="live-dot" />{' '}
        {tr(onlineCount === 1 ? '{count} person online' : '{count} people online', {
          count: formatNumber(onlineCount),
        })}
      </div>
    </aside>
  );
}
