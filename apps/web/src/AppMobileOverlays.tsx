import { X } from 'lucide-react';
import type { ComponentProps, MouseEvent, ReactNode } from 'react';
import type { Channel, PublicUser, ServerMember, Share, VoiceMember, VoiceRoom } from '@dorham/contracts';
import { AndroidDownloadStatus } from './AndroidDownloadStatus';
import type { ModalType, Snapshot } from './app-types';
import { DiscordMobileNav } from './DiscordMobileNav';
import { t as tr } from './i18n';
import { MemberListRow } from './MemberListRow';
import { MobileCallBar, MobileNavigation, MobileSheet, ParticipantList } from './MobileExperience';
import { MusicBotRow, MusicVoiceButton } from './MusicQuickControls';
import { MUSIC_ID } from './music-state';

type RosterMenuBindings = ComponentProps<typeof MemberListRow>['menuBindings'];

export function AppMobileOverlays({
  android,
  compactWeb,
  isDiscord,
  snapshot,
  conversationId,
  serverId,
  incomingSharePresent,
  room,
  voiceChannel,
  musicBot,
  musicBotActions,
  musicMuted,
  toggleMusicMute,
  muted,
  deafened,
  audioTesting,
  listenOnly,
  micHelp,
  ownShare,
  sharingBusy,
  connected,
  voiceStatus,
  voiceBusy,
  voiceActive,
  soundboardButton,
  modal,
  membersOpen,
  mobileNav,
  voicePreview,
  roster,
  online,
  unread,
  voiceMembers,
  bindRoster,
  onOpenMusic,
  onReturnToCall,
  onToggleMute,
  onToggleDeafen,
  onToggleShare,
  onOpenShareSetup,
  onDisconnectVoice,
  onToggleMobileNav,
  onCloseMobileNav,
  onSelectHome,
  onOpenMembers,
  onCloseMembers,
  onOpenSettings,
  onSelectProfile,
  onVoiceMemberContext,
  onCloseVoicePreview,
  onJoinOrShowVoicePreview,
}: {
  android: boolean;
  compactWeb: boolean;
  isDiscord: boolean;
  snapshot: Snapshot;
  conversationId: string | null;
  serverId: string | null;
  incomingSharePresent: boolean;
  room: VoiceRoom | null;
  voiceChannel: Channel | undefined;
  musicBot: VoiceMember | undefined;
  musicBotActions: { serverDeafened?: boolean; remove: () => void; removing: boolean };
  musicMuted: boolean;
  toggleMusicMute: () => void;
  muted: boolean;
  deafened: boolean;
  audioTesting: boolean;
  listenOnly: boolean;
  micHelp: ReactNode;
  ownShare: Share | undefined;
  sharingBusy: boolean;
  connected: boolean;
  voiceStatus: string;
  voiceBusy: boolean;
  voiceActive: boolean;
  soundboardButton: ReactNode;
  modal: ModalType;
  membersOpen: boolean;
  mobileNav: boolean;
  voicePreview: Channel | null;
  roster: ServerMember[];
  online: Set<string>;
  unread: (cv: string | null) => boolean;
  voiceMembers: (channelId: string) => ComponentProps<typeof ParticipantList>['members'];
  bindRoster: (user: PublicUser, openProfile: () => void) => RosterMenuBindings;
  onOpenMusic: () => void;
  onReturnToCall: () => void;
  onToggleMute: () => void;
  onToggleDeafen: () => void;
  onToggleShare: () => void;
  onOpenShareSetup: () => void;
  onDisconnectVoice: () => void;
  onToggleMobileNav: () => void;
  onCloseMobileNav: () => void;
  onSelectHome: () => void;
  onOpenMembers: () => void;
  onCloseMembers: () => void;
  onOpenSettings: () => void;
  onSelectProfile: (user: PublicUser) => void;
  onVoiceMemberContext: (user: PublicUser, channelId: string, event: MouseEvent<HTMLElement>) => void;
  onCloseVoicePreview: () => void;
  onJoinOrShowVoicePreview: (channel: Channel) => void;
}) {
  return (
    <>
      {android && <AndroidDownloadStatus />}
      {incomingSharePresent && !conversationId && (
        <p className="preview-status" role="status">
          {tr('Choose a conversation for your share.')}
        </p>
      )}

      {android && room && (
        <MobileCallBar
          music={room.musicAvailable ? <MusicVoiceButton open={onOpenMusic} /> : undefined}
          musicMute={musicBot ? { muted: musicMuted, toggle: toggleMusicMute } : undefined}
          name={voiceChannel?.name || tr('Voice channel')}
          count={room.members.filter(m => m.user.id !== MUSIC_ID).length}
          muted={muted}
          deafened={deafened || audioTesting}
          listenOnly={listenOnly || audioTesting}
          microphoneHelp={micHelp}
          sharing={Boolean(ownShare)}
          busy={sharingBusy || !connected}
          status={voiceStatus}
          participants={onReturnToCall}
          mute={onToggleMute}
          deafen={onToggleDeafen}
          share={onToggleShare}
          shareSettings={ownShare ? onOpenShareSetup : undefined}
          soundboard={soundboardButton}
          leave={onDisconnectVoice}
        />
      )}

      {(android || compactWeb) &&
        (isDiscord ? (
          <DiscordMobileNav
            activeTab={
              modal === 'settings'
                ? 'you'
                : membersOpen
                  ? 'members'
                  : !serverId && !mobileNav
                    ? 'messages'
                    : 'servers'
            }
            unreadDms={snapshot.dms.some(dm => unread(dm.id))}
            voiceActive={voiceActive}
            onServers={onToggleMobileNav}
            onMessages={onSelectHome}
            onMembers={onOpenMembers}
            onYou={onOpenSettings}
          />
        ) : (
          android && (
            <MobileNavigation
              voiceActive={voiceActive}
              home={onSelectHome}
              channels={onToggleMobileNav}
              members={onOpenMembers}
            />
          )
        ))}

      {membersOpen && (
        <MobileSheet title={tr('Members')} close={onCloseMembers}>
          {room && (
            <>
              <h3>
                {tr('In voice')} · <bdi>{voiceChannel?.name}</bdi>
              </h3>
              <ParticipantList
                musicRow={
                  musicBot ? (
                    <MusicBotRow
                      {...musicBotActions}
                      title={musicBot.trackTitle}
                      active={musicBot.playbackStatus === 'playing'}
                      muted={musicMuted}
                      toggle={toggleMusicMute}
                      open={() => {
                        onCloseMembers();
                        onOpenMusic();
                      }}
                    />
                  ) : undefined
                }
                members={room.members}
                actions={(user, event) => {
                  onCloseMembers();
                  onVoiceMemberContext(user, room.channelId, event);
                }}
              />
            </>
          )}
          {serverId && (
            <>
              <h3>{tr('Server members')}</h3>
              {roster.map(member => {
                const openProfile = () => {
                  onCloseMembers();
                  onSelectProfile(member.user);
                };
                return (
                  <MemberListRow
                    key={member.user.id}
                    member={member}
                    online={online.has(member.user.id)}
                    compact
                    openProfile={openProfile}
                    menuBindings={bindRoster(member.user, openProfile)}
                  />
                );
              })}
            </>
          )}
          {!room && !serverId && <p>{tr('Open a server to see its members.')}</p>}
        </MobileSheet>
      )}

      {voicePreview && (
        <MobileSheet title={voicePreview.name} close={onCloseVoicePreview}>
          <ParticipantList
            members={voiceMembers(voicePreview.id)}
            actions={user => {
              onCloseVoicePreview();
              onSelectProfile(user);
            }}
          />
          <button
            className="primary"
            disabled={voiceBusy || !connected}
            onClick={() => onJoinOrShowVoicePreview(voicePreview)}
          >
            {tr(room?.channelId === voicePreview.id ? 'Show participants' : 'Join voice')}
          </button>
        </MobileSheet>
      )}

      {mobileNav && (
        <button
          aria-label={tr('Close navigation')}
          className="mobile-scrim"
          onClick={onCloseMobileNav}
        >{compactWeb && <X size={19} />}</button>
      )}
    </>
  );
}
