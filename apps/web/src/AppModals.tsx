import { lazy, Suspense, type MouseEvent, type ReactNode } from 'react';
import { Capacitor } from '@capacitor/core';
import { Download, MessageCircle, Search } from 'lucide-react';
import type { PublicUser, Share, VoiceMember, VoiceRoom } from '@dorham/contracts';
import type { MediaTransport } from '@dorham/media';
import type { VoiceInputMode } from '../../../packages/contracts/src/voice-hotkeys';
import type { MicrophoneBlock } from '../../../packages/media/src/microphone-access';
import { normalizePeopleSearch } from '../../../packages/contracts/src/persian';
import { request } from './api';
import { Modal, SimpleForm } from './AppPrimitives';
import type { ModalType, Snapshot } from './app-types';
import { VoiceCheck } from './CallTools';
import { ChannelDiscovery } from './ChannelDiscovery';
import { VoiceModeration } from './ExpansionControls';
import { t as tr } from './i18n';
import { microphoneReason } from './MicrophoneHelp';
import { Avatar } from './UserAvatar';

const AudioSettings = lazy(() =>
  import('./AudioSettings').then(module => ({ default: module.AudioSettings })),
);

export function AppActionModal({
  modal,
  snapshot,
  userId,
  online,
  search,
  setSearch,
  inCall,
  connected,
  directActive,
  directReady,
  muted,
  activeMicReason,
  deafened,
  self,
  voiceMode,
  stats,
  setStats,
  liveMetrics,
  voiceStatus,
  room,
  ownShare,
  transport,
  onClose,
  onError,
  onRun,
  onRefresh,
  onServerCreated,
  onEnterInvitedServer,
  onStartDM,
  onOpenVoiceModeration,
}: {
  modal: Exclude<ModalType, null | 'settings' | 'manage'>;
  snapshot: Snapshot;
  userId: string;
  online: Set<string>;
  search: string;
  setSearch: (value: string) => void;
  inCall: boolean;
  connected: boolean;
  directActive: boolean;
  directReady: boolean;
  muted: boolean;
  activeMicReason: MicrophoneBlock | undefined;
  deafened: boolean;
  self: VoiceMember | undefined;
  voiceMode: VoiceInputMode;
  stats: Record<string, unknown>;
  setStats: (value: Record<string, unknown>) => void;
  liveMetrics: ReactNode;
  voiceStatus: string;
  room: VoiceRoom | null;
  ownShare: Share | undefined;
  transport: MediaTransport | null;
  onClose: () => void;
  onError: (e: unknown) => void;
  onRun: (fn: () => Promise<unknown>) => Promise<void>;
  onRefresh: () => Promise<void>;
  onServerCreated: (serverId: string) => void;
  onEnterInvitedServer: (result: { id: string; channelId?: string | null }, enterVoice?: boolean) => Promise<void>;
  onStartDM: (user: PublicUser) => Promise<void>;
  onOpenVoiceModeration: (user: PublicUser, channelId: string, event: MouseEvent<HTMLElement>) => void;
}) {
  const titles: Record<Exclude<ModalType, null | 'settings' | 'manage'>, string> = {
    server: tr('A place to call yours.'),
    join: tr('Join a server'),
    people: tr('Start a conversation.'),
    diagnostics: tr('Voice & connection'),
  };

  return (
    <Modal title={titles[modal]} close={onClose}>
      {modal === 'server' && (
        <SimpleForm
          label={tr('Server name')}
          placeholder={tr('The usual crowd')}
          button={tr('Create space')}
          submit={async value => {
            const result = await request('/servers', { name: value });
            await onRefresh();
            onServerCreated(result.id);
          }}
          error={onError}
        />
      )}

      {modal === 'join' && (
        <>
          <SimpleForm
            label={tr('Invite link or code')}
            placeholder={tr('Paste your invite here')}
            button={tr('Join the conversation')}
            submit={async value => {
              let code = value.trim();
              try {
                code = new URL(code).searchParams.get('invite') || code;
              } catch {
                /* raw code */
              }
              const result = await request('/invites/join', { code });
              onClose();
              await onEnterInvitedServer(result, true);
            }}
            error={onError}
          />
          <ChannelDiscovery
            open={async result => {
              onClose();
              await onEnterInvitedServer(result, true);
            }}
            error={onError}
          />
        </>
      )}

      {modal === 'people' && (
        <div className="modal-people">
          <label className="search-box">
            <Search size={17} />
            <input
              placeholder={tr('Search by name')}
              aria-label={tr('Search people')}
              value={search}
              onChange={e => setSearch(e.target.value)}
            />
          </label>
          {snapshot.users
            .filter(
              u =>
                u.id !== userId &&
                normalizePeopleSearch(`${u.displayName} ${u.username}`).includes(
                  normalizePeopleSearch(search),
                ),
            )
            .map(user => (
              <button
                className="member-row"
                key={user.id}
                onClick={() => {
                  void onRun(() => onStartDM(user));
                }}
              >
                <Avatar user={user} online={online.has(user.id)} />
                <span>
                  <strong>{user.displayName}</strong>
                  <small>@{user.username}</small>
                </span>
                {snapshot.dms.some(
                  dm => dm.user.id === user.id && (dm.lastMessageAt || 0) > 0,
                ) && <span className="existing-conversation">{tr('Already chatted')}</span>}
                <MessageCircle size={18} />
              </button>
            ))}
          {snapshot.users.length === 1 && (
            <p>{tr('No one else has registered yet. Share your instance address with a friend.')}</p>
          )}
        </div>
      )}

      {modal === 'diagnostics' && (
        <div className="diagnostics">
          <VoiceCheck
            active={inCall}
            account={snapshot.me.id}
            connected={connected && (!directActive || directReady)}
            muted={muted}
            reason={activeMicReason ? microphoneReason(activeMicReason) : undefined}
            deafened={deafened || Boolean(self?.serverDeafened)}
            serverMuted={Boolean(self?.serverMuted)}
            mode={voiceMode}
            stats={stats}
          />
          {liveMetrics}
          <p>{tr(voiceStatus || 'Join a voice channel to see media diagnostics.')}</p>
          {self?.serverMuted && (
            <p className="warning">{tr('A moderator has muted your microphone.')}</p>
          )}
          {room && (
            <VoiceModeration
              room={room}
              channels={snapshot.channels}
              account={snapshot.me.id}
              open={(user, event) => onOpenVoiceModeration(user, room.channelId, event)}
            />
          )}
          <Suspense fallback={<p role="status">{tr('Please wait…')}</p>}>
            <AudioSettings account={snapshot.me.id} transport={transport} error={onError} />
          </Suspense>
          <details className="connection-details">
            <summary>{tr('Connection details')}</summary>
            <p>{tr('Open Share screen to choose a preset or advanced settings.')}</p>
            {room && Capacitor.getPlatform() === 'android' && (
              <label>
                {tr('Audio output')}
                <select
                  onChange={e => {
                    void onRun(() => transport!.setDevice(e.target.value));
                  }}
                  defaultValue="speaker"
                >
                  <option value="speaker">{tr('Speaker')}</option>
                  <option value="earpiece">{tr('Earpiece')}</option>
                  <option value="bluetooth">{tr('Bluetooth')}</option>
                </select>
              </label>
            )}
            <p>
              {ownShare &&
                tr(
                  (ownShare.maxFrameRate ?? 15) < 30
                    ? '15fps · waiting for a 30fps slot'
                    : '30fps available',
                )}
            </p>
            <p>
              {tr('Room coordinator:')}{' '}
              {room?.members.find(m => m.user.id === room.coordinatorId)?.user.displayName ||
                'none'}{' '}
              {tr('· epoch')} {room?.coordinatorEpoch || 0}
            </p>
            <button
              className="secondary"
              onClick={() => {
                void onRun(async () => {
                  const value = (await transport?.getStats()) || {};
                  setStats(value);
                  const blob = new Blob([JSON.stringify(value, null, 2)], {
                    type: 'application/json',
                  });
                  const url = URL.createObjectURL(blob);
                  const a = document.createElement('a');
                  a.href = url;
                  a.download = 'dorham-media-diagnostics.json';
                  a.click();
                  setTimeout(() => URL.revokeObjectURL(url), 1000);
                });
              }}
            >
              <Download size={16} /> {tr('Save connection diagnostics')}
            </button>
            <pre>{JSON.stringify(stats, null, 2)}</pre>
          </details>
        </div>
      )}
    </Modal>
  );
}
