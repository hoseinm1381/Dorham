import { expect, type Page } from '@playwright/test';
import { execFile } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import path from 'node:path';
import { promisify } from 'node:util';
import { usePackagedListenOnly } from './tauri-test-microphone';

const run = promisify(execFile);

export async function proveOverlay(main: Page, server: string, token: string, displayName: string, pid: number) {
  const response = await fetch(server + '/api/v1/servers', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` },
    body: JSON.stringify({ requestId: randomUUID(), name: 'Overlay qualification' }),
  });
  expect(response.ok).toBe(true);
  await response.body?.cancel();
  await main.reload();
  await usePackagedListenOnly(main);
  await main.getByRole('button', { name: 'Open Overlay qualification', exact: true }).click();
  const join = () => main.getByRole('button', { name: 'Lounge', exact: true }).click();
  const leave = () => main.getByRole('button', { name: 'Disconnect voice', exact: true }).click();
  const overlays = () => main.context().pages().filter(page => page.url() === 'https://localhost/overlay.html');
  const native = async (action: 'inspect' | 'lock' | 'unlock' = 'inspect') => {
    const { stdout } = await run('powershell.exe', [
      '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File',
      path.resolve('tests/fixtures/tauri-overlay-window.ps1'), String(pid), action,
    ], { windowsHide: true, timeout: 5000 });
    return stdout.trim() ? JSON.parse(stdout) : null;
  };
  const responsive = async () => {
    let timeout: ReturnType<typeof setTimeout> | undefined;
    try {
      await Promise.race([
        main.evaluate(async () => (await window.desktop!.getAppInfo!()).version),
        new Promise<never>((_, reject) => {
          timeout = setTimeout(() => reject(new Error('Desktop command stopped responding while updating the overlay')), 2500);
        }),
      ]);
    } finally {
      clearTimeout(timeout);
    }
  };
  const configure = (values: boolean[]) => main.evaluate(async states => {
    for (const enabled of states) {
      await window.desktop!.configureOverlay!({ enabled, position: 'bottom-right', opacity: 60 });
    }
  }, values);
  const assertShown = async () => {
    await expect.poll(() => overlays().length, { timeout: 15000 }).toBe(1);
    const overlay = overlays()[0];
    await expect(overlay.locator('.member .name')).toHaveText([displayName]);
    await expect(overlay.locator('.member .state')).toHaveAttribute('aria-label', /^(Muted|Listening)$/);
    await expect.poll(() => native(), { timeout: 6000 }).toEqual({ count: 1, visible: true, focused: false, noActivate: true, clickThrough: true });
    await responsive();
  };
  const assertClosed = async () => {
    await expect.poll(() => overlays().length, { timeout: 6000 }).toBe(0);
    await expect.poll(async () => (await native()).count, { timeout: 6000 }).toBe(0);
    await responsive();
  };

  expect(await main.evaluate(() => window.desktop!.getOverlay!())).toMatchObject({ enabled: true, opacity: 60 });
  await configure([false]);
  await join();
  await expect(main.locator('.gaming-voice')).toBeVisible();
  await expect(main.locator('.voice-panel')).toContainText('Listening only', { timeout: 20000 });
  await configure([true]);
  // The preference event triggers a renderer overlay update on a short timer.
  await expect.poll(async () => { await responsive(); return overlays().length; }, { timeout: 15000 }).toBe(1);
  await assertShown();
  await main.getByRole('button', { name: 'Account settings', exact: true }).click();
  await main.getByRole('tab', { name: 'Game overlay', exact: true }).click();
  const art = overlays()[0].locator('.voice-art');
  const preview = main.locator('.overlay-preview .voice-art');
  const apply = main.getByRole('button', { name: 'Apply changes', exact: true });
  for (const [label, layout] of [['Pills', 'pills'], ['Tiles', 'tiles']]) {
    await main.getByRole('radio', { name: label, exact: true }).check();
    await expect(preview).toHaveAttribute('data-layout', layout);
    await apply.click();
    await expect(art).toHaveAttribute('data-layout', layout);
  }
  await main.getByLabel('Avatar shape').selectOption('rounded-square');
  const scale = main.getByRole('slider', { name: 'Overlay size' });
  await scale.press('Home');
  await expect(preview).toHaveCSS('zoom', '0.75');
  await scale.press('End');
  await main.getByRole('slider', { name: 'Overlay opacity' }).fill('85');
  await main.getByLabel('Overlay position').selectOption('top-right');
  await expect(preview).toHaveAttribute('data-avatar-shape', 'rounded-square');
  await expect(preview).toHaveCSS('zoom', '1.5');
  await apply.click();
  await expect(art).toHaveAttribute('data-avatar-shape', 'rounded-square');
  await expect(art).toHaveCSS('zoom', '1.5');
  await expect(overlays()[0].locator('body')).toHaveCSS('opacity', '0.85');
  await expect(art.locator('.avatar')).toHaveCSS('border-radius', '8px');
  await expect.poll(() => main.evaluate(() => window.desktop!.getOverlay!()))
    .toMatchObject({ layout: 'tiles', position: 'top-right', scale: 150, opacity: 85 });
  if (process.env.DORHAM_TEST_OVERLAY_SCREENSHOT) {
    await main.screenshot({ path: process.env.DORHAM_TEST_OVERLAY_SCREENSHOT });
  }
  const viewport = await main.context().newCDPSession(main);
  try {
    await viewport.send('Emulation.setDeviceMetricsOverride', {
      width: 760, height: 640, deviceScaleFactor: 1, mobile: false,
    });
    await expect.poll(() => preview.evaluate(element => {
      const sample = element.getBoundingClientRect();
      const screen = element.parentElement!.getBoundingClientRect();
      return sample.left >= screen.left && sample.right <= screen.right;
    })).toBe(true);
  } finally {
    await viewport.send('Emulation.clearDeviceMetricsOverride');
    await viewport.detach();
  }
  await main.getByRole('button', { name: 'Reset appearance', exact: true }).click();
  await expect(preview).toHaveAttribute('data-layout', 'classic');
  await apply.click();
  await expect(art).toHaveAttribute('data-layout', 'classic');
  await expect(art).toHaveCSS('zoom', '1');
  await main.getByRole('button', { name: 'Close dialog', exact: true }).click();
  await main.evaluate(() => window.desktop!.configureOverlay!({ enabled: true, position: 'bottom-right', opacity: 25 }));
  await expect(overlays()[0].locator('body')).toHaveCSS('opacity', '0.25');
  await main.evaluate(() => window.desktop!.updateOverlay!({ channel: 'Lounge', language: 'en-US', sharing: true, members: [{ name: 'Fixture viewer', muted: true, deafened: false, serverMuted: false, speaking: false, watching: true }] }));
  await expect(overlays()[0].locator('#audience')).toContainText('Stream viewers · 1');
  await expect(overlays()[0].locator('.member')).toContainText('Fixture viewer');
  await expect(overlays()[0].locator('.member [data-icon="eye-on"]')).toBeVisible();
  await configure([false]);
  await configure([true]);
  await assertShown();
  const pickerOpened = main.context().waitForEvent('page', { timeout: 15000 });
  const share = main.evaluate(async () => {
    try {
      await window.desktop!.captureNativeVideo!({ width: 400, height: 220, fps: 15 }, false);
      return 'shared';
    } catch (error) { return (error as Error).name; }
  });
  void share.catch(() => {});
  const picker = await pickerOpened;
  await expect(picker).toHaveURL('https://localhost/capture-picker.html');
  await expect.poll(async () => (await native()).visible, { timeout: 6000 }).toBe(false);
  await picker.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(share).resolves.toBe('NotAllowedError');
  await assertShown();
  await configure([false]);
  await assertClosed();
  await configure([true, false, true, false, true, false]);
  await assertClosed();
  const creating = main.context().waitForEvent('page', { timeout: 15000 });
  await configure([true]);
  await creating;
  await configure([false]);
  await assertClosed();
  await configure([true]);
  await assertShown();
  await native('lock');
  await assertClosed();
  await native('unlock');
  await assertShown();
  await leave();
  await assertClosed();
  await join();
  await assertShown();
  await leave();
  await assertClosed();
  await main.evaluate(() => window.desktop!.configureOverlay!({
    enabled: false, position: 'bottom-right', opacity: 85, layout: 'tiles', avatarShape: 'rounded-square', scale: 150,
  }));
  console.log(JSON.stringify({ overlayDuringCall: true, appearancePreviewAndApply: true, customLayouts: true, scaleAndShape: true, resetAppearance: true, hiddenDuringPicker: true, restoredAfterPicker: true, preferenceEvent: true, rapidToggle: true, rejoinEnabled: true, sameParticipant: true, desktopCommandsResponsive: true, clickThroughStyles: true, nonActivating: true, windowsSessionMessage: true }));
}
