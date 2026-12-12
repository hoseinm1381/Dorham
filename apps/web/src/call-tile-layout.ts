import { useLayoutEffect, useRef, useState, type CSSProperties } from 'react';

const gap = 8;

export function fitCallTiles(count: number, width: number, height: number, video: boolean) {
  const minWidth = video ? 210 : 132;
  const minHeight = video ? 124 : 98;
  const ratio = video ? 16 / 9 : 1.65;
  const maxColumns = Math.max(1, Math.floor((width + gap) / (minWidth + gap)));
  let best: { score: number; rows: number; shortRow: number; extra: number } | undefined;
  for (let rows = Math.ceil(count / maxColumns); rows <= count && rows > 0; rows++) {
    const shortRow = Math.floor(count / rows);
    const extra = count % rows;
    const narrowest = (width + gap) / (shortRow + Number(extra > 0)) - gap;
    const rowHeight = Math.max(minHeight, (height + gap) / rows - gap);
    const widest = (width + gap) / shortRow - gap;
    // Maximize the smallest tile's usable area while avoiding shallow strips and scrolling.
    const fittedHeight = Math.min(rowHeight, narrowest / ratio);
    const overflow = Math.max(0, rows * (minHeight + gap) - gap - height);
    const excessWidth = Math.max(0, widest / rowHeight / ratio - 1);
    const score = fittedHeight ** 2 / (1 + 0.6 * excessWidth + overflow / Math.max(height, minHeight));
    if (!best || score > best.score) best = { score, rows, shortRow, extra };
  }
  if (!best) return { columns: 1, rows: 1, minHeight, spans: [] };
  const { rows, shortRow, extra } = best;
  // Balanced row sizes are consecutive, so their product is a common grid span.
  const columns = extra ? shortRow * (shortRow + 1) : shortRow;
  const spans = Array.from({ length: rows }, (_, index) => {
    const size = shortRow + Number(index < extra);
    return Array<number>(size).fill(columns / size);
  }).flat();
  return { columns, rows, minHeight, spans };
}

export function useCallTileGrid(count: number, enabled: boolean, video = false) {
  const ref = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element || !enabled) return;
    const resize = () => {
      const { offsetWidth: width, offsetHeight: height } = element;
      setSize(old => old.width === width && old.height === height ? old : { width, height });
    };
    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(element);
    return () => observer.disconnect();
  }, [enabled]);
  const { columns, rows, minHeight, spans } = fitCallTiles(count, size.width, size.height, video);
  const style: CSSProperties | undefined = enabled ? {
    gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
    gridTemplateRows: `repeat(${rows}, minmax(${minHeight}px, 1fr))`,
  } : undefined;
  const cellStyle = (index: number): CSSProperties | undefined => enabled ? { gridColumn: `span ${spans[index] || 1}` } : undefined;
  return { ref, style, cellStyle };
}
