import { describe, expect, it, vi } from 'vitest';
import { fitView, pictureIn, usePictureTouch } from '../apps/web/src/native-picture';
vi.mock('react', () => ({ useRef: (current: unknown) => ({ current }) }));

describe('Android screen share viewport', () => {
  for (const [width, height] of [[390, 844], [844, 390], [320, 180]]) {
    for (const [sw, sh] of [[1920, 1080], [1080, 1920], [3440, 1440], [800, 800]]) {
      it(`keeps all four corners of ${sw}×${sh} inside ${width}×${height}`, () => {
        const box = { width, height, left: 17, top: 34 };
        const frame = pictureIn(box, { width: sw, height: sh }, fitView);
        expect(frame.width / frame.height).toBeCloseTo(sw / sh);
        expect(frame.left - box.left).toBeCloseTo((width - frame.width) / 2);
        expect(frame.top - box.top).toBeCloseTo((height - frame.height) / 2);
        expect(frame.width).toBeLessThanOrEqual(width + 0.00001);
        expect(frame.height).toBeLessThanOrEqual(height + 0.00001);
        expect(Math.max(frame.width / width, frame.height / height)).toBeCloseTo(1);
      });
    }
  }
  it('pins the gesture midpoint, bounds panning, and restores Fit', () => {
    const box = { left: 0, top: 0, width: 400, height: 300 };
    const source = { width: 800, height: 600 };
    const touch = usePictureTouch(view => ({ box, picture: pictureIn(box, source, view) }), () => {});
    const event = (id: number, x: number, y: number) => ({ pointerId: id, clientX: x, clientY: y, currentTarget: { setPointerCapture() {} } }) as unknown as React.PointerEvent<HTMLButtonElement>;
    touch.handlers.onPointerDown(event(1, 100, 100));
    touch.handlers.onPointerDown(event(2, 200, 100));
    touch.handlers.onPointerMove(event(2, 300, 100));
    const enlarged = pictureIn(box, source, touch.view.current);
    expect(enlarged).toEqual({ left: -100, top: -100, width: 800, height: 600 });
    touch.handlers.onLostPointerCapture(event(2, 300, 100));
    touch.handlers.onPointerMove(event(1, 990, 990));
    expect(pictureIn(box, source, touch.view.current)).toMatchObject({ left: 0, top: 0 });
    touch.reset();
    expect(pictureIn(box, source, touch.view.current)).toEqual(box);
  });
});
