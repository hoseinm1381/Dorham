import { Ellipsis, Radio } from 'lucide-react';
import type { PublicUser, VoiceMember } from '@dorham/contracts';
import type { MouseEvent } from 'react';
import { formatNumber, t } from './i18n';
import { SpeakingButton } from './LiveStatus';
import { voiceMemberStatus, VoiceMemberStatusIcon } from './MobileExperience';
import { Avatar } from './UserAvatar';

export function VoiceChannelIcon({ count }: { count: number }) {
  return <span className="voice-channel-icon" data-occupied={count > 0} title={count ? t('People in voice: {count}', { count: formatNumber(count) }) : undefined}>
    <Radio size={18}/>{count > 0 && <span className="voice-channel-count" aria-hidden="true">{formatNumber(count)}</span>}
  </span>;
}

export function CallParticipants({ members, sharing, layout, focusedId, onFocus, onMenu, onWatch }: {
  members: VoiceMember[]; sharing: ReadonlySet<string>; layout: 'grid' | 'list' | 'strip'; focusedId?: string;
  onFocus: (userId: string) => void; onMenu: (user: PublicUser, event: MouseEvent<HTMLElement>) => void;
  onWatch: (userId: string) => void;
}) {
  return <div className={`call-participants call-participants-${layout}`} role="group" aria-label={t('Call participants')}>
    {members.filter(member => member.user.kind !== 'music').map(member => {
      const { user } = member, status = voiceMemberStatus(member), live = sharing.has(user.id);
      return <div className="call-person" key={user.id} data-focused={focusedId === user.id}>
        <SpeakingButton type="button" className="call-person-focus" userId={user.id} aria-pressed={focusedId === user.id} aria-label={t('Focus on {name}', { name: user.displayName })} onClick={() => onFocus(user.id)} onContextMenu={event => onMenu(user, event)}>
          <Avatar user={user}/><span><bdi>{user.displayName}</bdi><VoiceMemberStatusIcon status={status} size={15}/></span>
        </SpeakingButton>
        <div className="call-person-actions">
          {live && <button type="button" className="live-badge" aria-label={t('Watch stream from {name}', { name: user.displayName })} onClick={() => onWatch(user.id)}>{t('LIVE')}</button>}
          <button type="button" aria-label={t('Controls for {name}', { name: user.displayName })} onClick={event => onMenu(user, event)}><Ellipsis size={17}/></button>
        </div>
      </div>;
    })}
  </div>;
}
