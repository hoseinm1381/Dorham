import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { OutboxRetries } from '../apps/web/src/outbox-retry';
import { confirmMessageDelivery } from '../apps/web/src/message-delivery';
import { downloadAttachment, request, uploadAttachment } from '../apps/web/src/api';

vi.mock('@capacitor/core', () => ({ Capacitor: { isNativePlatform: () => false, getPlatform: () => 'web' }, registerPlugin: () => ({}) }));
const partial = vi.hoisted(() => vi.fn(async (..._args: unknown[]) => {}));
vi.mock('../apps/web/src/offline-storage', () => ({
  storageScope: () => 'test', saveUpload: async () => {}, removeLocal: async () => {},
  readLocal: async () => undefined, savePartialMedia: partial,
}));
beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('window', new EventTarget());
});
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); vi.clearAllMocks(); });
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });

it('allows another conversation through during backoff while keeping retries ordered', () => {
  const retries = new OutboxRetries();
  const rows = ['a', 'a', 'b'].map((conversationId, i) => ({ conversationId, requestId: String(i) }));
  retries.defer('0', { status: 503 }, 0);
  expect(retries.next(rows, 100)?.item).toBe(rows[2]);
  expect(retries.next(rows.slice(0, 2), 100)?.delay).toBeGreaterThan(0);
  expect(retries.next(rows, 2500)?.item).toBe(rows[0]);
  expect(retries.defer('0', { status: 403 }, 3000)).toBe(false);
});

it('limits malformed successful responses, including wrong receipts, across online events', async () => {
  const retries = new OutboxRetries();
  vi.stubGlobal('fetch', vi.fn(async () => new Response('{')));
  const error = await request('/messages', {}).catch(e => e);
  expect(error).toMatchObject({ status: 200, code: 'INVALID_RESPONSE' });
  for (let i = 0; i < 3; i++) {
    expect(retries.defer('id', error, 0)).toBe(true);
    retries.resume();
  }
  const invalid = await Promise.resolve().then(() => confirmMessageDelivery({}, 'a', 'user', 'id')).catch(e => e);
  expect(retries.defer('id', invalid, 0)).toBe(false);
  expect(retries.defer('other', new TypeError('fetch failed'), 0)).toBe(true);
});

const file = new File(['data'], 'file.txt');
const draft = { file, requestId: 'req', reserved: { id: 'id', resumable: true, state: 'waiting', expiresAt: 0 } };

it('rechecks upload position through a lost status request and does not repeat a committed patch', async () => {
  const fetch = vi.fn()
    .mockRejectedValueOnce(new TypeError('offline'))
    .mockResolvedValueOnce(json({ offset: 0, state: 'waiting' }))
    .mockRejectedValueOnce(new TypeError('lost patch response'))
    .mockResolvedValueOnce(json({}, 503))
    .mockResolvedValueOnce(json({ offset: 4, state: 'ready' }));
  vi.stubGlobal('fetch', fetch);
  const result = uploadAttachment(file, 'cv', undefined, undefined, draft);
  await vi.advanceTimersByTimeAsync(5000);
  await expect(result).resolves.toMatchObject({ id: 'id' });
  expect(fetch.mock.calls.map(c => c[1].method)).toEqual(['GET', 'GET', 'PATCH', 'GET', 'GET']);
});

it('does not retry a forbidden offset read', async () => {
  const fetch = vi.fn().mockResolvedValueOnce(json({}, 403));
  vi.stubGlobal('fetch', fetch);
  await expect(uploadAttachment(file, 'cv', undefined, undefined, draft)).rejects.toMatchObject({ status: 403 });
  expect(fetch).toHaveBeenCalledOnce();
});

it('resets the idle download deadline on progress, then retains a partial download', async () => {
  const fetch = vi.fn(async (url: string, { signal }: { signal: AbortSignal }) => {
    if (url.endsWith('/auth/renew')) return json({});
    return new Response(new ReadableStream({
      start(controller) {
        setTimeout(() => controller.enqueue(new Uint8Array([1, 2])), 30000);
        signal.addEventListener('abort', () => controller.error(signal.reason), { once: true });
      },
    }), { headers: { ETag: '"v1"', 'Content-Length': '10' } });
  });
  vi.stubGlobal('fetch', fetch);
  const completed = expect(downloadAttachment('id', 'photo.jpg')).rejects.toThrow('Download paused');
  await vi.advanceTimersByTimeAsync(50000);
  expect(partial).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(26000);
  await completed;
  expect(partial).toHaveBeenCalledWith('test', 'partial:id', expect.objectContaining({ size: 2 }), '"v1"', undefined);
});
