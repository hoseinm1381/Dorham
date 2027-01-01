import { lazy, Suspense, useEffect, useMemo, useRef, useState, type Dispatch, type FormEvent, type SetStateAction } from 'react';
import { Capacitor } from '@capacitor/core';
import { Activity, AudioLines, X } from 'lucide-react';
import type { Channel, ConversationEvent, PublicUser } from '@dorham/contracts';
import type { MediaTransport } from '@dorham/media';
import { ack } from '../../../packages/media/src/signaling';
import { TemporaryPassword } from './AccountControls';
import { activity, changeActivity } from './activity';
import type { Page } from './ActivityCenter';
import { useAndroidNotifications } from './AndroidNotifications';
import { useAndroidDownloads } from './android-transfer-queue';
import { dismissAndroidShare, request, serverUrl, type AndroidShare } from './api';
import { AppMobileOverlays } from './AppMobileOverlays';
import { AppActionModal } from './AppModals';
import { AppNavigation } from './AppNavigation';
import { IconButton, Modal } from './AppPrimitives';
import { AppProfileDialog, toggleUserBlock } from './AppProfileDialog';
import { AppTopbar } from './AppTopbar';
import { missingBrowserShareAudio, type ModalType, type Snapshot } from './app-types';
import { saveVoiceLevel } from './audio-choices';
import { AuthPage } from './AuthPage';
import { CallContext, CallStrip, ScreenMetrics } from './CallTools';
import { GamesProvider } from './ChessLauncher';
import { ConnectionPing } from './ConnectionPing';
import { reconcileMessagesWithUsers } from './conversation-events';
import { DirectCallBanner, useDirectCall } from './DirectCall';
import { DirectMessagesHome, orderedDirectChats } from './DirectMessagesHome';
import { DiscordHome } from './DiscordHome';
import { FeatureAnnouncements, FeatureContext, useFeatureState } from './Features';
import { t as tr, translatedError, useLanguage } from './i18n';
import { useMemberModeration } from './MemberContextMenu';
import { MembersSidebar } from './MembersSidebar';
import { MessageComposer } from './MessageComposer';
import { sendConversationMessage } from './message-sender';
import { MessageTimeline } from './MessageTimeline';
import { MicrophoneHelp, MicrophoneHelpButton } from './MicrophoneHelp';
import { useMobileLayout } from './MobileExperience';
import { MusicBotRow } from './MusicQuickControls';
import { unlockSounds } from './notifications';
import { storageScope } from './offline-storage';
import { QueuedMessages, useOutbox } from './outbox';
import { RecoverySetup } from './RecoverySetup';
import { screenSummary } from './ScreenShareSettings';
import type { ServerSection } from './ServerSettings';
import { showSoundboard, Soundboard, useSoundboard } from './Soundboard';
import { SpeechVoicePrompt, useSpeechVoicePrompt } from './SpeechVoiceSettings';
import { useTransfers } from './transfers';
import { useUiMigrationPrompt, useUiMode } from './ui-mode';
import { useUpdateNotice } from './update-notice';
import { useAuthSession } from './useAuthSession';
import { useConversationDraftActions } from './useConversationDraft';
import { useConversationHistory } from './useConversationHistory';
import { useDeepLinks } from './useDeepLinks';
import { useRealtimeSession, type MessageNotice } from './useRealtimeSession';
import { Avatar } from './UserAvatar';
import { useVoiceInput } from './VoiceInput';
import { VoiceChannelDetails } from './VoiceChannelDetails';
import { useVoiceSession } from './useVoiceSession';
import { VoiceTransfer } from './VoiceTransfer';
import { useVoiceTts } from './VoiceTts';
import { WindowsOverlayBridge } from './WindowsVoiceOverlay';
import './expansion.css';
import './message-finder.css';
import './social.css';
import './update-075.css';
import './voice-layout.css';

const MusicPanel = lazy(() => import('./MusicPanel').then(m => ({ default: m.MusicPanel })));
const MessageFinder = lazy(() => import('./MessageFinder').then(m => ({ default: m.MessageFinder })));
const AccountSettings = lazy(() => import('./AccountSettings').then(m => ({ default: m.AccountSettings })));
const ServerSettings = lazy(() => import('./ServerSettings').then(m => ({ default: m.ServerSettings })));
const ActivityCenter = lazy(() => import('./ActivityCenter').then(m => ({ default: m.ActivityCenter })));
const GamingVoice = lazy(() => import('./GamingVoice').then(m => ({ default: m.GamingVoice })));
const ScreenShareSetup = lazy(() => import('./ScreenShareSetup').then(m => ({ default: m.ScreenShareSetup })));
const UiModePrompt = lazy(() => import('./UiModePrompt').then(m => ({ default: m.UiModePrompt })));
const WhatsNew = lazy(() => import('./WhatsNew').then(m => ({ default: m.WhatsNew })));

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

  const [serverId, setServerId] = useState<string | null>(null);
  const [conversationId, setConversationId] = useState<string | null>(null);
  const [toast, setToast] = useState('');
  const [messageFinder, setMessageFinder] = useState<'search' | 'pins'>();
  const [incomingShare, setIncomingShare] = useState<AndroidShare>();
  const [sending, setSending] = useState(false);
  const [statusPopoverOpen, setStatusPopoverOpen] = useState(false);
  const [membersOpen, setMembersOpen] = useState(false);
  const [voicePreview, setVoicePreview] = useState<Channel | null>(null);
  const [viewerOpen, setViewerOpen] = useState(false);
  const [chatOpen, setChatOpen] = useState(false);
  const [androidChatOpen, setAndroidChatOpen] = useState<boolean>();
  const [modal, setModal] = useState<ModalType>(null);
  const [settingsSection, setSettingsSection] = useState<'speech' | undefined>();
  const [profile, setProfile] = useState<PublicUser | null>(null);
  const [search, setSearch] = useState('');
  const [mobileNav, setMobileNav] = useState(false);
  const [serverSettings, setServerSettings] = useState<{ section?: ServerSection; kind?: 'text' | 'voice' }>();
  const [center, setCenter] = useState<Page>();
  const [, refreshFlags] = useState(0);
  const [ttsDraft, setTtsDraft] = useState<string>();
  const [ttsEnabled, setTtsEnabled] = useState(true);
  const [routeOpen, setRouteOpen] = useState(false);
  const [audioTesting, setAudioTesting] = useState(false);
  const [messageNotice, setMessageNotice] = useState<MessageNotice | null>(null);
  const [showUpdateHistory, setShowUpdateHistory] = useState(false);
  const [membersCollapsed, setMembersCollapsed] = useState(() => {
    try { return localStorage.getItem('dorham-members-collapsed') === 'true'; } catch { return false; }
  });

  const routedMessage = useRef<{ conversation: string; message: string } | null>(null);
  const current = useRef<string | null>(null);
  const scroll = useRef<HTMLDivElement>(null);
  const bottom = useRef<HTMLDivElement>(null);
  const lastTyping = useRef(0);
  const readObscured = useRef(false);
  const changingDeafen = useRef(false);
  const historyRef = useRef<{
    resumeHistory: (cv: string) => void;
    applyEvent: (event: ConversationEvent) => void;
    setTyping: Dispatch<SetStateAction<Record<string, number>>>;
    setMessages: Dispatch<SetStateAction<import('@dorham/contracts').Message[]>>;
  }>(null);
  const sessionCleanupRef = useRef<() => void>(() => {});

  current.current = conversationId;
  readObscured.current = Boolean(
    modal || profile || membersOpen || center || mobileNav || voicePreview || messageFinder,
  );

  function error(e: unknown) { setToast(translatedError(e)); }
  async function run(fn: () => Promise<unknown>) { try { await fn(); } catch (e) { error(e); } }

  const auth = useAuthSession({
    serverId,
    setServerId,
    setConversationId,
    onError: error,
    onSnapshotUpdated: (_data, users, deleted) => {
      historyRef.current?.setMessages(old => reconcileMessagesWithUsers(old, users, deleted));
      setProfile(old => (old && !deleted.has(old.id) ? users.get(old.id) || old : null));
      realtimeRef.current?.updateRoomUsers(users);
    },
    onSessionCleared: () => {
      sessionCleanupRef.current();
      historyRef.current?.setMessages([]);
      setModal(null);
      setCenter(undefined);
    },
  });

  const {
    snapshot, setSnapshot, snapshotRef, loading, online, setOnline,
    authReady, cachedView, setCachedView, restoringSession,
    members, membersServer, refresh, refreshMemberState, logout,
  } = auth;
  const userId = snapshot?.me.id;
  const phoneRoot = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const viewport = window.visualViewport;
    const root = phoneRoot.current;
    if (!compactWeb || !viewport || !root) return;
    const fit = () => {
      const keyboard = viewport.scale === 1 && innerHeight - viewport.height > 100;
      root.toggleAttribute('data-keyboard', keyboard);
      if (keyboard) root.style.setProperty('--phone-height', viewport.height + 'px');
      else root.style.removeProperty('--phone-height');
    };
    fit();
    viewport.addEventListener('resize', fit);
    return () => {
      viewport.removeEventListener('resize', fit);
      root.removeAttribute('data-keyboard');
      root.style.removeProperty('--phone-height');
    };
  }, [compactWeb, userId]);
  useAndroidNotifications(userId, language);

  const viewerChatOpen = android ? Boolean(conversationId) && (androidChatOpen ?? false) : chatOpen;
  const handleViewerChange = (active: boolean) => {
    setViewerOpen(active);
    if (!active) setAndroidChatOpen(undefined);
  };

  const draftActions = useConversationDraftActions(userId, serverUrl() || location.origin, conversationId);
  const { setReply, setEditing } = draftActions;

  const authors = useMemo(() => {
    const users = new Map(snapshot?.users.map(u => [u.id, u]) || []);
    for (const id of snapshot?.deletedUserIds || []) {
      users.set(id, { id, username: '', displayName: tr('Deleted account'), bio: '', avatar: null, status: 'offline', deleted: true });
    }
    return users;
  }, [snapshot?.users, snapshot?.deletedUserIds]);

  const transfers = useTransfers();
  const downloads = useAndroidDownloads();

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

  // Global sound unlock, audio-test signal, and Ctrl+K / Ctrl+I shortcuts.
  useEffect(() => {
    const unlock = () => unlockSounds();
    const audioTestChanged = (e: Event) => setAudioTesting(Boolean((e as CustomEvent).detail));
    window.addEventListener('pointerdown', unlock);
    window.addEventListener('keydown', unlock);
    window.addEventListener('dorham-audio-test', audioTestChanged);
    return () => {
      window.removeEventListener('pointerdown', unlock);
      window.removeEventListener('keydown', unlock);
      window.removeEventListener('dorham-audio-test', audioTestChanged);
    };
  }, []);

  useEffect(() => {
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
    if (!toast) return;
    const t = setTimeout(() => setToast(''), toast === missingBrowserShareAudio ? 2500 : 7000);
    return () => clearTimeout(t);
  }, [toast]);

  const inputMuted = useRef<() => boolean>(() => true);
  const direct = useDirectCall(error, () => inputMuted.current());
  const directActive = direct.call?.phase === 'active';
  const shareSetupFlagRef = useRef(false);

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
    shareSetup: shareSetupFlagRef.current,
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

  const realtimeRef = useRef<{ updateRoomUsers: (users: Map<string, PublicUser>) => void }>(null);
  realtimeRef.current = {
    updateRoomUsers: users =>
      setRoom(old => (old ? { ...old, members: old.members.map(m => ({ ...m, user: users.get(m.user.id) || m.user })) } : null)),
  };
  sessionCleanupRef.current = () => {
    void media.current?.leave();
    socket.current?.disconnect();
    setRoom(null);
    setScreens({});
  };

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

  const outbox = useOutbox(storageScope(), authReady && !snapshot?.me.mustChangePassword, history.applyEvent, connected);

  const listenOnly = Boolean(micBlock);
  const senderEpoch = room?.members.find(member => member.user.id === userId)?.epoch;
  const speechKey = JSON.stringify([conversationId, room?.channelId, senderEpoch]);
  const ttsSend = ttsDraft === speechKey;
  const setTtsSend = (value: boolean) => setTtsDraft(value ? speechKey : undefined);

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
    () => changingDeafen.current || audioTesting || Boolean(room && listenOnly),
  );
  inputMuted.current = voiceInput.isMuted;
  const muted = voiceInput.muted || audioTesting || listenOnly;

  const activeServer = snapshot?.servers.find(s => s.id === serverId);
  const activeChannel = conversationId ? snapshot?.channels.find(c => c.conversationId === conversationId) : undefined;
  const activeDM = snapshot?.dms.find(d => d.id === conversationId);
  const voiceChannel = snapshot?.channels.find(c => c.id === room?.channelId);
  const activeMicReason = room ? micBlock : direct.micBlock;

  const voice = useVoiceSession({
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
    voiceInputPrepare: voiceInput.prepare,
    voiceInputMuteBeforeDeafen: voiceInput.muteBeforeDeafen,
    changingDeafenRef: changingDeafen,
    setServerId,
    setConversationId,
    setMobileNav,
    setMembersOpen,
    setVoicePreview,
    setAndroidChatOpen,
    setChatOpen,
    run,
    error,
  });
  shareSetupFlagRef.current = voice.shareSetup;

  const [recoveryDoneAccount, setRecoveryDoneAccount] = useState('');
  const releasePlatform = android ? 'Android' : window.desktop ? 'Windows' : 'Web';
  const recoveryPending = Boolean(snapshot && !snapshot.me.guest && recoveryDoneAccount !== snapshot.me.id);
  const features = useFeatureState(socket, userId);
  const onboardingReady = Boolean(authReady && !loading && snapshot && !snapshot.me.mustChangePassword && !recoveryPending);
  const uiPromptActive = Boolean(showUiPrompt && !recoveryPending);
  const speechPrompt = useSpeechVoicePrompt(
    Boolean(onboardingReady && !snapshot?.me.guest && !uiPromptActive),
    userId,
    features.speechVoices,
  );
  const speechPending = Boolean(snapshot && !snapshot.me.guest && (!features.featuresReady || speechPrompt.open));
  const updateNotice = useUpdateNotice(
    Boolean(onboardingReady && !uiPromptActive && !speechPending),
    releasePlatform,
  );
  const selfDeafenedByServer = Boolean(room?.members.find(member => member.user.id === userId)?.serverDeafened);
  const soundboard = useSoundboard(socket, room, userId, deafened || audioTesting || !features.soundboard || selfDeafenedByServer);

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
    streamAudio: voice.memberStreamAudio,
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

  useVoiceTts(socket, room, deafened || audioTesting || selfDeafenedByServer, ttsEnabled, authReady ? userId : undefined, setToast);

  function selectConversation(nextConversationId: string | null) {
    setConversationId(nextConversationId);
    if (document.visibilityState === 'visible') {
      setMessageNotice(old => (old?.conversationId === nextConversationId ? null : old));
    }
  }

  async function enterInvitedServer(result: { id: string; channelId?: string | null }, enterVoice = false) {
    const data = await request<Snapshot>('/bootstrap');
    setSnapshot(data);
    const channels = data.channels.filter(channel => channel.serverId === result.id);
    const target = channels.find(channel => channel.id === result.channelId) || channels.find(channel => channel.kind === 'text');
    setServerId(result.id);
    selectConversation(target?.conversationId || channels.find(channel => channel.kind === 'text')?.conversationId || null);
    setMobileNav(false);
    voice.setInvitedVoice(target?.kind === 'voice' ? target : null);
    if (enterVoice && target?.kind === 'voice') await run(() => voice.joinVoice(target));
  }

  async function navigateChannel(target: { serverId: string; channelId: string }) {
    const channel = await request(`/channels/${encodeURIComponent(target.channelId)}`);
    if (channel.server_id !== target.serverId) throw new Error('This channel link is invalid.');
    await refresh();
    setServerId(target.serverId);
    selectConversation(channel.conversation_id || null);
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
    selectConversation(conversation);
    setMobileNav(false);
  }

  useDeepLinks({
    android,
    authReady,
    userId,
    refresh,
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

  useEffect(() => {
    if (!android) return;
    const back = (event: Event) => {
      if (event.defaultPrevented) return;
      if (voice.microphoneHelpOpen || moderation.menuOpen || membersOpen || voicePreview || mobileNav || modal || profile || voice.soundboardOpen) {
        event.preventDefault();
        if (voice.microphoneHelpOpen) voice.closeMicrophoneHelp();
        else if (moderation.menuOpen) moderation.closeMenu();
        else if (voice.soundboardOpen) voice.setSoundboardOpen(false);
        else if (membersOpen) setMembersOpen(false);
        else if (voicePreview) setVoicePreview(null);
        else if (profile) setProfile(null);
        else if (modal) setModal(null);
        else setMobileNav(false);
      }
    };
    window.addEventListener('dorham-back', back);
    return () => window.removeEventListener('dorham-back', back);
  }, [android, voice.microphoneHelpOpen, moderation.menuOpen, membersOpen, voicePreview, mobileNav, modal, profile, voice.soundboardOpen]);

  async function startDM(user: PublicUser) {
    const result = await request('/dms', { userId: user.id });
    await refresh();
    setServerId(null);
    selectConversation(result.id);
    setProfile(null);
    setModal(null);
    setMobileNav(false);
  }

  async function sendQuickDM(user: PublicUser, text: string) {
    const result = await request('/dms', { userId: user.id });
    await request('/messages', { conversationId: result.id, requestId: crypto.randomUUID(), content: text, attachmentIds: [] });
    await refresh();
    setServerId(null);
    selectConversation(result.id);
    setProfile(null);
    setMobileNav(false);
  }

  async function send(e?: Pick<FormEvent, 'preventDefault'>, retry = false) {
    e?.preventDefault();
    if (!conversationId || !snapshot || sending) return;
    await sendConversationMessage({
      conversationId,
      snapshot,
      snapshotRef,
      activeChannel,
      room,
      senderEpoch,
      ttsSend,
      retry,
      draftActions,
      outbox,
      socket: socket.current,
      currentConversation: () => current.current,
      onSendingChange: setSending,
      onApplyEvent: history.applyEvent,
      onHistoryJump: () => history.setHistoryJump(n => n + 1),
      onError: error,
    });
  }

  if (loading) return <div className="loading"><img src="./icon.svg" alt="" /><span>{tr('Finding your people…')}</span></div>;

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

  const conversationServer = snapshot.channels.find(channel => channel.conversationId === conversationId)?.serverId || '';
  const onlineCount = serverId ? members.filter(member => online.has(member.user.id)).length : online.size;
  const voiceStatusLabel = tr(listenOnly && realtime.healthy ? 'Listening only' : voiceStatus || 'Connecting media…');
  const micHelp = room && micBlock ? <MicrophoneHelpButton open={voice.openMicrophoneHelp} /> : null;
  const canModerateSoundboard = Boolean(voiceChannel?.permissions.moderate);
  const soundboardAvailable = features.soundboard && showSoundboard(features.catalog, voiceChannel?.serverId, canModerateSoundboard, features.grants.soundboardPlus !== undefined);
  const soundboardButton = soundboardAvailable && (
    <button type="button" className="icon-button soundboard-button" title={tr('Soundboard')} aria-label={tr('Soundboard')} aria-haspopup="dialog" onClick={() => voice.setSoundboardOpen(true)}>
      <AudioLines size={17} />
    </button>
  );
  const shareLabel = tr(voice.ownShare ? 'Stop sharing' : 'Share screen');

  function toggleMembers() {
    if ((android && compact) || matchMedia('(max-width:1200px)').matches) { setMembersOpen(value => !value); return; }
    const next = !membersCollapsed;
    setMembersCollapsed(next);
    try { localStorage.setItem('dorham-members-collapsed', String(next)); } catch { /* session preference */ }
  }
  function selectTextChannel(channel: Channel) {
    voice.setCallView(null);
    selectConversation(channel.conversationId);
    setMobileNav(false);
    if (viewerOpen) setChatOpen(true);
  }
  const closeViewerChat = () => { if (android) setAndroidChatOpen(false); else setChatOpen(false); };

  const pingFor = (user: PublicUser) => <ConnectionPing name={user.displayName} userId={user.id} online={online.has(user.id)} />;
  const voiceStarts = new Map(snapshot.voicePresence?.map(({ channelId, startedAt }) => [channelId, startedAt]));
  if (room) voiceStarts.set(room.channelId, room.startedAt);
  const voiceMembers = (channelId: string) =>
    (room?.channelId === channelId ? room.members : snapshot.voicePresence?.find(v => v.channelId === channelId)?.members) || [];
  const voiceCount = (channelId: string) => voiceMembers(channelId).filter(member => member.user.kind !== 'music').length;
  const voiceActive = connected && snapshot.channels.some(channel => channel.kind === 'voice' && channel.serverId === serverId && voiceCount(channel.id) > 0);

  const renderVoiceChannelDetails = (channel: Channel) => (
    <VoiceChannelDetails
      channel={channel}
      members={voiceMembers(channel.id)}
      room={room}
      voicePresence={snapshot.voicePresence}
      connected={connected}
      userId={userId!}
      voiceBusy={voice.voiceBusy}
      android={android}
      musicBot={voice.musicBot}
      musicMuted={!voice.musicListening.level}
      removingMusic={voice.removingMusic}
      toggleMusicMute={voice.musicListening.toggle}
      removeMusic={voice.removeMusic}
      openMusic={voice.openMusic}
      bindMember={(user, channelId) => moderation.bind(user, channelId) as Record<string, unknown>}
      onSelectProfile={setProfile}
      onPreviewVoice={setVoicePreview}
      onJoinVoice={ch => { void run(() => voice.joinVoice(ch)); }}
      onWatchStream={voice.watchFromChannel}
    />
  );

  const accountProfile = (
    <button {...moderation.bind(snapshot.me)} className="account-info" onClick={() => (isDiscord ? setStatusPopoverOpen(v => !v) : setModal('settings'))}>
      <Avatar user={snapshot.me} online small />
      <span><strong>{snapshot.me.displayName}</strong><small>{tr(snapshot.me.status)}</small></span>
    </button>
  );
  const liveMetrics = voice.ownShare && (
    <ScreenMetrics stats={stats} requested={screenSummary(voice.screenPreferences, snapshot.screenPolicy, voice.ownShare)} sound={Boolean(voice.ownShare.includeAudio && localScreen?.audioScope !== 'none')} still={Boolean(room?.sharePreviews && voice.shareStill)} />
  );
  const transfersBusy = sending || outbox.rows.some(row => !row.state) || transfers.some(row => row.state === 'active') || downloads.some(job => ['waiting', 'downloading'].includes(job.state));
  const layoutClass = android
    ? (mobileLayout === 'landscape' ? 'android-mobile android-landscape' : 'android-mobile')
    : compactWeb ? (mobileLayout === 'landscape' ? 'phone-web phone-web-landscape' : 'phone-web') : '';

  return (
    <CallContext.Provider
      value={!inCall ? null : {
        title: voiceChannel?.name || direct.call?.peerName || tr('Voice channel'),
        muted: directActive ? voiceInput.muted : muted,
        deafened,
        sharing: Boolean(voice.ownShare),
        disabled: audioTesting || Boolean(activeMicReason) || Boolean(room && listenOnly),
        mute: voiceInput.toggle,
        deafen: voice.toggleDeafen,
        inspect: () => setModal('diagnostics'),
        back: () => { if (directActive) { setServerId(null); selectConversation(direct.call!.conversationId); } else voice.returnToCall(); },
        leave: () => { void run(() => (directActive && socket.current ? direct.finish(socket.current, direct.call!.id) : media.current!.leave())); },
      }}
    >
      <FeatureContext.Provider value={features}>
        <GamesProvider gameAudioSilenced={deafened || audioTesting || Boolean(self?.serverDeafened)} me={snapshot.me} room={room} serverId={voiceChannel?.serverId || null} socket={socket.current}>
          <div
            ref={phoneRoot}
            className={`app ${isDiscord ? 'discord-ui' : 'legacy-ui'} ${layoutClass} ${mobileNav ? 'nav-open' : ''} ${membersCollapsed ? 'members-collapsed' : ''}`}
            data-onboarding={recoveryPending || (!snapshot.me.guest && !features.featuresReady) ? 'pending' : 'ready'}
          >
            <AppNavigation
              snapshot={snapshot} isDiscord={isDiscord} android={android} compact={compact} compactWeb={compactWeb}
              mobileNav={mobileNav} connected={connected} healthy={realtime.healthy} serverId={serverId} conversationId={conversationId}
              activeServer={activeServer} recentDMs={recentDMs} online={online} room={room} voiceChannel={voiceChannel}
              voiceBusy={voice.voiceBusy} voiceStarts={voiceStarts} voiceStatusLabel={voiceStatusLabel} micBlock={micBlock}
              micHelp={micHelp} ownShare={voice.ownShare} shareLabel={shareLabel} sharingBusy={voice.sharingBusy}
              screenPreferences={voice.screenPreferences} soundboardButton={soundboardButton} statusPopoverOpen={statusPopoverOpen}
              setStatusPopoverOpen={setStatusPopoverOpen} routeOpen={routeOpen} setRouteOpen={setRouteOpen}
              routeBusy={transfersBusy} inCall={inCall || Boolean(direct.call) || voice.voiceBusy} stats={stats}
              muted={muted} deafened={deafened} audioTesting={audioTesting} listenOnly={listenOnly}
              voiceMode={voiceInput.preferences.mode} voiceLocked={voiceInput.locked} accountProfile={accountProfile}
              unread={unread} voiceCount={voiceCount} renderVoiceChannelDetails={renderVoiceChannelDetails}
              dropChannelProps={channel => moderation.drop(channel) as Record<string, unknown>}
              onSelectHome={() => { setServerId(null); selectConversation(null); setMobileNav(false); }}
              onSelectServer={id => { setServerId(id); selectConversation(snapshot.channels.find(c => c.serverId === id && c.kind === 'text')?.conversationId || null); }}
              onSelectFriends={() => { selectConversation(null); setMobileNav(false); }}
              onSelectDM={id => { selectConversation(id); setMobileNav(false); }}
              onSelectTextChannel={selectTextChannel} onSelectVoiceChannel={voice.selectVoiceChannel}
              onOpenVoiceChat={voice.openVoiceChat} onOpenModal={setModal} onOpenServerSettings={openServerSettings}
              onRefresh={refresh} onError={error}
              onDisconnectVoice={() => { void run(() => media.current!.leave()); }}
              onReturnToCall={voice.returnToCall} onToggleShare={voice.toggleShare} onOpenShareSetup={() => voice.setShareSetup(true)}
              onOpenMusic={voice.openMusic} onToggleMute={voiceInput.toggle} onToggleDeafen={voice.toggleDeafen}
            />

            <main className={`main ${voice.callOpen ? (isDiscord ? 'dedicated-call-view call-tiles-view' : 'dedicated-call-view') : ''} ${voice.callOpen && viewerChatOpen ? 'dedicated-call-chat' : ''} ${viewerOpen ? 'stream-viewer-active' : ''} ${viewerOpen && viewerChatOpen ? 'chat-drawer-open' : ''}`}>
              <AppTopbar
                compactWeb={compactWeb}
                snapshot={snapshot} isDiscord={isDiscord} compact={compact} mobileNav={mobileNav} voiceActive={voiceActive}
                conversationId={conversationId} activeChannel={activeChannel} activeDM={activeDM} connected={realtime.healthy}
                online={online} inCall={inCall || Boolean(direct.call) || voice.voiceBusy} transfersBusy={transfersBusy}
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
                    failedMessages={outbox.rows.filter(row => row.state === 'failed')}
                    dismissMessage={id => { void outbox.remove(id).catch(error); }}
                    settings={() => { setCenter(undefined); setModal('settings'); }}
                    diagnostics={() => { setCenter(undefined); setModal('diagnostics'); }}
                    person={user => { setCenter(undefined); setProfile(user); }}
                    enter={server => {
                      setCenter(undefined); setServerId(server.id);
                      selectConversation(snapshot.channels.find(c => c.serverId === server.id && c.kind === 'text')?.conversationId || null);
                      setMobileNav(false); voice.setCallView(null);
                    }}
                    open={(id, message) => {
                      setCenter(undefined); setMobileNav(false); voice.setCallView(null);
                      if (viewerOpen) { setChatOpen(true); setAndroidChatOpen(true); }
                      if (message) { if (activity(storageScope()).flagged[id] === message) flag(id); openMessage(id, message); }
                      else { setServerId(snapshot.channels.find(c => c.conversationId === id)?.serverId || null); selectConversation(id); }
                    }}
                  />
                </Suspense>
              )}

              <FeatureAnnouncements />
              <VoiceTransfer
                socket={socket} connected={connected} inCall={Boolean(room || direct.call)} busy={voice.voiceBusy || audioTesting}
                move={target => {
                  const channel = snapshot.channels.find(item => item.id === target.channelId);
                  if (channel) void run(() => voice.joinVoice(channel, target));
                  else void run(async () => { await refresh(); setToast('The call changed on your other device. Try again.'); });
                }}
              />
              {(compactWeb && room && !viewerOpen) || (directActive && direct.ready && !direct.reconnecting && !direct.audioBlocked && !direct.micBlock)
                ? <CallStrip />
                : <DirectCallBanner direct={direct} socket={socket.current} muted={voiceInput.muted} toggle={voiceInput.toggle} run={run} microphoneHelp={voice.openMicrophoneHelp} />}

              {activeDM?.blocked && <p className="blocked-chat-note" role="status">{tr('Direct messaging is blocked between these accounts. Existing history is kept.')}</p>}

              {voice.invitedVoice && serverId === voice.invitedVoice.serverId && room?.channelId !== voice.invitedVoice.id && snapshot.channels.some(channel => channel.id === voice.invitedVoice!.id) && (
                <div className="invite-voice-landing" role="status">
                  <span>{tr('Invited to {name}', { name: voice.invitedVoice.name })}</span>
                  <button className="primary" disabled={voice.voiceBusy || !connected} onClick={() => { void run(async () => { await voice.joinVoice(voice.invitedVoice!); voice.setInvitedVoice(null); }); }}>{tr('Join voice')}</button>
                  <IconButton title={tr('Dismiss notification')} onClick={() => voice.setInvitedVoice(null)}><X /></IconButton>
                </div>
              )}

              {messageNotice && (
                <div className="message-notice" role="status">
                  <button onClick={() => { setServerId(messageNotice.serverId || null); selectConversation(messageNotice.conversationId); setMessageNotice(null); setMobileNav(false); }}>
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
                    key={room.channelId} returnSignal={voice.returnSignal} callOpen={voice.callOpen} tiled={isDiscord}
                    toggleCall={() => (voice.callOpen ? voice.setCallView(null) : voice.returnToCall())}
                    watchUser={voice.watchRequest?.channelId === room.channelId ? voice.watchRequest.userId : undefined}
                    clearWatch={() => voice.setWatchRequest(undefined)}
                    chatUnread={unread(voiceChannel?.conversationId || null)}
                    streamAudio={voice.streamAudio} changeStreamAudio={voice.changeStreamAudio}
                    mobilePlayer={android || compactWeb} room={room} userId={userId!}
                    name={voiceChannel?.name || tr('Voice channel')} transport={media.current}
                    navigation={serverId} screens={screens} localScreen={localScreen} previewOwn={voice.previewOwn}
                    toggleOwn={voice.toggleOwnPreview} error={error} viewer={handleViewerChange} watching={voice.setWatchingShares}
                    streamTools={voice.streamTools} sharePreviews={voice.sharePreviews} chatOpen={viewerChatOpen}
                    closeChat={closeViewerChat} chatAvailable={Boolean(voiceChannel?.conversationId || conversationId)}
                    toggleChat={voiceChannel?.conversationId ? () => voice.toggleVoiceChat(viewerChatOpen) : () => (android ? setAndroidChatOpen(!viewerChatOpen) : setChatOpen(!viewerChatOpen))}
                    participants={() => setMembersOpen(true)}
                    musicRow={voice.musicBot ? <MusicBotRow {...voice.musicBotActions} title={voice.musicBot.trackTitle} active={voice.musicBot.playbackStatus === 'playing'} muted={!voice.musicListening.level} toggle={voice.musicListening.toggle} open={voice.openMusic} /> : undefined}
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
                    compactWeb={compactWeb}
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
                  inCall={inCall || voice.voiceBusy || Boolean(direct.call)}
                  onStartDM={user => { void run(() => startDM(user)); }}
                  onStartCall={dmId => { if (socket.current) void run(() => direct.start(socket.current!, dmId)); }}
                  onUnblock={user => { void run(() => toggleUserBlock(user.id, true, refresh)); }}
                  onDiscover={() => setModal('people')} onOpenProfile={setProfile}
                />
              ) : (
                <DirectMessagesHome
                  me={snapshot.me} chats={recentDMs}
                  open={id => { setServerId(null); selectConversation(id); setMobileNav(false); }}
                  discover={() => setModal('people')}
                />
              )}
            </main>

            <MembersSidebar
              serverId={serverId} isDiscord={isDiscord} roster={members} online={online} onlineCount={onlineCount}
              servers={snapshot.servers} channels={snapshot.channels} voicePresence={snapshot.voicePresence}
              activeVoiceChannelId={room?.channelId} onToggleMembers={toggleMembers} onSelectProfile={setProfile}
              onJoinVoice={channel => { setServerId(channel.serverId); void run(() => voice.joinVoice(channel)); }}
              onJoinServerModal={() => setModal('join')} pingFor={pingFor} bindRoster={moderation.bindRoster}
            />

            <AppMobileOverlays
              android={android} compactWeb={compactWeb} isDiscord={isDiscord} snapshot={snapshot}
              conversationId={conversationId} serverId={serverId} incomingSharePresent={Boolean(incomingShare)}
              room={room} voiceChannel={voiceChannel} musicBot={voice.musicBot} musicBotActions={voice.musicBotActions}
              musicMuted={!voice.musicListening.level} toggleMusicMute={voice.musicListening.toggle}
              muted={muted} deafened={deafened} audioTesting={audioTesting} listenOnly={listenOnly}
              micHelp={micHelp} ownShare={voice.ownShare} sharingBusy={voice.sharingBusy} connected={connected}
              voiceStatus={voiceStatus} voiceBusy={voice.voiceBusy} voiceActive={voiceActive}
              soundboardButton={soundboardButton} modal={modal} membersOpen={membersOpen} mobileNav={mobileNav}
              voicePreview={voicePreview} roster={members} online={online} unread={unread} voiceMembers={voiceMembers}
              bindRoster={moderation.bindRoster} onOpenMusic={voice.openMusic} onReturnToCall={voice.returnToCall}
              onToggleMute={voiceInput.toggle} onToggleDeafen={voice.toggleDeafen} onToggleShare={voice.toggleShare}
              onOpenShareSetup={() => voice.setShareSetup(true)} onDisconnectVoice={() => { void run(() => media.current!.leave()); }}
              onToggleMobileNav={() => { setMembersOpen(false); setMobileNav(value => !value); }}
              onCloseMobileNav={() => setMobileNav(false)}
              onSelectHome={() => { setServerId(null); selectConversation(null); setMembersOpen(false); setMobileNav(compactWeb && snapshot.dms.length > 0); }}
              onOpenMembers={() => { setMobileNav(false); setMembersOpen(true); }}
              onCloseMembers={() => { moderation.closeMenu(); setMembersOpen(false); }}
              onOpenSettings={() => { setMobileNav(false); setMembersOpen(false); setModal('settings'); }}
              onSelectProfile={setProfile}
              onVoiceMemberContext={(user, channelId, event) => moderation.bind(user, channelId).onContextMenu(event)}
              onCloseVoicePreview={() => setVoicePreview(null)}
              onJoinOrShowVoicePreview={channel => {
                setVoicePreview(null);
                if (room?.channelId === channel.id) voice.returnToCall();
                else void run(async () => {
                  await voice.joinVoice(channel);
                  if (isDiscord && media.current?.room?.channelId === channel.id) {
                    voice.setCallView(channel.id);
                    if (channel.conversationId) selectConversation(channel.conversationId);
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
                  logout={() => logout(() => { void media.current?.leave(); })}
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
                    setServerId(null); selectConversation(null); setModal(null); await refresh();
                  }}
                  account={snapshot.me.id} instanceAdmin={snapshot.me.instanceAdmin} server={activeServer}
                  categories={(snapshot.categories || []).filter(c => c.serverId === serverId)}
                  channels={snapshot.channels.filter(c => c.serverId === serverId)}
                  members={members} refresh={refreshMemberState} error={error}
                />
              </Suspense>
            )}

            {modal && modal !== 'settings' && modal !== 'manage' && (
              <AppActionModal
                modal={modal} snapshot={snapshot} userId={userId!} online={online} search={search} setSearch={setSearch}
                inCall={inCall} connected={connected} directActive={directActive} directReady={direct.ready}
                muted={directActive ? voiceInput.muted : muted} activeMicReason={activeMicReason} deafened={deafened}
                self={self} voiceMode={voiceInput.preferences.mode} stats={stats} setStats={setStats}
                liveMetrics={liveMetrics} voiceStatus={voiceStatus} room={room} ownShare={voice.ownShare}
                transport={media.current} onClose={() => setModal(null)} onError={error} onRun={run} onRefresh={refresh}
                onServerCreated={id => { setServerId(id); selectConversation(null); setModal(null); }}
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

            {voice.soundboardOpen && soundboardAvailable && room && (
              <Modal title={tr('Soundboard')} wide close={() => voice.setSoundboardOpen(false)}>
                <Soundboard key={room.channelId} socket={socket} channelId={room.channelId} serverId={voiceChannel?.serverId} moderate={canModerateSoundboard} canSpeak={Boolean(connected && self && !self.serverMuted && !deafened)} volume={soundboard.volume} change={soundboard.change} error={error} />
              </Modal>
            )}

            {voice.microphoneHelpOpen && activeMicReason && (
              <Modal title={tr('Microphone help')} close={voice.closeMicrophoneHelp}>
                <MicrophoneHelp reason={activeMicReason} account={snapshot.me.id} />
              </Modal>
            )}

            {voice.shareSetup && room && (
              <Modal title={tr('Screen sharing')} wide close={() => { if (!voice.sharingBusy) voice.setShareSetup(false); }}>
                {liveMetrics}
                <Suspense fallback={<p role="status">{tr('Please wait…')}</p>}>
                  <ScreenShareSetup
                    still={room.sharePreviews ? voice.shareStill : undefined} setStill={voice.changeShareStill}
                    value={voice.screenPreferences} policy={snapshot.screenPolicy} share={voice.ownShare}
                    sourceName={localScreen?.sourceName}
                    switchSource={media.current?.getCapabilities().switchShareSource ? voice.switchShareSource : undefined}
                    soundSupported={Boolean(media.current?.getCapabilities().sharedAudio)}
                    busy={voice.sharingBusy || !connected}
                    submit={voice.submitShareSetup}
                  />
                </Suspense>
              </Modal>
            )}

            {voice.musicOpen && room && userId && (
              <Suspense fallback={<div role="status" className="toast">{tr('Loading music…')}</div>}>
                <MusicPanel key={room.channelId} account={userId} channel={room.channelId} name={voiceChannel?.name || tr('Voice channel')} socket={socket.current} listening={voice.musicListening} close={voice.closeMusic} />
              </Suspense>
            )}

            {profile && !profile.deleted && (
              <AppProfileDialog
                profile={profile} me={snapshot.me} isDiscord={isDiscord} online={online.has(profile.id)}
                roster={members} members={members} activeServer={activeServer} blockedUsers={snapshot.blockedUsers || []}
                directCalls={Boolean(snapshot.directCalls)} connected={connected} inCall={inCall} voiceBusy={voice.voiceBusy}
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

            {updateNotice.open && !recoveryPending && !uiPromptActive && !speechPrompt.open && (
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

            {speechPrompt.open && !recoveryPending && !uiPromptActive && <SpeechVoicePrompt close={speechPrompt.close} error={error} />}
            {uiPromptActive && <Suspense fallback={null}><UiModePrompt open={uiPromptActive} /></Suspense>}
            {moderation.menu}
            {window.desktop && <WindowsOverlayBridge streamViewers={voice.ownShare ? voice.streamTools.viewersFor(voice.ownShare.id) : undefined} musicMuted={!voice.musicListening.level} room={userId ? room : null} name={voiceChannel?.name || tr('Voice channel')} language={language} />}
            {toastView}
            {!snapshot.me.guest && (
              <RecoverySetup
                key={snapshot.me.id}
                account={snapshot.me.id}
                username={snapshot.me.username}
                error={error}
                onDone={() => setRecoveryDoneAccount(snapshot.me.id)}
              />
            )}
          </div>
        </GamesProvider>
      </FeatureContext.Provider>
    </CallContext.Provider>
  );
}
