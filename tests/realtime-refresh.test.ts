import { afterEach, expect, it, vi } from 'vitest';
import { realtimeRefresh } from '../apps/web/src/realtime-refresh';

afterEach(() => { vi.useRealTimers(); });

it('recovers bootstrap after socket success and coalesces repeated changes', async () => {
  vi.useFakeTimers();
  const read = vi.fn(async (_members: boolean) => {}).mockRejectedValueOnce(new Error('timeout'));
  const ready = vi.fn(), report = vi.fn();
  const sync = realtimeRefresh(read, ready, report);
  sync.connect();
  sync.changed();
  sync.changed();
  await vi.advanceTimersByTimeAsync(1999);
  expect(read).toHaveBeenCalledOnce();
  expect(ready).toHaveBeenLastCalledWith(false);
  await vi.advanceTimersByTimeAsync(1);
  expect(read.mock.calls).toEqual([[false],[true]]);
  expect(ready).toHaveBeenLastCalledWith(true);
  expect(report).toHaveBeenCalledOnce();
  sync.unavailable();
  expect(ready).toHaveBeenLastCalledWith(false);
  sync.stop();
  await vi.advanceTimersByTimeAsync(60000);
  expect(read).toHaveBeenCalledTimes(2);
});

it('ignores a previous socket response and does not loop on auth refusal', async () => {
  vi.useFakeTimers();
  let release!: () => void;
  const ready = vi.fn();
  const read = vi.fn(async () => {}).mockImplementationOnce(() => new Promise<void>(resolve => { release = resolve; }))
    .mockRejectedValueOnce({ status: 403 });
  const sync = realtimeRefresh(read, ready, vi.fn());
  sync.connect();
  sync.stop();
  sync.connect();
  release();
  await vi.advanceTimersByTimeAsync(60000);
  expect(read).toHaveBeenCalledTimes(2);
  expect(ready).not.toHaveBeenCalledWith(true);
});
