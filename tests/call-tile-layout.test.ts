import { describe, expect, it } from 'vitest';
import { fitCallTiles } from '../apps/web/src/call-tile-layout';

describe('call tile fitting', () => {
  it('fills each row without empty cells across phone, chat and wide desktop stages', () => {
    for (const [width, height] of [[288, 400], [368, 660], [618, 210], [466, 580], [960, 520], [1500, 850], [2300, 900]]) {
      for (const video of [false, true]) {
        for (let count = 1; count <= 16; count++) {
          const layout = fitCallTiles(count, width, height, video);
          expect(layout.spans).toHaveLength(count);
          const rows: number[] = [];
          let filled = 0, members = 0;
          for (const span of layout.spans) {
            filled += span;
            members++;
            expect(filled).toBeLessThanOrEqual(layout.columns);
            if (filled === layout.columns) {
              const tileWidth = (width - (members - 1) * 8) / members;
              expect(tileWidth).toBeGreaterThanOrEqual(video ? 210 : 132);
              rows.push(members);
              filled = members = 0;
            }
          }
          expect(filled).toBe(0);
          expect(rows).toHaveLength(layout.rows);
          expect(Math.max(...rows) - Math.min(...rows)).toBeLessThanOrEqual(1);
        }
      }
    }
  });

  it('fits a trio side by side in landscape and stacks it in portrait', () => {
    const landscape = fitCallTiles(3, 840, 220, true);
    const portrait = fitCallTiles(3, 360, 660, true);
    expect(landscape.rows).toBe(1);
    expect(portrait.rows).toBe(3);
  });

  it('avoids shallow full-width strips in a tall desktop call', () => {
    expect(fitCallTiles(3, 804, 784, false).spans).toEqual([1, 1, 2]);
  });
});
