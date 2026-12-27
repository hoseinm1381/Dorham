import type { Channel, PublicUser, VoiceMember, VoicePresence, VoiceRoom } from '@dorham/contracts';
import { VoiceGames } from './ChessLauncher';
import { t as tr } from './i18n';
import { SpeakingButton } from './LiveStatus';
import { voiceMemberStatus, VoiceMemberStatusIcon } from './MobileExperience';
import { MusicBotRow } from './MusicQuickControls';
import { MUSIC_ID } from './music-state';
import { Avatar } from './UserAvatar';

export function VoiceChannelDetails({
  channel,
  members,
  room,
  voicePresence,
  connected,
  userId,
  voiceBusy,
  android,
  musicBot,
  musicMuted,
  removingMusic,
  toggleMusicMute,
  removeMusic,
  openMusic,
  bindMember,
  onSelectProfile,
  onPreviewVoice,
  onJoinVoice,
  onWatchStream,
}: {
  channel: Channel;
  members: Pick<VoiceMember, 'user' | 'muted' | 'deafened' | 'serverMuted' | 'serverDeafened'>[];
  room: VoiceRoom | null;
  voicePresence: VoicePresence[] | undefined;
  connected: boolean;
  userId: string;
  voiceBusy: boolean;
  android: boolean;
  musicBot: VoiceMember | undefined;
  musicMuted: boolean;
  removingMusic: boolean;
  toggleMusicMute: () => void;
  removeMusic: () => void;
  openMusic: () => void;
  bindMember: (user: PublicUser, channelId: string) => Record<string, unknown>;
  onSelectProfile: (user: PublicUser) => void;
  onPreviewVoice: (channel: Channel) => void;
  onJoinVoice: (channel: Channel) => void;
  onWatchStream: (channel: Channel, streamer: PublicUser) => void;
}) {
  const inThisRoom = room?.channelId === channel.id;

  return (
    <>
      {members.length > 0 && (
        <div
          className="voice-mini-members"
          aria-label={tr('Participants in {name}', { name: channel.name })}
        >
          {members.map(m =>
            m.user.id === MUSIC_ID ? (
              <MusicBotRow
                key={MUSIC_ID}
                serverDeafened={m.serverDeafened}
                remove={inThisRoom ? removeMusic : undefined}
                removing={removingMusic}
                title={inThisRoom ? musicBot?.trackTitle : undefined}
                active={inThisRoom && musicBot?.playbackStatus === 'playing'}
                muted={musicMuted}
                toggle={inThisRoom ? toggleMusicMute : undefined}
                open={() => {
                  if (inThisRoom) openMusic();
                  else if (android) onPreviewVoice(channel);
                  else onJoinVoice(channel);
                }}
              />
            ) : (
              <div className="channel-voice-person" key={m.user.id}>
                <SpeakingButton
                  {...bindMember(m.user, channel.id)}
                  className="voice-member-profile"
                  userId={m.user.id}
                  onClick={() => onSelectProfile(m.user)}
                >
                  <Avatar user={m.user} small />
                  <span>{m.user.displayName}</span>
                  <VoiceMemberStatusIcon status={voiceMemberStatus(m)} size={13} />
                </SpeakingButton>
                {connected &&
                  m.user.id !== userId &&
                  (inThisRoom
                    ? room.shares.some(share => share.userId === m.user.id)
                    : voicePresence
                        ?.find(entry => entry.channelId === channel.id)
                        ?.sharingUserIds?.includes(m.user.id)) && (
                    <button
                      type="button"
                      className="channel-live-action"
                      disabled={voiceBusy}
                      aria-label={tr('Watch stream from {name}', { name: m.user.displayName })}
                      title={tr('Watch stream from {name}', { name: m.user.displayName })}
                      onClick={() => onWatchStream(channel, m.user)}
                    >
                      {tr('LIVE')}
                    </button>
                  )}
              </div>
            ),
          )}
        </div>
      )}
      <VoiceGames channelId={channel.id} />
    </>
  );
}
