import type { ReactNode } from 'react';
import { MessageCircle } from 'lucide-react';
import type { PublicUser, Server, ServerMember } from '@dorham/contracts';
import { assetUrl, request } from './api';
import { Modal } from './AppPrimitives';
import { DiscordUserPopout } from './DiscordUserPopout';
import { Tags } from './ExpansionControls';
import { RankBadge } from './Features';
import { t as tr } from './i18n';
import { Avatar } from './UserAvatar';

export function AppProfileDialog({
  profile,
  me,
  isDiscord,
  online,
  roster,
  members,
  activeServer,
  blockedUsers,
  directCalls,
  connected,
  inCall,
  voiceBusy,
  hasDirectCall,
  soundboardEnabled,
  soundboardMutedSenders,
  toggleSoundboardSender,
  ping,
  onClose,
  onStartDM,
  onQuickMessage,
  onStartCall,
  onToggleBlock,
  onOpenProfileActions,
}: {
  profile: PublicUser;
  me: PublicUser;
  isDiscord: boolean;
  online: boolean;
  roster: ServerMember[];
  members: ServerMember[];
  activeServer: Server | undefined;
  blockedUsers: PublicUser[];
  directCalls: boolean;
  connected: boolean;
  inCall: boolean;
  voiceBusy: boolean;
  hasDirectCall: boolean;
  soundboardEnabled: boolean;
  soundboardMutedSenders: ReadonlySet<string>;
  toggleSoundboardSender: (id: string) => void;
  ping: ReactNode;
  onClose: () => void;
  onStartDM: (user: PublicUser) => void;
  onQuickMessage: (user: PublicUser, text: string) => Promise<void>;
  onStartCall: (user: PublicUser) => void;
  onToggleBlock: (user: PublicUser) => void;
  onOpenProfileActions: (user: PublicUser, anchor: HTMLElement) => void;
}) {
  const isBlocked = blockedUsers.some(u => u.id === profile.id);

  if (isDiscord) {
    return (
      <DiscordUserPopout
        user={profile}
        meId={me.id}
        online={online}
        member={roster.find(m => m.user.id === profile.id)}
        blocked={isBlocked}
        canCall={Boolean(
          directCalls &&
            !me.guest &&
            !profile.guest &&
            online &&
            connected &&
            !inCall &&
            !voiceBusy &&
            !hasDirectCall,
        )}
        onClose={onClose}
        onStartDM={onStartDM}
        onQuickMessage={onQuickMessage}
        onStartCall={onStartCall}
        onToggleBlock={onToggleBlock}
        ping={ping}
      />
    );
  }

  const isSelf = profile.id === me.id;
  const mutedSoundboard = soundboardMutedSenders.has(profile.id);

  return (
    <Modal title={profile.displayName} close={onClose}>
      <div
        className="profile-detail"
        style={profile.profileAccent ? { borderColor: profile.profileAccent } : undefined}
      >
        {profile.profileBanner && (
          <img className="profile-banner-image" src={assetUrl(profile.profileBanner)} alt="" />
        )}
        <Avatar user={profile} online={online} />
        <span dir="ltr">@{profile.username}</span>
        <RankBadge user={profile} label />
        {ping}
        <p dir="auto">{profile.bio || tr('A little mystery is a good thing.')}</p>
        <Tags tags={profile.tags} />
        {activeServer && members.some(member => member.user.id === profile.id) && (
          <button
            className="secondary"
            type="button"
            aria-haspopup="menu"
            onClick={event => onOpenProfileActions(profile, event.currentTarget)}
          >
            {tr('Member actions')}
          </button>
        )}
        {soundboardEnabled && !isSelf && (
          <button
            className="secondary"
            aria-pressed={mutedSoundboard}
            onClick={() => toggleSoundboardSender(profile.id)}
          >
            {tr(mutedSoundboard ? 'Unmute their soundboard' : 'Mute their soundboard')}
          </button>
        )}
        {!isSelf && (
          <button
            className="chat-block-button"
            onClick={() => onToggleBlock(profile)}
          >
            {tr(isBlocked ? 'Unblock person' : 'Block person')}
          </button>
        )}
        {!isSelf && (
          <button className="primary" onClick={() => onStartDM(profile)}>
            <MessageCircle size={17} /> {tr('Send a message')}
          </button>
        )}
      </div>
    </Modal>
  );
}

export async function toggleUserBlock(userId: string, currentlyBlocked: boolean, refresh: () => Promise<void>) {
  await request(`/users/${userId}/block`, { blocked: !currentlyBlocked });
  await refresh();
}
