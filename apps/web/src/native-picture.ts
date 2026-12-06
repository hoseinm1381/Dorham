import { useRef, type PointerEvent } from 'react';

type Point = { x: number; y: number };
export type Picture = { width: number; height: number; left: number; top: number };
type View = { scale: number; x: number; y: number };
export const fitView: View = { scale: 1, x: 0, y: 0 };
const clamp = (value: number, min: number, max: number) => Math.max(min, Math.min(max, value));

export function pictureIn(box: Picture, source: { width: number; height: number }, view: View): Picture {
  if (!source.width || !source.height) return box;
  const factor = Math.min(box.width / source.width, box.height / source.height) * view.scale;
  const width = source.width * factor, height = source.height * factor;
  const offset = (size: number, available: number, pan: number) => size <= available ? (available - size) / 2 : clamp((available - size) / 2 + pan, available - size, 0);
  return { width, height, left: box.left + offset(width, box.width, view.x), top: box.top + offset(height, box.height, view.y) };
}

// Keep the source pixel under the pinch midpoint as fingers spread or translate.
export function usePictureTouch(layout: (current: View) => { box: Picture; picture: Picture }, update: () => void) {
  const view = useRef(fitView), fingers = useRef(new Map<number, Point>()), moved = useRef(false);
  const position = (event: PointerEvent) => ({ x: event.clientX, y: event.clientY });
  const reset = () => { view.current = fitView; update(); };
  const handlers = {
    onPointerDown(event: PointerEvent<HTMLButtonElement>) {
      if (!fingers.current.size) moved.current = false;
      fingers.current.set(event.pointerId, position(event));
      if (fingers.current.size > 1) moved.current = true;
      event.currentTarget.setPointerCapture(event.pointerId);
    },
    onPointerMove(event: PointerEvent<HTMLButtonElement>) {
      if (!fingers.current.has(event.pointerId)) return;
      const before = [...fingers.current.values()];
      fingers.current.set(event.pointerId, position(event));
      const after = [...fingers.current.values()];
      if (after.length > 2 || (after.length === 1 && view.current.scale === 1)) return;
      const center = ([a, b = a]: Point[]) => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
      const distance = ([a, b]: Point[]) => Math.max(1, Math.hypot(b.x - a.x, b.y - a.y));
      const from = center(before), to = center(after);
      if (from.x === to.x && from.y === to.y && after.length === 1) return;
      const scale = clamp(view.current.scale * (after.length === 2 ? distance(after) / distance(before) : 1), 1, 4);
      const { box, picture } = layout(view.current);
      if (!picture.width || !picture.height) return;
      const ratio = scale / view.current.scale;
      view.current = { scale, x: to.x - (from.x - picture.left) * ratio - box.left - (box.width - picture.width * ratio) / 2,
        y: to.y - (from.y - picture.top) * ratio - box.top - (box.height - picture.height * ratio) / 2 };
      moved.current = true;
      update();
    },
    onLostPointerCapture(event: PointerEvent) { fingers.current.delete(event.pointerId); },
  };
  return { view, reset, handlers, moved };
}
