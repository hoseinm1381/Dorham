import { expect, it, vi } from 'vitest';

const bridge = vi.hoisted(() => ({
  check: vi.fn(), install: vi.fn(), prepare: vi.fn(async () => undefined),
  setInfo: vi.fn(), current: null as unknown, status: { state: 'idle', progress: 0, sha256: '' },
}));
vi.mock('@capacitor/core', () => ({
  Capacitor: { getPlatform: () => 'android' },
  registerPlugin: () => bridge,
}));
vi.mock('react', async importOriginal => ({
  ...await importOriginal<typeof import('react')>(),
  useRef: (current: unknown) => ({ current }),
  useEffect: () => {},
  useCallback: (callback: unknown) => callback,
  useState: (initial: unknown) => initial === null
    ? [bridge.current, bridge.setInfo]
    : [typeof initial === 'function' ? initial() : bridge.status, vi.fn()],
}));

import { ReleaseProvider } from '../apps/web/src/ReleaseProvider';

function provider() {
  return ReleaseProvider({ children: null }).props.value as {
    refresh(): Promise<boolean>;
    install(): Promise<void>;
    status: { state: string };
  };
}

it('signals offline checks to the caller, clears stale metadata, and coalesces concurrent checks', async () => {
  bridge.check.mockRejectedValueOnce(Error('offline'));
  const release = provider();
  expect(await Promise.all([release.refresh(), release.refresh()])).toEqual([false, false]);
  expect(bridge.check).toHaveBeenCalledTimes(1);
  expect(bridge.setInfo).toHaveBeenCalledWith(null);
});

it('binds automatic preparation and installation to the reviewed APK and ignores stale progress', async () => {
  const file = { available: true, current: '3.0.5', latest: '3.0.6', sha256: 'a'.repeat(64) };
  bridge.current = file;
  bridge.check.mockResolvedValueOnce(file);
  bridge.status = { state: 'ready', progress: 100, sha256: 'b'.repeat(64) };
  const release = provider();
  expect(release.status.state).toBe('idle');
  expect(await release.refresh()).toBe(true);
  expect(bridge.prepare).toHaveBeenCalledWith({ version: file.latest, sha256: file.sha256, automatic: true });
  bridge.status.sha256 = file.sha256;
  await provider().install();
  expect(bridge.install).toHaveBeenCalledWith({ version: file.latest, sha256: file.sha256, cacheOnly: true });
});
