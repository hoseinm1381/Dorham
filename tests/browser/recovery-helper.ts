import { expect, type Page } from '@playwright/test';
export async function completeRecovery(page: Page) {
  const speechDialog = page.getByRole('dialog', { name: 'Choose your speech voice', exact: true });
  if (await speechDialog.isVisible().catch(() => false)) {
    await speechDialog.getByRole('button', { name: 'Done', exact: true }).click();
    await expect(speechDialog).toBeHidden();
  }
  const popup = page.getByRole('dialog', { name: 'Protect your account', exact: true }); await expect(popup).toBeVisible();
  if (await popup.getByLabel('I have saved my recovery codes', { exact: true }).count()) {
    await popup.getByLabel('I have saved my recovery codes', { exact: true }).check(); await popup.getByRole('button', { name: 'Continue to Dorham', exact: true }).click();
  } else await popup.getByRole('button', { name: 'I already saved my codes', exact: true }).click();
  await expect(popup).toBeHidden();
  if (await speechDialog.isVisible().catch(() => false)) {
    await speechDialog.getByRole('button', { name: 'Done', exact: true }).click();
    await expect(speechDialog).toBeHidden();
  }
}
export async function chooseScreen(page: Page) {
  await page.getByRole('dialog', { name: 'Screen sharing', exact: true }).getByRole('button', { name: 'Choose screen', exact: true }).click();
}
export function watchStreamControl(page: Page) {
  return page.locator('.gaming-voice').getByRole('button', { name: /^Watch stream(?: from .+)?$/ }).first();
}
