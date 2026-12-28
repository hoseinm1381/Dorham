import { useEffect, useId, useMemo, useRef, useState, type MouseEvent, type ReactNode } from 'react';
import { Capacitor } from '@capacitor/core';
import {
  ChevronDown,
  LayoutGrid,
  Maximize,
  MessageCircle,
  Minimize,
  MonitorUp,
  Phone,
  Radio,
  Users,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react';
import type { PublicUser, Share, VoiceRoom } from '@dorham/contracts';
import type { MediaTransport, RemoteScreen } from '@dorham/media';
import { CallParticipants, CallPerson } from './CallParticipants';
import { useCallTileGrid } from './call-tile-layout';
import { formatNumber, t } from './i18n';
import { ParticipantList } from './MobileExperience';
import { StreamAudience, type useStreamAudience } from './StreamAudience';
import { StreamView } from './StreamView';
import './android-stream.css';
import './gaming.css';
import './stream-stage.css';

type Props = {
  mobilePlayer?: boolean;
  room: VoiceRoom;
  userId: string;
  name: string;
  transport: MediaTransport | null;
  navigation: string | null;
  screens: Record<string, RemoteScreen>;
  localScreen: RemoteScreen | null;
  previewOwn: boolean;
  toggleOwn: () => void;
  error: (e: unknown) => void;
  viewer: (active: boolean) => void;
  watching: (ids: string[]) => void;
  streamTools: ReturnType<typeof useStreamAudience>;
  sharePreviews: Record<string, string>;
  callOpen: boolean;
  tiled: boolean;
  toggleCall: () => void;
  returnSignal: number;
  watchUser?: string;
  clearWatch: () => void;
  chatUnread: boolean;
  streamAudio: Record<string, { level: number; muted: boolean }>;
  changeStreamAudio: (id: string, level: number, muted: boolean) => void;
  musicRow?: ReactNode;
  chatOpen: boolean;
  chatAvailable?: boolean;
  toggleChat: () => void;
  closeChat: () => void;
  participants?: () => void;
  memberActions?: (user: PublicUser, event: MouseEvent<HTMLElement>) => void;
};

function shareAudioLabel(screen: RemoteScreen) {
  if (screen.audioScope === 'application') return t('Selected application sound');
  if (screen.audioScope !== 'system') return t('Video only');
  if (screen.native) return t('Phone sound, excluding Dorham');
  return t(screen.includesDorhamAudio === false ? 'Computer sound, excluding Dorham' : 'Computer sound, may include Dorham voices and notifications');
}

export function GamingVoice(p: Props) {
  const android = Capacitor.getPlatform() === 'android';
  const [selected, setSelected] = useState<string[]>([]), [previewClosedLease, setPreviewClosedLease] = useState<string | null>(null);
  const previewClosed = Boolean(p.localScreen?.leaseId && previewClosedLease === p.localScreen.leaseId);
  const setPreviewClosed = (closed: boolean) => setPreviewClosedLease(closed && p.localScreen?.leaseId ? p.localScreen.leaseId : null);
  const [layout, setLayout] = useState<'grid' | 'focus'>('grid'), [focusId, setFocusId] = useState<string>(), [focusedUser, setFocusedUser] = useState<string>();
  const [showMembers, setShowMembers] = useState(true), [replaceWith, setReplaceWith] = useState<string>();
  const [selectionBusy, setSelectionBusy] = useState(false);
  const updatingSelection = useRef(false), navigationRef = useRef(p.navigation), returnRef = useRef(p.returnSignal);
  const [streamListOpen, setStreamListOpen] = useState(false), [callControlsOpen, setCallControlsOpen] = useState(false);
  const shareListId = useId();
  const [miniId, setMiniId] = useState<string>(), [pointerBusy, setPointerBusy] = useState(false);
  const selectedRef = useRef(selected); selectedRef.current = selected;
  const own = p.room.shares.find(s => s.userId === p.userId), previewSelected = p.previewOwn && !previewClosed, showOwn = previewSelected && Boolean(own && p.localScreen);
  const effectiveMiniId = miniId && selected.includes(miniId) ? miniId : undefined;
  const mini = selected.length === 1 && selected[0] === effectiveMiniId && !showOwn;
  const active = (selected.length > 0 || showOwn) && !mini;
  const focusedStream = selected.includes(focusId || '') ? focusId : selected[0];
  const primaryStream = showOwn && (focusId === own?.id || !focusedStream) ? own?.id : focusedStream;
  const watchingIds = useMemo(
    () => selected.filter(id => Boolean(p.screens[id]) && p.room.shares.some(share => share.id === id)),
    [selected, p.screens, p.room.shares],
  );
  const watchingKey = watchingIds.join('\n');
  useEffect(() => {
    p.watching(watchingKey ? watchingKey.split('\n') : []);
    return () => p.watching([]);
  }, [p.watching, watchingKey]);
  async function stopWatching(id: string) {
    const share = p.room.shares.find(s => s.id === id);
    if (share) await p.transport?.subscribe(share, false);
    setMiniId(old => old === id ? undefined : old);
    setSelected(old => old.filter(x => x !== id));
  }
  async function updateSelection(update: () => Promise<void>) {
    if (updatingSelection.current) return;
    updatingSelection.current = true;
    setSelectionBusy(true);
    try { await update(); }
    catch (cause) { p.error(cause); }
    finally { updatingSelection.current = false; setSelectionBusy(false); }
  }
  async function closeViewer() {
    setPreviewClosed(true);
    setStreamListOpen(false);
    setCallControlsOpen(false);
    setReplaceWith(undefined);
    await updateSelection(async () => { for (const id of selectedRef.current) await stopWatching(id); });
  }
  const closeRef = useRef(closeViewer); closeRef.current = closeViewer;
  useEffect(() => {
    if (returnRef.current !== p.returnSignal) {
      returnRef.current = p.returnSignal;
      navigationRef.current = p.navigation;
      setMiniId(undefined);
      return;
    }
    if (navigationRef.current === p.navigation || selectionBusy) return;
    navigationRef.current = p.navigation;
    setPreviewClosed(true);
    setStreamListOpen(false);
    setReplaceWith(undefined);
    if (!focusedStream) return;
    setMiniId(focusedStream);
    void updateSelection(async () => { for (const id of selectedRef.current) if (id !== focusedStream) await stopWatching(id); });
  }, [p.navigation, p.returnSignal, selectionBusy, focusedStream]);
  useEffect(() => {
    p.viewer(active);
    return () => p.viewer(false);
  }, [active]);
  useEffect(() => {
    if (!android || !active) return;
    const back = (event: Event) => {
      if (event.defaultPrevented || document.querySelector('dialog[open],.android-stream-expanded,.member-context-menu,.nav-open')) return;
      event.preventDefault();
      if (streamListOpen) setStreamListOpen(false);
      else void closeRef.current().catch(p.error);
    };
    window.addEventListener('dorham-back', back, true);
    return () => window.removeEventListener('dorham-back', back, true);
  }, [android, active, streamListOpen, p.error]);
  useEffect(() => {
    setSelected(old => {
      const next = old.filter(id => p.room.shares.some(s => s.id === id));
      return next.length === old.length ? old : next;
    });
  }, [p.room.shares]);
  function watch(share: Share, mode: 'only' | 'add', replace?: string) {
    const current = selectedRef.current;
    if (updatingSelection.current || !p.transport) return;
    if (mode === 'add' && current.length >= 3 && !replace) {
      setReplaceWith(share.id);
      setStreamListOpen(true);
      setControlsVisible(true);
      return;
    }
    void updateSelection(async () => {
      const transport = p.transport!;
      const newSubscription = !current.includes(share.id);
      const removals = mode === 'only' ? current.filter(id => id !== share.id) : replace ? [replace] : [];
      try {
        if (newSubscription) await transport.subscribe(share, true);
        for (const id of removals) await stopWatching(id);
      }
      catch (cause) {
        if (newSubscription) await transport.subscribe(share, false).catch(() => {});
        throw cause;
      }
      setSelected(old => old.includes(share.id) ? old : [...old, share.id]);
      setFocusId(share.id);
      if (mode === 'only' || !current.length) setLayout('focus');
      setMiniId(undefined);
      setReplaceWith(undefined);
      if (mode === 'only') { setPreviewClosed(true); setStreamListOpen(false); }
      else if (streamListOpen) shareListButton.current?.focus();
    });
  }
  const watchRequest = useRef({ watch, clear: p.clearWatch });
  watchRequest.current = { watch, clear: p.clearWatch };
  const requestedShare = p.watchUser && p.room.shares.find(share => share.userId === p.watchUser && share.userId !== p.userId);
  useEffect(() => {
    if (!p.watchUser || selectionBusy || updatingSelection.current || !p.transport) return;
    if (requestedShare) watchRequest.current.watch(requestedShare, 'only');
    else p.error(t('This stream has ended.'));
    watchRequest.current.clear();
  }, [p.watchUser, requestedShare, p.transport, selectionBusy, p.error]);
  function person(id: string) { return p.room.members.find(m => m.user.id === id)?.user.displayName || t('Member'); }
  const point = (id: string) => (x: number, y: number) => { void p.streamTools.point(id, x, y).catch(p.error); };
  const marker = (id: string) => p.streamTools.marker?.leaseId === id ? p.streamTools.marker : undefined;
  const allowPointers = async (id: string, enabled: boolean) => {
    setPointerBusy(true);
    try {
      await p.streamTools.enable(id, enabled);
      if (enabled && p.localScreen && !showOwn) {
        setPreviewClosed(false);
        if (!p.previewOwn) p.toggleOwn();
      }
    } catch (cause) { p.error(cause); }
    finally { setPointerBusy(false); }
  };
  const focused = (android || p.mobilePlayer) && active;
  const closeChatRef = useRef(p.closeChat);
  closeChatRef.current = p.closeChat;
  useEffect(() => { if (focused) closeChatRef.current(); }, [focused]);
  const controlsScope = `${active}:${p.navigation ?? ''}`;
  const [controlsVisibleScope, setControlsVisibleScope] = useState<string | null>(null);
  const controlsVisible = controlsVisibleScope === controlsScope;
  const setControlsVisible = (next: boolean | ((prev: boolean) => boolean)) => {
    setControlsVisibleScope(prev => {
      const currentlyVisible = prev === controlsScope;
      const value = typeof next === 'function' ? next(currentlyVisible) : next;
      return value ? controlsScope : null;
    });
  };
  const shareListButton = useRef<HTMLButtonElement>(null);
  const [interaction, setInteraction] = useState(0);
  const stage = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!focused || !controlsVisible || streamListOpen || callControlsOpen || p.chatOpen) return;
    const timer = setTimeout(() => {
      if (!stage.current?.querySelector(':focus-visible, input:active, .pointer-mode[aria-pressed="true"]')) setControlsVisible(false);
    }, 3500);
    return () => clearTimeout(timer);
  }, [focused, controlsVisible, interaction, streamListOpen, callControlsOpen, p.chatOpen]);
  const toggleControls = focused ? () => {
    if (controlsVisible && p.chatOpen) p.toggleChat();
    setControlsVisible(value => !value);
    setStreamListOpen(false);
    setCallControlsOpen(false);
  } : undefined;
  const members = p.room.members.filter(member => member.user.kind !== 'music');
  const memberCount = formatNumber(members.length);
  const hasMultipleViews = selected.length + Number(showOwn) > 1;
  const callGrid = p.callOpen && p.tiled;
  const unwatchedMembers = members.filter(member => !p.room.shares.some(share =>
    share.userId === member.user.id && (selected.includes(share.id) || showOwn && share.id === own?.id)));
  const hasSecondaryTiles = active ? hasMultipleViews || unwatchedMembers.length > 0 : members.length > 1;
  const viewerGrid = active && layout === 'grid';
  const gridPeople = viewerGrid && callGrid ? unwatchedMembers : [];
  const screenGrid = useCallTileGrid(selected.length + Number(showOwn) + gridPeople.length, viewerGrid, true);
  const compactShareControls = callGrid && !p.mobilePlayer && !active;
  const [shareDetailsOpen, setShareDetailsOpen] = useState(false);
  const chatLabel = t(p.chatOpen ? 'Hide chat' : 'Show chat');
  const chatButton = p.chatAvailable !== false && (
    <button
      className="viewer-chat-toggle call-chat-button"
      aria-label={active || callGrid ? chatLabel : t('Voice chat')}
      title={chatLabel}
      aria-description={p.chatUnread ? t('Unread voice messages') : undefined}
      aria-expanded={p.chatOpen}
      onClick={p.toggleChat}
    >
      <MessageCircle size={16} />
      {!focused && !callGrid && !active && <span>{t('Voice chat')}</span>}
      {p.chatUnread && <i className="call-chat-unread" />}
    </button>
  );
  const nextLayout = layout === 'grid' ? 'focus' : 'grid';
  const layoutLabel = t(nextLayout === 'grid' ? 'Grid' : 'Focus');
  const stripLabel = t(showMembers ? 'Hide participant strip' : 'Show participant strip');
  const canSwitchLayout = active ? hasMultipleViews || callGrid && unwatchedMembers.length > 0 : members.length > 1;
  const layoutButtons = (canSwitchLayout || layout === 'focus' && hasSecondaryTiles) && <div className="call-layout-choices" role="group" aria-label={t('Call layout')}>
    {canSwitchLayout && <button type="button" aria-label={layoutLabel} title={layoutLabel} onClick={() => setLayout(nextLayout)}>{nextLayout === 'grid' ? <LayoutGrid size={16}/> : <Maximize size={16}/>}</button>}
    {layout === 'focus' && hasSecondaryTiles && <button type="button" aria-pressed={showMembers} aria-label={stripLabel} title={stripLabel} onClick={() => setShowMembers(value => !value)}><Users size={16}/></button>}
  </div>;
  const focusedMember = members.find(member => member.user.id === focusedUser) ?? members[0];
  const sharing = new Map(p.room.shares.map(share => [share.userId, { own: share.userId === p.userId, image: p.sharePreviews[share.id] }]));
  const memberActions = p.memberActions ?? (() => {});
  const watchMember = (id: string) => {
    const share = p.room.shares.find(item => item.userId === id);
    if (!share) return;
    if (share.id === own?.id) {
      if (!p.localScreen) return;
      setPreviewClosed(false);
      if (!p.previewOwn) p.toggleOwn();
      focusStream(share.id);
    } else watch(share, active ? 'add' : 'only');
  };
  const focusStream = (id: string) => { setFocusId(id); setLayout('focus'); };
  const focusMember = (id: string) => {
    setFocusedUser(id);
    const stream = p.room.shares.find(share => share.userId === id);
    if (stream && (selected.includes(stream.id) || showOwn && stream.id === own?.id)) focusStream(stream.id);
    else if (active) {
      if (stream && id !== p.userId) watch(stream, 'add');
      return;
    }
    setLayout('focus');
  };
  const participants = (people: VoiceRoom['members'], display: 'grid' | 'list' | 'strip') => (
    <CallParticipants
      members={people}
      sharing={sharing}
      layout={display}
      focusedId={!active && layout === 'focus' ? focusedMember?.user.id : undefined}
      onFocus={!active && display !== 'list' && members.length > 1 ? focusMember : undefined}
      onMenu={memberActions}
      onWatch={watchMember}
    />
  );
  const sharesButton = (
    <button
      ref={shareListButton}
      type="button"
      aria-expanded={streamListOpen}
      aria-controls={shareListId}
      aria-label={t('Screen shares')}
      title={t('Screen shares')}
      onClick={() => setStreamListOpen(!streamListOpen)}
    >
      <MonitorUp size={17} />
      <span className="viewer-share-count">{formatNumber(p.room.shares.length)}</span>
    </button>
  );
  const close = <button aria-label={t('Close stream viewer')} onClick={() => { void closeViewer().catch(p.error); }}><X size={18}/></button>;
  return (
    <section
      ref={stage}
      onKeyDown={event => {
        if (event.key !== 'Escape' || !streamListOpen || document.fullscreenElement) return;
        event.stopPropagation();
        setStreamListOpen(false);
        shareListButton.current?.focus();
      }}
      onPointerUp={focused && controlsVisible ? () => setInteraction(value => value + 1) : undefined}
      onBlur={focused && controlsVisible ? () => setInteraction(value => value + 1) : undefined}
      className={[
        'voice-stage gaming-voice',
        p.callOpen ? 'call-view-open' : '',
        callGrid ? 'call-grid-open' : '',
        p.room.shares.length ? 'has-shares' : '',
        active ? 'viewer-open' : '',
        focused ? `android-stream-viewer mobile-watch ${controlsVisible ? 'watch-controls-visible' : 'watch-clean'}` : '',
        focused && callControlsOpen ? 'viewer-call-controls-open' : '',
      ].filter(Boolean).join(' ')}
      aria-label={t('Voice channel')}
    >
    {focused ? <header className="android-stream-header">
      <strong><MonitorUp size={18}/><bdi>{p.name}</bdi></strong>
      <div>
        {Boolean(p.room.shares.length) && sharesButton}
        {chatButton}
        <button className="android-stream-call-toggle" aria-label={t('Call controls')} aria-expanded={callControlsOpen} onClick={() => setCallControlsOpen(!callControlsOpen)}><Phone size={17}/></button>
        {close}
      </div>
    </header> : active ? <header className="gaming-voice-header viewer-toolbar">
      <span><Radio size={16}/><strong><bdi>{p.name}</bdi></strong><small>{t('{count}/16 in voice', { count: memberCount })}</small></span>
      <span>{layoutButtons}{sharesButton}{chatButton}{close}</span>
    </header> : <header className="gaming-voice-header">
      <span><Radio size={16}/><strong><bdi>{p.name}</bdi></strong><small>{t('{count}/16 in voice', { count: memberCount })}</small></span>
      <span>
        {callGrid && layoutButtons}
        {callGrid && p.room.shares.some(share => share.userId !== p.userId) && sharesButton}
        {p.participants && !p.callOpen && p.room.shares.length > 0 && <button type="button" className="stream-participants" aria-label={t('Show participants')} title={t('Show participants')} onClick={p.participants}><Users size={16}/></button>}
        {chatButton}
        <button type="button" aria-label={t(p.callOpen ? 'Close call view' : 'Open call view')} title={t(p.callOpen ? 'Close call view' : 'Open call view')} aria-expanded={p.callOpen} onClick={p.toggleCall}>{p.callOpen ? <Minimize size={16}/> : <Users size={16}/>}</button>
      </span>
    </header>}
    {p.callOpen &&
      !active &&
      (p.tiled ? (
        layout === 'grid' || members.length < 2 ? (
          participants(members, 'grid')
        ) : (
          <>
            {focusedMember && participants([focusedMember], 'grid')}
            {showMembers && participants(members.filter(member => member !== focusedMember), 'strip')}
          </>
        )
      ) : (
        participants(members, 'list')
      ))}
    {p.callOpen && p.musicRow && !active && <div className="call-music-row">{p.musicRow}</div>}
    {p.participants && !p.callOpen && !p.room.shares.length && <div className="mobile-voice-people"><button onClick={p.participants}>{t('Show participants')} · {memberCount}</button><ParticipantList musicRow={p.musicRow} members={p.room.members} actions={memberActions}/></div>}
    <div id={shareListId} className="share-list" hidden={active && !streamListOpen || callGrid && !streamListOpen && !own} data-tile-summaries={callGrid && !active && !streamListOpen}>
      {focused && layoutButtons}
      {p.room.shares.map(share => {
        const isOwn = share.id === own?.id;
        const title = person(share.userId);
        const watching = selected.includes(share.id);
        const audioLabel = isOwn && p.localScreen?.sourceName ? shareAudioLabel(p.localScreen) : undefined;
        const viewerIds = p.streamTools.viewersFor(share.id);
        const names = viewerIds && p.room.members.filter(member => viewerIds.includes(member.user.id)).map(member => member.user.displayName);
        const still = p.sharePreviews[share.id];
        return <div key={share.id} className={isOwn ? 'own-share' : 'remote-share'}>
          {still && (!callGrid || active) && <img className="share-list-still" src={still} alt="" draggable={false}/>}
          {isOwn && compactShareControls ? (
            <button
              type="button"
              className="share-identity own-share-toggle"
              aria-label={t('Screen share settings')}
              title={t('Screen share settings')}
              aria-expanded={shareDetailsOpen}
              onClick={() => setShareDetailsOpen(value => !value)}
            >
              <MonitorUp size={16} />
              <small className="live-badge">{t('LIVE')}</small>
              <ChevronDown size={13} />
            </button>
          ) : (
            <span className="share-identity">
              <MonitorUp size={16} />
              <bdi title={title}>{title}</bdi>
              <small className="live-badge">{t('LIVE')}</small>
            </span>
          )}
          {(names || isOwn) && <StreamAudience names={names ?? []} />}
          {isOwn ? (!compactShareControls || shareDetailsOpen) && (
            <>
              <span className="share-tier">
                {t(share.tier === 'fallback' ? '15fps · waiting for a 30fps slot' : '30fps available')}
              </span>
              <div className="share-switches">
                <label className="share-switch" title={t('Preview my screen')}>
                  <input
                    type="checkbox"
                    aria-label={t('Preview my screen')}
                    checked={previewSelected}
                    onChange={() => {
                      if (p.previewOwn && previewClosed) setPreviewClosed(false);
                      else {
                        setPreviewClosed(false);
                        p.toggleOwn();
                      }
                    }}
                  />
                  {t('Preview')}
                </label>
                {!mini && (
                  <label className="share-switch" title={t('Allow live pointers')}>
                    <input
                      type="checkbox"
                      aria-label={t('Allow live pointers')}
                      checked={p.streamTools.policy.includes(share.id)}
                      disabled={pointerBusy}
                      onChange={event => {
                        void allowPointers(share.id, event.target.checked);
                      }}
                    />
                    {t('Live pointers')}
                  </label>
                )}
              </div>
              {audioLabel && (
                <div className="share-source">
                  <span className="share-source-label" role="status" title={`${p.localScreen?.sourceName} · ${audioLabel}`}>
                    <bdi>{p.localScreen?.sourceName}</bdi>
                    <span aria-hidden="true">·</span>
                    <span>{audioLabel}</span>
                  </span>
                  {share.includeAudio && p.localScreen?.audioScope !== 'none' && p.transport?.stopShareAudio && (
                    <button
                      type="button"
                      className="share-stop-audio"
                      aria-label={t('Stop sharing sound')}
                      title={t('Stop sharing sound')}
                      onClick={() => {
                        void p.transport?.stopShareAudio?.().catch(p.error);
                      }}
                    >
                      <VolumeX size={16} />
                    </button>
                  )}
                </div>
              )}
            </>
          ) : (
            <>
              <button
                type="button"
                className="watch-stream"
                data-watching={watching}
                disabled={selectionBusy}
                onClick={() => (watching ? void updateSelection(() => stopWatching(share.id)) : watch(share, 'only'))}
              >
                {t(watching ? 'Close stream' : 'Watch stream')}
              </button>
              {!watching && selected.length > 0 && (
                <button className="stream-option" type="button" disabled={selectionBusy} onClick={() => watch(share, 'add')}>
                  {t('Add to multiview')}
                </button>
              )}
              {watching && hasMultipleViews && (
                <button
                  className="stream-option"
                  type="button"
                  aria-pressed={primaryStream === share.id && layout === 'focus'}
                  onClick={() => focusStream(share.id)}
                >
                  {t('Focus stream')}
                </button>
              )}
              {replaceWith === share.id && (
                <div className="stream-replace" role="group" aria-label={t('Choose a stream to replace')}>
                  <span>{t('Choose a stream to replace')}</span>
                  {selected.map(id => (
                    <button key={id} type="button" disabled={selectionBusy} onClick={() => watch(share, 'add', id)}>
                      {person(p.room.shares.find(item => item.id === id)?.userId || '')}
                    </button>
                  ))}
                  <button type="button" onClick={() => setReplaceWith(undefined)}>
                    {t('Cancel')}
                  </button>
                </div>
              )}
            </>
          )}
        </div>;
      })}
    </div>
    {(active || mini) && (
      <div
        ref={screenGrid.ref}
        style={screenGrid.style}
        className={[
          'screens',
          hasMultipleViews ? 'multi-streams' : 'single-stream',
          viewerGrid ? 'stream-tile-grid' : '',
          layout === 'focus' && !mini ? 'stream-focus' : '',
          layout === 'focus' && !showMembers && !mini ? 'stream-focus-only' : '',
          mini ? 'screens-mini' : '',
        ].filter(Boolean).join(' ')}
      >
        {selected.map((id, index) => {
          const screen = p.screens[id];
          const share = p.room.shares.find(s => s.id === id);
          const { level = 100, muted = false } = p.streamAudio[id] ?? {};
          return (
            <StreamView
              viewerControl={
                share && screen?.leaseId === id && (viewerGrid || id === primaryStream) && p.streamTools.socket
                  ? { socket: p.streamTools.socket, userId: p.userId }
                  : undefined
              }
              cellStyle={screenGrid.cellStyle(index)}
              primary={id === primaryStream}
              focus={
                (canSwitchLayout && viewerGrid) || (hasMultipleViews && id !== primaryStream)
                  ? () => focusStream(id)
                  : undefined
              }
              toggleControls={toggleControls}
              controlsVisible={controlsVisible}
              key={id}
              screen={screen}
              name={share ? person(share.userId) : t('Member')}
              videoOnly={Boolean(share && !share.includeAudio)}
              close={() => {
                void updateSelection(() => stopWatching(id));
              }}
              mini={mini}
              setMini={selected.length === 1 && !showOwn && screen ? value => setMiniId(value ? id : undefined) : undefined}
              error={p.error}
              pointer={marker(id)}
              pointerEnabled={p.streamTools.policy.includes(id)}
              point={point(id)}
            >
              {share?.includeAudio ? (
                <div className="stream-volume">
                  <label htmlFor={`stream-volume-${id}`}>{t('Stream sound')}</label>
                  <input
                    id={`stream-volume-${id}`}
                    aria-label={t('Stream sound volume')}
                    type="range"
                    min={0}
                    max={200}
                    value={level}
                    onChange={e => {
                      p.changeStreamAudio(id, Number(e.target.value), muted);
                    }}
                  />
                  <span>{formatNumber(level)}%</span>
                  <button
                    type="button"
                    aria-label={t(muted ? 'Unmute stream sound' : 'Mute stream sound')}
                    aria-pressed={muted}
                    onClick={() => {
                      p.changeStreamAudio(id, level, !muted);
                    }}
                    title={t(muted ? 'Unmute stream sound' : 'Mute stream sound')}
                  >
                    {muted ? <VolumeX size={17} /> : <Volume2 size={17} />}
                  </button>
                </div>
              ) : null}
            </StreamView>
          );
        })}
        {showOwn && p.localScreen && own && (
          <StreamView
            cellStyle={screenGrid.cellStyle(selected.length)}
            primary={own.id === primaryStream}
            focus={
              (canSwitchLayout && viewerGrid) || (hasMultipleViews && own.id !== primaryStream)
                ? () => focusStream(own.id)
                : undefined
            }
            toggleControls={toggleControls}
            controlsVisible={controlsVisible}
            key="local"
            screen={p.localScreen}
            name={t('Your screen preview')}
            close={() => setPreviewClosed(true)}
            error={p.error}
            pointer={marker(own.id)}
            pointerEnabled={p.streamTools.policy.includes(own.id)}
            point={point(own.id)}
          />
        )}
        {gridPeople.map((member, index) => (
          <CallPerson
            key={member.user.id}
            member={member}
            live={sharing.get(member.user.id)}
            style={screenGrid.cellStyle(selected.length + Number(showOwn) + index)}
            onWatch={watchMember}
            onMenu={memberActions}
          />
        ))}
      </div>
    )}
    {active && layout === 'focus' && showMembers && participants(unwatchedMembers, 'strip')}
  </section>
  );
}
