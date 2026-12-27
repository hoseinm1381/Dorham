import { lazy, Suspense, useEffect, useMemo, useRef, useState, type Dispatch, type FormEvent, type SetStateAction } from 'react';
import { Capacitor } from '@capacitor/core';
import { Activity, AudioLines, X } from 'lucide-react';
import type { Channel, ConversationEvent, PublicUser, ServerMember } from '@dorham/contracts';
import type { MediaTransport } from '@dorham/media';
import { ack } from '../../../packages/media/src/signaling';
import { TemporaryPassword } from './AccountControls';
import { activity, changeActivity } from './activity';
import type { Page } from './ActivityCenter';
import { syncQuietTimes, useAndroidNotifications } from './AndroidNotifications';
import { restoringAndroidAccount } from './android-return';
import { useAndroidDownloads } from './android-transfer-queue';
import {
  dismissAndroidShare,
  forgetSession,
  initialize,
  request,
  serverUrl,
  signOut,
  type AndroidShare,
} from './api';
import { AppMobileOverlays } from './AppMobileOverlays';
import { AppActionModal } from './AppModals';
import { AppNavigation } from './AppNavigation';
import { IconButton, Modal } from './AppPrimitives';
import { AppProfileDialog, toggleUserBlock } from './AppProfileDialog';
import { AppTopbar } from './AppTopbar';
import {
  missingBrowserShareAudio,
  type ModalType,
  type Snapshot,
  type UnchangedSnapshot,
} from './app-types';
import { saveVoiceLevel } from './audio-choices';
import { AuthPage } from './AuthPage';
import { CallContext, CallStrip, ScreenMetrics } from './CallTools';
import { GamesProvider, VoiceGames } from './ChessLauncher';
import { ConnectionPing } from './ConnectionPing';
import { reconcileMessagesWithUsers } from './conversation-events';
import { DirectCallBanner, useDirectCall } from './DirectCall';
import { DirectMessagesHome, orderedDirectChats } from './DirectMessagesHome';
import { DiscordHome } from './DiscordHome';
import { FeatureAnnouncements, FeatureContext, useFeatureState } from './Features';
import { setLanguage, t as tr, translatedError, useLanguage } from './i18n';
import { launchRoute, routeState } from './launch-route';
import { acceptLatencies, SpeakingButton } from './LiveStatus';
import { useMemberModeration } from './MemberContextMenu';
import { MembersSidebar } from './MembersSidebar';
import { MessageComposer } from './MessageComposer';
import { confirmMessageDelivery } from './message-delivery';
import { MessageTimeline } from './MessageTimeline';
import { MicrophoneHelp, MicrophoneHelpButton } from './MicrophoneHelp';
import {
  useMobileLayout,
  voiceMemberStatus,
  VoiceMemberStatusIcon,
} from './MobileExperience';
import { MusicBotRow } from './MusicQuickControls';
import { MUSIC_ID, useMusicListening } from './music-state';
import { playCue, unlockSounds } from './notifications';
import {
  activateStorage,
  readLocal,
  rememberedAccount,
  retainLocalConversations,
  saveLocalSession,
  signOutStorage,
  storageAccountChanged,
  storageScope,
} from './offline-storage';
import { QueuedMessages, useOutbox } from './outbox';
import { RecoverySetup } from './RecoverySetup';
import { readScreenPreferences, saveScreenPreferences, screenSummary } from './ScreenShareSettings';
import type { ServerSection } from './ServerSettings';
import {
  readShareStillPreference,
  saveShareStillPreference,
  useSharePreviews,
} from './SharePreviews';
import { showSoundboard, Soundboard, useSoundboard } from './Soundboard';
import { SpeechVoicePrompt, useSpeechVoicePrompt } from './SpeechVoiceSettings';
import { useStreamAudience } from './StreamAudience';
import { useTransfers } from './transfers';
import { useUiMigrationPrompt, useUiMode } from './ui-mode';
import { draftStore, useConversationDraftActions } from './useConversationDraft';
import { useConversationHistory } from './useConversationHistory';
import { useDeepLinks } from './useDeepLinks';
import { useRealtimeSession, type MessageNotice } from './useRealtimeSession';
import { Avatar } from './UserAvatar';
import { useVoiceInput } from './VoiceInput';
import { VoiceTransfer, type VoiceTransferTarget } from './VoiceTransfer';
import { useVoiceTts } from './VoiceTts';
import { useUpdateNotice } from './update-notice';
import { WindowsOverlayBridge } from './WindowsVoiceOverlay';
import './expansion.css';
import './message-finder.css';
import './social.css';
import './update-075.css';
import './voice-layout.css';

const MusicPanel = lazy(() =>
  import('./MusicPanel').then(module => ({ default: module.MusicPanel })),
);
const MessageFinder = lazy(() =>
  import('./MessageFinder').then(module => ({ default: module.MessageFinder })),
);
const AccountSettings = lazy(() =>
  import('./AccountSettings').then(module => ({ default: module.AccountSettings })),
);
const ServerSettings = lazy(() =>
  import('./ServerSettings').then(module => ({ default: module.ServerSettings })),
);
const ActivityCenter = lazy(() =>
  import('./ActivityCenter').then(module => ({ default: module.ActivityCenter })),
);
const GamingVoice = lazy(() =>
  import('./GamingVoice').then(module => ({ default: module.GamingVoice })),
);
const ScreenShareSetup = lazy(() =>
  import('./ScreenShareSetup').then(module => ({ default: module.ScreenShareSetup })),
);
const UiModePrompt = lazy(() =>
  import('./UiModePrompt').then(module => ({ default: module.UiModePrompt })),
);
const WhatsNew = lazy(() =>
  import('./WhatsNew').then(module => ({ default: module.WhatsNew })),
);

function errorCode(cause: unknown): string | undefined {
  if (typeof cause === 'object' && cause !== null && 'code' in cause) {
    const code = (cause as { code?: unknown }).code;
    return typeof code === 'string' ? code : undefined;
  }
  return undefined;
}

function errorStatus(cause: unknown): number | undefined {
  if (typeof cause === 'object' && cause !== null && 'status' in cause) {
    const status = (cause as { status?: unknown }).status;
    return typeof status === 'number' ? status : undefined;
  }
  return undefined;
}

export function App() {
  const android = Capacitor.getPlatform() === 'android';
  const uiMode = useUiMode();
  const isDiscord = uiMode === 'discord';
  const showUiPrompt = useUiMigrationPrompt();
  const mobileLayout = useMobileLayout();
  const compact = mobileLayout !== 'wide';
  const compactWeb = !android && !window.desktop && compact;
  const language = useLanguage();
  useEffect(() => { void window.desktop?.setLanguage?.(language); }, [language]);

  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [toast, setToast] = useState('');
  const [online, setOnline] = useState<Set<string>>(new Set());
  useAndroidNotifications(snapshot?.me.id, language);

  const [serverId, setServerId] = useState<string | null>(null);
  const [conversationId, setConversationId] = useState<string | null>(null);
  const [messageFinder, setMessageFinder] = useState<'search' | 'pins'>();
  const [incomingShare, setIncomingShare] = useState<AndroidShare>();
  const [authReady, setAuthReady] = useState(false);
  const [cachedView, setCachedView] = useState(false);
  const [restoringSession, setRestoringSession] = useState(restoringAndroidAccount);
  const [invitedVoice, setInvitedVoice] = useState<Channel | null>(null);
  const [sending, setSending] = useState(false);
  const [statusPopoverOpen, setStatusPopoverOpen] = useState(false);
  const [membersOpen, setMembersOpen] = useState(false);
  const [voicePreview, setVoicePreview] = useState<Channel | null>(null);
  const [viewerOpen, setViewerOpen] = useState(false);
  const [chatOpen, setChatOpen] = useState(false);
  const [shareSetup, setShareSetup] = useState(false);
  const [androidChatOpen, setAndroidChatOpen] = useState<boolean>();
  const [modal, setModal] = useState<ModalType>(null);
  const [settingsSection, setSettingsSection] = useState<'speech' | undefined>();
  const [profile, setProfile] = useState<PublicUser | null>(null);
  const [members, setMembers] = useState<ServerMember[]>([]);
  const [search, setSearch] = useState('');
  const [mobileNav, setMobileNav] = useState(false);
  const [serverSettings, setServerSettings] = useState<{ section?: ServerSection; kind?: 'text' | 'voice' }>();
  const [membersServer, setMembersServer] = useState<string | null>(null);
  const [memberRevision, setMemberRevision] = useState(0);
  const [center, setCenter] = useState<Page>();
  const [, refreshFlags] = useState(0);
  const [ttsDraft, setTtsDraft] = useState<string>();
  const [ttsEnabled, setTtsEnabled] = useState(true);
  const [routeOpen, setRouteOpen] = useState(false);
  const [sharingBusy, setSharingBusy] = useState(false);
  const [voiceBusy, setVoiceBusy] = useState(false);
  const [screenPreferences, setScreenPreferences] = useState(readScreenPreferences);
  const [microphoneHelpOpen, setMicrophoneHelpOpen] = useState(false);
  const [audioTesting, setAudioTesting] = useState(false);
  const [messageNotice, setMessageNotice] = useState<MessageNotice | null>(null);
  const [membersCollapsed, setMembersCollapsed] = useState(() => {
    try { return localStorage.getItem('dorham-members-collapsed') === 'true'; } catch { return false; }
  });
  const [previewOwn, setPreviewOwn] = useState(() => {
    try { return localStorage.getItem('dorham-own-screen-preview') === 'true'; } catch { return false; }
  });

  const routedMessage = useRef<{ conversation: string; message: string } | null>(null);
  const sessionGeneration = useRef(0);
  const joining = useRef(false);
  const current = useRef<string | null>(null);
  const snapshotRef = useRef<Snapshot | null>(null);
  const scroll = useRef<HTMLDivElement>(null);
  const bottom = useRef<HTMLDivElement>(null);
  const lastTyping = useRef(0);
  const refreshPromise = useRef<Promise<void> | null>(null);
  const refreshPending = useRef(false);
  const readObscured = useRef(false);
  const changingDeafen = useRef(false);

  current.current = conversationId;
  snapshotRef.current = snapshot;
  readObscured.current = Boolean(
    modal || profile || membersOpen || center || mobileNav || voicePreview || messageFinder,
  );

  const userId = snapshot?.me.id;
  const viewerChatOpen = android ? Boolean(conversationId) && (androidChatOpen ?? false) : chatOpen;
  useEffect(() => { if (!viewerOpen) setAndroidChatOpen(undefined); }, [viewerOpen]);

  const { read: readDraft, setDraft, setReply, setEditing, setPendingFiles, setPendingSend } =
    useConversationDraftActions(userId, serverUrl() || location.origin, conversationId);

  const authors = useMemo(() => {
    const users = new Map(snapshot?.users.map(u => [u.id, u]) || []);
    for (const id of snapshot?.deletedUserIds || []) {
      users.set(id, { id, username: '', displayName: tr('Deleted account'), bio: '', avatar: null, status: 'offline', deleted: true });
    }
    return users;
  }, [snapshot?.users, snapshot?.deletedUserIds]);

  const transfers = useTransfers();
  const downloads = useAndroidDownloads();

  function error(e: unknown) { setToast(translatedError(e)); }
  async function run(fn: () => Promise<unknown>) { try { await fn(); } catch (e) { error(e); } }
  function openServerSettings(section?: ServerSection, kind?: 'text' | 'voice') {
    setServerSettings({ section, kind });
    setModal('manage');
  }
  const flag = (id: string, message?: string) => {
    changeActivity(storageScope(), data => {
      if (message) data.flagged[id] = message;
      else delete data.flagged[id];
    });
    refreshFlags(n => n + 1);
  };

  useEffect(() => {
    const unlock = () => unlockSounds();
    window.addEventListener('pointerdown', unlock);
    window.addEventListener('keydown', unlock);
    return () => {
      window.removeEventListener('pointerdown', unlock);
      window.removeEventListener('keydown', unlock);
    };
  }, []);

  useEffect(() => {
    setCenter(undefined);
    if (!userId) return;
    function keys(e: KeyboardEvent) {
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.isComposing || e.repeat || !['k', 'i'].includes(e.key.toLowerCase())) return;
      if (document.querySelector('dialog[open]:not(.activity-center)')) return;
      e.preventDefault();
      setCenter(e.key.toLowerCase() === 'k' ? 'Switch' : 'Inbox');
    }
    window.addEventListener('keydown', keys);
    return () => window.removeEventListener('keydown', keys);
  }, [userId]);

  useEffect(() => {
    const changed = (e: Event) => setAudioTesting(Boolean((e as CustomEvent).detail));
    window.addEventListener('dorham-audio-test', changed);
    return () => window.removeEventListener('dorham-audio-test', changed);
  }, []);

  const direct = useDirectCall(error);
  const directActive = direct.call?.phase === 'active';

  const historyRef = useRef<{
    resumeHistory: (cv: string) => void;
    applyEvent: (event: ConversationEvent) => void;
    setTyping: Dispatch<SetStateAction<Record<string, number>>>;
  }>(null);

  const realtime = useRealtimeSession({
    authReady,
    userId,
    mustChangePassword: snapshot?.me.mustChangePassword,
    snapshotRef,
    setSnapshot,
    currentConversationRef: current,
    readObscuredRef: readObscured,
    direct,
    directActive,
    modal,
    shareSetup,
    routeOpen,
    setOnline,
    setToast,
    setMessageNotice,
    onError: error,
    onRefresh: refresh,
    onRefreshMemberState: refreshMemberState,
    onResumeHistory: cv => historyRef.current?.resumeHistory(cv),
    onApplyEvent: ev => historyRef.current?.applyEvent(ev),
    onSetTyping: updater => historyRef.current?.setTyping(updater),
  });

  const {
    socket, media, connected, room, setRoom, voiceStatus, screens, setScreens,
    localScreen, deafened, setDeafened, deafenedRef, volumes, setVolumes,
    stats, setStats, micBlock, inCall,
  } = realtime;

  const history = useConversationHistory({
    conversationId,
    authReady,
    cachedView,
    setCachedView,
    snapshot,
    snapshotRef,
    setSnapshot,
    socketRef: socket,
    scrollRef: scroll,
    readObscuredRef: readObscured,
    routedMessageRef: routedMessage,
    setMessageFinder,
    onError: error,
    onRefresh: refresh,
  });
  historyRef.current = history;

  const listenOnly = Boolean(micBlock);
  const senderEpoch = room?.members.find(member => member.user.id === userId)?.epoch;
  const speechKey = JSON.stringify([conversationId, room?.channelId, senderEpoch]);
  const ttsSend = ttsDraft === speechKey;
  const setTtsSend = (value: boolean) => setTtsDraft(value ? speechKey : undefined);
  useEffect(() => { setShareSetup(false); }, [room?.channelId]);

  const voiceTarget = useRef<Pick<MediaTransport, 'setMuted'>>(null);
  voiceTarget.current = {
    setMuted: async value => {
      if (direct.isActive()) await direct.setMuted(value);
      else await media.current?.setMuted(value);
    },
  };
  const currentVoiceKey = room
    ? [room.channelId, senderEpoch ?? ''].join(':')
    : directActive ? direct.call!.id : '';
  const voiceInput = useVoiceInput(
    voiceTarget,
    inCall,
    error,
    setToast,
    () => (deafenedRef.current ? currentVoiceKey : ''),
    () => changingDeafen.current || Boolean(room && (audioTesting || listenOnly)),
  );
  const muted = voiceInput.muted || audioTesting || listenOnly;

  useEffect(() => {
    const revoked = () => {
      const origin = serverUrl() || location.origin;
      const account = snapshotRef.current?.me.id || rememberedAccount(origin);
      if (account) {
        draftStore().clear(account, origin);
        void signOutStorage(origin, account).catch(() => {});
      }
      sessionGeneration.current++;
      setAuthReady(false);
      setCachedView(false);
      setRestoringSession(false);
      void forgetSession();
      void media.current?.leave();
      socket.current?.disconnect();
      setSnapshot(null);
      history.setMessages([]);
      setServerId(null);
      setConversationId(null);
      setModal(null);
      setRoom(null);
      setScreens({});
    };
    const accountChanged = (event: StorageEvent) => {
      const account = snapshotRef.current?.me.id;
      if (account && storageAccountChanged(event, serverUrl() || location.origin, account)) revoked();
    };
    window.addEventListener('dorham-session-revoked', revoked);
    window.addEventListener('storage', accountChanged);
    return () => {
      window.removeEventListener('dorham-session-revoked', revoked);
      window.removeEventListener('storage', accountChanged);
    };
  }, []);

  function rememberSnapshot(data: Snapshot) {
    const origin = serverUrl() || location.origin;
    const old = rememberedAccount(origin);
    if (old && old !== data.me.id) void signOutStorage(origin, old).catch(() => {});
    const scope = activateStorage(origin, data.me.id);
    void syncQuietTimes(data.me.id, data.channels, data.dms).catch(() => {});
    const allowed = new Set([
      ...data.channels.map(channel => channel.conversationId).filter(Boolean),
      ...data.dms.map(dm => dm.id),
    ] as string[]);
    draftStore().retain(data.me.id, origin, allowed);
    const {
      me, servers, channels, dms, users, unread, mediaTransport,
      blockedUsers, deletedUserIds, directCalls, screenPolicy, bootstrapVersion,
    } = data;
    void saveLocalSession(scope, {
      me, servers, channels, dms, users, unread, mediaTransport,
      blockedUsers, deletedUserIds, directCalls, screenPolicy, bootstrapVersion,
    }).catch(() => {});
    void retainLocalConversations(scope, allowed).catch(() => {});
    setAuthReady(true);
    setRestoringSession(false);
    setSnapshot(data);
  }

  async function refresh() {
    if (refreshPromise.current) { refreshPending.current = true; return refreshPromise.current; }
    const generation = sessionGeneration.current;
    refreshPromise.current = (async () => {
      do {
        refreshPending.current = false;
        let response: Snapshot | UnchangedSnapshot;
        const known = snapshotRef.current?.bootstrapVersion || '';
        try {
          response = await request<Snapshot | UnchangedSnapshot>(`/bootstrap?sync=1&known=${encodeURIComponent(known)}`);
        } catch (e: unknown) {
          if (errorCode(e) !== 'PASSWORD_CHANGE_REQUIRED') throw e;
          const identity = await request('/auth/me');
          if (generation === sessionGeneration.current) {
            rememberSnapshot({ me: identity.user, servers: [], channels: [], dms: [], users: [], unread: {}, mediaTransport: 'livekit' });
          }
          return;
        }
        if (generation !== sessionGeneration.current) return;
        if ('unchanged' in response) {
          const retained = response;
          setSnapshot(previous =>
            previous?.bootstrapVersion === retained.bootstrapVersion
              ? { ...previous, voicePresence: retained.voicePresence }
              : previous,
          );
          setAuthReady(true);
          setRestoringSession(false);
          void request('/presence').then(presence => {
            if (generation === sessionGeneration.current) {
              setOnline(new Set(presence.online));
              acceptLatencies(presence.latencies);
            }
          }).catch(() => {});
          continue;
        }
        const data = response;
        rememberSnapshot(data);
        setConversationId(previous =>
          previous && !data.channels.some(c => c.conversationId === previous) && !data.dms.some(d => d.id === previous) ? null : previous,
        );
        const users = new Map(data.users.map(u => [u.id, u]));
        users.set(data.me.id, data.me);
        const deleted = new Set(data.deletedUserIds);
        history.setMessages(old => reconcileMessagesWithUsers(old, users, deleted));
        setProfile(old => (old && !deleted.has(old.id) ? users.get(old.id) || old : null));
        setRoom(old => (old ? { ...old, members: old.members.map(m => ({ ...m, user: users.get(m.user.id) || m.user })) } : null));
        if (data.me.language) setLanguage(data.me.language);
        void request('/presence').then(presence => {
          if (generation === sessionGeneration.current) {
            setOnline(new Set(presence.online));
            acceptLatencies(presence.latencies);
          }
        }).catch(() => {});
      } while (refreshPending.current);
    })();
    try { await refreshPromise.current; } finally { refreshPromise.current = null; }
  }

  useEffect(() => {
    let active = true;
    const resume = () => {
      if (routeState()?.phase === 'failed') { window.location.reload(); return; }
      if (!routeState() || routeState()?.phase === 'connected') void request('/auth/me').then(refresh).catch(() => {});
    };
    void initialize().then(async () => {
      if (!active) return;
      const connection = launchRoute(serverUrl());
      const origin = serverUrl() || location.origin;
      const account = rememberedAccount(origin);
      const generation = sessionGeneration.current;
      if (account) {
        if (active) setRestoringSession(true);
        const cached = await readLocal<Snapshot>(JSON.stringify([origin, account]), 'session', 'bootstrap').catch(() => undefined);
        if (active && generation === sessionGeneration.current && cached?.me.id === account && !cached.me.mustChangePassword && rememberedAccount(origin) === account) {
          activateStorage(origin, account);
          setSnapshot(cached);
          setCachedView(true);
          setLoading(false);
          if (cached.me.language) setLanguage(cached.me.language);
          const last = localStorage.getItem(`dorham-last-chat:${storageScope()}`);
          const channel = cached.channels.find(item => item.conversationId === last);
          if (!location.search && last && (channel || cached.dms.some(dm => dm.id === last))) {
            setServerId(channel?.serverId || null);
            setConversationId(last);
          }
        }
      }
      if (!(await connection) || !active) return;
      try {
        await request('/auth/me');
        if (active) await refresh();
      } catch (cause: unknown) {
        if (active && generation === sessionGeneration.current) {
          setRestoringSession(!(errorStatus(cause) === 401 && errorCode(cause) === 'UNAUTHENTICATED'));
        }
      }
    }).catch(() => {}).finally(() => { if (active) setLoading(false); });
    window.addEventListener('online', resume);
    return () => { active = false; window.removeEventListener('online', resume); };
  }, []);

  const outbox = useOutbox(storageScope(), authReady && !snapshot?.me.mustChangePassword, history.applyEvent, connected);

  useEffect(() => {
    if (authReady || (!restoringSession && !userId)) return;
    const timer = setInterval(() => {
      if ((!routeState() || routeState()?.phase === 'connected') && navigator.onLine !== false && document.visibilityState === 'visible') {
        void request('/auth/me').then(refresh).catch((cause: unknown) => {
          if (errorStatus(cause) === 401 && errorCode(cause) === 'UNAUTHENTICATED') setRestoringSession(false);
        });
      }
    }, 8000);
    return () => clearInterval(timer);
  }, [authReady, restoringSession, userId]);

  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(''), toast === missingBrowserShareAudio ? 2500 : 7000);
    return () => clearTimeout(t);
  }, [toast]);

  const [musicChannel, setMusicChannel] = useState<string>();
  const musicListening = useMusicListening(userId || null, room, media);
  const musicBot = room?.members.find(member => member.user.id === MUSIC_ID);
  const openMusic = () => { if (room?.musicAvailable) setMusicChannel(room.channelId); };
  const [removingMusic, setRemovingMusic] = useState(false);
  const removeMusic = () => {
    if (!room?.musicAvailable || !musicBot || removingMusic) return;
    setRemovingMusic(true);
    void run(() => request('/voice/' + encodeURIComponent(room.channelId) + '/music', { action: 'stop' })).finally(() => setRemovingMusic(false));
  };
  const musicBotActions = { serverDeafened: musicBot?.serverDeafened, remove: removeMusic, removing: removingMusic };
  useEffect(() => { setMusicChannel(undefined); }, [room?.channelId, userId]);

  const conversationServer = snapshot?.channels.find(channel => channel.conversationId === conversationId)?.serverId || '';

  useEffect(() => {
    if (document.visibilityState === 'visible') {
      setMessageNotice(old => (old?.conversationId === conversationId ? null : old));
    }
  }, [conversationId]);

  useEffect(() => {
    if (serverId && snapshot && !snapshot.servers.some(s => s.id === serverId)) {
      setServerId(null);
      setConversationId(null);
    }
    if (conversationId && snapshot && !snapshot.channels.some(c => c.conversationId === conversationId) && !snapshot.dms.some(d => d.id === conversationId)) {
      setConversationId(null);
    }
  }, [snapshot, serverId, conversationId]);

  async function refreshMemberState() {
    const generation = sessionGeneration.current;
    try { await refresh(); } finally {
      if (generation === sessionGeneration.current) setMemberRevision(value => value + 1);
    }
  }

  useEffect(() => { setMembers([]); setMembersServer(null); }, [serverId, userId]);
  useEffect(() => {
    if (!serverId || !userId) return;
    let cancelled = false;
    void request<ServerMember[]>(`/servers/${serverId}/members`).then(rows => {
      if (!cancelled) { setMembers(rows); setMembersServer(serverId); }
    }).catch((cause: unknown) => {
      if (cancelled) return;
      const status = errorStatus(cause);
      if (status === 403 || status === 404) { setMembers([]); setMembersServer(null); }
      error(cause);
    });
    return () => { cancelled = true; };
  }, [serverId, userId, snapshot?.users, snapshot?.servers, memberRevision]);

  const [watchingShares, setWatchingShares] = useState<string[]>([]);
  const [callView, setCallView] = useState<string | null>(null);
  const [returnSignal, setReturnSignal] = useState(0);
  const [watchRequest, setWatchRequest] = useState<{ channelId: string; userId: string }>();
  const [streamAudio, setStreamAudio] = useState<Record<string, { level: number; muted: boolean }>>({});
  const ownShare = room?.shares.find(s => s.userId === userId);
  const [shareStill, setShareStill] = useState(readShareStillPreference);
  const sharePreviews = useSharePreviews(socket, connected, room, localScreen, shareStill);
  const changeShareStill = (enabled: boolean) => { setShareStill(enabled); saveShareStillPreference(enabled); };
  const streamTools = useStreamAudience(socket, connected, room?.channelId, ownShare?.id, watchingShares, Boolean(room?.shares.length));

  useEffect(() => {
    setStreamAudio({});
    setCallView(currentView => (currentView === room?.channelId ? currentView : null));
  }, [room?.channelId]);

  function changeStreamAudio(id: string, level: number, mutedState: boolean) {
    setStreamAudio(currentAudio => ({ ...currentAudio, [id]: { level, muted: mutedState } }));
    media.current?.setStreamVolume?.(id, mutedState ? 0 : level / 100);
  }
  function memberStreamAudio(id: string) {
    const share = room?.shares.find(item => item.userId === id && item.includeAudio);
    if (!share || id === userId || !watchingShares.includes(share.id)) return;
    const { level = 100, muted: isMuted = false } = streamAudio[share.id] ?? {};
    return { level, muted: isMuted, change: (value: number, nextMuted: boolean) => changeStreamAudio(share.id, value, nextMuted) };
  }

  const releasePlatform = android ? 'Android' : window.desktop ? 'Windows' : 'Web';
  const updateNotice = useUpdateNotice(Boolean(authReady && !loading && snapshot && !snapshot.me.mustChangePassword), releasePlatform);
  const [showUpdateHistory, setShowUpdateHistory] = useState(false);
  const features = useFeatureState(socket, userId);
  const speechPrompt = useSpeechVoicePrompt(
    Boolean(authReady && !loading && snapshot && !snapshot.me.guest && !snapshot.me.mustChangePassword),
    userId,
    features.speechVoices,
  );
  const soundboard = useSoundboard(
    socket, room, userId,
    deafened || audioTesting || !features.soundboard || Boolean(room?.members.find(member => member.user.id === userId)?.serverDeafened),
  );
  const [soundboardOpen, setSoundboardOpen] = useState(false);
  useEffect(() => { setSoundboardOpen(false); }, [room?.channelId, userId]);

  const moderation = useMemberModeration({
    me: snapshot?.me,
    serverId,
    servers: snapshot?.servers || [],
    channels: snapshot?.channels || [],
    members,
    presence: snapshot?.voicePresence || [],
    room,
    transport: media.current,
    volumes,
    streamAudio: memberStreamAudio,
    setVolume: (id, value) => {
      setVolumes(old => ({ ...old, [id]: value }));
      saveVoiceLevel(userId!, id, value);
      media.current?.setVolume(id, value / 100);
    },
    profile: setProfile,
    soundboard: features.soundboard ? soundboard : undefined,
    error,
    changed: refresh,
  });

  useVoiceTts(
    socket, room,
    deafened || audioTesting || Boolean(room?.members.find(m => m.user.id === userId)?.serverDeafened),
    ttsEnabled, authReady ? userId : undefined, setToast,
  );

  async function enterInvitedServer(result: { id: string; channelId?: string | null }, enterVoice = false) {
    const data = await request<Snapshot>('/bootstrap');
    setSnapshot(data);
    const channels = data.channels.filter(channel => channel.serverId === result.id);
    const target = channels.find(channel => channel.id === result.channelId) || channels.find(channel => channel.kind === 'text');
    setServerId(result.id);
    setConversationId(target?.conversationId || channels.find(channel => channel.kind === 'text')?.conversationId || null);
    setMobileNav(false);
    setInvitedVoice(target?.kind === 'voice' ? target : null);
    if (enterVoice && target?.kind === 'voice') await run(() => joinVoice(target));
  }

  async function navigateChannel(target: { serverId: string; channelId: string }) {
    const channel = await request(`/channels/${encodeURIComponent(target.channelId)}`);
    if (channel.server_id !== target.serverId) throw new Error('This channel link is invalid.');
    await refresh();
    setServerId(target.serverId);
    setConversationId(channel.conversation_id || null);
    setMobileNav(false);
    if (channel.kind === 'voice') setToast(`Select ${channel.name} to join voice.`);
  }

  function openMessage(conversation: string, id: string) {
    const saved = snapshotRef.current;
    const channel = saved?.channels.find(item => item.conversationId === conversation);
    if (!channel && !saved?.dms.some(dm => dm.id === conversation)) {
      error(new Error('That conversation is no longer available.'));
      return;
    }
    setMessageFinder(undefined);
    if (current.current === conversation) {
      if (history.messages.some(message => message.id === id)) history.setRevealMessage({ id });
      else void history.loadHistory(conversation, false, id);
      return;
    }
    routedMessage.current = { conversation, message: id };
    setServerId(channel?.serverId || null);
    setConversationId(conversation);
    setMobileNav(false);
  }

  useDeepLinks({
    android,
    authReady,
    userId,
    snapshotRef,
    setIncomingShare,
    setServerId,
    setConversationId,
    setMobileNav,
    onEnterInvitedServer: enterInvitedServer,
    onNavigateChannel: navigateChannel,
    onOpenMessage: openMessage,
    onRun: run,
    onError: error,
    onClearReveal: () => history.setRevealMessage(undefined),
  });

  async function startDM(user: PublicUser) {
    const result = await request('/dms', { userId: user.id });
    await refresh();
    setServerId(null);
    setConversationId(result.id);
    setProfile(null);
    setModal(null);
    setMobileNav(false);
  }

  async function sendQuickDM(user: PublicUser, text: string) {
    const result = await request('/dms', { userId: user.id });
    await request('/messages', { conversationId: result.id, requestId: crypto.randomUUID(), content: text, attachmentIds: [] });
    await refresh();
    setServerId(null);
    setConversationId(result.id);
    setProfile(null);
    setMobileNav(false);
  }

  async function send(e?: Pick<FormEvent, 'preventDefault'>, retry = false) {
    e?.preventDefault();
    const { text: draft, reply, editing, files: pendingFiles, pending: pendingSend } = readDraft();
    if (!conversationId || !snapshot || sending || snapshot.dms.some(dm => dm.id === conversationId && dm.user.deleted) || (!retry && !draft.trim() && !pendingFiles.length)) return;
    const cv = conversationId;
    const account = snapshot.me.id;
    const original = readDraft();
    const now = Date.now();
    const speechCommand = Boolean(activeChannel && !editing && /^\/tts(?:\s|$)/i.test(draft.trim()));
    const content = speechCommand ? draft.trim().slice(4).trim() : draft.trim();
    if (!retry && !content && !pendingFiles.length) return;
    const same = pendingSend && pendingSend.content === content && pendingSend.replyTo === (reply?.id || null)
      && JSON.stringify(pendingSend.attachmentIds) === JSON.stringify(pendingFiles.map(f => f.id))
      && pendingSend.editMessageId === editing?.id;
    const speech = activeChannel && room && senderEpoch && !editing && (ttsSend || speechCommand)
      ? { channelId: room.channelId, epoch: senderEpoch, sentAt: now }
      : undefined;
    const pending = (retry || same) && pendingSend ? pendingSend : {
      requestId: crypto.randomUUID(), content, tts: false, speech,
      replyTo: reply?.id || null, attachmentIds: pendingFiles.map(f => f.id),
      createdAt: now, status: 'sending' as const, editMessageId: editing?.id,
    };
    if (Date.now() - pending.createdAt >= 86400000) {
      error(new Error('Retry expired. Check the conversation before sending again.'));
      return;
    }
    if (!pending.editMessageId && !pendingSend && !retry && storageScope()) {
      setSending(true);
      try {
        await outbox.add({
          conversationId: cv, requestId: pending.requestId, content: pending.content,
          tts: pending.tts, speech: pending.speech, replyTo: pending.replyTo,
          attachmentIds: pending.attachmentIds, createdAt: pending.createdAt,
        });
        const latest = readDraft();
        if (latest === original || (latest.text === original.text && latest.reply?.id === original.reply?.id && latest.editing?.id === original.editing?.id && latest.files === original.files)) {
          setDraft(''); setReply(null); setPendingFiles([]); draftStore().flush();
        }
        history.setHistoryJump(n => n + 1);
      } catch (cause) { error(cause); } finally { setSending(false); }
      return;
    }
    setSending(true);
    setPendingSend({ ...pending, status: 'sending', error: undefined });
    draftStore().flush();
    try {
      if (pending.editMessageId) {
        await request(`/messages/${pending.editMessageId}`, { requestId: pending.requestId, content: pending.content }, 'PATCH');
      } else {
        const body = { conversationId: cv, requestId: pending.requestId, content: pending.content, tts: pending.tts, speech: pending.speech, replyTo: pending.replyTo, attachmentIds: pending.attachmentIds };
        const event = socket.current?.connected ? await ack<ConversationEvent>(socket.current, 'message:send', body) : await request<ConversationEvent>('/messages', body);
        if (snapshotRef.current?.me.id !== account) return;
        history.applyEvent(confirmMessageDelivery(event, cv, account, pending.requestId));
        if (snapshotRef.current?.dms.some(dm => dm.id === cv)) playCue('sent', snapshotRef.current?.me.status === 'busy');
      }
      if (snapshotRef.current?.me.id !== account) return;
      const latest = readDraft();
      const sentOriginal = content === pending.content && (original.reply?.id || null) === pending.replyTo && original.editing?.id === pending.editMessageId && JSON.stringify(original.files.map(f => f.id)) === JSON.stringify(pending.attachmentIds);
      if (sentOriginal && latest.text === original.text && latest.reply?.id === original.reply?.id && latest.editing?.id === original.editing?.id && JSON.stringify(latest.files.map(f => f.id)) === JSON.stringify(original.files.map(f => f.id))) {
        if (pending.editMessageId) setEditing(null);
        else { setDraft(''); setReply(null); setPendingFiles([]); }
      }
      setPendingSend(null);
      draftStore().flush();
      if (current.current === cv) history.setHistoryJump(n => n + 1);
      if (socket.current?.connected) void ack(socket.current, 'typing', { conversationId: cv, active: false });
    } catch (e: unknown) {
      if (snapshotRef.current?.me.id !== account) return;
      setPendingSend({ ...pending, status: 'failed', error: translatedError(e) });
      draftStore().flush();
      if (current.current === cv) error(e);
    } finally { setSending(false); }
  }

  useEffect(() => {
    if (!android) return;
    const back = (event: Event) => {
      if (event.defaultPrevented) return;
      if (microphoneHelpOpen || moderation.menuOpen || membersOpen || voicePreview || mobileNav || modal || profile || soundboardOpen) {
        event.preventDefault();
        if (microphoneHelpOpen) setMicrophoneHelpOpen(false);
        else if (moderation.menuOpen) moderation.closeMenu();
        else if (soundboardOpen) setSoundboardOpen(false);
        else if (membersOpen) setMembersOpen(false);
        else if (voicePreview) setVoicePreview(null);
        else if (profile) setProfile(null);
        else if (modal) setModal(null);
        else setMobileNav(false);
      }
    };
    window.addEventListener('dorham-back', back);
    return () => window.removeEventListener('dorham-back', back);
  }, [android, microphoneHelpOpen, moderation.menuOpen, membersOpen, voicePreview, mobileNav, modal, profile, soundboardOpen]);

  useEffect(() => { if (!micBlock && !direct.micBlock) setMicrophoneHelpOpen(false); }, [micBlock, direct.micBlock]);

  function toggleDeafen() {
    if ((!media.current && !directActive) || changingDeafen.current) return;
    const transport = directActive ? direct : media.current!;
    const next = !deafenedRef.current;
    changingDeafen.current = true;
    if (next) deafenedRef.current = true;
    void run(async () => {
      try {
        if (next) await voiceInput.muteBeforeDeafen();
        await transport.setDeafened(next);
        deafenedRef.current = next;
        setDeafened(next);
      } catch (cause) {
        deafenedRef.current = !next;
        await transport.setDeafened(!next).catch(() => {});
        throw cause;
      } finally { changingDeafen.current = false; }
    });
  }

  async function joinVoice(channel: Channel, transfer?: VoiceTransferTarget) {
    if (direct.call) { error('End the direct call before joining voice.'); return; }
    if (!media.current || joining.current || media.current.room?.channelId === channel.id) return;
    joining.current = true;
    setVoiceBusy(true);
    try {
      await voiceInput.prepare(transfer?.deafened || (transfer ? transfer.muted : deafenedRef.current || undefined));
      if (transfer) {
        deafenedRef.current = transfer.deafened;
        await media.current.setDeafened(transfer.deafened);
        setDeafened(transfer.deafened);
      }
      await media.current.join(channel.id, transfer?.epoch);
      setMobileNav(false);
    } finally { joining.current = false; setVoiceBusy(false); }
  }

  if (loading) return <div className="loading"><img src="./icon.svg" alt="" /><span>{tr('Finding your people…')}</span></div>;

  const activeServer = snapshot?.servers.find(s => s.id === serverId);
  const activeChannel = conversationId ? snapshot?.channels.find(c => c.conversationId === conversationId) : undefined;
  const activeDM = snapshot?.dms.find(d => d.id === conversationId);
  const voiceChannel = snapshot?.channels.find(c => c.id === room?.channelId);
  const self = room?.members.find(m => m.user.id === userId);
  const recentDMs = orderedDirectChats(snapshot?.dms || []);
  const unread = (cv: string | null) =>
    Boolean(cv && (activity(storageScope()).flagged[cv] || (snapshot?.unread[cv] && snapshot.unread[cv].sequence > snapshot.unread[cv].readSequence)));
  const toastView = toast && (
    <div role={toast === missingBrowserShareAudio ? 'status' : 'alert'} className="toast">
      <Activity size={18} />
      <span>{tr(toast)}</span>
      <IconButton title={tr('Dismiss notification')} onClick={() => setToast('')}><X /></IconButton>
    </div>
  );

  if (!snapshot && restoringSession) return <div className="loading"><img src="./icon.svg" alt="" /><span role="status">{tr('Reconnecting to your account…')}</span></div>;
  if (!snapshot) return <><AuthPage onLogin={refresh} onError={error} compact={compactWeb} />{toastView}</>;
  if (snapshot.me.mustChangePassword) return <><TemporaryPassword refresh={refresh} error={error} />{toastView}</>;

  const roster = membersServer === serverId ? members : [];
  const onlineCount = serverId ? roster.filter(member => online.has(member.user.id)).length : online.size;
  const focusScreens = viewerOpen;
  const voiceStatusLabel = tr(listenOnly ? 'Listening only' : voiceStatus || 'Connecting media…');
  const activeMicReason = room ? micBlock : direct.micBlock;
  const openMicrophoneHelp = () => setMicrophoneHelpOpen(true);
  const micHelp = room && micBlock ? <MicrophoneHelpButton open={openMicrophoneHelp} /> : null;
  const canModerateSoundboard = Boolean(voiceChannel?.permissions.moderate);
  const soundboardAvailable = features.soundboard && showSoundboard(features.catalog, voiceChannel?.serverId, canModerateSoundboard, features.grants.soundboardPlus !== undefined);
  const soundboardButton = soundboardAvailable && (
    <button type="button" className="icon-button soundboard-button" title={tr('Soundboard')} aria-label={tr('Soundboard')} aria-haspopup="dialog" onClick={() => setSoundboardOpen(true)}>
      <AudioLines size={17} />
    </button>
  );
  const shareLabel = tr(ownShare ? 'Stop sharing' : 'Share screen');

  function toggleShare() {
    if (!ownShare) { setShareSetup(true); return; }
    setSharingBusy(true);
    void run(() => media.current!.stopShare()).finally(() => setSharingBusy(false));
  }
  async function switchShareSource() {
    const switchSource = media.current?.switchShareSource;
    if (!switchSource || sharingBusy || !connected) return;
    setSharingBusy(true);
    try { await switchSource.call(media.current); setShareSetup(false); }
    catch (e) { if (!(e instanceof DOMException && e.name === 'NotAllowedError')) error(e); }
    finally { setSharingBusy(false); }
  }
  function toggleOwnPreview() {
    const next = !previewOwn;
    setPreviewOwn(next);
    try { localStorage.setItem('dorham-own-screen-preview', String(next)); } catch { /* session preference */ }
  }
  function toggleMembers() {
    if ((android && compact) || matchMedia('(max-width:1200px)').matches) { setMembersOpen(value => !value); return; }
    const next = !membersCollapsed;
    setMembersCollapsed(next);
    try { localStorage.setItem('dorham-members-collapsed', String(next)); } catch { /* session preference */ }
  }

  const pingFor = (user: PublicUser) => <ConnectionPing name={user.displayName} userId={user.id} online={online.has(user.id)} />;
  const voiceStarts = new Map(snapshot.voicePresence?.map(({ channelId, startedAt }) => [channelId, startedAt]));
  if (room) voiceStarts.set(room.channelId, room.startedAt);
  const voiceMembers = (channelId: string) =>
    (room?.channelId === channelId ? room.members : snapshot.voicePresence?.find(v => v.channelId === channelId)?.members) || [];
  const voiceCount = (channelId: string) => voiceMembers(channelId).filter(member => member.user.kind !== 'music').length;
  const voiceActive = connected && snapshot.channels.some(channel => channel.kind === 'voice' && channel.serverId === serverId && voiceCount(channel.id) > 0);
  const callOpen = Boolean(room && callView === room.channelId && serverId === voiceChannel?.serverId);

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
    if (room?.channelId === channel.id) { returnToCall(); return; }
    if (android) { setVoicePreview(channel); return; }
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
  function selectTextChannel(channel: Channel) {
    setCallView(null);
    setConversationId(channel.conversationId);
    setMobileNav(false);
    if (viewerOpen) setChatOpen(true);
  }
  const toggleVoiceChat = () => {
    if (!voiceChannel) return;
    if (viewerChatOpen && conversationId === voiceChannel.conversationId) {
      if (android) setAndroidChatOpen(false);
      else setChatOpen(false);
    } else openVoiceChat(voiceChannel);
  };
  const closeViewerChat = () => { if (android) setAndroidChatOpen(false); else setChatOpen(false); };

  const renderVoiceChannelDetails = (channel: Channel) => (
    <>
      {voiceMembers(channel.id).length > 0 && (
        <div className="voice-mini-members" aria-label={tr('Participants in {name}', { name: channel.name })}>
          {voiceMembers(channel.id).map(m =>
            m.user.id === MUSIC_ID ? (
              <MusicBotRow
                key={MUSIC_ID}
                serverDeafened={m.serverDeafened}
                remove={room?.channelId === channel.id ? removeMusic : undefined}
                removing={removingMusic}
                title={room?.channelId === channel.id ? musicBot?.trackTitle : undefined}
                active={room?.channelId === channel.id && musicBot?.playbackStatus === 'playing'}
                muted={!musicListening.level}
                toggle={room?.channelId === channel.id ? musicListening.toggle : undefined}
                open={() => {
                  if (room?.channelId === channel.id) openMusic();
                  else if (android) setVoicePreview(channel);
                  else void run(() => joinVoice(channel));
                }}
              />
            ) : (
              <div className="channel-voice-person" key={m.user.id}>
                <SpeakingButton {...moderation.bind(m.user, channel.id)} className="voice-member-profile" userId={m.user.id} onClick={() => setProfile(m.user)}>
                  <Avatar user={m.user} small />
                  <span>{m.user.displayName}</span>
                  <VoiceMemberStatusIcon status={voiceMemberStatus(m)} size={13} />
                </SpeakingButton>
                {connected && m.user.id !== userId && (
                  room?.channelId === channel.id
                    ? room.shares.some(share => share.userId === m.user.id)
                    : snapshot.voicePresence?.find(entry => entry.channelId === channel.id)?.sharingUserIds?.includes(m.user.id)
                ) && (
                  <button type="button" className="channel-live-action" disabled={voiceBusy} aria-label={tr('Watch stream from {name}', { name: m.user.displayName })} title={tr('Watch stream from {name}', { name: m.user.displayName })} onClick={() => watchFromChannel(channel, m.user)}>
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

  const accountProfile = (
    <button {...moderation.bind(snapshot.me)} className="account-info" onClick={() => (isDiscord ? setStatusPopoverOpen(v => !v) : setModal('settings'))}>
      <Avatar user={snapshot.me} online small />
      <span><strong>{snapshot.me.displayName}</strong><small>{tr(snapshot.me.status)}</small></span>
    </button>
  );
  const liveMetrics = ownShare && (
    <ScreenMetrics stats={stats} requested={screenSummary(screenPreferences, snapshot.screenPolicy, ownShare)} sound={Boolean(ownShare.includeAudio && localScreen?.audioScope !== 'none')} still={Boolean(room?.sharePreviews && shareStill)} />
  );
  const transfersBusy = sending || outbox.rows.length > 0 || transfers.some(row => row.state === 'active') || downloads.some(job => ['waiting', 'downloading'].includes(job.state));

  return (
    <CallContext.Provider
      value={!inCall ? null : {
        title: voiceChannel?.name || direct.call?.peerName || tr('Voice channel'),
        muted: directActive ? voiceInput.muted : muted,
        deafened,
        sharing: Boolean(ownShare),
        disabled: audioTesting || Boolean(activeMicReason) || Boolean(room && listenOnly),
        mute: voiceInput.toggle,
        deafen: toggleDeafen,
        inspect: () => setModal('diagnostics'),
        back: () => { if (directActive) { setServerId(null); setConversationId(direct.call!.conversationId); } else returnToCall(); },
        leave: () => { void run(() => (directActive && socket.current ? direct.finish(socket.current, direct.call!.id) : media.current!.leave())); },
      }}
    >
      <FeatureContext.Provider value={features}>
        <GamesProvider gameAudioSilenced={deafened || audioTesting || Boolean(self?.serverDeafened)} me={snapshot.me} room={room} serverId={voiceChannel?.serverId || null} socket={socket.current}>
          <div className={`app ${isDiscord ? 'discord-ui' : 'legacy-ui'} ${android ? (mobileLayout === 'landscape' ? 'android-mobile android-landscape' : 'android-mobile') : compactWeb ? (mobileLayout === 'landscape' ? 'phone-web phone-web-landscape' : 'phone-web') : ''} ${mobileNav ? 'nav-open' : ''} ${membersCollapsed ? 'members-collapsed' : ''}`}>
            <AppNavigation
              snapshot={snapshot} isDiscord={isDiscord} android={android} compact={compact} compactWeb={compactWeb}
              mobileNav={mobileNav} connected={connected} serverId={serverId} conversationId={conversationId}
              activeServer={activeServer} recentDMs={recentDMs} online={online} room={room} voiceChannel={voiceChannel}
              voiceBusy={voiceBusy} voiceStarts={voiceStarts} voiceStatusLabel={voiceStatusLabel} micBlock={micBlock}
              micHelp={micHelp} ownShare={ownShare} shareLabel={shareLabel} sharingBusy={sharingBusy}
              screenPreferences={screenPreferences} soundboardButton={soundboardButton} statusPopoverOpen={statusPopoverOpen}
              setStatusPopoverOpen={setStatusPopoverOpen} routeOpen={routeOpen} setRouteOpen={setRouteOpen}
              routeBusy={transfersBusy} inCall={inCall || Boolean(direct.call) || voiceBusy} stats={stats}
              muted={muted} deafened={deafened} audioTesting={audioTesting} listenOnly={listenOnly}
              voiceMode={voiceInput.preferences.mode} voiceLocked={voiceInput.locked} accountProfile={accountProfile}
              unread={unread} voiceCount={voiceCount} renderVoiceChannelDetails={renderVoiceChannelDetails}
              dropChannelProps={channel => moderation.drop(channel) as Record<string, unknown>}
              onSelectHome={() => { setServerId(null); setConversationId(null); setMobileNav(false); }}
              onSelectServer={id => { setServerId(id); setConversationId(snapshot.channels.find(c => c.serverId === id && c.kind === 'text')?.conversationId || null); }}
              onSelectFriends={() => { setConversationId(null); setMobileNav(false); }}
              onSelectDM={id => { setConversationId(id); setMobileNav(false); }}
              onSelectTextChannel={selectTextChannel} onSelectVoiceChannel={selectVoiceChannel}
              onOpenVoiceChat={openVoiceChat} onOpenModal={setModal} onOpenServerSettings={openServerSettings}
              onRefresh={refresh} onError={error}
              onDisconnectVoice={() => { void run(() => media.current!.leave()); }}
              onReturnToCall={returnToCall} onToggleShare={toggleShare} onOpenShareSetup={() => setShareSetup(true)}
              onOpenMusic={openMusic} onToggleMute={voiceInput.toggle} onToggleDeafen={toggleDeafen}
            />

            <main className={`main ${callOpen ? (isDiscord ? 'dedicated-call-view call-tiles-view' : 'dedicated-call-view') : ''} ${callOpen && viewerChatOpen ? 'dedicated-call-chat' : ''} ${focusScreens ? 'stream-viewer-active' : ''} ${focusScreens && viewerChatOpen ? 'chat-drawer-open' : ''}`}>
              <AppTopbar
                snapshot={snapshot} isDiscord={isDiscord} compact={compact} mobileNav={mobileNav} voiceActive={voiceActive}
                conversationId={conversationId} activeChannel={activeChannel} activeDM={activeDM} connected={connected}
                online={online} inCall={inCall || Boolean(direct.call) || voiceBusy} transfersBusy={transfersBusy}
                membersCollapsed={membersCollapsed} unread={unread} pingSelf={pingFor(snapshot.me)}
                onToggleMobileNav={() => setMobileNav(value => !value)} onOpenCenter={setCenter} onOpenFinder={setMessageFinder}
                onStartDirectCall={dmId => { if (socket.current) void run(() => direct.start(socket.current!, dmId)); }}
                onCloseDM={dmId => setMessageNotice(old => (old?.conversationId === dmId ? null : old))}
                onRefresh={refresh} onRun={run} onToggleMembers={toggleMembers}
              />

              {center && (
                <Suspense fallback={null}>
                  <ActivityCenter
                    page={center} select={setCenter} close={() => setCenter(undefined)} snapshot={snapshot}
                    current={conversationId} flag={flag}
                    settings={() => { setCenter(undefined); setModal('settings'); }}
                    diagnostics={() => { setCenter(undefined); setModal('diagnostics'); }}
                    person={user => { setCenter(undefined); setProfile(user); }}
                    enter={server => {
                      setCenter(undefined); setServerId(server.id);
                      setConversationId(snapshot.channels.find(c => c.serverId === server.id && c.kind === 'text')?.conversationId || null);
                      setMobileNav(false); setCallView(null);
                    }}
                    open={(id, message) => {
                      setCenter(undefined); setMobileNav(false); setCallView(null);
                      if (viewerOpen) { setChatOpen(true); setAndroidChatOpen(true); }
                      if (message) { if (activity(storageScope()).flagged[id] === message) flag(id); openMessage(id, message); }
                      else { setServerId(snapshot.channels.find(c => c.conversationId === id)?.serverId || null); setConversationId(id); }
                    }}
                  />
                </Suspense>
              )}

              <FeatureAnnouncements />
              <VoiceTransfer
                socket={socket} connected={connected} inCall={Boolean(room || direct.call)} busy={voiceBusy || audioTesting}
                move={target => {
                  const channel = snapshot.channels.find(item => item.id === target.channelId);
                  if (channel) void run(() => joinVoice(channel, target));
                  else void run(async () => { await refresh(); setToast('The call changed on your other device. Try again.'); });
                }}
              />
              {(compactWeb && room && !viewerOpen) || (directActive && direct.ready && !direct.audioBlocked && !direct.micBlock)
                ? <CallStrip />
                : <DirectCallBanner direct={direct} socket={socket.current} muted={voiceInput.muted} toggle={voiceInput.toggle} run={run} microphoneHelp={openMicrophoneHelp} />}

              {activeDM?.blocked && <p className="blocked-chat-note" role="status">{tr('Direct messaging is blocked between these accounts. Existing history is kept.')}</p>}

              {invitedVoice && serverId === invitedVoice.serverId && room?.channelId !== invitedVoice.id && snapshot.channels.some(channel => channel.id === invitedVoice.id) && (
                <div className="invite-voice-landing" role="status">
                  <span>{tr('Invited to {name}', { name: invitedVoice.name })}</span>
                  <button className="primary" disabled={voiceBusy || !connected} onClick={() => { void run(async () => { await joinVoice(invitedVoice); setInvitedVoice(null); }); }}>{tr('Join voice')}</button>
                  <IconButton title={tr('Dismiss notification')} onClick={() => setInvitedVoice(null)}><X /></IconButton>
                </div>
              )}

              {messageNotice && (
                <div className="message-notice" role="status">
                  <button onClick={() => { setServerId(messageNotice.serverId || null); setConversationId(messageNotice.conversationId); setMessageNotice(null); setMobileNav(false); }}>
                    {messageNotice.channel
                      ? tr(messageNotice.mention ? '{name} mentioned you in #{channel}' : '{name} posted in #{channel}', { name: messageNotice.author, channel: messageNotice.channel })
                      : tr('New message from {name}', { name: messageNotice.author })}
                  </button>
                  <IconButton title={tr('Dismiss notification')} onClick={() => setMessageNotice(null)}><X /></IconButton>
                </div>
              )}

              {room && (
                <Suspense fallback={null}>
                  <GamingVoice
                    key={room.channelId} returnSignal={returnSignal} callOpen={callOpen} tiled={isDiscord}
                    toggleCall={() => (callOpen ? setCallView(null) : returnToCall())}
                    watchUser={watchRequest?.channelId === room.channelId ? watchRequest.userId : undefined}
                    clearWatch={() => setWatchRequest(undefined)}
                    chatUnread={unread(voiceChannel?.conversationId || null)}
                    streamAudio={streamAudio} changeStreamAudio={changeStreamAudio}
                    mobilePlayer={android || compactWeb} room={room} userId={userId!}
                    name={voiceChannel?.name || tr('Voice channel')} transport={media.current}
                    navigation={serverId} screens={screens} localScreen={localScreen} previewOwn={previewOwn}
                    toggleOwn={toggleOwnPreview} error={error} viewer={setViewerOpen} watching={setWatchingShares}
                    streamTools={streamTools} sharePreviews={sharePreviews} chatOpen={viewerChatOpen}
                    closeChat={closeViewerChat} chatAvailable={Boolean(voiceChannel?.conversationId || conversationId)}
                    toggleChat={voiceChannel?.conversationId ? toggleVoiceChat : () => (android ? setAndroidChatOpen(!viewerChatOpen) : setChatOpen(!viewerChatOpen))}
                    participants={() => setMembersOpen(true)}
                    musicRow={musicBot ? <MusicBotRow {...musicBotActions} title={musicBot.trackTitle} active={musicBot.playbackStatus === 'playing'} muted={!musicListening.level} toggle={musicListening.toggle} open={openMusic} /> : undefined}
                    memberActions={(user, event) => moderation.bind(user, room.channelId).onContextMenu(event)}
                  />
                </Suspense>
              )}

              {conversationId ? (
                <>
                  <MessageTimeline
                    conversationId={conversationId} conversationServer={conversationServer} userId={userId!}
                    activeChannel={activeChannel} activeDM={activeDM} authReady={authReady} cachedView={cachedView}
                    messages={history.messages} authors={authors} hasMore={history.hasMore} historyBusy={history.historyBusy}
                    historyDetached={history.historyDetached} historyJump={history.historyJump} revealMessage={history.revealMessage}
                    unreadStartSequence={history.unreadStartSequence} isUnread={unread(conversationId)}
                    scrollRef={scroll} bottomRef={bottom} onLoadHistory={history.loadHistory}
                    onVisibleRead={history.visibleRead} onOpenMessage={openMessage} onSelectProfile={setProfile}
                    onFlagMessage={flag} onToast={setToast} onError={error} onRun={run} onApplyEvent={history.applyEvent}
                    onReply={message => { setReply(message); setEditing(null); }} onEdit={setEditing}
                    onEnterInvitedServer={enterInvitedServer} onNavigateChannel={navigateChannel}
                    pingFor={pingFor} bindModeration={user => moderation.bind(user) as Record<string, unknown>}
                  />
                  <QueuedMessages
                    rows={outbox.rows.filter(row => row.conversationId === conversationId)} sending={outbox.sending}
                    cancel={id => { void outbox.remove(id).catch(error); }} retry={id => { void outbox.retry(id).catch(error); }}
                  />
                  <MessageComposer
                    key={conversationId} me={snapshot.me} conversationId={conversationId} activeChannel={activeChannel}
                    activeDM={activeDM} incomingShare={incomingShare}
                    clearShare={id => { dismissAndroidShare(id); setIncomingShare(v => (v?.id === id ? undefined : v)); }}
                    members={members} membersServer={membersServer} serverId={serverId} blockedUsers={snapshot.blockedUsers}
                    channels={snapshot.channels} users={snapshot.users} room={room} typing={history.typing}
                    sending={sending} ttsSend={ttsSend} setTtsSend={setTtsSend} ttsEnabled={ttsEnabled}
                    setTtsEnabled={setTtsEnabled} error={error} send={retry => send(undefined, retry)}
                    typingChanged={() => {
                      if (socket.current?.connected && Date.now() - lastTyping.current > 2000) {
                        lastTyping.current = Date.now();
                        void ack(socket.current, 'typing', { conversationId, active: true }).catch(() => {});
                      }
                    }}
                  />
                </>
              ) : isDiscord ? (
                <DiscordHome
                  me={snapshot.me} users={snapshot.users} dms={snapshot.dms} blockedUsers={snapshot.blockedUsers || []}
                  online={online} directCalls={snapshot.directCalls} connected={connected}
                  inCall={inCall || voiceBusy || Boolean(direct.call)}
                  onStartDM={user => { void run(() => startDM(user)); }}
                  onStartCall={dmId => { if (socket.current) void run(() => direct.start(socket.current!, dmId)); }}
                  onUnblock={user => { void run(() => toggleUserBlock(user.id, true, refresh)); }}
                  onDiscover={() => setModal('people')} onOpenProfile={setProfile}
                />
              ) : (
                <DirectMessagesHome
                  me={snapshot.me} chats={recentDMs}
                  open={id => { setServerId(null); setConversationId(id); setMobileNav(false); }}
                  discover={() => setModal('people')}
                />
              )}
            </main>

            <MembersSidebar
              serverId={serverId} isDiscord={isDiscord} roster={roster} online={online} onlineCount={onlineCount}
              servers={snapshot.servers} channels={snapshot.channels} voicePresence={snapshot.voicePresence}
              activeVoiceChannelId={room?.channelId} onToggleMembers={toggleMembers} onSelectProfile={setProfile}
              onJoinVoice={channel => { setServerId(channel.serverId); void run(() => joinVoice(channel)); }}
              onJoinServerModal={() => setModal('join')} pingFor={pingFor} bindRoster={moderation.bindRoster}
            />

            <AppMobileOverlays
              android={android} compactWeb={compactWeb} isDiscord={isDiscord} snapshot={snapshot}
              conversationId={conversationId} serverId={serverId} incomingSharePresent={Boolean(incomingShare)}
              room={room} voiceChannel={voiceChannel} musicBot={musicBot} musicBotActions={musicBotActions}
              musicMuted={!musicListening.level} toggleMusicMute={musicListening.toggle}
              muted={muted} deafened={deafened} audioTesting={audioTesting} listenOnly={listenOnly}
              micHelp={micHelp} ownShare={ownShare} sharingBusy={sharingBusy} connected={connected}
              voiceStatus={voiceStatus} voiceBusy={voiceBusy} voiceActive={voiceActive}
              soundboardButton={soundboardButton} modal={modal} membersOpen={membersOpen} mobileNav={mobileNav}
              voicePreview={voicePreview} roster={roster} online={online} unread={unread} voiceMembers={voiceMembers}
              bindRoster={moderation.bindRoster} onOpenMusic={openMusic} onReturnToCall={returnToCall}
              onToggleMute={voiceInput.toggle} onToggleDeafen={toggleDeafen} onToggleShare={toggleShare}
              onOpenShareSetup={() => setShareSetup(true)} onDisconnectVoice={() => { void run(() => media.current!.leave()); }}
              onToggleMobileNav={() => { setMembersOpen(false); setMobileNav(value => !value); }}
              onCloseMobileNav={() => setMobileNav(false)}
              onSelectHome={() => { setServerId(null); setConversationId(null); setMembersOpen(false); setMobileNav(false); }}
              onOpenMembers={() => { setMobileNav(false); setMembersOpen(true); }}
              onCloseMembers={() => { moderation.closeMenu(); setMembersOpen(false); }}
              onOpenSettings={() => { setMobileNav(false); setMembersOpen(false); setModal('settings'); }}
              onSelectProfile={setProfile}
              onVoiceMemberContext={(user, channelId, event) => moderation.bind(user, channelId).onContextMenu(event)}
              onCloseVoicePreview={() => setVoicePreview(null)}
              onJoinOrShowVoicePreview={channel => {
                setVoicePreview(null);
                if (room?.channelId === channel.id) returnToCall();
                else void run(async () => {
                  await joinVoice(channel);
                  if (isDiscord && media.current?.room?.channelId === channel.id) {
                    setCallView(channel.id);
                    if (channel.conversationId) setConversationId(channel.conversationId);
                  }
                });
              }}
            />

            {modal === 'settings' && (
              <Suspense fallback={<div role="status" className="toast">{tr('Please wait…')}</div>}>
                <AccountSettings
                  initial={settingsSection} notice={toastView}
                  close={() => { setModal(null); setSettingsSection(undefined); }}
                  transport={media.current} me={snapshot.me} blockedUsers={snapshot.blockedUsers || []}
                  refresh={refresh} error={error}
                  logout={async () => {
                    const origin = serverUrl() || location.origin;
                    sessionGeneration.current++;
                    setAuthReady(false);
                    draftStore().clear(snapshot.me.id, origin);
                    await signOutStorage(origin, snapshot.me.id).catch(() => {});
                    void media.current?.leave();
                    try { await signOut(); } finally {
                      setSnapshot(null); history.setMessages([]); setModal(null); setConversationId(null); setServerId(null);
                    }
                  }}
                />
              </Suspense>
            )}

            {modal === 'manage' && activeServer && (
              <Suspense fallback={<div role="status" className="toast">{tr('Please wait…')}</div>}>
                <ServerSettings
                  notice={toastView} key={activeServer.id} initial={serverSettings?.section} initialKind={serverSettings?.kind}
                  close={() => setModal(null)}
                  leave={async () => {
                    await request(`/servers/${activeServer.id}/leave`, {});
                    setServerId(null); setConversationId(null); setModal(null); await refresh();
                  }}
                  account={snapshot.me.id} instanceAdmin={snapshot.me.instanceAdmin} server={activeServer}
                  categories={(snapshot.categories || []).filter(c => c.serverId === serverId)}
                  channels={snapshot.channels.filter(c => c.serverId === serverId)}
                  members={roster} refresh={refreshMemberState} error={error}
                />
              </Suspense>
            )}

            {modal && modal !== 'settings' && modal !== 'manage' && (
              <AppActionModal
                modal={modal} snapshot={snapshot} userId={userId!} online={online} search={search} setSearch={setSearch}
                inCall={inCall} connected={connected} directActive={directActive} directReady={direct.ready}
                muted={directActive ? voiceInput.muted : muted} activeMicReason={activeMicReason} deafened={deafened}
                self={self} voiceMode={voiceInput.preferences.mode} stats={stats} setStats={setStats}
                liveMetrics={liveMetrics} voiceStatus={voiceStatus} room={room} ownShare={ownShare}
                transport={media.current} onClose={() => setModal(null)} onError={error} onRun={run} onRefresh={refresh}
                onServerCreated={id => { setServerId(id); setConversationId(null); setModal(null); }}
                onEnterInvitedServer={enterInvitedServer} onStartDM={startDM}
                onOpenVoiceModeration={(user, channelId, event) => moderation.bind(user, channelId).onContextMenu(event)}
              />
            )}

            {voiceInput.warning && (
              <Modal title={tr('Talk while deafened?')} close={voiceInput.cancel}>
                <p>{tr('People in the voice channel can hear you. You will still be unable to hear the call.')}</p>
                <div className="voice-warning-actions">
                  <button className="secondary" autoFocus onClick={voiceInput.cancel}>{tr('Keep microphone muted')}</button>
                  <button className="primary" onClick={voiceInput.confirm}>{tr(voiceInput.preferences.mode === 'push' ? 'Allow next push to talk' : 'Turn on microphone')}</button>
                </div>
              </Modal>
            )}

            {soundboardOpen && soundboardAvailable && room && (
              <Modal title={tr('Soundboard')} wide close={() => setSoundboardOpen(false)}>
                <Soundboard key={room.channelId} socket={socket} channelId={room.channelId} serverId={voiceChannel?.serverId} moderate={canModerateSoundboard} canSpeak={Boolean(connected && self && !self.serverMuted && !deafened)} volume={soundboard.volume} change={soundboard.change} error={error} />
              </Modal>
            )}

            {microphoneHelpOpen && activeMicReason && (
              <Modal title={tr('Microphone help')} close={() => setMicrophoneHelpOpen(false)}>
                <MicrophoneHelp reason={activeMicReason} account={snapshot.me.id} />
              </Modal>
            )}

            {shareSetup && room && (
              <Modal title={tr('Screen sharing')} wide close={() => { if (!sharingBusy) setShareSetup(false); }}>
                {liveMetrics}
                <Suspense fallback={<p role="status">{tr('Please wait…')}</p>}>
                  <ScreenShareSetup
                    still={room.sharePreviews ? shareStill : undefined} setStill={changeShareStill}
                    value={screenPreferences} policy={snapshot.screenPolicy} share={ownShare}
                    sourceName={localScreen?.sourceName}
                    switchSource={media.current?.getCapabilities().switchShareSource ? switchShareSource : undefined}
                    soundSupported={Boolean(media.current?.getCapabilities().sharedAudio)}
                    busy={sharingBusy || !connected}
                    submit={async (next, sound) => {
                      if (sharingBusy || !connected) return;
                      setSharingBusy(true);
                      try {
                        if (ownShare) await media.current!.setShareQuality(next.quality, next.bandwidth);
                        else await media.current!.startShare(next.quality, { includeAudio: sound, bandwidth: next.bandwidth });
                        setScreenPreferences(next); saveScreenPreferences(next); setShareSetup(false);
                      } catch (e) { error(e); } finally { setSharingBusy(false); }
                    }}
                  />
                </Suspense>
              </Modal>
            )}

            {room?.musicAvailable && musicChannel === room.channelId && userId && (
              <Suspense fallback={<div role="status" className="toast">{tr('Loading music…')}</div>}>
                <MusicPanel key={musicChannel} account={userId} channel={musicChannel} name={voiceChannel?.name || tr('Voice channel')} socket={socket.current} listening={musicListening} close={() => setMusicChannel(undefined)} />
              </Suspense>
            )}

            {profile && !profile.deleted && (
              <AppProfileDialog
                profile={profile} me={snapshot.me} isDiscord={isDiscord} online={online.has(profile.id)}
                roster={roster} members={members} activeServer={activeServer} blockedUsers={snapshot.blockedUsers || []}
                directCalls={Boolean(snapshot.directCalls)} connected={connected} inCall={inCall} voiceBusy={voiceBusy}
                hasDirectCall={Boolean(direct.call)} soundboardEnabled={features.soundboard}
                soundboardMutedSenders={soundboard.mutedSenders} toggleSoundboardSender={soundboard.toggleSender}
                ping={pingFor(profile)} onClose={() => setProfile(null)}
                onStartDM={user => { void run(() => startDM(user)); }}
                onQuickMessage={(user, text) => run(() => sendQuickDM(user, text))}
                onStartCall={user => { void run(async () => { const dm = await request('/dms', { userId: user.id }); if (socket.current) await direct.start(socket.current, dm.id); setProfile(null); }); }}
                onToggleBlock={user => { void run(() => toggleUserBlock(user.id, Boolean(snapshot.blockedUsers?.some(u => u.id === user.id)), refresh)); }}
                onOpenProfileActions={(user, anchor) => moderation.openProfileActions(user, anchor)}
              />
            )}

            {messageFinder && conversationId && (
              <Modal title={tr(messageFinder === 'pins' ? 'Pinned messages' : 'Search messages')} wide close={() => setMessageFinder(undefined)}>
                <Suspense fallback={<p role="status">{tr('Please wait…')}</p>}>
                  <MessageFinder
                    conversation={conversationId} server={serverId} initial={messageFinder}
                    channels={new Map(snapshot.channels.filter(c => c.conversationId).map(c => [c.conversationId!, `#${c.name}`]))}
                    canPin={Boolean(activeChannel?.permissions.moderate || (activeDM && !activeDM.blocked))}
                    open={message => openMessage(message.conversationId, message.id)}
                  />
                </Suspense>
              </Modal>
            )}

            {updateNotice.open && !showUiPrompt && !speechPrompt.open && (
              <Modal title={tr('What’s new') + ' · ' + updateNotice.version} close={updateNotice.close}>
                {showUpdateHistory ? <Suspense fallback={<p role="status">{tr('Please wait…')}</p>}><WhatsNew initial={releasePlatform} /></Suspense> : (
                  <>
                    <ul>{updateNotice.notes.map(note => <li key={note}>{tr(note)}</li>)}</ul>
                    <div className="update-notice-actions">
                      <button className="secondary" onClick={() => setShowUpdateHistory(true)}>{tr('View update history')}</button>
                      <button className="secondary" onClick={() => { updateNotice.close(); setSettingsSection('speech'); setModal('settings'); }}>{tr('Choose speech voice')}</button>
                      <button className="primary" onClick={updateNotice.close}>{tr('Continue')}</button>
                    </div>
                  </>
                )}
              </Modal>
            )}

            {speechPrompt.open && !showUiPrompt && <SpeechVoicePrompt close={speechPrompt.close} error={error} />}
            {showUiPrompt && <Suspense fallback={null}><UiModePrompt open={showUiPrompt} /></Suspense>}
            {moderation.menu}
            {window.desktop && <WindowsOverlayBridge streamViewers={ownShare ? streamTools.viewersFor(ownShare.id) : undefined} musicMuted={!musicListening.level} room={userId ? room : null} name={voiceChannel?.name || tr('Voice channel')} language={language} />}
            {toastView}
            {!snapshot.me.guest && <RecoverySetup key={snapshot.me.id} account={snapshot.me.id} username={snapshot.me.username} error={error} />}
          </div>
        </GamesProvider>
      </FeatureContext.Provider>
    </CallContext.Provider>
  );
}
