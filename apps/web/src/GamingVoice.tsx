import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { Capacitor } from '@capacitor/core';
import { MonitorUp, Radio, X, MessageCircle, Maximize, Minimize, LayoutGrid, Phone, Volume2, VolumeX, PictureInPicture2, MousePointer2, ExternalLink, MoveHorizontal, Users } from 'lucide-react';
import type { Share, VoiceRoom } from '@dorham/contracts';
import type { MediaTransport, RemoteScreen } from '@dorham/media';
import { NativeScreenSurface } from './NativeScreenSurface';
import { ParticipantList } from './MobileExperience';
import type { PublicUser } from '@dorham/contracts';
import { t, formatNumber } from './i18n';
import './gaming.css';
import './android-stream.css';
import { StreamAudience } from './StreamAudience';
import type { StreamPointer, useStreamAudience } from './StreamAudience';
import { pointOnVideo, VideoPointer } from './StreamPointer';

function ConnectingStream({ cancel }: { cancel?: () => void }) {
  const [delayed, setDelayed] = useState(false);
  useEffect(() => { const timer = setTimeout(() => setDelayed(true), 15000); return () => clearTimeout(timer); }, []);
  return <div className="stream-connecting"><p className="screen-status" role="status">{t(delayed ? 'No video received yet. Check the media connection or reopen this stream.' : 'Connecting to screen…')}</p>{cancel && <button onClick={cancel}>{t('Cancel')}</button>}</div>;
}

const noStreamSound = 'No sound is being shared. Ask the sharer to restart with Share sound and enable audio in the screen picker.';

type StreamViewProps = {
  toggleControls?: () => void; controlsVisible?: boolean;
  screen?: RemoteScreen; name: string; close: () => void; videoOnly?: boolean; children?: ReactNode;
  mini?: boolean; setMini?: (value: boolean) => void; pointer?: StreamPointer;
  pointerEnabled?: boolean; point?: (x: number, y: number) => void; error?: (cause: unknown) => void;
};
function StreamView({ toggleControls, controlsVisible, screen, name, close, videoOnly, children, mini, setMini, pointer, pointerEnabled, point, error }: StreamViewProps) {
  const android = Capacitor.getPlatform() === 'android';
  const browser = !android && !window.desktop;
  const container = useRef<HTMLDivElement>(null), [fullscreen, setFullscreen] = useState(false);
  const expandedDialog = useRef<HTMLDialogElement>(null), [expanded, setExpanded] = useState(false);
  const video = useRef<HTMLVideoElement>(null), lastFrame = useRef<HTMLCanvasElement>(null);
  const resetZoom = useRef<(() => void) | null>(null);
  const nativeMini = useRef<(() => Promise<void>) | null>(null);
  const [desktopMini, setDesktopMini] = useState(false);
  const compactWindow = useRef(false);
  useEffect(() => () => {
    if (!compactWindow.current) return;
    document.documentElement.removeAttribute('data-stream-window');
    void window.desktop?.setMiniWindow?.(false).catch(() => {});
  }, []);
  const [pointing, setPointing] = useState(false), [otherCorner, setOtherCorner] = useState(false);
  useEffect(() => { if (!pointerEnabled || mini) setPointing(false); }, [pointerEnabled, mini]);
  const [received, setReceived] = useState(false), [delayed, setDelayed] = useState(false), [stalled, setStalled] = useState(false);
  const stream = screen?.stream, attach = screen?.attach;
  useEffect(() => {
    const element = video.current;
    if (!element || !stream) return;
    setReceived(false);
    setDelayed(false);
    const detach = attach?.(element);
    if (!attach) element.srcObject = stream;
    const timeout = setTimeout(() => setDelayed(true), 15000);
    let previousTime = -1, lastMotion = performance.now();
    const health = setInterval(() => {
      if (!element.videoWidth || element.readyState < HTMLMediaElement.HAVE_CURRENT_DATA || element.currentTime === previousTime) {
        if (performance.now() - lastMotion > 3000) setStalled(true);
        return;
      }
      previousTime = element.currentTime; lastMotion = performance.now();
      setReceived(true); setStalled(false);
      const canvas = lastFrame.current;
      if (canvas) {
        canvas.width = Math.min(element.videoWidth, 640);
        canvas.height = Math.round(canvas.width * element.videoHeight / element.videoWidth);
        canvas.getContext('2d')?.drawImage(element, 0, 0, canvas.width, canvas.height);
      }
    }, 1000);
    return () => { clearTimeout(timeout); clearInterval(health); detach?.(); element.srcObject = null; };
  }, [stream, attach]);
  useEffect(() => {
    if (android) return;
    const changed = () => setFullscreen(document.fullscreenElement === container.current);
    document.addEventListener('fullscreenchange', changed);
    return () => document.removeEventListener('fullscreenchange', changed);
  }, [android]);
  useEffect(() => {
    if (!android || !fullscreen) return;
    const back = (event: Event) => {
      if (event.defaultPrevented) return;
      event.preventDefault();
      setFullscreen(false);
    };
    window.addEventListener('dorham-back', back, true);
    return () => window.removeEventListener('dorham-back', back, true);
  }, [android, fullscreen]);
  const toggleFullscreen = async () => {
    if (android) { setFullscreen(value => !value); return; }
    const dialog = expandedDialog.current;
    if (expanded && dialog) {
      dialog.close();
      dialog.show();
      setExpanded(false);
      return;
    }
    const element = container.current;
    if (element && document.fullscreenElement === element) {
      await document.exitFullscreen().catch(() => {});
      return;
    }
    if (document.fullscreenEnabled && element?.requestFullscreen) {
      try { await element.requestFullscreen(); return; }
      catch { /* Fall back if the browser declines fullscreen. */ }
    }
    if (dialog?.isConnected && !dialog.matches(':modal') && document.fullscreenElement !== element) {
      // Promote the existing player without detaching its video or audio.
      dialog.close();
      dialog.showModal();
      setExpanded(true);
    }
  };
  const isFullscreen = fullscreen || expanded;
  const toggleMini = async () => {
    if (desktopMini) {
      await window.desktop?.setMiniWindow?.(false);
      compactWindow.current = false;
      setDesktopMini(false);
      document.documentElement.removeAttribute('data-stream-window');
    }
    if (isFullscreen) await toggleFullscreen();
    setMini?.(!mini);
  };
  async function floatOutside() {
    if (window.desktop?.setMiniWindow) {
      await window.desktop.setMiniWindow(true);
      compactWindow.current = true;
      setDesktopMini(true);
      document.documentElement.setAttribute('data-stream-window', '');
      return;
    }
    if (android) {
      if (!nativeMini.current) throw new Error('Wait for the stream to connect.');
      await nativeMini.current();
      return;
    }
    const element = video.current;
    if (!element?.requestPictureInPicture || !document.pictureInPictureEnabled) throw new Error('Floating outside Dorham is unavailable on this device.');
    if (document.pictureInPictureElement !== element) await element.requestPictureInPicture();
  }
  const sendPoint = pointing && pointerEnabled && !mini ? point : undefined;
  const hasPicture = Boolean(android || screen || lastFrame.current?.width);
  const player = <div ref={container} className={`stream-view ${android && fullscreen ? 'android-stream-expanded' : ''} ${mini ? 'stream-mini' : ''} ${mini && otherCorner ? 'stream-mini-other-corner' : ''}`}>
    {hasPicture ? <div className="screen">
      {screen?.native ? <NativeScreenSurface screen={screen} watch={mini ? undefined : toggleControls} controlsVisible={controlsVisible} resetZoom={resetZoom} marker={pointer} point={sendPoint} enterMini={nativeMini}/> : android && !screen ? <ConnectingStream/> : <video ref={video} hidden={!screen} className={sendPoint ? 'pointer-target' : undefined} onClick={event => pointOnVideo(event, sendPoint)} onDoubleClick={sendPoint ? undefined : toggleFullscreen} autoPlay playsInline muted onLoadedData={() => setReceived(true)} onEmptied={() => setReceived(false)}/>}
      {!screen?.native && <VideoPointer video={video} marker={pointer}/>}
      <canvas className="stream-last-frame" ref={lastFrame} width={0} height={0} hidden={Boolean(screen || !lastFrame.current?.width)} aria-hidden="true"/>
      {!screen?.native && (!android || screen) && (!received || !screen || stalled) && <p className="screen-status" role="status">{t(lastFrame.current?.width ? 'Video interrupted. Keeping the last frame while reconnecting.' : delayed ? 'No video received yet. Check the media connection or reopen this stream.' : 'Connecting to screen…')}</p>}
      {toggleControls && (!screen?.native || mini) && !sendPoint && <button className="stream-tap-surface" type="button" aria-label={t(controlsVisible ? 'Hide player controls' : 'Show player controls')} aria-expanded={controlsVisible} onClick={toggleControls}/>}
      <div className="screen-controls">
        <bdi>{name}</bdi>
        {videoOnly && <small className="screen-video-only" title={t(noStreamSound)} aria-description={t(noStreamSound)}>{t('Video only')}</small>}
        {!android && !mini && children}
        <span>
          {screen?.native && !mini && toggleControls && <button type="button" aria-label={t('Fit entire screen')} onClick={() => resetZoom.current?.()}>{t('Fit')}</button>}
          {pointerEnabled && !mini && <button type="button" aria-label={t('Point on shared screen')} title={t('Point on shared screen')} className="pointer-mode" aria-pressed={pointing} onClick={() => setPointing(!pointing)}><MousePointer2 size={17}/></button>}
          {setMini && <button type="button" aria-label={t(mini ? 'Restore stream' : 'Open mini player')} title={t(mini ? 'Restore stream' : 'Open mini player')} onClick={() => { void toggleMini().catch(error); }}>{mini ? <Maximize size={17}/> : <PictureInPicture2 size={17}/>}</button>}
          {mini && !desktopMini && <button type="button" aria-label={t('Move mini player to other corner')} title={t('Move mini player to other corner')} onClick={() => setOtherCorner(!otherCorner)}><MoveHorizontal size={17}/></button>}
          {mini && !desktopMini && (android ? Boolean(screen?.native) : Boolean(window.desktop?.setMiniWindow || document.pictureInPictureEnabled)) && <button type="button" aria-label={t('Float above other apps')} title={t('Float above other apps')} onClick={() => { void floatOutside().catch(error); }}><ExternalLink size={16}/></button>}
          {!mini && <button aria-label={t(isFullscreen ? 'Exit fullscreen stream' : 'Fullscreen stream')} onClick={toggleFullscreen}>{isFullscreen ? <Minimize size={17}/> : <Maximize size={17}/>}</button>}
          <button aria-label={t('Stop watching stream')} onClick={close}><X size={17}/></button>
        </span>
      </div>
    </div> : <ConnectingStream cancel={close}/>}
    {pointing && pointerEnabled && !mini && <p className="stream-pointer-instructions" role="status">{t('Tap or click the video to show everyone where you’re pointing.')}</p>}
    {(android || !hasPicture) && !mini && children}
  </div>;
  return browser ? <dialog ref={expandedDialog} open className="web-stream-dialog" aria-label={name} onCancel={e => { e.preventDefault(); void toggleFullscreen(); }}>{player}</dialog> : player;
}
type Props = {
  mobilePlayer?: boolean;
  room: VoiceRoom; userId: string; name: string; transport: MediaTransport | null; navigation: string | null;
  screens: Record<string, RemoteScreen>; localScreen: RemoteScreen | null; previewOwn: boolean; toggleOwn: () => void;
  error: (e: unknown) => void; viewer: (active: boolean) => void;
  watching: (ids: string[]) => void; audienceNames: string[];
  streamTools: ReturnType<typeof useStreamAudience>;
  music?: React.ReactNode; musicRow?: React.ReactNode; chatOpen: boolean; chatAvailable?: boolean; toggleChat: () => void; participants?: () => void; memberActions?: (user: PublicUser, event: React.MouseEvent<HTMLElement>) => void;
};

function shareAudioLabel(screen: RemoteScreen) {
  if (screen.audioScope === 'application') return t('Selected application sound');
  if (screen.audioScope !== 'system') return t('Video only');
  if (screen.native) return t('Phone sound, excluding Dorham');
  return t(screen.includesDorhamAudio === false ? 'Computer sound, excluding Dorham' : 'Computer sound, may include Dorham voices and notifications');
}

export function GamingVoice(p: Props) {
  const android = Capacitor.getPlatform() === 'android';
  const [multi, setMulti] = useState(false), [selected, setSelected] = useState<string[]>([]), [streamLevels, setStreamLevels] = useState<Record<string, number>>({}), [streamMuted, setStreamMuted] = useState<Record<string, boolean>>({}), [previewClosed, setPreviewClosed] = useState(false);
  const [streamListOpen, setStreamListOpen] = useState(false), [callControlsOpen, setCallControlsOpen] = useState(false);
  const shareListId = useId();
  const [miniId, setMiniId] = useState<string>(), [pointerBusy, setPointerBusy] = useState(false);
  const selectedRef = useRef(selected); selectedRef.current = selected;
  const own = p.room.shares.find(s => s.userId === p.userId), previewSelected = p.previewOwn && !previewClosed, showOwn = previewSelected && Boolean(own && p.localScreen);
  const mini = selected.length === 1 && selected[0] === miniId && !showOwn;
  const active = (selected.length > 0 || showOwn) && !mini;
  const miniRef = useRef(mini); miniRef.current = mini;
  const watchingKey = JSON.stringify(selected.filter(id => Boolean(p.screens[id]) && p.room.shares.some(share => share.id === id)));
  useEffect(() => { p.watching(JSON.parse(watchingKey)); }, [p.watching, watchingKey]);
  useEffect(() => () => p.watching([]), [p.watching]);
  async function stopWatching(id: string) { const share = p.room.shares.find(s => s.id === id); setMiniId(old => old === id ? undefined : old); setSelected(old => old.filter(x => x !== id)); if (share) await p.transport?.subscribe(share, false); }
  async function closeViewer() { const ids = [...selectedRef.current]; setSelected([]); setPreviewClosed(true); setStreamListOpen(false); for (const id of ids) { const share = p.room.shares.find(s => s.id === id); if (share) await p.transport?.subscribe(share, false); } }
  const closeRef = useRef(closeViewer); closeRef.current = closeViewer;
  useEffect(() => { if (!miniRef.current) void closeRef.current().catch(p.error); }, [p.navigation]);
  useEffect(() => { setPreviewClosed(false); }, [p.localScreen?.leaseId]);
  useEffect(() => { p.viewer(active); }, [active]);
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
  useEffect(() => { if (!active) { setStreamListOpen(false); setCallControlsOpen(false); } }, [active]);
  useEffect(() => { setSelected(old => old.filter(id => p.room.shares.some(s => s.id === id))); }, [p.room.shares]);
  useEffect(() => { if (!selected.includes(miniId || '')) setMiniId(undefined); }, [selected, miniId]);
  useEffect(() => () => { p.viewer(false); }, []);
  async function watch(share: Share) {
    if (selectedRef.current.includes(share.id)) { await stopWatching(share.id); return; }
    if (!multi || selectedRef.current.length >= 3) for (const id of [...selectedRef.current]) await stopWatching(id);
    setSelected(old => [...old.filter(id => id !== share.id), share.id]);
    if (android && !multi) setStreamListOpen(false);
    try { await p.transport?.subscribe(share, true); }
    catch (e) { setSelected(old => old.filter(id => id !== share.id)); throw e; }
  }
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
  const [controlsVisible, setControlsVisible] = useState(false);
  const [interaction, setInteraction] = useState(0);
  const stage = useRef<HTMLElement>(null);
  useEffect(() => { setControlsVisible(false); }, [active, p.navigation]);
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
  const memberCount = formatNumber(p.room.members.filter(member => member.user.kind !== 'music').length);
  const chatLabel = t(p.chatOpen ? 'Hide chat' : 'Show chat');
  const multiView = <label className="check-row"><input type="checkbox" checked={multi} onChange={e => { const enabled = e.target.checked; setMulti(enabled); if (!enabled) for (const id of selected.slice(1)) void stopWatching(id).catch(p.error); }}/>{t('Multi-view')}</label>;
  const close = <button aria-label={t('Close stream viewer')} onClick={() => { void closeViewer().catch(p.error); }}><X size={18}/></button>;
  return <section ref={stage} onPointerUp={focused && controlsVisible ? () => setInteraction(value => value + 1) : undefined} onBlur={focused && controlsVisible ? () => setInteraction(value => value + 1) : undefined} className={`voice-stage gaming-voice ${p.room.shares.length ? 'has-shares' : ''} ${active ? 'viewer-open' : ''} ${focused ? `android-stream-viewer mobile-watch ${controlsVisible ? 'watch-controls-visible' : 'watch-clean'}` : ''} ${focused && callControlsOpen ? 'viewer-call-controls-open' : ''}`} aria-label={t('Voice channel')}>
    {focused ? <header className="android-stream-header">
      <strong><MonitorUp size={18}/><bdi>{p.name}</bdi></strong>
      <div>
        {(p.room.shares.length > 1 || Boolean(own)) && <button aria-expanded={streamListOpen} aria-controls={shareListId} aria-label={t('Screen shares')} onClick={() => setStreamListOpen(!streamListOpen)}><LayoutGrid size={18}/></button>}
        {p.chatAvailable !== false && <button aria-label={chatLabel} aria-expanded={p.chatOpen} onClick={p.toggleChat}><MessageCircle size={18}/></button>}
        <button className="android-stream-call-toggle" aria-label={t('Call controls')} aria-expanded={callControlsOpen} onClick={() => setCallControlsOpen(!callControlsOpen)}><Phone size={17}/></button>
        {close}
      </div>
    </header> : <header className="gaming-voice-header">
      <span><Radio size={16}/><strong><bdi>{p.name}</bdi></strong><small>{t('{count}/16 in voice', { count: memberCount })}</small></span>
      <span>{p.music}
        {p.participants && p.room.shares.length > 0 && <button type="button" className="stream-participants" aria-label={t('Show participants')} title={t('Show participants')} onClick={p.participants}><Users size={16}/></button>}
        {active && <>{p.room.shares.length > 1 && multiView}<button className="viewer-chat-toggle" aria-expanded={p.chatOpen} onClick={p.toggleChat}><MessageCircle size={15}/>{chatLabel}</button>{close}</>}
      </span>
    </header>}
    {p.participants && !p.room.shares.length && <div className="mobile-voice-people"><button onClick={p.participants}>{t('Show participants')} · {memberCount}</button><ParticipantList musicRow={p.musicRow} members={p.room.members} actions={p.memberActions || (() => {})}/></div>}
    <div id={shareListId} className="share-list" hidden={focused && !streamListOpen}>
      {focused && p.room.shares.length > 1 && multiView}
      {p.room.shares.map(share => {
        const isOwn = share.id === own?.id;
        const title = person(share.userId);
        const watching = selected.includes(share.id);
        const audioLabel = isOwn && p.localScreen?.sourceName ? shareAudioLabel(p.localScreen) : undefined;
        return <div key={share.id} className={isOwn ? 'own-share' : 'remote-share'}>
          <span className="share-identity"><MonitorUp size={16}/><bdi title={title}>{title}</bdi><small className="live-badge">LIVE</small></span>
          {isOwn ? <>
            <StreamAudience names={p.audienceNames}/>
            <span className="share-tier">{t(share.tier === 'fallback' ? '15fps · waiting for a 30fps slot' : '30fps available')}</span>
            <div className="share-switches">
              <label className="share-switch" title={t('Preview my screen')}><input type="checkbox" aria-label={t('Preview my screen')} checked={previewSelected} onChange={() => { if (p.previewOwn && previewClosed) setPreviewClosed(false); else { setPreviewClosed(false); p.toggleOwn(); } }}/>{t('Preview')}</label>
              {!mini && <label className="share-switch" title={t('Allow live pointers')}><input type="checkbox" aria-label={t('Allow live pointers')} checked={p.streamTools.policy.includes(share.id)} disabled={pointerBusy} onChange={event => { void allowPointers(share.id, event.target.checked); }}/>{t('Live pointers')}</label>}
            </div>
            {audioLabel && <div className="share-source">
              <span className="share-source-label" role="status" title={`${p.localScreen?.sourceName} · ${audioLabel}`}><bdi>{p.localScreen?.sourceName}</bdi><span aria-hidden="true">·</span><span>{audioLabel}</span></span>
              {share.includeAudio && p.localScreen?.audioScope !== 'none' && p.transport?.stopShareAudio && <button type="button" className="share-stop-audio" aria-label={t('Stop sharing sound')} title={t('Stop sharing sound')} onClick={() => { void p.transport?.stopShareAudio?.().catch(p.error); }}><VolumeX size={16}/></button>}
            </div>}
          </> : <button className="watch-stream" data-watching={watching} onClick={() => { void watch(share).catch(p.error); }}>{t(watching ? 'Close stream' : 'Watch stream')}</button>}
        </div>;
      })}
    </div>
    {(active || mini) && <div className={`screens ${multi ? 'multi-streams' : 'single-stream'} ${mini ? 'screens-mini' : ''}`}>
      {showOwn && p.localScreen && own && <StreamView toggleControls={toggleControls} controlsVisible={controlsVisible} key="local" screen={p.localScreen} name={t('Your screen preview')} close={() => setPreviewClosed(true)} error={p.error} pointer={marker(own.id)} pointerEnabled={p.streamTools.policy.includes(own.id)} point={point(own.id)}/>}
      {selected.map(id => {
        const screen = p.screens[id], share = p.room.shares.find(s => s.id === id);
        const level = streamLevels[id] ?? 100, muted = Boolean(streamMuted[id]);
        return <StreamView toggleControls={toggleControls} controlsVisible={controlsVisible} key={id} screen={screen} name={share ? person(share.userId) : t('Member')} videoOnly={Boolean(share && !share.includeAudio)} close={() => { void stopWatching(id).catch(p.error); }} mini={mini} setMini={selected.length === 1 && !showOwn && screen ? value => setMiniId(value ? id : undefined) : undefined} error={p.error} pointer={marker(id)} pointerEnabled={p.streamTools.policy.includes(id)} point={point(id)}>
          {share?.includeAudio ? <div className="stream-volume">
            <label htmlFor={`stream-volume-${id}`}>{t('Stream sound')}</label>
            <input id={`stream-volume-${id}`} aria-label={t('Stream sound volume')} type="range" min={0} max={200} value={level} onChange={e => {
              const value = Number(e.target.value);
              setStreamLevels(old => ({ ...old, [id]: value }));
              p.transport?.setStreamVolume?.(id, muted ? 0 : value / 100);
            }}/>
            <span>{formatNumber(level)}%</span>
            <button type="button" aria-label={t(muted ? 'Unmute stream sound' : 'Mute stream sound')} aria-pressed={muted} onClick={() => {
              setStreamMuted(old => ({ ...old, [id]: !muted }));
              p.transport?.setStreamVolume?.(id, muted ? level / 100 : 0);
            }} title={t(muted ? 'Unmute stream sound' : 'Mute stream sound')}>{muted ? <VolumeX size={17}/> : <Volume2 size={17}/>}</button>
          </div> : null}
        </StreamView>;
      })}
    </div>}
  </section>;
}
