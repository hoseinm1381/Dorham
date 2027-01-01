import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { expect, it, vi } from 'vitest';
import { releaseNotesFor } from '../apps/web/src/WhatsNew';

function worker() {
  const origin = 'https://dorham.invalid';
  const fetch = vi.fn<() => Promise<Response>>();
  const put = vi.fn();
  const cache = {
    match: async (key: string | Request) => key === './' ? new Response('saved app') : undefined,
    put,
  };
  let dispatch!: (event: object) => void;
  runInNewContext(readFileSync('apps/web/public/sw.js', 'utf8'), {
    URL, Response, fetch,
    self: {
      location: { origin },
      addEventListener(name: string, handler: typeof dispatch) {
        if (name === 'fetch') dispatch = handler;
      },
    },
    caches: { open: async () => cache, keys: async () => [] },
  });
  function navigate(path: string) {
    let response: Promise<Response> | undefined;
    dispatch({
      request: { url: origin + path, method: 'GET', mode: 'navigate' },
      respondWith(value: Promise<Response>) { response = value; },
      waitUntil() {},
    });
    return response;
  }
  return { navigate, fetch, put };
}

it('falls back to the shell only when the server or network is unavailable', async () => {
  const { navigate, fetch, put } = worker();
  fetch.mockResolvedValueOnce(new Response('bad gateway', { status: 502 }))
    .mockRejectedValueOnce(new Error('offline'))
    .mockResolvedValueOnce(new Response('forbidden', { status: 403 }))
    .mockResolvedValueOnce(new Response('new app'));
  expect(await (await navigate('/'))?.text()).toBe('saved app');
  expect(await (await navigate('/?invite=abc'))?.text()).toBe('saved app');
  expect((await navigate('/'))?.status).toBe(403);
  expect(await (await navigate('/'))?.text()).toBe('new app');
  expect(put).toHaveBeenCalledTimes(1);
});

it('leaves downloads to the browser without caching files or substituting HTML', () => {
  const { navigate, fetch, put } = worker();
  for (const path of ['/downloads/3.0.6/setup.exe', '/downloads/android.apk', '/downloads/windows.json']) {
    expect(navigate(path)).toBeUndefined();
  }
  expect(fetch).not.toHaveBeenCalled();
  expect(put).not.toHaveBeenCalled();
  expect(readFileSync('apps/web/index.html', 'utf8')).not.toContain('windows-update-252.js');
});

it('keeps recent notes for each platform and Windows patch releases', () => {
  for (const platform of ['Web', 'Android', 'Windows'] as const) {
    for (const patch of platform === 'Windows' ? [1, 2, 3, 4, 5, 6] : [5, 6]) {
      expect(releaseNotesFor(platform, '3.0.' + patch)).not.toContain('Dorham was updated.');
    }
  }
});
