import { useEffect, useId, useRef, useState, type RefObject } from 'react';
import { registerPlugin } from '@capacitor/core';
import type { RemoteScreen } from '@dorham/media';
import { t } from './i18n';
import type { StreamPointer } from './StreamAudience';
import { pictureIn, usePictureTouch, type Picture } from './native-picture';
interface DorhamMediaVideoPlugin {
  enterStreamMini(options: { id: string }): Promise<void>;
  setVideoPointer(options: { id: string; marker: StreamPointer | null }): Promise<void>;
  addListener(
    eventName: 'videoView',
    listener: (event: { id: string; ready: boolean; width?: number; height?: number }) => void,
  ): Promise<{ remove(): Promise<void> }>;
  setVideoView(options: Record<string, unknown>): Promise<void>;
  removeVideoView(options: { id: string }): Promise<void>;
}
const media = registerPlugin<DorhamMediaVideoPlugin>('DorhamMedia');

export function NativeScreenSurface({
  screen,
  controlling,
  onReady,
  marker,
  point,
  enterMini,
  watch,
  controlsVisible,
  resetZoom,
}: {
  screen: RemoteScreen;
  controlling?: boolean;
  onReady?: (ready: boolean) => void;
  watch?: () => void;
  controlsVisible?: boolean;
  resetZoom?: RefObject<(() => void) | null>;
  marker?: StreamPointer;
  point?: (x: number, y: number) => void;
  enterMini?: RefObject<(() => Promise<void>) | null>;
}) {
  const id = useId(), surface = useRef<HTMLDivElement>(null), [ready, setReady] = useState(false), [failed, setFailed] = useState(false);
  useEffect(() => { onReady?.(ready && !failed); return () => onReady?.(false); }, [onReady, ready, failed]);
  const dimensions = useRef({ width: 0, height: 0 });
  const box = useRef<Picture>({ width: 0, height: 0, left: 0, top: 0 });
  const scheduleMeasure = useRef<() => void>(() => {});
  const touch = usePictureTouch(current => ({ box: box.current, picture: pictureIn(box.current, dimensions.current, current) }), () => scheduleMeasure.current());
  useEffect(() => {
    touch.reset();
    if (resetZoom) resetZoom.current = touch.reset;
    return () => { if (resetZoom) resetZoom.current = null; };
  }, [screen.leaseId, Boolean(watch), Boolean(point), resetZoom]);
  useEffect(() => {
    if (!enterMini || !ready) return;
    enterMini.current = async () => { await media.enterStreamMini({ id }); };
    return () => { enterMini.current = null; };
  }, [enterMini, ready, id]);
  useEffect(() => {
    if (ready) void media.setVideoPointer({ id, marker: marker || null }).catch(() => {});
  }, [id, marker, ready]);
  useEffect(() => {
    let disposed = false, frame = 0, previous = '', handle: { remove(): Promise<void> } | undefined;
    const viewport = window.visualViewport;
    setReady(false); setFailed(false); dimensions.current = { width: 0, height: 0 };
    void media.addListener('videoView', (event: { id: string; ready: boolean; width?: number; height?: number }) => {
      if (disposed || event.id !== id) return;
      dimensions.current = { width: event.width || 0, height: event.height || 0 };
      setReady(event.ready); scheduleMeasure.current();
    }).then((value: typeof handle) => { if (disposed) void value?.remove(); else handle = value; }).catch(() => { if (!disposed) setFailed(true); });
    const measure = () => {
      frame = 0; const element = surface.current, rect = element?.getBoundingClientRect(); if (!rect || !element || disposed) return;
      const viewportLeft = viewport?.offsetLeft ?? 0, viewportTop = viewport?.offsetTop ?? 0;
      let left = Math.max(viewportLeft, rect.left), top = Math.max(viewportTop, rect.top);
      let right = Math.min(viewportLeft + (viewport?.width ?? innerWidth), rect.right), bottom = Math.min(viewportTop + (viewport?.height ?? innerHeight), rect.bottom);
      const expanded = document.querySelector('.android-stream-expanded');
      for (let parent = element.parentElement; parent; parent = parent.parentElement) {
        const style = getComputedStyle(parent);
        if (style.display !== 'contents' && (style.overflowX !== 'visible' || style.overflowY !== 'visible')) {
          const box = parent.getBoundingClientRect();
          if (style.overflowX !== 'visible') { left = Math.max(left, box.left); right = Math.min(right, box.right); }
          if (style.overflowY !== 'visible') { top = Math.max(top, box.top); bottom = Math.min(bottom, box.bottom); }
        }
        if (parent === expanded) break;
      }
      const scrim = document.querySelector('.mobile-scrim');
      const covered = document.querySelector('dialog[open],.member-context-menu') || scrim?.getClientRects().length || (expanded && !expanded.contains(element));
      box.current = { left, top, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
      const picture = pictureIn(box.current, dimensions.current, touch.view.current);
      const value = {
        id,
        userId: screen.userId,
        leaseId: screen.leaseId,
        local: screen.native?.local === true,
        x: picture.left - viewportLeft,
        y: picture.top - viewportTop,
        width: picture.width,
        height: picture.height,
        clipX: left - viewportLeft,
        clipY: top - viewportTop,
        clipWidth: Math.max(0, right - left),
        clipHeight: Math.max(0, bottom - top),
        visible: !document.hidden && !covered && right > left && bottom > top,
      };
      const next = JSON.stringify(value); if (next === previous) return; previous = next;
      void media.setVideoView(value).catch(() => { if (!disposed) setFailed(true); });
    };
    const schedule = () => { if (!frame) frame = requestAnimationFrame(measure); };
    scheduleMeasure.current = schedule;
    const resumed = () => { previous = ''; schedule(); };
    const resize = new ResizeObserver(schedule); if (surface.current) resize.observe(surface.current);
    const mutation = new MutationObserver(schedule);
    mutation.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['open', 'class', 'hidden'] });
    mutation.observe(document.documentElement, { attributes: true, attributeFilter: ['dir'] });
    viewport?.addEventListener('resize', schedule);
    viewport?.addEventListener('scroll', schedule);
    window.addEventListener('resize', schedule);
    document.addEventListener('scroll', schedule, true);
    document.addEventListener('visibilitychange', schedule);
    window.addEventListener('dorham-app-state', resumed);
    schedule();
    return () => {
      disposed = true;
      scheduleMeasure.current = () => {};
      cancelAnimationFrame(frame);
      resize.disconnect();
      mutation.disconnect();
      viewport?.removeEventListener('resize', schedule);
      viewport?.removeEventListener('scroll', schedule);
      window.removeEventListener('resize', schedule);
      document.removeEventListener('scroll', schedule, true);
      document.removeEventListener('visibilitychange', schedule);
      window.removeEventListener('dorham-app-state', resumed);
      void handle?.remove();
      void media.removeVideoView({ id }).catch(() => {});
    };
  }, [id, screen.leaseId, screen.userId, screen.native?.local]);
  return (
    <div className="native-video-surface">
      <div className="native-video-status" data-ready={ready && !failed} role="status">
        {t(failed ? 'Video could not be displayed. Reopen this stream.' : ready ? 'Video connected' : 'Connecting to screen…')}
      </div>
      <div
        ref={surface}
        className={`native-video-frame ${point ? 'pointer-target' : ''}`}
        aria-label={t(screen.native?.local ? 'Your screen preview' : 'Shared screen')}
        onClick={event => {
          if (!point || !ready || failed || (controlling && touch.moved.current)) return;
          const { width, height } = dimensions.current;
          if (!width || !height) return;
          const picture = pictureIn(box.current, dimensions.current, touch.view.current);
          const x = (event.clientX - picture.left) / picture.width;
          const y = (event.clientY - picture.top) / picture.height;
          if (x >= 0 && x <= 1 && y >= 0 && y <= 1) point(Math.round(x * 10000), Math.round(y * 10000));
        }}
      >
        {watch && (!point || controlling) && (
          <button
            type="button"
            className="stream-tap-surface native-picture-touch"
            {...touch.handlers}
            aria-expanded={controlling ? undefined : controlsVisible}
            aria-label={
              controlling
                ? t('Control shared screen')
                : t(controlsVisible ? 'Hide player controls' : 'Show player controls')
            }
            onClick={event => {
              if (!controlling && (!event.detail || !touch.moved.current)) watch();
            }}
          />
        )}
      </div>
    </div>
  );
}
