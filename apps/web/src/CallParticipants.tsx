import { Ellipsis, Play, Radio } from 'lucide-react';
import type { PublicUser, VoiceMember } from '@dorham/contracts';
import type { CSSProperties, MouseEvent } from 'react';
import { formatNumber, t } from './i18n';
import { useSpeaking } from './LiveStatus';
import { voiceMemberStatus, VoiceMemberStatusIcon } from './MobileExperience';
import { Avatar } from './UserAvatar';
import { useCallTileGrid } from './call-tile-layout';

export function VoiceChannelIcon({ count }: { count: number }) {
  return <span className="voice-channel-icon" data-occupied={count > 0} title={count ? t('People in voice: {count}', { count: formatNumber(count) }) : undefined}>
    <Radio size={18}/>{count > 0 && <span className="voice-channel-count" aria-hidden="true">{formatNumber(count)}</span>}
  </span>;
}

export type LiveTile = { image?: string; own: boolean };
type ParticipantActions = {
  onFocus?: (userId: string) => void;
  onMenu: (user: PublicUser, event: MouseEvent<HTMLElement>) => void;
  onWatch: (userId: string) => void;
};

export function CallPerson({ member, live, focused, style, onFocus, onMenu, onWatch }: ParticipantActions & {
  member: VoiceMember; live?: LiveTile; focused?: boolean; style?: CSSProperties;
}) {
  const { user } = member, status = voiceMemberStatus(member);
  const speakingClass = useSpeaking(user.id) ? 'call-person-focus speaking' : 'call-person-focus';
  const label = live ? (live.own ? t('Preview my screen') : t('Watch stream from {name}', { name: user.displayName })) : t('Focus on {name}', { name: user.displayName });
  const identity = <><Avatar user={user}/><span className="call-person-caption"><bdi>{user.displayName}</bdi><VoiceMemberStatusIcon status={status} size={15}/></span></>;
  return <div className="call-person" data-focused={focused} data-live={Boolean(live)} data-still={Boolean(live?.image)} style={style}>
    {live?.image && <img className="call-still" src={live.image} alt="" draggable={false}/>}
    {live || onFocus ? <button type="button" className={speakingClass} aria-pressed={live ? undefined : focused} aria-label={label} title={label} onClick={() => live ? onWatch(user.id) : onFocus?.(user.id)} onContextMenu={event => onMenu(user, event)}>
      {identity}{live && <span className="call-watch-cue" aria-hidden="true"><Play size={15}/><span>{t(live.own ? 'Preview' : 'Watch stream')}</span></span>}
    </button> : <div className={speakingClass} onContextMenu={event => onMenu(user, event)}>{identity}</div>}
    {live && <small className="live-badge call-live-tag" aria-hidden="true">{t('LIVE')}</small>}
    <div className="call-person-actions"><button type="button" aria-label={t('Controls for {name}', { name: user.displayName })} title={t('Controls for {name}', { name: user.displayName })} onClick={event => onMenu(user, event)}><Ellipsis size={17}/></button></div>
  </div>;
}

export function CallParticipants({ members, sharing, layout, focusedId, ...actions }: ParticipantActions & {
  members: VoiceMember[]; sharing: ReadonlyMap<string, LiveTile>; layout: 'grid' | 'list' | 'strip'; focusedId?: string;
}) {
  const grid = useCallTileGrid(members.length, layout === 'grid');
  if (!members.length) return null;
  return <div ref={grid.ref} style={grid.style} className={`call-participants call-participants-${layout}`} role="group" aria-label={t('Call participants')}>
    {members.map((member, index) => <CallPerson key={member.user.id} member={member} live={sharing.get(member.user.id)} focused={focusedId === member.user.id} style={grid.cellStyle(index)} {...actions}/>)}
  </div>;
}
