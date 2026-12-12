import { completeRecovery, chooseScreen, watchStreamControl } from './recovery-helper';
import { test, expect, type Page } from '@playwright/test';
import { mkdir, writeFile } from 'node:fs/promises';
import fa from '../../apps/web/src/locales/fa-IR.json' with { type: 'json' };
import release from '../../package.json' with { type: 'json' };
test.use({ trace: 'off', video: 'off' });
async function register(page: Page, name: string) {
  await page.addInitScript(version => localStorage.setItem('dorham.whats-new-seen', version), release.version); await page.goto('/'); await page.getByRole('button', { name: 'Create an account', exact: true }).click(); await page.getByLabel('Display name', { exact: true }).fill(name); await page.getByLabel('Username', { exact: true }).fill(name); await page.getByLabel('Password', { exact: true }).fill('Gaming-fixture-2026'); await page.getByRole('button', { name: 'Create account', exact: true }).click(); await completeRecovery(page); await expect(page.locator('.app')).toBeVisible(); }
async function api(page: Page, route: string, body?: any, method = body ? 'POST' : 'GET') { return page.evaluate(async ({ route, body, method }) => { const me = await (await fetch('/api/v1/auth/me')).json(); const r = await fetch('/api/v1' + route, { method, headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': me.csrf }, body: body ? JSON.stringify({ requestId: crypto.randomUUID(), ...body }) : undefined }); if (!r.ok) throw new Error(`API ${r.status}: ${await r.text()}`); return r.json(); }, { route, body, method }); }

test('saved permission denials survive reopening and drafts survive navigation and reload', async ({ page }) => {
  await register(page, `Reliable${Date.now().toString().slice(-7)}`); const server = await api(page, '/servers', { name: 'Reliable gaming' });
  await api(page, `/servers/${server.id}/channels`, { name: 'second', kind: 'text' }); await page.getByRole('button', { name: 'Open Reliable gaming', exact: true }).click();
  await page.getByRole('button', { name: 'general', exact: true }).click(); const composer = page.getByRole('textbox', { name: 'Message', exact: true });
  await composer.fill('A draft in general'); await page.getByRole('button', { name: 'second', exact: true }).click(); await composer.fill('A different draft'); await page.getByRole('button', { name: 'general', exact: true }).click(); await expect(composer).toHaveValue('A draft in general');
  await page.waitForTimeout(300); await page.reload(); await page.getByRole('button', { name: 'Open Reliable gaming', exact: true }).click(); await expect(composer).toHaveValue('A draft in general');
  const channel = (await api(page, '/bootstrap')).channels.find((c: any) => c.name === 'general');
  await api(page, `/channels/${channel.id}`, { role: 'member', permissions: { write: false }, expectedRevision: 0 }, 'PATCH');
  await page.locator('.space-heading').click(); await page.getByRole('tab', { name: 'permissions', exact: true }).click();
  const write = page.locator('.permission-row').filter({ hasText: /^write/ }).locator('select'); await expect(write).toHaveValue('false');
  await page.getByRole('button', { name: 'Save channel overrides', exact: true }).click(); await expect(page.getByRole('button', { name: 'Saved', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Close dialog', exact: true }).click(); await page.locator('.space-heading').click(); await page.getByRole('tab', { name: 'permissions', exact: true }).click(); await expect(write).toHaveValue('false');
  expect((await api(page, `/channels/${channel.id}/overrides?role=member`)).permissions.write).toBe(false);
});

test('2.1 voice tiles, sidebar watching, audience and return work across layouts', async ({ browser }) => {
  test.skip(process.env.DORHAM_BACKEND_ENGINE !== 'go', 'The room-wide audience uses the Go production backend.');
  const hostContext = await browser.newContext({ permissions: ['microphone'], viewport: { width: 1440, height: 900 } });
  const guestContext = await browser.newContext({ permissions: ['microphone'], viewport: { width: 1440, height: 900 } });
  hostContext.setDefaultTimeout(9000); guestContext.setDefaultTimeout(9000);
  try {
    const host = await hostContext.newPage(), guest = await guestContext.newPage();
    await guest.addInitScript(() => { localStorage.setItem('dorham.ui-mode', 'legacy'); localStorage.setItem('dorham.ui-choice-v2', 'done'); });
    await host.addInitScript(() => {
      navigator.mediaDevices.getDisplayMedia = async () => {
        const canvas = Object.assign(document.createElement('canvas'), { width: 854, height: 480 });
        const painter = canvas.getContext('2d')!;
        let frame = 0;
        const timer = setInterval(() => { painter.fillStyle = frame++ % 2 ? '#36a383' : '#6763c6'; painter.fillRect(0, 0, canvas.width, canvas.height); }, 100);
        const stream = canvas.captureStream(10), audio = new AudioContext(), oscillator = audio.createOscillator(), destination = audio.createMediaStreamDestination();
        oscillator.connect(destination); oscillator.start(); void audio.resume(); stream.addTrack(destination.stream.getAudioTracks()[0]);
        stream.getVideoTracks()[0].addEventListener('ended', () => { clearInterval(timer); oscillator.stop(); void audio.close(); });
        return stream;
      };
    });
    const hostName = 'TilesHost', guestName = 'TilesGuest';
    await register(host, hostName); await register(guest, guestName);
    const server = await api(host, '/servers', { name: 'Call layout' });
    const invite = await api(host, `/servers/${server.id}/invites`, {});
    await api(guest, '/invites/join', { code: invite.code });
    await api(guest, '/servers', { name: 'Browse elsewhere' });
    await guest.reload();
    await host.getByRole('button', { name: 'Open Call layout', exact: true }).click();
    await guest.getByRole('button', { name: 'Open Call layout', exact: true }).click();
    await host.getByRole('button', { name: 'Lounge', exact: true }).click();
    const grid = host.locator('.call-participants-grid');
    const composer = host.getByRole('textbox', { name: 'Message', exact: true });
    await expect(grid).toContainText(hostName);
    await expect(composer).toBeHidden();
    await expect(host.getByRole('button', { name: 'Focus', exact: true })).toBeHidden();
    const full = (await grid.boundingBox())!;
    expect(full.height).toBeGreaterThan(500);
    await host.getByRole('button', { name: 'Show chat', exact: true }).click();
    await expect(composer).toBeVisible();
    await expect.poll(async () => (await grid.boundingBox())!.width).toBeLessThan(full.width - 200);
    await expect.poll(async () => Math.abs((await grid.boundingBox())!.height - full.height)).toBeLessThan(12);
    await host.screenshot({ path: test.info().outputPath('discord-call-grid.png') });
    await host.getByRole('button', { name: 'Hide chat', exact: true }).click();
    await expect(composer).toBeHidden();
    await expect.poll(async () => (await grid.boundingBox())!.width).toBeGreaterThan(full.width - 4);
    await host.setViewportSize({ width: 900, height: 780 });
    const tall = (await grid.boundingBox())!.height;
    await host.getByRole('button', { name: 'Show chat', exact: true }).click();
    await expect(composer).toBeVisible();
    await expect.poll(async () => (await grid.boundingBox())!.height).toBeLessThan(tall - 150);
    await host.getByRole('button', { name: 'Hide chat', exact: true }).click();
    await expect.poll(async () => (await grid.boundingBox())!.height).toBeGreaterThan(tall - 5);
    await host.setViewportSize({ width: 1440, height: 900 });
    await expect(guest.locator('.voice-channel-count')).toHaveText('1');
    await guest.getByRole('button', { name: 'Open voice text chat' }).click();
    await expect(guest.locator('.topbar')).toContainText('Lounge');
    await expect(guest.locator('.gaming-voice')).toHaveCount(0);
    await host.getByRole('button', { name: 'Share screen', exact: true }).click();
    await chooseScreen(host);
    await expect(host.getByRole('checkbox', { name: 'Preview my screen' })).toBeHidden();
    const settings = host.getByRole('button', { name: 'Screen share settings', exact: true });
    await settings.click();
    await expect(host.getByRole('checkbox', { name: 'Preview my screen' })).toBeVisible();
    await settings.click();
    await guest.locator('.sidebar').getByRole('button', { name: `Watch stream from ${hostName}`, exact: true }).click();
    const video = guest.locator('.screen video');
    await expect.poll(() => video.evaluate((element: HTMLVideoElement) => element.videoWidth).catch(() => 0)).toBeGreaterThan(0);
    await host.getByRole('button', { name: 'Focus', exact: true }).click();
    await expect(host.locator('.call-participants-strip')).toBeVisible();
    await host.getByRole('button', { name: 'Hide participant strip' }).click();
    await expect(host.locator('.call-participants-strip')).toHaveCount(0);
    await guest.getByRole('button', { name: 'Screen shares', exact: true }).click();
    const audience = guest.locator('.remote-share').getByLabel('Stream viewers · 1', { exact: true });
    await audience.click();
    await expect(guest.locator('.remote-share .stream-audience-list')).toContainText(guestName);
    await guest.screenshot({ path: test.info().outputPath('legacy-stream-and-chat.png') });
    await expect(host.locator('.own-share').getByLabel('Stream viewers · 1', { exact: true })).toBeVisible();
    await guest.locator('.sidebar .voice-member-profile').filter({ hasText: hostName }).click({ button: 'right' });
    await expect(guest.getByRole('slider', { name: `Voice volume for ${hostName}` })).toBeVisible();
    await expect(guest.getByRole('group', { name: 'Stream audio', exact: true }).getByRole('slider')).toBeVisible();
    await guest.keyboard.press('Escape');
    await guest.getByRole('button', { name: 'Open Browse elsewhere', exact: true }).click();
    await expect(guest.locator('.stream-mini video')).toBeVisible();
    await guest.getByRole('button', { name: 'Return to call' }).click();
    await expect(guest.locator('.stream-mini')).toHaveCount(0);
    await expect(video).toBeVisible();
    await guest.setViewportSize({ width: 390, height: 844 });
    await expect(guest.locator('.mobile-watch.watch-clean')).toBeVisible();
    await expect(guest.getByRole('textbox', { name: 'Message', exact: true })).not.toBeVisible();
    await guest.screenshot({ path: test.info().outputPath('legacy-mobile-stream.png') });
    await guest.getByRole('button', { name: 'Show player controls' }).click();
    await guest.getByRole('button', { name: 'Screen shares' }).click();
    await expect(guest.locator('.remote-share .stream-audience')).toBeVisible();
    await host.getByRole('button', { name: 'Stop sharing', exact: true }).click();
    await expect(host.locator('.own-share')).toHaveCount(0);
  } finally { await Promise.all([hostContext.close(), guestContext.close()]); }
});

test('2.1 multiview keeps three streams until the viewer chooses which one to replace', async ({ browser }) => {
  test.skip(process.env.DORHAM_BACKEND_ENGINE !== 'go', 'Multiple concurrent screen shares use the Go fixture.');
  test.skip(Number(process.env.STANDARD_SHARE_SLOTS) < 4 || !process.env.STANDARD_SHARE_SLOTS, 'The fixture needs at least four screen-sharing slots.');
  const contexts = [];
  try {
    const pages = [];
    const names = ['GridViewer', 'GridFirst', 'GridSecond', 'GridThird', 'GridFourth'];
    for (const name of names) {
      const context = await browser.newContext({ permissions: ['microphone'], viewport: { width: 1440, height: 900 } });
      contexts.push(context);
      context.setDefaultTimeout(9000);
      const page = await context.newPage();
      await page.addInitScript(() => {
        navigator.mediaDevices.getDisplayMedia = async () => {
          const canvas = Object.assign(document.createElement('canvas'), { width: 854, height: 480 });
          const painter = canvas.getContext('2d')!;
          let frame = 0;
          const timer = setInterval(() => { painter.fillStyle = frame++ % 2 ? '#36a383' : '#6763c6'; painter.fillRect(0, 0, canvas.width, canvas.height); }, 250);
          const stream = canvas.captureStream(4);
          stream.getVideoTracks()[0].addEventListener('ended', () => clearInterval(timer));
          return stream;
        };
      });
      await register(page, name);
      pages.push(page);
    }
    const [viewer, ...publishers] = pages;
    const server = await api(viewer, '/servers', { name: 'Four shares' });
    const invite = await api(viewer, `/servers/${server.id}/invites`, { uses: 5 });
    for (const page of publishers) await api(page, '/invites/join', { code: invite.code });
    for (const page of pages) {
      await page.getByRole('button', { name: 'Open Four shares', exact: true }).click();
      await page.getByRole('button', { name: 'Lounge', exact: true }).click();
    }
    for (const page of publishers) {
      await page.getByRole('button', { name: 'Share screen', exact: true }).click();
      await chooseScreen(page);
      await expect(page.locator('.own-share')).toBeVisible({ timeout: 9000 });
    }
    const card = (name: string) => viewer.locator('.remote-share').filter({ hasText: name });
    const watching = (name: string) => card(name).getByRole('button', { name: 'Close stream', exact: true });
    await expect(viewer.locator('.remote-share')).toHaveCount(4);
    await viewer.getByRole('button', { name: 'Screen shares', exact: true }).click();
    await card(names[1]).getByRole('button', { name: 'Watch stream', exact: true }).click();
    await viewer.getByRole('button', { name: 'Screen shares', exact: true }).click();
    for (const name of names.slice(2, 4)) await card(name).getByRole('button', { name: 'Add to multiview', exact: true }).click();
    await card(names[4]).getByRole('button', { name: 'Add to multiview', exact: true }).click();
    const replacement = viewer.getByRole('group', { name: 'Choose a stream to replace' });
    for (const name of names.slice(1, 4)) await expect(watching(name)).toBeVisible();
    await replacement.getByRole('button', { name: 'Cancel', exact: true }).click();
    await expect(viewer.locator('.remote-share [data-watching=true]')).toHaveCount(3);
    await card(names[4]).getByRole('button', { name: 'Add to multiview', exact: true }).click();
    await replacement.getByRole('button', { name: names[2], exact: true }).click();
    for (const name of [names[1], names[3], names[4]]) await expect(watching(name)).toBeVisible();
    await expect(watching(names[2])).toHaveCount(0);
    await card(names[3]).getByRole('button', { name: 'Focus stream', exact: true }).click();
    await expect(viewer.locator('.stream-focus .stream-view[data-primary=true]')).toContainText(names[3]);
    for (const page of publishers) {
      await page.getByRole('button', { name: 'Stop sharing', exact: true }).click();
      await expect(page.locator('.own-share')).toHaveCount(0);
    }
  } finally { await Promise.all(contexts.map(context => context.close())); }
});

test('reading old history does not mark unseen new messages read and keeps a bounded rendered window', async ({ browser }) => {
  const a = await browser.newContext(), b = await browser.newContext(), reader = await a.newPage(), writer = await b.newPage();
  try {
    await register(reader, `Reader${Date.now().toString().slice(-7)}`); await register(writer, `Writer${Date.now().toString().slice(-7)}`);
    const server = await api(reader, '/servers', { name: 'Unread gaming' }), invite = await api(reader, `/servers/${server.id}/invites`, {}); await api(writer, '/invites/join', { code: invite.code });
    const channel = (await api(reader, '/bootstrap')).channels.find((c: any) => c.name === 'general');
    for (let i = 0; i < 65; i++) await api(writer, '/messages', { conversationId: channel.conversationId, content: `History ${i}: ` + 'A longer message to read. '.repeat(12) });
    await reader.bringToFront(); await reader.getByRole('button', { name: 'Open Unread gaming', exact: true }).click(); await expect(reader.getByTestId('message').last()).toBeVisible();
    await reader.waitForTimeout(700); await reader.locator('.message-scroll').evaluate(el => { el.scrollTop = 0; });
    await reader.getByRole('button', { name: 'Load earlier messages', exact: true }).click(); await reader.locator('.message-scroll').evaluate(el => { el.scrollTop = 0; }); await reader.waitForTimeout(300);
    expect(await reader.getByTestId('message').count()).toBeLessThan(65);
    const newEvent = await api(writer, '/messages', { conversationId: channel.conversationId, content: 'This must stay unread below the viewport' });
    await reader.waitForTimeout(900); const snapshot = await api(reader, '/bootstrap');
    expect(snapshot.unread[channel.conversationId].readSequence).toBeLessThan(newEvent.sequence);
    await expect(reader.getByRole('button', { name: 'New messages · Jump to latest', exact: true })).toBeVisible();
    await reader.getByRole('button', { name: 'New messages · Jump to latest', exact: true }).click();
    await expect.poll(async () => (await api(reader, '/bootstrap')).unread[channel.conversationId].readSequence).toBe(newEvent.sequence);
    await mkdir('artifacts/evidence', { recursive: true }); await reader.screenshot({ path: 'artifacts/evidence/v050-history.png' });
  } finally { await a.close(); await b.close(); }
});

test('a response lost after commit retries once without duplicates and cannot clear another channel draft', async ({ page }) => {
  await page.routeWebSocket('**/socket.io/**', socket => socket.close()); await page.route('**/socket.io/**', route => route.abort());
  await register(page, `Outbox${Date.now().toString().slice(-7)}`); const server = await api(page, '/servers', { name: 'Outbox gaming' }); await api(page, `/servers/${server.id}/channels`, { name: 'other', kind: 'text' });
  await page.reload(); await page.getByRole('button', { name: 'Open Outbox gaming', exact: true }).click(); await page.getByRole('button', { name: 'general', exact: true }).click();
  const channel = (await api(page, '/bootstrap')).channels.find((c: any) => c.name === 'general'), requests: string[] = [];
  await page.route('**/api/v1/messages', async route => { requests.push(route.request().postDataJSON().requestId); if (requests.length === 1) { await route.fetch(); await route.abort(); } else await route.continue(); });
  await page.getByRole('textbox', { name: 'Message', exact: true }).fill('Only one committed copy'); await page.getByRole('button', { name: 'Send message', exact: true }).click(); await expect(page.getByRole('button', { name: 'Retry message', exact: true })).toBeVisible();
  await page.getByRole('textbox', { name: 'Message', exact: true }).fill('A newer unsent draft');
  await page.getByRole('button', { name: 'Retry message', exact: true }).click(); await expect(page.getByTestId('pending-send')).toHaveCount(0); await expect(page.getByRole('textbox', { name: 'Message', exact: true })).toHaveValue('A newer unsent draft');
  expect(requests).toHaveLength(2); expect(requests[0]).toBe(requests[1]); expect((await api(page, `/conversations/${channel.conversationId}/messages`)).messages.filter((m: any) => m.content === 'Only one committed copy')).toHaveLength(1);
  let release!: () => void, intercepted!: () => void; const gate = new Promise<void>(r => { release = r; }), arrived = new Promise<void>(r => { intercepted = r; });
  await page.unroute('**/api/v1/messages'); await page.route('**/api/v1/messages', async route => { const response = await route.fetch(); intercepted(); await gate; await route.fulfill({ response }); });
  await page.getByRole('textbox', { name: 'Message', exact: true }).fill('A slow committed response'); await page.getByRole('button', { name: 'Send message', exact: true }).click(); await arrived;
  await page.getByRole('button', { name: 'other', exact: true }).click(); await page.getByRole('textbox', { name: 'Message', exact: true }).fill('Keep this newer draft'); release(); await page.waitForTimeout(400); await expect(page.getByRole('textbox', { name: 'Message', exact: true })).toHaveValue('Keep this newer draft');
});

test('watch is explicit, decoded video fills the viewer, chat drawer and navigation preserve voice', async ({ browser }) => {
  const a = await browser.newContext({ permissions: ['microphone'], viewport: { width: 1440, height: 1000 } }), b = await browser.newContext({ permissions: ['microphone'], viewport: { width: 1440, height: 1000 } }), first = await a.newPage(), second = await b.newPage();
  try {
    for (const page of [first, second]) await page.addInitScript(() => { (window as any).__captureCount = 0; navigator.mediaDevices.getDisplayMedia = async () => { (window as any).__captureCount++; const canvas = document.createElement('canvas'); canvas.width = 1280; canvas.height = 720; const context = canvas.getContext('2d')!; let n = 0; const timer = setInterval(() => { context.fillStyle = n++ % 2 ? '#34bca5' : '#7567d8'; context.fillRect(0, 0, canvas.width, canvas.height); }, 66); const stream = canvas.captureStream(15); stream.getVideoTracks()[0].addEventListener('ended', () => clearInterval(timer)); return stream; }; });
    await register(first, `GamingA${Date.now().toString().slice(-7)}`); await register(second, `GamingB${Date.now().toString().slice(-7)}`);
    const server = await api(first, '/servers', { name: 'Stream gaming' }), invite = await api(first, `/servers/${server.id}/invites`, {}); await api(second, '/invites/join', { code: invite.code });
    for (const page of [first, second]) { await page.getByRole('button', { name: 'Open Stream gaming', exact: true }).click(); await page.getByRole('button', { name: 'Lounge', exact: true }).click(); }
    await expect(first.locator('.voice-mini-members button')).toHaveCount(2); await first.getByRole('button', { name: 'Share screen', exact: true }).click(); await chooseScreen(first);
    const watch = watchStreamControl(second); await expect(watch).toBeVisible(); expect((await watch.boundingBox())!.height).toBeGreaterThanOrEqual(34); await expect(second.locator('.screen video')).toHaveCount(0);
    await watch.click(); await expect.poll(() => second.locator('.screen video').evaluate((v: HTMLVideoElement) => v.videoWidth)).toBeGreaterThan(0);
    const stage = await second.locator('.gaming-voice').boundingBox(); expect(stage!.height).toBeGreaterThan(500);
    await second.getByRole('button', { name: 'Show chat', exact: true }).click(); await expect(second.getByRole('textbox', { name: 'Message', exact: true })).toBeVisible();
    await second.getByRole('button', { name: 'Lounge', exact: true }).click(); await expect(second.locator('.voice-mini-members button:not(.channel-live-action)')).toHaveCount(2);
    await mkdir('artifacts/evidence', { recursive: true }); await second.screenshot({ path: 'artifacts/evidence/v050-stream-viewer.png' });
    await second.getByRole('button', { name: 'Home', exact: true }).click(); await expect(second.locator('.stream-mini video')).toBeVisible(); await expect(second.locator('.voice-panel')).toBeVisible();
    await second.getByRole('button', { name: 'Account settings', exact: true }).click(); await second.getByRole('tab', { name: 'Audio', exact: true }).click(); await second.locator('.audio-advanced > summary').click(); await expect(second.getByLabel('Speakers or headset', { exact: true })).toBeVisible(); await second.getByRole('button', { name: 'Close dialog', exact: true }).click();
    await second.getByRole('button', { name: 'Account settings', exact: true }).click(); await expect(second.locator('.app-version')).toContainText(release.version); await second.getByRole('tab', { name: 'Language', exact: true }).click(); await second.getByRole('combobox', { name: 'Language', exact: true }).selectOption('fa-IR'); await expect(second.locator('html')).toHaveAttribute('dir', 'rtl');
    for (let i=0;i<12;i++) { await second.keyboard.press('Tab'); expect(await second.evaluate(() => Boolean(document.activeElement?.closest('dialog')))).toBe(true); }
    await second.getByRole('button', { name: fa['Close dialog'], exact: true }).click(); await second.getByRole('button', { name: fa['Return to call'], exact: true }).click(); await expect(second.locator('.stream-mini')).toHaveCount(0); await expect.poll(() => second.locator('.screen video').evaluate((v: HTMLVideoElement) => v.videoWidth)).toBeGreaterThan(0);
    await second.setViewportSize({ width: 390, height: 844 }); await expect.poll(() => second.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390); await second.screenshot({ path: 'artifacts/evidence/v050-persian-mobile-viewer.png' });
    await writeFile('artifacts/evidence/v050-viewer-result.json', JSON.stringify({ decodedVideo: true, explicitWatch: true, largeStageHeight: stage!.height, voicePreservedOnNavigation: true }, null, 2));
  } finally { await a.close(); await b.close(); }
});
