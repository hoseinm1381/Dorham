import { test, expect, type Page } from '@playwright/test';
import { completeRecovery } from './recovery-helper';
import { existsSync } from 'node:fs';
import { writeFile } from 'node:fs/promises';
import { resolve, sep } from 'node:path';
import webPackage from '../../apps/web/package.json' with { type: 'json' };
test.use({ trace: 'off', video: 'off', actionTimeout: 12000 });
async function api(page: Page, route: string, body?: object) { return page.evaluate(async ({ route, body }) => { const me = await (await fetch('/api/v1/auth/me')).json(), response = await fetch('/api/v1' + route, { method: body ? 'POST' : 'GET', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': me.csrf }, body: body ? JSON.stringify({ requestId: crypto.randomUUID(), ...body }) : undefined }); if (!response.ok) throw Error('API ' + response.status); return response.json(); }, { route, body }); }
async function register(page: Page, name: string) { await page.goto('/'); await page.getByRole('button', { name: 'Create an account', exact: true }).click(); await page.getByLabel('Display name', { exact: true }).fill(name); await page.getByLabel('Username', { exact: true }).fill(name); await page.getByLabel('Password', { exact: true }).fill('Speech-fixture-password'); await page.getByRole('button', { name: 'Create account', exact: true }).click(); await completeRecovery(page); }
test('voice TTS stays checked across sends, preserves text, and respects voice and deafen', async ({ browser }) => {
  const chunks = 1;
  const contexts = await Promise.all([0, 1, 2].map(() => browser.newContext({ permissions: ['microphone'] }))), pages = await Promise.all(contexts.map(c => c.newPage()));
  try {
    for (const page of pages) await page.addInitScript(version => localStorage.setItem('dorham.whats-new-seen', version), webPackage.version);
    for (const page of pages) await page.addInitScript(() => { (window as any).__speech = []; const start = AudioBufferSourceNode.prototype.start; AudioBufferSourceNode.prototype.start = function(...args: any[]) { if (this.buffer) (window as any).__speech.push({ at: Date.now(), duration: this.buffer.duration, running: this.context.state === 'running', rms: Math.sqrt(this.buffer.getChannelData(0).reduce((n, v) => n + v * v, 0) / this.buffer.length) }); return (start as any).apply(this, args); }; });
    const suffix = Date.now().toString().slice(-6); for (let i = 0; i < 3; i++) await register(pages[i], `Tts${i}${suffix}`);
    const [first, second, outside] = pages, server = await api(first, '/servers', { name: 'Voice TTS lab' }), invite = await api(first, `/servers/${server.id}/invites`, { uses: 10 }); for (const page of [second, outside]) await api(page, '/invites/join', { code: invite.code });
    for (const page of pages) await page.getByRole('button', { name: 'Open Voice TTS lab', exact: true }).click();
    const input = first.getByRole('textbox', { name: 'Message', exact: true }), count = (page: Page) => page.evaluate(() => (window as any).__speech.length);
    await input.fill('/tts normal outside voice'); await first.getByRole('button', { name: 'Send message', exact: true }).click(); await expect(second.getByTestId('message').last()).toContainText('normal outside voice'); expect(await count(second)).toBe(0);
    await api(first, `/servers/${server.id}/channels`, { kind: 'voice', name: 'Elsewhere' }); await outside.getByRole('button', { name: 'Elsewhere', exact: true }).click();
    for (const page of [first, second]) { await page.getByRole('button', { name: 'Lounge', exact: true }).click(); await expect(page.locator('.gaming-voice')).toBeVisible(); }
    await input.fill('/tts سلام friends'); const sentAt = Date.now(); await first.getByRole('button', { name: 'Send message', exact: true }).click(); await expect.poll(() => count(second)).toBe(chunks); expect(await count(outside)).toBe(0); await expect(second.getByTestId('message').last()).toContainText('سلام friends');
    const decoded = await second.evaluate(() => (window as any).__speech[0]); expect(decoded.running).toBe(true); expect(decoded.rms).toBeGreaterThan(0.02);
    if (process.env.DORHAM_BACKEND_ENGINE === 'go') {
      expect(decoded.at - sentAt).toBeGreaterThanOrEqual(2900);
    }
    const checkbox = first.getByRole('checkbox', { name: 'Send as TTS', exact: true });
    const send = first.getByRole('button', { name: 'Send message', exact: true });
    await checkbox.check();
    await input.fill('Hello again'); await first.waitForTimeout(4100);
    const firstCheckedSend = Date.now();
    await send.click();
    await expect.poll(() => count(second)).toBe(2 * chunks);
    await expect(checkbox).toBeChecked();
    let weakAttempts = 0;
    const speechRoute = '**/api/v1/voice/tts/*/audio';
    await second.route(speechRoute, async route => {
      if (++weakAttempts === 1) {
        await route.fulfill({ status: 503 });
        return;
      }
      const response = await route.fetch();
      await new Promise(resolve => setTimeout(resolve, 10500));
      await route.fulfill({ response });
    });
    await input.fill('This should speak too');
    await first.waitForTimeout(Math.max(0, 4100 - (Date.now() - firstCheckedSend)));
    await input.press('Enter');
    await expect(second.getByTestId('message').last()).toContainText('This should speak too');
    await expect.poll(() => count(second), { timeout: 22000 }).toBe(3 * chunks);
    expect(weakAttempts).toBe(2);
    await second.unroute(speechRoute);
    await expect(checkbox).toBeChecked();
    await second.getByRole('button', { name: 'Deafen', exact: true }).click(); await first.waitForTimeout(4100); await input.fill('deafened listeners get text'); await send.click(); await expect(second.getByTestId('message').last()).toContainText('deafened listeners get text'); await second.waitForTimeout(3500); expect(await count(second)).toBe(3 * chunks);
    await expect(checkbox).toBeChecked();
    await checkbox.uncheck();
    await input.fill('Keep speech switched off'); await send.click();
    await expect(second.getByTestId('message').last()).toContainText('Keep speech switched off');
    await expect(checkbox).not.toBeChecked();
    await first.screenshot({ path: 'artifacts/evidence/v104-voice-tts.png' });
    await writeFile('artifacts/evidence/v104-voice-tts-browser.json', JSON.stringify({ decodedPcm: true, sourceRunning: decoded.running, rms: decoded.rms, sameVoiceOnly: true, outsideVoiceNormalText: true, slashCommand: true, checkbox: true, deafen: true, fixtureSpeech: true, realPiperSeparate: true }, null, 2));
  } finally { await Promise.allSettled(contexts.map(c => c.close())); }
});

test('Android composer keeps TTS checked and hands speech to native playback under congestion', async ({ browser, baseURL }) => {
  const extracted = process.env.DORHAM_ANDROID_TTS_ASSETS;
  test.skip(!extracted, 'Set DORHAM_ANDROID_TTS_ASSETS to the signed APK’s extracted public assets.');
  const root = resolve(extracted!);
  const contexts = await Promise.all([0, 1].map(() => browser.newContext({ permissions: ['microphone'], serviceWorkers: 'block' })));
  const [web, android] = await Promise.all(contexts.map(context => context.newPage()));
  try {
    for (const page of [web, android]) await page.addInitScript(version => localStorage.setItem('dorham.whats-new-seen', version), webPackage.version);
    await web.addInitScript(() => {
      const playback: number[] = [];
      Object.assign(window, { ttsWebFixture: playback });
      const start = AudioBufferSourceNode.prototype.start;
      AudioBufferSourceNode.prototype.start = function (...args) {
        if (this.buffer) playback.push(this.buffer.duration);
        return start.apply(this, args);
      };
    });
    await android.route(`${baseURL}/**`, route => {
      const pathname = new URL(route.request().url()).pathname;
      const file = resolve(root, pathname === '/' ? 'index.html' : pathname.slice(1));
      return file.startsWith(root + sep) && existsSync(file) ? route.fulfill({ path: file }) : route.continue();
    });
    await android.addInitScript(({ origin, version }) => {
      localStorage.setItem('dorham.server', origin);
      let secret: string | null = null;
      const callbacks = new Map<string, (data: object) => void>();
      const speech: string[] = [], videoProtection: boolean[] = [];
      const plugins = {
        DorhamSecrets: ['get', 'set'], DorhamNotifications: ['info', 'consumeLink'],
        DorhamUpdates: ['info', 'check', 'getStatus', 'addListener', 'removeListener'],
        DorhamMedia: ['addListener', 'removeListener', 'prepare', 'join', 'setState', 'setVolume', 'updateRoom', 'signal', 'leave', 'playSpeech', 'stopSpeech', 'setDataSaver'],
      };
      Object.assign(window, {
        androidBridge: {},
        ttsAndroidFixture: { speech, videoProtection, pressure: () => {
          const report = callbacks.get('networkPressure');
          if (!report) return false;
          report({ poor: true });
          return true;
        } },
        Capacitor: {
          PluginHeaders: Object.entries(plugins).map(([name, methods]) => ({ name, methods: methods.map(name => ({ name, rtype: name === 'addListener' ? 'callback' : 'promise' })) })),
          nativePromise: async (plugin: string, method: string, options: { value: string | null; wav: string; enabled: boolean }) => {
            if (plugin === 'DorhamSecrets') { if (method === 'set') secret = options.value; return { value: secret }; }
            if (plugin === 'DorhamUpdates') return { current: version, latest: version, available: false };
            if (plugin === 'DorhamMedia' && method === 'prepare') return { microphoneAvailable: false };
            if (plugin === 'DorhamMedia' && method === 'playSpeech') speech.push(atob(options.wav).slice(0, 4));
            if (plugin === 'DorhamMedia' && method === 'setDataSaver') videoProtection.push(options.enabled);
            return {};
          },
          nativeCallback: async (plugin: string, method: string, options: { eventName: string }, listener: (data: object) => void) => {
            if (plugin === 'DorhamMedia' && method === 'addListener') callbacks.set(options.eventName, listener);
            return 'fixture-listener';
          },
        },
      });
    }, { origin: baseURL!, version: webPackage.version });
    const suffix = Date.now().toString().slice(-6);
    await register(web, `speechWeb${suffix}`);
    const registration = android.waitForResponse(response => response.url().endsWith('/api/v1/auth/register') && response.status() === 201);
    await register(android, `speechAndroid${suffix}`);
    const { accessToken } = await (await registration).json();
    const server = await api(web, '/servers', { name: 'Android speech lab' });
    const invite = await api(web, `/servers/${server.id}/invites`, { uses: 1 });
    const joined = await fetch(`${baseURL}/api/v1/invites/join`, {
      method: 'POST', headers: { 'Content-Type': 'application/json', 'X-Dorham-Native': '1', Authorization: `Bearer ${accessToken}` },
      body: JSON.stringify({ requestId: crypto.randomUUID(), code: invite.code }),
    });
    expect(joined.ok).toBe(true);
    for (const page of [web, android]) {
      await page.getByRole('button', { name: 'Open Android speech lab', exact: true }).click();
      await page.getByRole('button', { name: 'Lounge', exact: true }).click();
      if (page === android) await page.getByRole('button', { name: 'Join voice', exact: true }).click();
      await expect(page.locator('.gaming-voice')).toBeVisible();
    }
    expect(await android.evaluate('window.ttsAndroidFixture.pressure()')).toBe(true);
    const speech = () => android.evaluate<string[]>('window.ttsAndroidFixture.speech.slice()');
    const checkbox = android.getByRole('checkbox', { name: 'Send as TTS', exact: true });
    const input = android.getByRole('textbox', { name: 'Message', exact: true });
    await checkbox.check();
    for (const message of ['First Android speech message', 'Second Android speech message']) {
      await input.fill(message);
      const sentAt = Date.now();
      await android.getByRole('button', { name: 'Send message', exact: true }).click();
      await expect(web.getByTestId('message').last()).toContainText(message);
      await expect(checkbox).toBeChecked();
      await android.waitForTimeout(Math.max(0, 4100 - (Date.now() - sentAt)));
    }
    await expect.poll(() => web.evaluate<number[]>('window.ttsWebFixture.slice()')).toEqual([0.5, 0.5]);
    const previousSpeech = (await speech()).length;
    await android.route('**/api/v1/voice/tts/*/audio', async route => {
      const response = await route.fetch();
      await new Promise(resolve => setTimeout(resolve, 1600));
      await route.fulfill({ response });
    });
    await web.getByRole('textbox', { name: 'Message', exact: true }).fill('/tts Android hears this on a weak link');
    await web.getByRole('button', { name: 'Send message', exact: true }).click();
    await expect.poll(speech).toHaveLength(previousSpeech + 1);
    expect((await speech()).at(-1)).toBe('RIFF');
    expect(await android.evaluate('window.ttsAndroidFixture.videoProtection.slice(-2)')).toEqual([true, false]);
  } finally { await Promise.allSettled(contexts.map(context => context.close())); }
});
