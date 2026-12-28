import { beforeEach, describe, expect, it, vi } from 'vitest';

const api = vi.hoisted(() => ({
  downloadAttachment: vi.fn(),
}));
const storage = vi.hoisted(() => {
  let scope = '["https://dorhamapp.ir","user-1"]';
  const listeners = new Set<() => void>();
  return {
    getScope: () => scope,
    setScope: (next: string) => {
      scope = next;
      for (const listener of listeners) listener();
    },
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
  };
});

vi.mock('../apps/web/src/api', () => ({
  downloadAttachment: api.downloadAttachment,
}));
vi.mock('../apps/web/src/offline-storage', () => ({
  storageScope: () => storage.getScope(),
  subscribeStorage: (listener: () => void) => storage.subscribe(listener),
}));

import {
  enqueueAndroidDownload,
  getAndroidDownloadsSnapshot,
  pauseAndroidDownload,
  removeAndroidDownload,
} from '../apps/web/src/android-transfer-queue';

describe('android-transfer-queue', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    storage.setScope(`["https://dorhamapp.ir","user-${Math.random()}"]`);
  });

  it('retains a paused download after 13+ subsequent successful downloads', async () => {
    // 1. Start and pause the first download.
    api.downloadAttachment.mockImplementationOnce(
      (_id: string, _name: string, _conv: string, _onProgress: (p: number) => void, signal: AbortSignal) =>
        new Promise((_resolve, reject) => {
          signal.addEventListener('abort', () => reject(new Error('aborted')), { once: true });
        }),
    );

    enqueueAndroidDownload('paused-1', 'archive.zip', 'conv-1', false);
    pauseAndroidDownload('paused-1');

    await vi.waitFor(() => {
      const paused = getAndroidDownloadsSnapshot().find(j => j.id === 'paused-1');
      expect(paused?.state).toBe('paused');
    });

    // 2. Run 15 successful downloads after the paused download.
    api.downloadAttachment.mockResolvedValue({ handle: 'h-ok' });
    for (let i = 1; i <= 15; i++) {
      enqueueAndroidDownload(`ok-${i}`, `file-${i}.bin`, 'conv-1', false);
      await vi.waitFor(() => {
        const job = getAndroidDownloadsSnapshot().find(j => j.id === `ok-${i}`);
        expect(job?.state).toBe('saved');
      });
    }

    // 3. The paused download must NOT have been evicted!
    const snapshot = getAndroidDownloadsSnapshot();
    const paused = snapshot.find(j => j.id === 'paused-1');
    expect(paused).toBeDefined();
    expect(paused?.state).toBe('paused');

    // 4. Saved history remains bounded (total jobs <= 13).
    expect(snapshot.length).toBeLessThanOrEqual(13);

    // 5. Resuming the paused download succeeds.
    enqueueAndroidDownload('paused-1', 'archive.zip', 'conv-1', false);
    await vi.waitFor(() => {
      expect(getAndroidDownloadsSnapshot().find(j => j.id === 'paused-1')?.state).toBe('saved');
    });
  });

  it('caps concurrent non-saved downloads at 8 and allows dismissing paused entries', async () => {
    api.downloadAttachment.mockImplementation(
      (_id: string, _name: string, _conv: string, _onProgress: (p: number) => void, signal: AbortSignal) =>
        new Promise((_resolve, reject) => {
          signal.addEventListener('abort', () => reject(new Error('aborted')), { once: true });
        }),
    );

    for (let i = 1; i <= 8; i++) {
      enqueueAndroidDownload(`pending-${i}`, `f-${i}.bin`, 'conv-1', false);
    }
    expect(() => enqueueAndroidDownload('pending-9', 'f-9.bin', 'conv-1', false))
      .toThrow('Pause or finish a download before adding another.');

    pauseAndroidDownload('pending-1');
    await vi.waitFor(() => {
      expect(getAndroidDownloadsSnapshot().find(j => j.id === 'pending-1')?.state).toBe('paused');
    });
    removeAndroidDownload('pending-1');
    expect(getAndroidDownloadsSnapshot().find(j => j.id === 'pending-1')).toBeUndefined();
  });
});
