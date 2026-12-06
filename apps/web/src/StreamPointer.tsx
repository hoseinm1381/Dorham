import { useEffect, useState, type MouseEvent, type RefObject } from 'react';
import type { StreamPointer } from './StreamAudience';

export function streamPoint(element: HTMLElement, width: number, height: number, clientX: number, clientY: number) {
  if (!width || !height) return;
  const box = element.getBoundingClientRect();
  const scale = Math.min(box.width / width, box.height / height);
  if (!(scale > 0)) return;
  const actualWidth = width * scale, actualHeight = height * scale;
  const left = box.left + (box.width - actualWidth) / 2, top = box.top + (box.height - actualHeight) / 2;
  const x = (clientX - left) / actualWidth, y = (clientY - top) / actualHeight;
  if (x >= 0 && x <= 1 && y >= 0 && y <= 1) return { x: Math.round(x * 10000), y: Math.round(y * 10000) };
}

export function VideoPointer({ video, marker }: { video: RefObject<HTMLVideoElement | null>; marker?: StreamPointer }) {
  const [point, setPoint] = useState<{left: number; top: number}>();
  useEffect(() => {
    const element = video.current;
    if (!element || !marker) return;
    const update = () => {
      const box = element.getBoundingClientRect();
      const {videoWidth: width, videoHeight: height} = element;
      if (!width || !height) return;
      const scale = Math.min(box.width / width, box.height / height);
      setPoint({
        left: box.left + (box.width - width * scale) / 2 + marker.x * width * scale / 10000,
        top: box.top + (box.height - height * scale) / 2 + marker.y * height * scale / 10000,
      });
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    element.addEventListener('resize', update);
    window.addEventListener('scroll', update, true);
    return () => { observer.disconnect(); element.removeEventListener('resize', update); window.removeEventListener('scroll', update, true); setPoint(undefined); };
  }, [marker, video]);
  return marker && point ? <span className="live-pointer-mark" style={point} aria-hidden="true"><i/><bdi>{marker.name}</bdi></span> : null;
}

export function pointOnVideo(event: MouseEvent<HTMLVideoElement>, send?: (x: number, y: number) => void) {
  if (!send) return;
  const { videoWidth, videoHeight } = event.currentTarget;
  const point = streamPoint(event.currentTarget, videoWidth, videoHeight, event.clientX, event.clientY);
  if (point) send(point.x, point.y);
}
