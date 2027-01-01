import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { Capacitor } from '@capacitor/core';
import {
  ExternalLink,
  LayoutGrid,
  Maximize,
  Minimize,
  MonitorUp,
  MousePointer2,
  MoveHorizontal,
  PictureInPicture2,
  X,
} from 'lucide-react';
import type { RemoteScreen } from '@dorham/media';
import { t } from './i18n';
import { NativeScreenSurface } from './NativeScreenSurface';
import type { StreamPointer } from './StreamAudience';
import { ControlStrip, RequestControl, useViewerControl, type ViewerControl } from './StreamControl';
import { pointOnVideo, VideoPointer } from './StreamPointer';

const noStreamSound =
  'No sound is being shared. Ask the sharer to restart with Share sound and enable audio in the screen picker.';

export function ConnectingStream({ cancel }: { cancel?: () => void }) {
  const [delayed, setDelayed] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setDelayed(true), 15000);
    return () => clearTimeout(timer);
  }, []);
  return (
    <div className="stream-connecting">
      <p className="screen-status" role="status">
        {t(
          delayed
            ? 'No video received yet. Check the media connection or reopen this stream.'
            : 'Connecting to screen…',
        )}
      </p>
      {cancel && <button onClick={cancel}>{t('Cancel')}</button>}
    </div>
  );
}

export type StreamViewProps = {
  viewerControl?: ViewerControl;
  toggleControls?: () => void;
  controlsVisible?: boolean;
  screen?: RemoteScreen;
  name: string;
  close: () => void;
  videoOnly?: boolean;
  children?: ReactNode;
  mini?: boolean;
  setMini?: (value: boolean) => void;
  pointer?: StreamPointer;
  pointerEnabled?: boolean;
  point?: (x: number, y: number) => void;
  error?: (cause: unknown) => void;
  primary?: boolean;
  focus?: () => void;
  cellStyle?: CSSProperties;
};

export function StreamView({
  viewerControl,
  toggleControls,
  controlsVisible,
  screen,
  name,
  close,
  videoOnly,
  children,
  mini,
  setMini,
  pointer,
  pointerEnabled,
  point,
  error,
  primary,
  focus,
  cellStyle,
}: StreamViewProps) {
  const android = Capacitor.getPlatform() === 'android';
  const browser = !android && !window.desktop;
  const container = useRef<HTMLDivElement>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const expandedDialog = useRef<HTMLDialogElement>(null);
  const [expanded, setExpanded] = useState(false);
  const video = useRef<HTMLVideoElement>(null);
  const lastFrame = useRef<HTMLCanvasElement>(null);
  const resetZoom = useRef<(() => void) | null>(null);
  const nativeMini = useRef<(() => Promise<void>) | null>(null);
  const [desktopMini, setDesktopMini] = useState(false);
  const compactWindow = useRef(false);

  useEffect(
    () => () => {
      if (!compactWindow.current) return;
      document.documentElement.removeAttribute('data-stream-window');
      void window.desktop?.setMiniWindow?.(false).catch(() => {});
    },
    [],
  );

  const [pointing, setPointing] = useState(false);
  const [otherCorner, setOtherCorner] = useState(false);

  const [received, setReceived] = useState(false);
  const [delayed, setDelayed] = useState(false);
  const [stalled, setStalled] = useState(false);
  const stream = screen?.stream;
  const attach = screen?.attach;
  const retryVideo = screen?.retryVideo;

  useEffect(() => {
    const element = video.current;
    if (!element || !stream) return;
    setReceived(false);
    setStalled(false);
    setDelayed(false);
    const detach = attach?.(element);
    if (!attach) element.srcObject = stream;
    const timeout = setTimeout(() => setDelayed(true), 15000);
    let previousTime = -1;
    let lastMotion = performance.now();
    const health = setInterval(() => {
      if (
        !element.videoWidth ||
        element.readyState < HTMLMediaElement.HAVE_CURRENT_DATA ||
        element.currentTime === previousTime
      ) {
        const idle = performance.now() - lastMotion;
        if (idle > 3000) setStalled(true);
        if (idle >= 8000 && !document.hidden) retryVideo?.();
        return;
      }
      previousTime = element.currentTime;
      lastMotion = performance.now();
      setReceived(true);
      setStalled(false);
      const canvas = lastFrame.current;
      if (canvas) {
        canvas.width = Math.min(element.videoWidth, 640);
        canvas.height = Math.round((canvas.width * element.videoHeight) / element.videoWidth);
        canvas.getContext('2d')?.drawImage(element, 0, 0, canvas.width, canvas.height);
      }
    }, 1000);
    return () => {
      clearTimeout(timeout);
      clearInterval(health);
      detach?.();
      element.srcObject = null;
    };
  }, [stream, attach, retryVideo]);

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
    if (android) {
      setFullscreen(value => !value);
      return;
    }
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
      try {
        await element.requestFullscreen();
        return;
      } catch {
        /* Fall back if the browser declines fullscreen. */
      }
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
    if (!mini) setPointing(false);
    setMini?.(!mini);
  };

  async function floatOutside() {
    if (window.desktop?.setMiniWindow) {
      if (isFullscreen) await toggleFullscreen();
      await window.desktop.setMiniWindow(true);
      compactWindow.current = true;
      setDesktopMini(true);
      document.documentElement.setAttribute('data-stream-window', '');
      setMini?.(true);
      return;
    }
    if (android) {
      if (!nativeMini.current) throw new Error('Wait for the stream to connect.');
      await nativeMini.current();
      return;
    }
    const element = video.current;
    if (!element?.requestPictureInPicture || !document.pictureInPictureEnabled) {
      throw new Error('Floating outside Dorham is unavailable on this device.');
    }
    if (document.pictureInPictureElement !== element) await element.requestPictureInPicture();
  }

  const [nativeReady, setNativeReady] = useState(false);
  const ready = screen?.native ? nativeReady : received && !stalled;
  const control = useViewerControl(viewerControl, !mini && ready ? screen?.leaseId : undefined);
  const controlling = control.active || control.state === 'pending';
  const activePointing = pointing && Boolean(pointerEnabled) && !mini && !controlling;
  const sendPoint = control.active ? control.click : activePointing ? point : undefined;

  const hasPicture = Boolean(android || screen || lastFrame.current?.width);
  const player = (
    <div
      ref={container}
      style={cellStyle}
      className={`stream-view ${controlling || control.notice ? 'assist-visible' : ''} ${
        android && fullscreen ? 'android-stream-expanded' : ''
      } ${mini ? 'stream-mini' : ''} ${mini && otherCorner ? 'stream-mini-other-corner' : ''}`}
      data-primary={primary}
    >
      <ControlStrip control={control} />
      {hasPicture ? (
        <div className="screen">
          {screen?.native ? (
            <NativeScreenSurface
              screen={screen}
              onReady={setNativeReady}
              controlling={control.active}
              watch={mini ? undefined : toggleControls}
              controlsVisible={controlsVisible}
              resetZoom={resetZoom}
              marker={pointer}
              point={sendPoint}
              enterMini={nativeMini}
            />
          ) : android && !screen ? (
            <ConnectingStream />
          ) : (
            <video
              ref={video}
              hidden={!screen}
              className={sendPoint ? 'pointer-target' : undefined}
              onClick={event => pointOnVideo(event, sendPoint)}
              onMouseMove={
                control.active ? event => pointOnVideo(event, control.move) : undefined
              }
              onContextMenu={
                control.active
                  ? event => {
                      event.preventDefault();
                      pointOnVideo(event, control.right);
                    }
                  : undefined
              }
              onWheel={
                control.active
                  ? event => {
                      event.stopPropagation();
                      if (event.deltaY) {
                        pointOnVideo(event, (x, y) =>
                          control.scroll(event.deltaY > 0 ? -1 : 1, x, y),
                        );
                      }
                    }
                  : undefined
              }
              onDoubleClick={sendPoint ? undefined : toggleFullscreen}
              autoPlay
              playsInline
              muted
              onLoadedData={() => setReceived(true)}
              onEmptied={() => setReceived(false)}
            />
          )}
          {!screen?.native && <VideoPointer video={video} marker={pointer} />}
          <canvas
            className="stream-last-frame"
            ref={lastFrame}
            width={0}
            height={0}
            hidden={Boolean(screen || !lastFrame.current?.width)}
            aria-hidden="true"
          />
          {!screen?.native && (!android || screen) && (!received || !screen || stalled) && (
            <p className="screen-status" role="status">
              {t(
                lastFrame.current?.width
                  ? 'Video interrupted. Keeping the last frame while reconnecting.'
                  : delayed
                    ? 'No video received yet. Check the media connection or reopen this stream.'
                    : 'Connecting to screen…',
              )}
            </p>
          )}
          {toggleControls && (!screen?.native || mini) && !sendPoint && (
            <button
              className="stream-tap-surface"
              type="button"
              aria-label={t(controlsVisible ? 'Hide player controls' : 'Show player controls')}
              aria-expanded={controlsVisible}
              onClick={toggleControls}
            />
          )}
          <div className="screen-controls">
            <span className="stream-identity">
              <MonitorUp size={14} aria-hidden="true" />
              <bdi>{name}</bdi>
              <small className="live-badge">{t('LIVE')}</small>
            </span>
            {videoOnly && (
              <small
                className="screen-video-only"
                title={t(noStreamSound)}
                aria-description={t(noStreamSound)}
              >
                {t('Video only')}
              </small>
            )}
            {!android && !mini && children}
            <span className="stream-actions">
              {focus && (
                <button
                  type="button"
                  aria-label={t('Focus stream from {name}', { name })}
                  title={t('Focus')}
                  onClick={focus}
                >
                  <LayoutGrid size={17} />
                </button>
              )}
              {screen?.native && !mini && toggleControls && (
                <button
                  type="button"
                  aria-label={t('Fit entire screen')}
                  onClick={() => resetZoom.current?.()}
                >
                  {t('Fit')}
                </button>
              )}
              <RequestControl control={control} />
              {!controlling && pointerEnabled && !mini && (
                <button
                  type="button"
                  aria-label={t('Point on shared screen')}
                  title={t('Point on shared screen')}
                  className="pointer-mode"
                  aria-pressed={activePointing}
                  onClick={() => setPointing(!activePointing)}
                >
                  <MousePointer2 size={17} />
                </button>
              )}
              {setMini && (
                <button
                  type="button"
                  aria-label={t(mini ? 'Restore stream' : 'Open mini player')}
                  title={t(mini ? 'Restore stream' : 'Open mini player')}
                  onClick={() => {
                    void toggleMini().catch(error);
                  }}
                >
                  {mini ? <Maximize size={17} /> : <PictureInPicture2 size={17} />}
                </button>
              )}
              {mini && !desktopMini && (
                <button
                  type="button"
                  aria-label={t('Move mini player to other corner')}
                  title={t('Move mini player to other corner')}
                  onClick={() => setOtherCorner(!otherCorner)}
                >
                  <MoveHorizontal size={17} />
                </button>
              )}
              {(mini || (setMini && !toggleControls)) &&
                !desktopMini &&
                (android
                  ? Boolean(screen?.native)
                  : Boolean(window.desktop?.setMiniWindow || document.pictureInPictureEnabled)) && (
                  <button
                    type="button"
                    aria-label={t('Float above other apps')}
                    title={t('Float above other apps')}
                    onClick={() => {
                      void floatOutside().catch(error);
                    }}
                  >
                    <ExternalLink size={16} />
                  </button>
                )}
              {!mini && (
                <button
                  aria-label={t(isFullscreen ? 'Exit fullscreen stream' : 'Fullscreen stream')}
                  onClick={toggleFullscreen}
                >
                  {isFullscreen ? <Minimize size={17} /> : <Maximize size={17} />}
                </button>
              )}
              <button aria-label={t('Stop watching stream')} onClick={close}>
                <X size={17} />
              </button>
            </span>
          </div>
        </div>
      ) : (
        <ConnectingStream cancel={close} />
      )}
      {activePointing && (
        <p className="stream-pointer-instructions" role="status">
          {t('Tap or click the video to show everyone where you’re pointing.')}
        </p>
      )}
      {(android || !hasPicture) && !mini && children}
      {focus && (
        <button
          type="button"
          className="stream-thumbnail"
          aria-label={t('Focus stream from {name}', { name })}
          onClick={focus}
        >
          <MonitorUp size={15} />
          <bdi>{name}</bdi>
          <small className="live-badge">{t('LIVE')}</small>
        </button>
      )}
    </div>
  );

  return browser ? (
    <dialog
      ref={expandedDialog}
      open
      className="web-stream-dialog"
      data-primary={primary}
      aria-label={name}
      onCancel={e => {
        e.preventDefault();
        void toggleFullscreen();
      }}
    >
      {player}
    </dialog>
  ) : (
    player
  );
}
