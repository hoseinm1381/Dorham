import { useRef, useState, type Dispatch, type RefObject, type SetStateAction } from 'react';
import type { Channel, PublicUser, VoiceRoom } from '@dorham/contracts';
import type { MediaTransport, RemoteScreen } from '@dorham/media';
import type { Socket } from 'socket.io-client';
import type { MicrophoneBlock } from '../../../packages/media/src/microphone-access';
import { request } from './api';
import type { useDirectCall } from './DirectCall';
import { MUSIC_ID, useMusicListening } from './music-state';
import { readScreenPreferences, saveScreenPreferences } from './ScreenShareSettings';
import {
  readShareStillPreference,
  saveShareStillPreference,
  useSharePreviews,
} from './SharePreviews';
import { useStreamAudience } from './StreamAudience';
import type { VoiceTransferTarget } from './VoiceTransfer';

/**
 * Coordinates voice-channel actions, screen sharing controls, stream audio
 * levels, music-bot controls, and channel-scoped modal open states without
 * relying on reset useEffects.
 */
export function useVoiceSession({
  android,
  isDiscord,
  userId,
  serverId,
  conversationId,
  connected,
  room,
  voiceChannel,
  localScreen,
  media,
  socket,
  direct,
  directActive,
  activeMicReason,
  deafenedRef,
  setDeafened,
  voiceInputPrepare,
  voiceInputMuteBeforeDeafen,
  changingDeafenRef,
  setServerId,
  setConversationId,
  setMobileNav,
  setMembersOpen,
  setVoicePreview,
  setAndroidChatOpen,
  setChatOpen,
  run,
  error,
}: {
  android: boolean;
  isDiscord: boolean;
  userId: string | undefined;
  serverId: string | null;
  conversationId: string | null;
  connected: boolean;
  room: VoiceRoom | null;
  voiceChannel: Channel | undefined;
  localScreen: RemoteScreen | null;
  media: RefObject<MediaTransport | null>;
  socket: RefObject<Socket | null>;
  direct: ReturnType<typeof useDirectCall>;
  directActive: boolean;
  activeMicReason: MicrophoneBlock | undefined;
  deafenedRef: RefObject<boolean>;
  setDeafened: Dispatch<SetStateAction<boolean>>;
  voiceInputPrepare: (muted?: boolean) => Promise<void>;
  voiceInputMuteBeforeDeafen: () => Promise<void>;
  changingDeafenRef: RefObject<boolean>;
  setServerId: Dispatch<SetStateAction<string | null>>;
  setConversationId: Dispatch<SetStateAction<string | null>>;
  setMobileNav: Dispatch<SetStateAction<boolean>>;
  setMembersOpen: Dispatch<SetStateAction<boolean>>;
  setVoicePreview: Dispatch<SetStateAction<Channel | null>>;
  setAndroidChatOpen: Dispatch<SetStateAction<boolean | undefined>>;
  setChatOpen: Dispatch<SetStateAction<boolean>>;
  run: (fn: () => Promise<unknown>) => Promise<void>;
  error: (e: unknown) => void;
}) {
  const [voiceBusy, setVoiceBusy] = useState(false);
  const [sharingBusy, setSharingBusy] = useState(false);
  const [screenPreferences, setScreenPreferences] = useState(readScreenPreferences);
  const [watchingShares, setWatchingShares] = useState<string[]>([]);
  const [callView, setCallView] = useState<string | null>(null);
  const [returnSignal, setReturnSignal] = useState(0);
  const [watchRequest, setWatchRequest] = useState<{ channelId: string; userId: string }>();
  const [streamAudioByChannel, setStreamAudioByChannel] = useState<{
    channelId: string | undefined;
    levels: Record<string, { level: number; muted: boolean }>;
  }>({ channelId: undefined, levels: {} });
  const [shareStill, setShareStill] = useState(readShareStillPreference);
  const [previewOwn, setPreviewOwn] = useState(() => {
    try {
      return localStorage.getItem('dorham-own-screen-preview') === 'true';
    } catch {
      return false;
    }
  });
  const [invitedVoice, setInvitedVoice] = useState<Channel | null>(null);
  const [removingMusic, setRemovingMusic] = useState(false);

  // Scoped modal keys eliminate 4 reset useEffects across channel/account transitions.
  const [shareSetupChannel, setShareSetupChannel] = useState<string | null>(null);
  const [soundboardKey, setSoundboardKey] = useState<string | null>(null);
  const [musicKey, setMusicKey] = useState<string | null>(null);
  const [micHelpReason, setMicHelpReason] = useState<MicrophoneBlock | null>(null);

  const joining = useRef(false);

  const roomKey = room && userId ? `${userId}:${room.channelId}` : null;
  const shareSetup = Boolean(room && shareSetupChannel === room.channelId);
  const setShareSetup = (open: boolean) => setShareSetupChannel(open && room ? room.channelId : null);
  const soundboardOpen = Boolean(roomKey && soundboardKey === roomKey);
  const setSoundboardOpen = (open: boolean) => setSoundboardKey(open ? roomKey : null);
  const musicOpen = Boolean(room?.musicAvailable && roomKey && musicKey === roomKey);
  const openMusic = () => {
    if (room?.musicAvailable && roomKey) setMusicKey(roomKey);
  };
  const closeMusic = () => setMusicKey(null);
  const microphoneHelpOpen = Boolean(activeMicReason && micHelpReason === activeMicReason);
  const openMicrophoneHelp = () => setMicHelpReason(activeMicReason ?? null);
  const closeMicrophoneHelp = () => setMicHelpReason(null);

  const streamAudio =
    streamAudioByChannel.channelId === room?.channelId ? streamAudioByChannel.levels : {};

  const ownShare = room?.shares.find(s => s.userId === userId);
  const sharePreviews = useSharePreviews(socket, connected, room, localScreen, shareStill);
  const streamTools = useStreamAudience(
    socket,
    connected,
    room?.channelId,
    ownShare?.id,
    watchingShares,
    Boolean(room?.shares.length),
  );

  const musicListening = useMusicListening(userId || null, room, media);
  const musicBot = room?.members.find(member => member.user.id === MUSIC_ID);
  const removeMusic = () => {
    if (!room?.musicAvailable || !musicBot || removingMusic) return;
    setRemovingMusic(true);
    void run(() =>
      request('/voice/' + encodeURIComponent(room.channelId) + '/music', { action: 'stop' }),
    ).finally(() => setRemovingMusic(false));
  };
  const musicBotActions = {
    serverDeafened: musicBot?.serverDeafened,
    remove: removeMusic,
    removing: removingMusic,
  };

  const changeShareStill = (enabled: boolean) => {
    setShareStill(enabled);
    saveShareStillPreference(enabled);
  };

  function changeStreamAudio(id: string, level: number, mutedState: boolean) {
    const channelId = room?.channelId;
    setStreamAudioByChannel(prev => ({
      channelId,
      levels: {
        ...(prev.channelId === channelId ? prev.levels : {}),
        [id]: { level, muted: mutedState },
      },
    }));
    media.current?.setStreamVolume?.(id, mutedState ? 0 : level / 100);
  }

  function memberStreamAudio(id: string) {
    const share = room?.shares.find(item => item.userId === id && item.includeAudio);
    if (!share || id === userId || !watchingShares.includes(share.id)) return;
    const { level = 100, muted: isMuted = false } = streamAudio[share.id] ?? {};
    return {
      level,
      muted: isMuted,
      change: (value: number, nextMuted: boolean) => changeStreamAudio(share.id, value, nextMuted),
    };
  }

  function toggleDeafen() {
    if ((!media.current && !directActive) || changingDeafenRef.current) return;
    const transport = directActive ? direct : media.current!;
    const next = !deafenedRef.current;
    changingDeafenRef.current = true;
    if (next) deafenedRef.current = true;
    void run(async () => {
      try {
        if (next) await voiceInputMuteBeforeDeafen();
        await transport.setDeafened(next);
        deafenedRef.current = next;
        setDeafened(next);
      } catch (cause) {
        deafenedRef.current = !next;
        await transport.setDeafened(!next).catch(() => {});
        throw cause;
      } finally {
        changingDeafenRef.current = false;
      }
    });
  }

  async function joinVoice(channel: Channel, transfer?: VoiceTransferTarget) {
    if (direct.call) {
      error('End the direct call before joining voice.');
      return;
    }
    if (!media.current || joining.current || media.current.room?.channelId === channel.id) return;
    joining.current = true;
    setVoiceBusy(true);
    try {
      await voiceInputPrepare(
        transfer?.deafened || (transfer ? transfer.muted : deafenedRef.current || undefined),
      );
      if (transfer) {
        deafenedRef.current = transfer.deafened;
        await media.current.setDeafened(transfer.deafened);
        setDeafened(transfer.deafened);
      }
      await media.current.join(channel.id, transfer?.epoch);
      setMobileNav(false);
    } finally {
      joining.current = false;
      setVoiceBusy(false);
    }
  }

  function toggleShare() {
    if (!ownShare) {
      setShareSetup(true);
      return;
    }
    setSharingBusy(true);
    void run(() => media.current!.stopShare()).finally(() => setSharingBusy(false));
  }

  async function switchShareSource() {
    const switchSource = media.current?.switchShareSource;
    if (!switchSource || sharingBusy || !connected) return;
    setSharingBusy(true);
    try {
      await switchSource.call(media.current);
      setShareSetup(false);
    } catch (e) {
      if (!(e instanceof DOMException && e.name === 'NotAllowedError')) error(e);
    } finally {
      setSharingBusy(false);
    }
  }

  function toggleOwnPreview() {
    const next = !previewOwn;
    setPreviewOwn(next);
    try {
      localStorage.setItem('dorham-own-screen-preview', String(next));
    } catch {
      /* session preference */
    }
  }

  const callOpen = Boolean(
    room && callView === room.channelId && serverId === voiceChannel?.serverId,
  );

  function returnToCall() {
    if (!room || !voiceChannel) return;
    setServerId(voiceChannel.serverId);
    if (voiceChannel.conversationId) setConversationId(voiceChannel.conversationId);
    setCallView(room.channelId);
    setReturnSignal(currentSignal => currentSignal + 1);
    setMobileNav(false);
    setMembersOpen(false);
  }

  function openVoiceChat(channel: Channel) {
    if (!channel.conversationId) return;
    setServerId(channel.serverId);
    setConversationId(channel.conversationId);
    setMobileNav(false);
    if (android) setAndroidChatOpen(true);
    else setChatOpen(true);
  }

  function selectVoiceChannel(channel: Channel) {
    if (room?.channelId === channel.id) {
      returnToCall();
      return;
    }
    if (android) {
      setVoicePreview(channel);
      return;
    }
    void run(async () => {
      await joinVoice(channel);
      if (isDiscord && media.current?.room?.channelId === channel.id) {
        setCallView(channel.id);
        if (channel.conversationId) setConversationId(channel.conversationId);
      }
    });
  }

  function watchFromChannel(channel: Channel, streamer: PublicUser) {
    void run(async () => {
      if (voiceBusy) return;
      if (media.current?.room?.channelId !== channel.id) await joinVoice(channel);
      if (media.current?.room?.channelId !== channel.id) return;
      setServerId(channel.serverId);
      setCallView(channel.id);
      setMobileNav(false);
      setWatchRequest({ channelId: channel.id, userId: streamer.id });
    });
  }

  function toggleVoiceChat(viewerChatOpen: boolean) {
    if (!voiceChannel) return;
    if (viewerChatOpen && conversationId === voiceChannel.conversationId) {
      if (android) setAndroidChatOpen(false);
      else setChatOpen(false);
    } else {
      openVoiceChat(voiceChannel);
    }
  }

  async function submitShareSetup(next: typeof screenPreferences, sound: boolean) {
    if (sharingBusy || !connected) return;
    setSharingBusy(true);
    try {
      if (ownShare) await media.current!.setShareQuality(next.quality, next.bandwidth);
      else {
        await media.current!.startShare(next.quality, {
          includeAudio: sound,
          bandwidth: next.bandwidth,
        });
      }
      setScreenPreferences(next);
      saveScreenPreferences(next);
      setShareSetup(false);
    } catch (e) {
      error(e);
    } finally {
      setSharingBusy(false);
    }
  }

  return {
    voiceBusy,
    sharingBusy,
    screenPreferences,
    watchingShares,
    setWatchingShares,
    callView,
    setCallView,
    callOpen,
    returnSignal,
    watchRequest,
    setWatchRequest,
    streamAudio,
    ownShare,
    shareStill,
    changeShareStill,
    sharePreviews,
    streamTools,
    previewOwn,
    toggleOwnPreview,
    invitedVoice,
    setInvitedVoice,
    shareSetup,
    setShareSetup,
    soundboardOpen,
    setSoundboardOpen,
    musicOpen,
    openMusic,
    closeMusic,
    musicListening,
    musicBot,
    musicBotActions,
    removingMusic,
    removeMusic,
    microphoneHelpOpen,
    openMicrophoneHelp,
    closeMicrophoneHelp,
    changeStreamAudio,
    memberStreamAudio,
    toggleDeafen,
    joinVoice,
    toggleShare,
    switchShareSource,
    submitShareSetup,
    returnToCall,
    openVoiceChat,
    selectVoiceChannel,
    watchFromChannel,
    toggleVoiceChat,
  };
}
