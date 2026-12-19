import { afterEach, expect, it, vi } from 'vitest';

const secrets = vi.hoisted(() => ({ get: vi.fn(), set: vi.fn(), previousClient: vi.fn() }));
vi.mock('@capacitor/core', () => ({
  Capacitor: { isNativePlatform: () => true, getPlatform: () => 'android' },
  registerPlugin: (name: string) => name === 'DorhamSecrets' ? secrets : {},
}));

afterEach(() => {
  vi.resetModules();
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

it.each([true, false])('returns from 2.7.4 with signedIn=%s without touching the vault', async signedIn => {
  const server = 'https://dorhamapp.ir';
  const values = new Map([['dorham.server', 'https://old.example'], ['dorham-account:' + server, 'someone-else']]);
  vi.stubGlobal('localStorage', {
    getItem: values.get.bind(values), setItem: values.set.bind(values), removeItem: values.delete.bind(values),
  });
  secrets.previousClient.mockResolvedValue({nativeClient: true, signedIn, autoUpdate: false});
  const migration = await import('../apps/web/src/android-return');
  await migration.prepareAndroidReturn();
  expect(values.get('dorham.server')).toBe(server);
  expect(values.has('dorham-account:' + server)).toBe(false);
  expect(values.get('dorham.auto-update')).toBe('false');
  expect(migration.restoringAndroidAccount).toBe(signedIn);
  values.set('dorham-account:' + server, 'confirmed');
  values.set('dorham.auto-update', 'true');
  await migration.prepareAndroidReturn();
  expect(values.get('dorham-account:' + server)).toBe('confirmed');
  expect(values.get('dorham.auto-update')).toBe('true');
  expect(secrets.set).not.toHaveBeenCalled();
  expect(secrets.get).not.toHaveBeenCalled();
});

it('keeps the custom server of a direct 2.6.4 upgrade', async () => {
  secrets.previousClient.mockResolvedValue({nativeClient:false});
  const {api} = await android('previous');
  await (await import('../apps/web/src/android-return')).prepareAndroidReturn();
  expect(api.serverUrl()).toBe('https://saved.example');
  expect(secrets.set).not.toHaveBeenCalled();
});

const reply = (body: object, status = 200) => new Response(JSON.stringify(body), { status });
const expired = () => reply({ error: { code: 'UNAUTHENTICATED' } }, 401);
const tokens = { accessToken: 'access', refreshToken: 'rotated', csrf: 'proof', user: { id: 'existing' } };
async function android(saved: string | null) {
  const fetch = vi.fn();
  vi.stubGlobal('window', { dispatchEvent: vi.fn() });
  vi.stubGlobal('localStorage', { getItem: (key: string) => key === 'dorham.server' ? 'https://saved.example' : null });
  vi.stubGlobal('fetch', fetch);
  secrets.get.mockImplementation(async () => ({ value: saved }));
  secrets.set.mockImplementation(async ({ value }) => { saved = value; });
  const api = await import('../apps/web/src/api');
  await api.initialize();
  return { api, fetch, read: () => saved };
}

it.each(['plain', 'pending'])('resumes a 2.6.4 %s credential after an interrupted Android upgrade', async mode => {
  const rotation = { id: 'pending-id', proof: 'x'.repeat(43) };
  const { api, read, fetch } = await android(mode === 'plain' ? 'previous' : JSON.stringify({ token: 'previous', rotation }));
  fetch.mockResolvedValueOnce(expired()).mockRejectedValueOnce(new TypeError('offline'))
    .mockResolvedValueOnce(expired()).mockResolvedValueOnce(reply(tokens)).mockResolvedValueOnce(reply({ user: tokens.user }));
  await expect(api.request('/auth/me')).rejects.toThrow();
  expect(read()).toContain('previous');
  expect(fetch.mock.calls[1][0]).toBe('https://saved.example/api/v1/auth/refresh-safe');
  if (mode === 'pending') expect(JSON.parse(fetch.mock.calls[1][1].body)).toEqual({
    refreshToken: 'previous', requestId: rotation.id, retryProof: rotation.proof,
  });
  await expect(api.request('/auth/me')).resolves.toEqual({ user: tokens.user });
  expect(fetch.mock.calls[3][1].body).toBe(fetch.mock.calls[1][1].body);
  expect(read()).toBe('rotated');
  expect(window.dispatchEvent).not.toHaveBeenCalled();
});

it('does not erase an Android session while the device key is locked', async () => {
  const { api, fetch, read } = await android('previous');
  secrets.get.mockRejectedValueOnce(new Error('locked'));
  fetch.mockResolvedValueOnce(expired());
  await expect(api.request('/auth/me')).rejects.toThrow('locked');
  expect(read()).toBe('previous');
  expect(secrets.set).not.toHaveBeenCalled();
});

it.each(['login', 'guest', 'register'])('keeps the Android %s flow on the native credential store', async route => {
  const { api, fetch, read } = await android(null);
  fetch.mockResolvedValueOnce(reply(tokens));
  await api.request('/auth/' + route, { username: 'sample' });
  expect(fetch.mock.calls[0][1].headers['X-Dorham-Native']).toBe('1');
  expect(read()).toBe('rotated');
  fetch.mockResolvedValueOnce(reply({}));
  await api.signOut();
  expect(read()).toBeNull();
});
