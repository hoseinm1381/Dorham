import {
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from 'react';
import { Capacitor, registerPlugin } from '@capacitor/core';
import type {
  ConversationEvent,
  Message,
  VoicePresence,
  VoiceRoom,
} from '@dorham/contracts';
import type { MediaEvents, MediaTransport, RemoteScreen } from '@dorham/media';
import type { Socket } from 'socket.io-client';
import { connectionProbeSchema } from '../../../packages/contracts/src/connection';
import { VoiceMembershipCues } from '../../../packages/contracts/src/voice-notifications';
import { DeferredTransport } from '../../../packages/media/src/deferred';
import type { MicrophoneBlock } from '../../../packages/media/src/microphone-access';
import {
  monitorBulkTransfers,
  setMediaTransferPolicy,
  speechTransferWaiting,
} from '../../../packages/media/src/network-pressure';
import { activity, alertAllowed } from './activity';
import { allowAndroidMessageAlert, notifyAndroidMessage } from './AndroidNotifications';
import { connectSocket, maintainSession, request, serverUrl } from './api';
import { missingBrowserShareAudio, type ModalType, type Snapshot } from './app-types';
import { readAudioChoices, useAudioRouting } from './audio-choices';
import { readAudioProcessingPreferences } from './AudioProcessingControls';
import type { useDirectCall } from './DirectCall';
import { onBackup } from './launch-route';
import { acceptLatencies, latencyStore, speakingStore } from './LiveStatus';
import { readBoostNoise, readMicrophoneGain } from './microphone-preferences';
import { initialMusicLevel, MUSIC_ID } from './music-state';
import { readNoiseRemoval } from './noise-removal-preferences';
import { playCue } from './notifications';
import { storageScope, storageSettings, subscribeStorage } from './offline-storage';
import { readVoiceClarity } from './voice-clarity-preferences';
import { realtimeRefresh } from './realtime-refresh';

export type MessageNotice = {
  conversationId: string;
  author: string;
  serverId?: string;
  channel?: string;
  mention?: boolean;
};

export function useRealtimeSession({
  authReady,
  userId,
  mustChangePassword,
  snapshotRef,
  setSnapshot,
  currentConversationRef,
  readObscuredRef,
  direct,
  directActive,
  modal,
  shareSetup,
  routeOpen,
  setOnline,
  setToast,
  setMessageNotice,
  onError,
  onRefresh,
  onRefreshMemberState,
  onResumeHistory,
  onApplyEvent,
  onSetTyping,
}: {
  authReady: boolean;
  userId: string | undefined;
  mustChangePassword: boolean | undefined;
  snapshotRef: RefObject<Snapshot | null>;
  setSnapshot: Dispatch<SetStateAction<Snapshot | null>>;
  currentConversationRef: RefObject<string | null>;
  readObscuredRef: RefObject<boolean>;
  direct: ReturnType<typeof useDirectCall>;
  directActive: boolean;
  modal: ModalType;
  shareSetup: boolean;
  routeOpen: boolean;
  setOnline: Dispatch<SetStateAction<Set<string>>>;
  setToast: Dispatch<SetStateAction<string>>;
  setMessageNotice: Dispatch<SetStateAction<MessageNotice | null>>;
  onError: (e: unknown) => void;
  onRefresh: () => Promise<void>;
  onRefreshMemberState: () => Promise<void>;
  onResumeHistory: (cv: string) => void;
  onApplyEvent: (event: ConversationEvent) => void;
  onSetTyping: Dispatch<SetStateAction<Record<string, number>>>;
}) {
  const [connected, setConnected] = useState(false);
  const [synchronized, setSynchronized] = useState(false);
  const [room, setRoom] = useState<VoiceRoom | null>(null);
  const [voiceStatus, setVoiceStatus] = useState('');
  const [screens, setScreens] = useState<Record<string, RemoteScreen>>({});
  const [localScreen, setLocalScreen] = useState<RemoteScreen | null>(null);
  const [deafened, setDeafened] = useState(false);
  const [volumes, setVolumes] = useState<Record<string, number>>({});
  const [stats, setStats] = useState<Record<string, unknown>>({});
  const [micBlock, setMicBlock] = useState<MicrophoneBlock>();

  const socket = useRef<Socket | null>(null);
  const media = useRef<MediaTransport | null>(null);
  const roomRef = useRef<VoiceRoom | null>(null);
  roomRef.current = room;
  const deafenedRef = useRef(false);
  const liveMessageSequences = useRef<Record<string, number>>({});
  const voiceCues = useRef(new VoiceMembershipCues());
  const callbacksRef = useRef({
    onError,
    onRefresh,
    onRefreshMemberState,
    onResumeHistory,
    onApplyEvent,
    onSetTyping,
  });
  callbacksRef.current = {
    onError,
    onRefresh,
    onRefreshMemberState,
    onResumeHistory,
    onApplyEvent,
    onSetTyping,
  };

  const inCall = Boolean(room) || directActive;
  const previousDirect = useRef(false);

  useEffect(() => {
    if (directActive !== previousDirect.current && !room) {
      deafenedRef.current = false;
      setDeafened(false);
    }
    previousDirect.current = directActive;
  }, [directActive, room]);

  const dataSaver = useSyncExternalStore(subscribeStorage, () => storageSettings().dataSaver);
  useEffect(() => {
    setMediaTransferPolicy(inCall, dataSaver);
    window.desktop?.setInCall(inCall);
    if (Capacitor.getPlatform() === 'android') {
      window.dispatchEvent(new CustomEvent('dorham-native-call', { detail: Boolean(room) }));
    }
  }, [inCall, dataSaver, Boolean(room)]);

  useEffect(() => {
    if (Capacitor.getPlatform() !== 'android' || !room?.channelId) return;
    const plugin = registerPlugin<{ setDataSaver(options: { enabled: boolean }): Promise<void> }>(
      'DorhamMedia',
    );
    let previous: boolean | undefined;
    const apply = () => {
      const enabled = dataSaver || speechTransferWaiting();
      if (enabled === previous) return;
      previous = enabled;
      void plugin.setDataSaver({ enabled }).catch(() => {});
    };
    apply();
    return monitorBulkTransfers(apply);
  }, [room?.channelId, dataSaver]);

  useEffect(() => () => setMediaTransferPolicy(false, false), []);

  useEffect(() => {
    latencyStore.replace({});
    speakingStore.replace({});
    liveMessageSequences.current = {};
    setMessageNotice(null);
  }, [userId]);

  useAudioRouting(media, Boolean(room) || (directActive && direct.ready), userId, cause => callbacksRef.current.onError(cause));

  // Poll media diagnostics only while an inspection view is open.
  useEffect(() => {
    if (modal !== 'diagnostics' && !shareSetup && !routeOpen) return;
    setStats({});
    let stopped = false;
    const collect = () => {
      if (!document.hidden) {
        void media.current
          ?.getStats()
          .then(value => {
            if (!stopped) setStats(value);
          })
          .catch(() => {});
      }
    };
    collect();
    const timer = setInterval(collect, 5000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [modal, shareSetup, routeOpen, room?.channelId, localScreen?.leaseId]);

  // Report aggregate call quality telemetry every 30s during multi-participant calls.
  useEffect(() => {
    if (!room?.channelId || !authReady) return;
    const controller = new AbortController();
    let previous = 0;
    let busy = false;
    const timer = setInterval(async () => {
      if (
        busy ||
        navigator.onLine === false ||
        (roomRef.current?.members.filter(member => member.user.kind !== 'music').length ?? 0) < 2
      ) {
        return;
      }
      busy = true;
      try {
        const quality = await media.current?.getConnectionQuality?.();
        if (
          !quality ||
          !Number.isFinite(quality.concealment) ||
          !Number.isFinite(quality.streamFreezes) ||
          controller.signal.aborted
        ) {
          return;
        }
        const streamFreezes = Math.min(1000, Math.max(0, Math.round(quality.streamFreezes - previous)));
        previous = quality.streamFreezes;
        await request(
          '/connection/quality',
          {
            concealmentBasisPoints: Math.round(
              10000 * Math.max(0, Math.min(1, quality.concealment)),
            ),
            streamFreezes,
          },
          'POST',
          true,
          { signal: controller.signal },
        );
      } catch {
        /* Diagnostics never interrupt an active call. */
      } finally {
        busy = false;
      }
    }, 30000);
    return () => {
      controller.abort();
      clearInterval(timer);
    };
  }, [authReady, room?.channelId]);

  // Socket.IO connection + DeferredTransport lifecycle.
  useEffect(() => {
    if (!authReady || !userId || snapshotRef.current?.me.mustChangePassword) return;
    deafenedRef.current = false;
    setDeafened(false);
    setVolumes(readAudioChoices(userId).levels);

    const s = connectSocket();
    socket.current = s;
    const detachDirectCall = direct.attach(s, userId);

    const emit = <K extends keyof MediaEvents>(kind: K, payload: MediaEvents[K]) => {
      if (kind === 'room') {
        const value = payload as VoiceRoom | null;
        for (const cue of voiceCues.current.transition(
          value?.channelId || null,
          value?.members.filter(m => m.user.id !== MUSIC_ID).map(m => m.user.id),
        )) {
          playCue(cue, snapshotRef.current?.me.status === 'busy');
        }
        setRoom(value);
        if (value && snapshotRef.current?.me.id) {
          const levels = readAudioChoices(snapshotRef.current.me.id).levels;
          for (const member of value.members) {
            if (member.user.id !== MUSIC_ID && levels[member.user.id] !== undefined) {
              media.current?.setVolume(member.user.id, levels[member.user.id] / 100);
            }
          }
        }
        if (!value) {
          setMicBlock(undefined);
          setLocalScreen(null);
          setScreens({});
          speakingStore.replace({});
        } else {
          setScreens(old =>
            Object.fromEntries(
              Object.entries(old).filter(([key]) => value.shares.some(share => share.id === key)),
            ),
          );
        }
      }
      if (kind === 'listenOnly') {
        const block = payload as MediaEvents['listenOnly'];
        setMicBlock(typeof block === 'string' ? block : block ? 'unknown' : undefined);
      }
      if (kind === 'notice') setToast(payload as string);
      if (kind === 'browserShareWithoutAudio') setToast(missingBrowserShareAudio);
      if (kind === 'localScreen') setLocalScreen(payload as RemoteScreen | null);
      if (kind === 'screen') {
        const screen = payload as RemoteScreen;
        setScreens(old => ({ ...old, [screen.leaseId]: screen }));
      }
      if (kind === 'screenRemoved') {
        setScreens(old => Object.fromEntries(Object.entries(old).filter(([key]) => key !== payload)));
      }
      if (kind === 'speaking') {
        const v = payload as MediaEvents['speaking'];
        speakingStore.replace(old =>
          old[v.userId] === v.speaking ? old : { ...old, [v.userId]: v.speaking },
        );
      }
      if (kind === 'status') setVoiceStatus(payload as string);
      if (kind === 'error') callbacksRef.current.onError(payload);
      if (kind === 'stats') setStats(payload as Record<string, unknown>);
    };

    const options = {
      socket: s,
      userId,
      emit,
      initialMusicVolume: () => initialMusicLevel(userId) / 100,
      dataSaver: () => storageSettings().dataSaver,
      serverOrigin: serverUrl(),
      channelName: (id: string) =>
        snapshotRef.current?.channels.find(channel => channel.id === id)?.name || 'Voice channel',
      audioProcessing: readAudioProcessingPreferences(),
      noiseRemoval: readNoiseRemoval(),
      microphoneGain: readMicrophoneGain(),
      boostNoise: readBoostNoise(),
      voiceClarity: readVoiceClarity(),
      screenPolicy: snapshotRef.current?.screenPolicy,
    };

    const transport = new DeferredTransport(
      Capacitor.getPlatform() === 'android' && !onBackup()
        ? 'native'
        : snapshotRef.current?.mediaTransport === 'livekit'
          ? 'livekit'
          : 'mesh',
      options,
      direct,
    );
    media.current = transport;

    s.on('connection:probe', (body: unknown, reply: unknown) => {
      if (typeof reply === 'function' && connectionProbeSchema.safeParse(body).success) {
        reply({ version: 1 });
      }
    });
    s.on('connection:latencies', acceptLatencies);
    const sync = realtimeRefresh(
      members => members ? callbacksRef.current.onRefreshMemberState() : callbacksRef.current.onRefresh(),
      setSynchronized,
      error => callbacksRef.current.onError(error),
    );
    window.addEventListener('dorham-api-unavailable', sync.unavailable);
    s.on('connect', () => {
      setConnected(true);
      sync.connect();
      if (currentConversationRef.current) {
        callbacksRef.current.onResumeHistory(currentConversationRef.current);
      }
    });

    let retryConnection: ReturnType<typeof setTimeout> | undefined;
    let disposed = false;
    const retrySocket = () => {
      if (disposed || s.active || s.connected || retryConnection || navigator.onLine === false) {
        return;
      }
      retryConnection = setTimeout(() => {
        retryConnection = undefined;
        void request('/auth/me')
          .then(() => {
            if (!disposed && !s.active && !s.connected) s.connect();
          })
          .catch(retrySocket);
      }, 4000);
    };
    window.addEventListener('online', retrySocket);
    s.on('disconnect', () => {
      setConnected(false);
      sync.stop();
      latencyStore.replace({});
      retrySocket();
    });
    s.on('connect_error', e => {
      setConnected(false);
      callbacksRef.current.onError(e);
      retrySocket();
    });
    s.on('voice:directory', (voicePresence: VoicePresence[]) => {
      for (const cue of voiceCues.current.directory(
        voicePresence.map(entry => ({
          ...entry,
          members: entry.members.filter(m => m.user.id !== MUSIC_ID),
        })),
        userId,
      )) {
        playCue(cue, snapshotRef.current?.me.status === 'busy');
      }
      setSnapshot(old => (old ? { ...old, voicePresence } : old));
    });
    s.on('capacity', data => callbacksRef.current.onError(data.message));
    s.on('state:changed', sync.changed);
    s.on('presence', p =>
      setOnline(old => {
        const next = new Set(old);
        if (p.online) next.add(p.userId);
        else next.delete(p.userId);
        return next;
      }),
    );
    s.on('conversation:event', (event: ConversationEvent) => {
      if (event.sequence > (liveMessageSequences.current[event.conversationId] || 0)) {
        liveMessageSequences.current[event.conversationId] = event.sequence;
        const m = event.payload as Message;
        const channel = snapshotRef.current?.channels.find(
          c => c.conversationId === event.conversationId,
        );
        const mention =
          event.kind === 'message' && Boolean(channel && m.mentions?.some(u => u.userId === userId));
        const rules = activity(storageScope()).alerts;
        const rule = rules[event.conversationId] || (channel && rules[channel.serverId]);
        const isDirect =
          event.direct || snapshotRef.current?.dms.some(dm => dm.id === event.conversationId);
        if (
          event.kind === 'message' &&
          m.sequence === event.sequence &&
          m.author?.id !== userId &&
          !m.deleted &&
          !snapshotRef.current?.blockedUsers?.some(u => u.id === m.author.id) &&
          alertAllowed(rule, Boolean(isDirect || mention)) &&
          (currentConversationRef.current !== event.conversationId ||
            document.visibilityState !== 'visible' ||
            !document.hasFocus() ||
            readObscuredRef.current ||
            document.querySelector('dialog[open]')) &&
          allowAndroidMessageAlert(event.conversationId)
        ) {
          if (snapshotRef.current?.me.status !== 'busy') {
            void notifyAndroidMessage(event.conversationId, m.author.displayName);
          }
          setMessageNotice({
            conversationId: event.conversationId,
            author:
              snapshotRef.current?.users.find(u => u.id === m.author.id)?.displayName ||
              m.author.displayName,
            ...(channel ? { serverId: channel.serverId, channel: channel.name, mention } : {}),
          });
          playCue('message', snapshotRef.current?.me.status === 'busy');
        }
      }
      callbacksRef.current.onApplyEvent(event);
    });
    s.on('typing', t => {
      if (t.conversationId === currentConversationRef.current) {
        callbacksRef.current.onSetTyping(old => ({ ...old, [t.userId]: t.active ? Date.now() + 5000 : 0 }));
      }
    });

    const meter = setInterval(() => {
      callbacksRef.current.onSetTyping(old =>
        Object.values(old).some(expiry => expiry <= Date.now())
          ? Object.fromEntries(Object.entries(old).filter(([, expiry]) => expiry > Date.now()))
          : old,
      );
    }, 5000);
    const pulse = () => {
      void maintainSession().catch(e => callbacksRef.current.onError(e));
    };
    const authTimer = setInterval(pulse, 60000);
    window.addEventListener('dorham-native-pulse', pulse);

    return () => {
      disposed = true;
      window.removeEventListener('dorham-api-unavailable', sync.unavailable);
      sync.stop();
      setConnected(false);
      clearTimeout(retryConnection);
      window.removeEventListener('online', retrySocket);
      clearInterval(authTimer);
      window.removeEventListener('dorham-native-pulse', pulse);
      clearInterval(meter);
      detachDirectCall();
      void transport.destroy();
      s.removeAllListeners();
      s.disconnect();
      socket.current = null;
      media.current = null;
    };
  }, [authReady, userId, mustChangePassword]);

  return {
    socket,
    media,
    connected,
    healthy: connected && synchronized &&
      (!directActive || (direct.ready && !direct.reconnecting)) &&
      (!room || !/reconnect|connecting|repairing|failed|taking too long/i.test(voiceStatus)),
    room,
    setRoom,
    voiceStatus,
    screens,
    setScreens,
    localScreen,
    deafened,
    setDeafened,
    deafenedRef,
    volumes,
    setVolumes,
    stats,
    setStats,
    micBlock,
    inCall,
  };
}
