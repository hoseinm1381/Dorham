import { Capacitor, registerPlugin } from '@capacitor/core';
import instance from './instance.json';

type Previous = { nativeClient: boolean; signedIn?: boolean; autoUpdate?: boolean };
const secrets = registerPlugin<{ previousClient(): Promise<Previous> }>('DorhamSecrets');
const marker = 'dorham.return-from-27';
export let restoringAndroidAccount = false;

// Run before the cached account or the auto-update preference is read.
export async function prepareAndroidReturn() {
  if (Capacitor.getPlatform() !== 'android') return;
  const previous = await secrets.previousClient();
  if (!previous.nativeClient) return;
  const server = instance.canonicalServerUrl;
  if (!localStorage.getItem(marker)) {
    // 2.7 always used this host. setServer() would discard the shared refresh token.
    localStorage.setItem('dorham.server', server);
    // A different person might have signed in or out while WebView was unused.
    localStorage.removeItem('dorham-account:' + server);
    if (typeof previous.autoUpdate === 'boolean')
      localStorage.setItem('dorham.auto-update', String(previous.autoUpdate));
    localStorage.setItem(marker, '1');
  }
  restoringAndroidAccount = Boolean(previous.signedIn);
}
