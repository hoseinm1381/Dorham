import { expect, test } from '@playwright/test';
import { completeRecovery } from './recovery-helper';

test('reopens a dropped socket, marks partial HTTP failure and retries bootstrap without a reload', async ({page}) => {
  await page.addInitScript(() => {
    const sockets: WebSocket[] = [];
    window.WebSocket = class extends WebSocket {
      constructor(url: string | URL, protocols?: string | string[]) {
        super(url, protocols);
        if (this.url.includes('/socket.io/')) sockets.push(this);
      }
    };
    Object.assign(window, { closeDorham: () => sockets.find(s => s.readyState === WebSocket.OPEN)?.close() });
  });
  await page.goto('/');
  const button = (name: string) => page.getByRole('button', { name, exact: true });
  await button('Create an account').click();
  await page.getByLabel('Display name', {exact:true}).fill('Network check');
  await page.getByLabel('Username', {exact:true}).fill('net' + Date.now().toString().slice(-8));
  await page.getByLabel('Password', {exact:true}).fill('test-reconnect-307');
  await button('Create account').click();
  await completeRecovery(page);
  if (await button('Continue').isVisible()) await button('Continue').click();
  const status = page.locator('.connection-pill');
  await expect(status).toContainText('All connected');
  let unavailable = true, failures = 0;
  await page.route('**/api/v1/bootstrap**', async route => {
    if (!unavailable) return route.continue();
    failures++;
    await route.fulfill({status:503, json:{error:{message:'Temporary outage'}}});
  });
  await page.evaluate(() => (window as any).closeDorham());
  await expect.poll(() => failures).toBeGreaterThan(0);
  await expect(status).toContainText('Reconnecting');
  unavailable = false;
  await expect(status).toContainText('All connected');
  await expect(button('Create a server')).toBeVisible();
});
