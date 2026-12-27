import type { ReactNode } from 'react';
import {
  Activity,
  ArrowRight,
  ChevronDown,
  Globe,
  Hash,
  HeadphoneOff,
  Headphones,
  MessageCircle,
  Mic,
  MicOff,
  MonitorUp,
  PhoneOff,
  Plus,
  Radio,
  Settings,
  ShieldCheck,
  Sparkles,
  Users,
} from 'lucide-react';
import type { Channel, ChannelCategory, PublicUser, Server, Share, VoiceRoom } from '@dorham/contracts';
import type { VoiceInputMode } from '../../../packages/contracts/src/voice-hotkeys';
import type { MicrophoneBlock } from '../../../packages/media/src/microphone-access';
import { assetUrl, serverUrl } from './api';
import { IconButton } from './AppPrimitives';
import type { ModalType, Snapshot } from './app-types';
import { VoiceChannelIcon } from './CallParticipants';
import { GamesButton, VoiceGames } from './ChessLauncher';
import { DiscordChannelSidebar } from './DiscordChannelSidebar';
import { DiscordStatusPopover } from './DiscordStatusPopover';
import { formatNumber, t as tr } from './i18n';
import { routeState } from './launch-route';
import { microphoneReason } from './MicrophoneHelp';
import { MusicVoiceButton } from './MusicQuickControls';
import { RouteIndicator } from './RouteIndicator';
import { screenSummary, type ScreenPreferences } from './ScreenShareSettings';
import { ServerRailList } from './ServerFolders';
import type { ServerSection } from './ServerSettings';
import { Avatar } from './UserAvatar';
import { VoiceDuration } from './VoiceDuration';

declare const __APP_VERSION__: string;

export function AppNavigation({
  snapshot,
  isDiscord,
  android,
  compact,
  compactWeb,
  mobileNav,
  connected,
  serverId,
  conversationId,
  activeServer,
  recentDMs,
  online,
  room,
  voiceChannel,
  voiceBusy,
  voiceStarts,
  voiceStatusLabel,
  micBlock,
  micHelp,
  ownShare,
  shareLabel,
  sharingBusy,
  screenPreferences,
  soundboardButton,
  statusPopoverOpen,
  setStatusPopoverOpen,
  routeOpen,
  setRouteOpen,
  routeBusy,
  inCall,
  stats,
  muted,
  deafened,
  audioTesting,
  listenOnly,
  voiceMode,
  voiceLocked,
  accountProfile,
  unread,
  voiceCount,
  renderVoiceChannelDetails,
  dropChannelProps,
  onSelectHome,
  onSelectServer,
  onSelectFriends,
  onSelectDM,
  onSelectTextChannel,
  onSelectVoiceChannel,
  onOpenVoiceChat,
  onOpenModal,
  onOpenServerSettings,
  onRefresh,
  onError,
  onDisconnectVoice,
  onReturnToCall,
  onToggleShare,
  onOpenShareSetup,
  onOpenMusic,
  onToggleMute,
  onToggleDeafen,
}: {
  snapshot: Snapshot;
  isDiscord: boolean;
  android: boolean;
  compact: boolean;
  compactWeb: boolean;
  mobileNav: boolean;
  connected: boolean;
  serverId: string | null;
  conversationId: string | null;
  activeServer: Server | undefined;
  recentDMs: Snapshot['dms'];
  online: Set<string>;
  room: VoiceRoom | null;
  voiceChannel: Channel | undefined;
  voiceBusy: boolean;
  voiceStarts: Map<string, number | undefined>;
  voiceStatusLabel: string;
  micBlock: MicrophoneBlock | undefined;
  micHelp: ReactNode;
  ownShare: Share | undefined;
  shareLabel: string;
  sharingBusy: boolean;
  screenPreferences: ScreenPreferences;
  soundboardButton: ReactNode;
  statusPopoverOpen: boolean;
  setStatusPopoverOpen: (open: boolean) => void;
  routeOpen: boolean;
  setRouteOpen: (open: boolean) => void;
  routeBusy: boolean;
  inCall: boolean;
  stats: Record<string, unknown>;
  muted: boolean;
  deafened: boolean;
  audioTesting: boolean;
  listenOnly: boolean;
  voiceMode: VoiceInputMode;
  voiceLocked: boolean;
  accountProfile: ReactNode;
  unread: (cv: string | null) => boolean;
  voiceCount: (channelId: string) => number;
  renderVoiceChannelDetails: (channel: Channel) => ReactNode;
  dropChannelProps: (channel: Channel) => Record<string, unknown>;
  onSelectHome: () => void;
  onSelectServer: (id: string) => void;
  onSelectFriends: () => void;
  onSelectDM: (dmId: string) => void;
  onSelectTextChannel: (channel: Channel) => void;
  onSelectVoiceChannel: (channel: Channel) => void;
  onOpenVoiceChat: (channel: Channel) => void;
  onOpenModal: (modal: ModalType) => void;
  onOpenServerSettings: (section?: ServerSection, kind?: 'text' | 'voice') => void;
  onRefresh: () => Promise<void>;
  onError: (e: unknown) => void;
  onDisconnectVoice: () => void;
  onReturnToCall: () => void;
  onToggleShare: () => void;
  onOpenShareSetup: () => void;
  onOpenMusic: () => void;
  onToggleMute: () => void;
  onToggleDeafen: () => void;
}) {
  const inertNav = compact && (android || compactWeb) && !mobileNav;
  const hasUnreadDms = snapshot.dms.some(dm => unread(dm.id));
  const categories: ChannelCategory[] = snapshot.categories || [];
  const micTitle = micBlock
    ? microphoneReason(micBlock)
    : voiceMode === 'push'
      ? tr(voiceLocked ? 'Enable push to talk' : muted ? 'Push to talk ready' : 'Mute microphone')
      : muted
        ? tr('Unmute microphone')
        : tr('Mute microphone');

  return (
    <>
      <nav inert={inertNav} className="server-rail" aria-label={tr('Servers')}>
        <div className="discord-rail-item">
          <span
            className={`discord-rail-pill ${!serverId ? 'active' : hasUnreadDms ? 'unread' : ''}`}
          />
          <button
            className={`home-logo ${!serverId ? 'selected' : ''}`}
            aria-label={tr('Home')}
            onClick={onSelectHome}
          >
            <img src="./icon.svg" alt="Dorham" />
            {hasUnreadDms && <i className="home-unread" aria-label={tr('Unread direct messages')} />}
          </button>
        </div>
        <div className="rail-divider" />

        {isDiscord ? (
          <ServerRailList
            servers={snapshot.servers}
            serverId={serverId}
            hasUnread={id => snapshot.channels.some(c => c.serverId === id && unread(c.conversationId))}
            onSelect={onSelectServer}
          />
        ) : (
          snapshot.servers.map(server => (
            <button
              key={server.id}
              title={server.name}
              aria-label={tr('Open {name}', { name: server.name })}
              className={`server-icon ${serverId === server.id ? 'selected' : ''}`}
              onClick={() => onSelectServer(server.id)}
            >
              {server.icon ? (
                <img crossOrigin="anonymous" src={assetUrl(server.icon)} alt="" />
              ) : (
                server.name
                  .split(' ')
                  .map(s => s[0])
                  .join('')
                  .slice(0, 2)
                  .toUpperCase()
              )}
              {snapshot.channels.some(c => c.serverId === server.id && unread(c.conversationId)) && (
                <i />
              )}
            </button>
          ))
        )}

        <button
          className="server-icon add"
          title={tr('Create a server')}
          aria-label={tr('Create a server')}
          onClick={() => onOpenModal('server')}
        >
          <Plus />
        </button>
        <button
          className="server-icon join"
          title={tr('Join a server')}
          aria-label={tr('Join a server')}
          onClick={() => onOpenModal('join')}
        >
          <Globe />
        </button>
        <div className="rail-bottom">
          <span className="version-tag">
            {isDiscord ? __APP_VERSION__.split('.').slice(0, 2).join('.') : tr('BETA')}
          </span>
          <span
            className={`connection-light ${connected ? 'connected' : ''}`}
            title={connected ? tr('Connected') : tr('Reconnecting')}
          />
        </div>
      </nav>

      <aside className="sidebar" inert={inertNav}>
        <button className="space-heading" onClick={() => activeServer && onOpenServerSettings()}>
          <span>{activeServer?.name || (isDiscord ? tr('Direct Messages') : tr('Your corner'))}</span>
          {activeServer ? <ChevronDown size={17} /> : <MessageCircle size={19} />}
        </button>

        <div className="sidebar-scroll">
          {activeServer?.banner && (
            <img
              className="community-banner"
              src={assetUrl(activeServer.banner)}
              alt=""
              loading="lazy"
            />
          )}

          {!serverId ? (
            <>
              <button
                className={`nav-item home-nav ${!conversationId ? 'selected' : ''}`}
                onClick={onSelectFriends}
              >
                <Users size={19} />
                <span>{isDiscord ? tr('Friends') : tr('People')}</span>
                <span className="count">{formatNumber(online.size)}</span>
              </button>
              <div className="section-label">
                {tr('DIRECT MESSAGES')}
                <IconButton title={tr('New direct message')} onClick={() => onOpenModal('people')}>
                  <Plus />
                </IconButton>
              </div>
              {recentDMs.map(dm => (
                <button
                  className={`nav-item dm-item ${conversationId === dm.id ? 'selected' : ''}`}
                  key={dm.id}
                  onClick={() => onSelectDM(dm.id)}
                >
                  <Avatar user={dm.user} online={online.has(dm.user.id)} small />
                  <span>{dm.user.displayName}</span>
                  {unread(dm.id) && <i className="unread-dot" />}
                </button>
              ))}
              {recentDMs.length === 0 && (
                <p className="dm-empty-hint">
                  {tr('Click the')} <b>+</b> {tr('next to Direct messages to talk to someone.')}
                </p>
              )}
              {!isDiscord && (
                <div className="sidebar-card">
                  <Sparkles size={21} />
                  <h4>{tr('Make room for everyone.')}</h4>
                  <p>
                    {tr('Create a server for your friends, your team, or your next big idea.')}
                  </p>
                  <button onClick={() => onOpenModal('server')}>
                    {tr('Create a space')} <ArrowRight size={14} />
                  </button>
                </div>
              )}
            </>
          ) : isDiscord && activeServer ? (
            <>
              <DiscordChannelSidebar
                server={activeServer}
                categories={categories}
                channels={snapshot.channels}
                conversationId={conversationId}
                room={room}
                connected={connected}
                voiceBusy={voiceBusy}
                voiceStarts={voiceStarts}
                voiceCount={id => (connected ? voiceCount(id) : 0)}
                unread={unread}
                canManageChannels={Boolean(activeServer.permissions?.manageChannels)}
                onSelectText={onSelectTextChannel}
                onSelectVoice={onSelectVoiceChannel}
                onOpenVoiceChat={onOpenVoiceChat}
                onAddChannel={kind => onOpenServerSettings('channels', kind)}
                onRefresh={onRefresh}
                onError={onError}
                renderVoiceDetails={renderVoiceChannelDetails}
                dropProps={dropChannelProps}
              />
              {activeServer.permissions?.createInvites && (
                <button
                  className="secondary invite-people"
                  onClick={() => onOpenServerSettings('invites')}
                >
                  {tr('Invite people')}
                </button>
              )}
            </>
          ) : (
            <>
              {(['text', 'voice'] as const).map(kind => (
                <div key={kind}>
                  <div className="section-label">
                    {tr(kind === 'text' ? 'TEXT CHANNELS' : 'VOICE LOUNGES')}
                    {activeServer?.permissions?.manageChannels && (
                      <IconButton
                        title={tr('Add {kind} channel', {
                          kind: tr(kind === 'text' ? 'Text' : 'Voice'),
                        })}
                        onClick={() => onOpenServerSettings('channels', kind)}
                      >
                        <Plus />
                      </IconButton>
                    )}
                  </div>
                  {snapshot.channels
                    .filter(c => c.serverId === serverId && c.kind === kind)
                    .map(channel => (
                      <div key={channel.id}>
                        <div className="legacy-channel-row">
                          <button
                            aria-label={kind === 'voice' ? channel.name : undefined}
                            aria-description={
                              kind === 'voice' && connected && voiceCount(channel.id)
                                ? tr('People in voice: {count}', { count: voiceCount(channel.id) })
                                : undefined
                            }
                            {...dropChannelProps(channel)}
                            className={`nav-item channel-item ${kind === 'text' && conversationId === channel.conversationId ? 'selected' : ''} ${room?.channelId === channel.id ? 'voice-selected' : ''}`}
                            onClick={() =>
                              kind === 'voice'
                                ? onSelectVoiceChannel(channel)
                                : onSelectTextChannel(channel)
                            }
                            disabled={kind === 'voice' && voiceBusy}
                          >
                            {kind === 'text' ? (
                              <Hash size={19} />
                            ) : (
                              <VoiceChannelIcon count={connected ? voiceCount(channel.id) : 0} />
                            )}
                            <span>{channel.name}</span>
                            {unread(channel.conversationId) && <i className="unread-dot" />}
                            {kind === 'voice' && connected && (
                              <VoiceDuration startedAt={voiceStarts.get(channel.id)} />
                            )}
                          </button>
                          {kind === 'voice' && channel.conversationId && (
                            <button
                              type="button"
                              className="legacy-voice-chat-btn"
                              aria-label={tr('Open voice text chat')}
                              title={tr('Open voice text chat')}
                              onClick={() => onOpenVoiceChat(channel)}
                            >
                              <MessageCircle size={16} />
                              {unread(channel.conversationId) && <i className="call-chat-unread" />}
                            </button>
                          )}
                        </div>
                        {kind === 'voice' && renderVoiceChannelDetails(channel)}
                      </div>
                    ))}
                </div>
              ))}
              {activeServer?.permissions?.createInvites && (
                <button
                  className="secondary invite-people"
                  onClick={() => onOpenServerSettings('invites')}
                >
                  {tr('Invite people')}
                </button>
              )}
              <div className="server-note">
                <ShieldCheck size={16} />
                <span>{tr('A space for good company.')}</span>
              </div>
            </>
          )}
        </div>

        {room && (
          <div className="voice-panel">
            <div>
              <span className="voice-signal">
                <Radio size={15} />
                <span title={voiceStatusLabel}>{voiceStatusLabel}</span>
              </span>
              <IconButton title={tr('Disconnect voice')} danger onClick={onDisconnectVoice}>
                <PhoneOff />
              </IconButton>
            </div>
            {micBlock && (
              <p className="mic-block-status" role="status">
                {microphoneReason(micBlock)}
              </p>
            )}
            <button
              type="button"
              className="voice-location return-to-call"
              aria-label={tr('Return to call')}
              title={tr('Return to call')}
              onClick={onReturnToCall}
            >
              <span>{tr('Return to call')}</span>
              <bdi>{voiceChannel?.name}</bdi>
            </button>
            {serverId !== voiceChannel?.serverId && <VoiceGames channelId={room.channelId} />}
            <div className="voice-panel-actions">
              <button
                type="button"
                className={'icon-button share-screen-button ' + (ownShare ? 'active' : '')}
                aria-label={shareLabel}
                title={
                  ownShare
                    ? shareLabel +
                      ' · ' +
                      screenSummary(screenPreferences, snapshot.screenPolicy, ownShare)
                    : shareLabel
                }
                disabled={sharingBusy || !connected}
                onClick={onToggleShare}
              >
                <MonitorUp size={17} />
              </button>
              {ownShare && (
                <IconButton
                  title={tr('Adjust sharing settings')}
                  disabled={sharingBusy || !connected}
                  popup="dialog"
                  onClick={onOpenShareSetup}
                >
                  <Settings />
                </IconButton>
              )}
              <GamesButton />
              {soundboardButton}
              {room.musicAvailable && <MusicVoiceButton open={onOpenMusic} />}
              <IconButton
                title={tr('Connection diagnostics')}
                onClick={() => onOpenModal('diagnostics')}
              >
                <Activity />
              </IconButton>
            </div>
          </div>
        )}

        <div className="account-bar">
          {isDiscord && (
            <DiscordStatusPopover
              me={snapshot.me}
              open={statusPopoverOpen}
              close={() => setStatusPopoverOpen(false)}
              openSettings={() => onOpenModal('settings')}
              refresh={onRefresh}
              error={onError}
            />
          )}
          {routeState() && serverUrl() === 'https://dorhamapp.ir' ? (
            <div className="route-profile">
              {accountProfile}
              <RouteIndicator
                id={snapshot.me.id}
                connected={connected}
                busy={routeBusy}
                inCall={inCall}
                prefix={snapshot.me.id + '\n' + (serverUrl() || location.origin) + '\n'}
                open={routeOpen}
                toggle={setRouteOpen}
                stats={stats}
              />
            </div>
          ) : (
            accountProfile
          )}
          <IconButton
            title={micTitle}
            active={muted}
            disabled={!room || audioTesting || listenOnly}
            onClick={onToggleMute}
          >
            {muted ? <MicOff /> : <Mic />}
          </IconButton>
          {!android && micHelp}
          <IconButton
            title={deafened || audioTesting ? tr('Undeafen') : tr('Deafen')}
            active={deafened || audioTesting}
            disabled={!room || audioTesting}
            onClick={onToggleDeafen}
          >
            {deafened || audioTesting ? <HeadphoneOff /> : <Headphones />}
          </IconButton>
          <IconButton title={tr('Account settings')} onClick={() => onOpenModal('settings')}>
            <Settings />
          </IconButton>
        </div>
      </aside>
    </>
  );
}

export type AppNavigationMember = PublicUser;
