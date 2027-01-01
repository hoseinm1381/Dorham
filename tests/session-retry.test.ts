import { afterEach, expect, it, vi } from 'vitest';
import { useAuthSession } from '../apps/web/src/useAuthSession';

const { request, effects } = vi.hoisted(() => ({
  request: vi.fn(), effects: [] as Array<() => void | (() => void)>,
}));
vi.mock('react', () => ({
  useState: (initial: unknown) => [initial, vi.fn()],
  useRef: (current: unknown) => ({ current }),
  useEffect: (effect: () => void | (() => void)) => { effects.push(effect); },
}));
vi.mock('../apps/web/src/api', () => ({ request, initialize: async () => {}, serverUrl: () => 'https://example.test' }));
vi.mock('../apps/web/src/android-return', () => ({ restoringAndroidAccount: true }));
vi.mock('../apps/web/src/AndroidNotifications', () => ({}));
vi.mock('../apps/web/src/i18n', () => ({}));
vi.mock('../apps/web/src/LiveStatus', () => ({}));
vi.mock('../apps/web/src/useConversationDraft', () => ({}));
vi.mock('../apps/web/src/launch-route', () => ({ routeState: () => null, launchRoute: async () => true }));
vi.mock('../apps/web/src/offline-storage', () => ({ rememberedAccount: () => null }));
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); effects.length = 0; });

it('shares one slow session check across startup, polling and online notifications and retries after failure', async () => {
  vi.useFakeTimers();
  vi.stubGlobal('navigator', { onLine: true });
  vi.stubGlobal('document', { visibilityState: 'visible' });
  vi.stubGlobal('window', new EventTarget());
  let reject!: (e: Error) => void;
  request.mockImplementation(() => new Promise((_resolve, no) => { reject = no; }));
  useAuthSession({
    serverId: null, setServerId: vi.fn(), setConversationId: vi.fn(), onError: vi.fn(),
    onSnapshotUpdated: vi.fn(), onSessionCleared: vi.fn(),
  });
  const cleanups = effects.map(effect => effect());
  try {
    await vi.advanceTimersByTimeAsync(17000);
    window.dispatchEvent(new Event('online'));
    expect(request).toHaveBeenCalledExactlyOnceWith('/auth/me');
    reject(new Error('offline'));
    await vi.advanceTimersByTimeAsync(8000);
    expect(request).toHaveBeenCalledTimes(2);
  } finally {
    for (const cleanup of cleanups) cleanup?.();
  }
});
