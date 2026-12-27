import { beforeEach, expect, it, vi } from 'vitest';
import { pendingAndroidShare, readAndroidShare, dismissAndroidShare } from '../apps/web/src/api';

const bridge = vi.hoisted(() => ({
  pendingShare: vi.fn(), readShare: vi.fn(), dismissShare: vi.fn().mockResolvedValue(undefined),
}));
vi.mock('@capacitor/core', () => ({
  registerPlugin: () => bridge,
  Capacitor: { isNativePlatform: () => false, getPlatform: () => 'web' },
}));
beforeEach(() => vi.clearAllMocks());

it('keeps a Persian caption and a URL without reading files when no files were shared', async () => {
  const share = { id: 'a', names: [], text: 'سلام https://example.org' };
  bridge.pendingShare.mockResolvedValue(share);
  expect(await pendingAndroidShare()).toEqual(share);
  expect(await readAndroidShare(share, new AbortController().signal)).toEqual([]);
  expect(bridge.readShare).not.toHaveBeenCalled();
  dismissAndroidShare(share.id);
  expect(bridge.dismissShare).toHaveBeenCalledWith({ id: 'a' });
});

it('reassembles chunks in order and restarts offsets per file', async () => {
  const share = { id: 'b', names: ['پرونده.rar', 'README'], text: '' };
  bridge.readShare.mockResolvedValueOnce({ data: btoa('abc') })
    .mockResolvedValueOnce({ data: btoa('def') }).mockResolvedValueOnce({ done: true })
    .mockResolvedValueOnce({ data: btoa('z') }).mockResolvedValueOnce({ done: true });
  const files = await readAndroidShare(share, new AbortController().signal);
  expect(files.map(f => f.name)).toEqual(share.names);
  expect(await Promise.all(files.map(f => f.text()))).toEqual(['abcdef', 'z']);
  expect(bridge.readShare.mock.calls.map(([v]) => [v.index, v.offset])).toEqual([[0,0],[0,3],[0,6],[1,0],[1,1]]);
});

it('stops reading a cancelled share and rejects empty files', async () => {
  const share = { id: 'c', names: ['file'], text: '' };
  const job = new AbortController();
  bridge.readShare.mockImplementationOnce(() => { job.abort(); return { data: btoa('a') }; });
  await expect(readAndroidShare(share, job.signal)).rejects.toThrow();
  expect(bridge.readShare).toHaveBeenCalledTimes(1);
  bridge.readShare.mockResolvedValueOnce({ done: true });
  await expect(readAndroidShare(share, new AbortController().signal)).rejects.toThrow('Empty shared file');
});
