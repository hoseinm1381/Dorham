import { test, expect } from '@playwright/test';
import { completeRecovery } from './recovery-helper';

test('new user defaults to Discord 2.0 UI, uses categories/voice text chat/popout, and switches to Legacy UI in Settings', async ({ page }) => {
  const user = `V2User${Date.now().toString().slice(-6)}`;
  await page.goto('/');
  await page.getByRole('button', { name: 'Create an account', exact: true }).click();
  await page.getByLabel('Display name', { exact: true }).fill(user);
  await page.getByLabel('Username', { exact: true }).fill(user);
  await page.getByLabel('Password', { exact: true }).fill('correct-horse-123');
  await page.getByRole('button', { name: 'Create account', exact: true }).click();
  await completeRecovery(page);

  const whatsNew = page.getByRole('dialog', { name: /What’s new/ });
  if (await whatsNew.isVisible({ timeout: 3000 }).catch(() => false)) {
    await whatsNew.getByRole('button', { name: 'Continue', exact: true }).click();
  }

  // Brand-new user lands straight in Discord 2.0 UI without migration popup
  await expect(page.locator('html')).toHaveAttribute('data-ui', 'discord');
  await expect(page.getByTestId('choose-discord-ui')).toBeHidden();
  await expect(page.locator('.discord-friends-page')).toBeVisible();
  await expect(page.locator('.discord-active-now')).toBeVisible();

  // Create a server
  await page.getByRole('button', { name: 'Create a server', exact: true }).click();
  await page.getByLabel('Server name', { exact: true }).fill('Discord Squad');
  await page.getByRole('button', { name: 'Create space', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Open Discord Squad', exact: true })).toBeVisible();

  // Create a collapsible channel category
  await page.getByRole('button', { name: 'Create category', exact: true }).click();
  await page.getByPlaceholder('Category name').fill('Gaming Rooms');
  await page.locator('.discord-cat-inline-form button[type="submit"]').click();
  await expect(page.getByRole('button', { name: 'Gaming Rooms' })).toBeVisible();

  // Open Voice Channel Text Chat on Lounge and send a message
  await page.getByRole('button', { name: 'Open voice text chat' }).first().click();
  await expect(page.locator('.topbar')).toContainText('Lounge');
  const composer = page.locator('.composer textarea');
  await composer.fill('Voice chat works in 2.0!');
  await composer.press('Enter');
  await expect(page.locator('[data-testid="message"]').last()).toContainText('Voice chat works in 2.0!');

  // Click user in member list to open floating Discord User Popout
  await page.locator('.member-row').first().click();
  await expect(page.locator('.discord-user-popout')).toBeVisible();
  await page.locator('.discord-popout-close').click();
  await expect(page.locator('.discord-user-popout')).toBeHidden();

  // Switch to Legacy UI in Settings -> Appearance and verify classic Home returns
  await page.getByRole('button', { name: 'Account settings', exact: true }).click();
  await page.getByRole('tab', { name: 'Appearance' }).click();
  await page.getByTestId('settings-ui-legacy').click();
  await expect(page.locator('html')).toHaveAttribute('data-ui', 'legacy');
  await page.getByTestId('settings-ui-discord').click();
  await expect(page.locator('html')).toHaveAttribute('data-ui', 'discord');
});

test('existing 1.x device sees 2.0 UI migration popup and can choose New UI or Legacy UI', async ({ page }) => {
  const user = `Legacy${Date.now().toString().slice(-6)}`;
  await page.goto('/');
  await page.getByRole('button', { name: 'Create an account', exact: true }).click();
  await page.getByLabel('Display name', { exact: true }).fill(user);
  await page.getByLabel('Username', { exact: true }).fill(user);
  await page.getByLabel('Password', { exact: true }).fill('correct-horse-123');
  await page.getByRole('button', { name: 'Create account', exact: true }).click();
  await completeRecovery(page);

  // Simulate upgrading from 1.6.10 on an existing device
  await page.evaluate(() => {
    localStorage.removeItem('dorham.ui-mode');
    localStorage.removeItem('dorham.ui-choice-v2');
    localStorage.setItem('dorham.whats-new-seen', '1.6.10');
  });
  await page.reload();

  // Existing user stays on Legacy behind the modal and sees the 2.0 choice popup
  await expect(page.locator('html')).toHaveAttribute('data-ui', 'legacy');
  await expect(page.getByTestId('choose-discord-ui')).toBeVisible();
  await expect(page.getByTestId('choose-legacy-ui')).toBeVisible();

  // Choose New Discord UI
  await page.getByTestId('choose-discord-ui').click();
  await expect(page.locator('html')).toHaveAttribute('data-ui', 'discord');
  await expect(page.getByTestId('choose-discord-ui')).toBeHidden();
});

test('mobile 390x844 Discord UI renders full-width chat, slide-out drawer, and bottom nav cleanly', async ({ browser }, testInfo) => {
  const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  const page = await ctx.newPage();
  const user = `Mob${Date.now().toString().slice(-6)}`;
  await page.goto('/');
  await page.getByRole('button', { name: 'Create an account', exact: true }).click();
  await page.getByLabel('Display name', { exact: true }).fill(user);
  await page.getByLabel('Username', { exact: true }).fill(user);
  await page.getByLabel('Password', { exact: true }).fill('correct-horse-123');
  await page.getByRole('button', { name: 'Create account', exact: true }).click();
  await completeRecovery(page);
  const whatsNew = page.getByRole('dialog', { name: /What’s new/ });
  if (await whatsNew.isVisible({ timeout: 2500 }).catch(() => false)) {
    await whatsNew.getByRole('button', { name: 'Continue', exact: true }).click();
  }

  // Verify full-width main area and visible bottom nav
  const mainBox = await page.locator('.main').boundingBox();
  expect(mainBox!.width).toBeGreaterThanOrEqual(380);
  await expect(page.locator('.discord-mobile-nav')).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath('mobile-home.png') });

  // Open slide-out drawer and create a server
  await page.getByRole('button', { name: 'Servers', exact: true }).click();
  await expect(page.locator('.app')).toHaveClass(/nav-open/);
  await page.screenshot({ path: testInfo.outputPath('mobile-drawer.png') });

  await page.getByRole('button', { name: 'Create a server', exact: true }).click();
  await page.getByLabel('Server name', { exact: true }).fill('Mobile Squad');
  await page.getByRole('button', { name: 'Create space', exact: true }).click();
  await page.getByRole('button', { name: 'Open Mobile Squad', exact: true }).click();
  await page.locator('.discord-channel-main').first().click();

  const composer = page.locator('.composer textarea');
  await composer.fill('Hello from Discord Mobile 2.0.2!');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.locator('[data-testid="message"]').last()).toContainText('Hello from Discord Mobile 2.0.2!');
  await page.screenshot({ path: testInfo.outputPath('mobile-chat.png') });
  await ctx.close();
});
