import { completeRecovery } from './recovery-helper';
import { test, expect, type Page } from '@playwright/test';
import { mkdir } from 'node:fs/promises';
import release from '../../package.json' with { type: 'json' };
async function register(page: Page, name: string) {
  await page.addInitScript(version => localStorage.setItem('dorham.whats-new-seen', version), release.version);
  await page.goto('/'); await page.getByRole('button', { name: 'Create an account', exact: true }).click();
  await page.getByLabel('Display name', { exact: true }).fill(name); await page.getByLabel('Username', { exact: true }).fill(name); await page.getByLabel('Password', { exact: true }).fill('Member-invite-fixture');
  await page.getByRole('button', { name: 'Create account', exact: true }).click(); await completeRecovery(page); await expect(page.locator('.app')).toBeVisible();
}
async function api(page: Page, route: string, body: object) {
  return page.evaluate(async ({ route, body }) => {
    const auth = await (await fetch('/api/v1/auth/me')).json();
    const response = await fetch('/api/v1' + route, { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': auth.csrf }, body: JSON.stringify({ requestId: crypto.randomUUID(), ...body }) });
    if (!response.ok) throw new Error(`API ${response.status}`); return response.json();
  }, { route, body });
}
test('members create and copy their own links; only the owner can disable member invitations live', async ({ browser }) => {
  const ownerContext = await browser.newContext(), memberContext = await browser.newContext();
  const owner = await ownerContext.newPage(), member = await memberContext.newPage();
  try {
    const suffix = Date.now().toString().slice(-7); await register(owner, `InviteOwner${suffix}`); await register(member, `InviteMember${suffix}`);
    const server = await api(owner, '/servers', { name: 'Invite lab' }), seed = await api(owner, `/servers/${server.id}/invites`, {});
    await api(member, '/invites/join', { code: seed.code });
    for (const page of [owner, member]) await page.getByRole('button', { name: 'Open Invite lab', exact: true }).click();
    await member.getByRole('button', { name: 'Invite people', exact: true }).click();
    const dialog = member.getByRole('dialog'); await expect(dialog.getByRole('checkbox', { name: 'Allow members to create invite links', exact: true })).toHaveCount(0);
    await dialog.getByRole('button', { name: 'Create invite link', exact: true }).click(); await expect(dialog.getByLabel('Invite link', { exact: true })).toHaveCount(1);
    const value = await dialog.getByLabel('Invite link', { exact: true }).inputValue(); expect(value).toContain('?invite='); expect(value).not.toContain(seed.code);
    await expect(dialog.getByRole('button', { name: 'Copy invite', exact: true })).toBeEnabled();
    await owner.getByRole('button', { name: 'Invite people', exact: true }).click();
    const enabled = owner.getByRole('checkbox', { name: 'Allow members to create invite links', exact: true }); await expect(enabled).toBeChecked();
    await mkdir('artifacts/evidence', { recursive: true });
    await owner.screenshot({ path: 'artifacts/evidence/v052-owner-invites.png' }); await member.screenshot({ path: 'artifacts/evidence/v052-member-invites.png' });
    await enabled.uncheck(); await expect(member.getByRole('button', { name: 'Invite people', exact: true })).toHaveCount(0);
    await expect(dialog.getByRole('button', { name: 'Create invite link', exact: true })).toHaveCount(0);
    await enabled.check(); await expect(dialog.getByRole('button', { name: 'Create invite link', exact: true })).toBeVisible();
    await expect(dialog.getByLabel('Invite link', { exact: true })).toHaveValue(value);
  } finally { await ownerContext.close(); await memberContext.close(); }
});

test('finds public channels by ID and accepts channel invitations in chat', async ({ browser }) => {
  const owner = await browser.newPage(), recipient = await browser.newPage({ permissions: ['microphone'] });
  try {
    const suffix = Date.now().toString().slice(-7);
    const recipientName = 'DiscoveryGuest' + suffix;
    await register(owner, 'DiscoveryOwner' + suffix);
    await register(recipient, recipientName);
    const publicServer = await api(owner, '/servers', { name: 'Public channel lab' });
    await owner.getByRole('button', { name: 'Open Public channel lab', exact: true }).click();
    await owner.locator('.space-heading').click();
    await owner.getByRole('tab', { name: 'Invitations', exact: true }).click();
    const publicSettings = owner.getByRole('region', { name: 'Public discovery', exact: true });
    const discoverChannel = publicSettings.getByLabel('Channel for public discovery');
    await expect(discoverChannel).toBeVisible();
    await discoverChannel.selectOption({ label: '# general' });
    await publicSettings.getByRole('checkbox', { name: 'List this channel in public search' }).check();
    const publicId = 'public-' + suffix;
    await publicSettings.getByLabel('Public channel ID').fill(publicId);
    await publicSettings.getByRole('button', { name: 'Save discovery settings' }).click();
    await expect(discoverChannel.getByRole('option', { name: '# general · ' + publicId })).toHaveCount(1);
    await discoverChannel.selectOption({ label: '♪ Lounge' });
    await expect(publicSettings.getByRole('checkbox', { name: 'List this channel in public search' })).not.toBeChecked();
    await discoverChannel.selectOption({ label: '# general · ' + publicId });
    await expect(publicSettings.getByLabel('Public channel ID')).toHaveValue(publicId);

    await recipient.getByRole('button', { name: 'Join a server', exact: true }).click();
    const join = recipient.getByRole('dialog', { name: 'Join a server', exact: true });
    await join.getByLabel('Channel name or public ID').fill(publicId);
    await join.getByRole('button', { name: 'Find channels' }).click();
    await expect(join.getByRole('list', { name: 'Public channels' })).toContainText(publicId);
    await join.getByRole('button', { name: 'Join channel', exact: true }).click();
    await expect(recipient.locator('.space-heading')).toHaveText('Public channel lab');

    const privateServer = await api(owner, '/servers', { name: 'Invite card lab' });
    const destination = await api(owner, '/servers/' + privateServer.id + '/channels', { name: 'meet-here', kind: 'text' });
    const invite = await api(owner, '/servers/' + privateServer.id + '/invites', { channelId: destination.id, uses: 1 });
    const recipientId = await recipient.evaluate(async () => (await (await fetch('/api/v1/auth/me')).json()).user.id);
    const dm = await api(owner, '/dms', { userId: recipientId });
    await api(owner, '/messages', { conversationId: dm.id, content: invite.url });
    await recipient.getByRole('button', { name: 'Home', exact: true }).click();
    await recipient.locator('.sidebar').getByRole('button', { name: new RegExp('DiscoveryOwner' + suffix) }).click();
    const card = recipient.locator('.inline-channel-invite');
    await expect(card).toContainText('meet-here');
    await expect(card).toContainText('Invite card lab');
    await card.getByRole('button', { name: 'Accept invite' }).click();
    await expect(recipient.locator('.space-heading')).toHaveText('Invite card lab');
    await expect(recipient.locator('.topbar')).toContainText('meet-here');
    expect(new URL(recipient.url()).searchParams.has('invite')).toBe(false);
    expect(recipient.context().pages()).toHaveLength(1);

    const voice = await api(owner, '/servers/' + privateServer.id + '/channels', { name: 'Meet in voice', kind: 'voice' });
    const voiceInvite = await api(owner, '/servers/' + privateServer.id + '/invites', { channelId: voice.id });
    await api(owner, '/messages', { conversationId: dm.id, content: voiceInvite.url });
    await recipient.getByRole('button', { name: 'Home', exact: true }).click();
    await recipient.locator('.sidebar').getByRole('button', { name: new RegExp('DiscoveryOwner' + suffix) }).click();
    const voiceCard = recipient.locator('.inline-channel-invite').filter({ hasText: 'Meet in voice' });
    await voiceCard.getByRole('button', { name: 'Open', exact: true }).click();
    await expect(recipient.locator('.gaming-voice')).toContainText('Meet in voice');
    expect(recipient.context().pages()).toHaveLength(1);
  } finally {
    await Promise.all([owner.close(), recipient.close()]);
  }
});
