import { expect, test } from '@playwright/test';
import { completeRecovery } from './recovery-helper';

test('members and composer stay usable across the compact layout boundary', async ({ page }) => {
  const user = 'Size' + Date.now().toString().slice(-7);
  const button = (name: string) => page.getByRole('button', { name, exact: true });
  await page.goto('/');
  await button('Create an account').click();
  await page.getByLabel('Display name', { exact: true }).fill(user);
  await page.getByLabel('Username', { exact: true }).fill(user);
  await page.getByLabel('Password', { exact: true }).fill('test-password-306');
  await button('Create account').click();
  await completeRecovery(page);
  if (await button('Continue').isVisible()) await button('Continue').click();
  await button('Create a server').click();
  await page.getByLabel('Server name', { exact: true }).fill('Layout');
  await button('Create space').click();
  await page.getByText('general', { exact: true }).first().click();
  const field = page.locator('.composer textarea');
  await field.fill('پیش‌نویس');
  for (const width of [600, 601, 640, 740, 741, 768]) {
    await page.setViewportSize({ width, height: 900 });
    const members = width <= 740 ? page.locator('.discord-mobile-nav').getByRole('button', { name: 'Members' }) : page.locator('.topbar').getByRole('button', { name: /members/i });
    await expect(members).toBeInViewport({ ratio: 0.95 });
    await expect.poll(() => field.evaluate(el => el.clientWidth)).toBeGreaterThan(200);
    await members.click();
    await expect(page.locator('.mobile-sheet')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.locator('.mobile-sheet')).toBeHidden();
    await expect(field).toHaveValue('پیش‌نویس');
  }
});
