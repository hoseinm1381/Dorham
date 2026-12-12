import { useState } from 'react';
import { Capacitor } from '@capacitor/core';
import { CircleHelp } from 'lucide-react';
import { microphoneBlock, type MicrophoneBlock } from '../../../packages/media/src/microphone-access';
import { readAudioChoices } from './AudioDevices';
import { t } from './i18n';
import './microphone-help.css';

const reasons: Record<MicrophoneBlock, string> = {
  permission: 'Microphone permission was denied.',
  missing: 'Dorham could not find a microphone.',
  device: 'Dorham found the microphone but could not open it.',
  constraints: 'The selected microphone could not use these audio settings.',
  unsupported: 'Microphone access is unavailable in this app or browser.',
  unknown: 'Dorham could not start the microphone.',
};

export function microphoneReason(reason: MicrophoneBlock) { return t(reasons[reason]); }

export function MicrophoneHelpButton({ open }: { open: () => void }) {
  return <button type="button" className="icon-button microphone-help-button" aria-haspopup="dialog" aria-label={t('Microphone help')} title={t('Microphone help')} onClick={open}><CircleHelp size={17}/></button>;
}

export function MicrophoneHelp({ reason, account }: { reason: MicrophoneBlock; account: string }) {
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState('');
  const desktop = window.desktop;
  const android = Capacitor.getPlatform() === 'android';
  const permissionHelp = desktop
    ? 'Open Windows microphone privacy settings and turn on Microphone access and Let desktop apps access your microphone.'
    : android ? 'Open Android Settings, then Apps, Dorham, Permissions, and allow Microphone.'
    : 'Open the site controls next to the address bar and allow microphone access for Dorham.';
  async function check(reset = false) {
    setBusy(true);
    setResult('');
    try {
      if (reset) {
        try { await desktop?.resetMicrophonePermission?.(); }
        catch { setResult('Dorham could not reset the saved permission. Check Windows microphone settings.'); return; }
      }
      if (!navigator.mediaDevices?.getUserMedia) {
        setResult(reasons.unsupported);
        return;
      }
      const { input } = readAudioChoices(account);
      const stream = await navigator.mediaDevices.getUserMedia({ audio: input ? { deviceId: { exact: input } } : true });
      stream.getTracks().forEach(track => track.stop());
      setResult('Dorham opened the microphone. Rejoin the call to try speaking.');
    } catch (error) {
      setResult(reasons[microphoneBlock(error) || 'unknown']);
    } finally { setBusy(false); }
  }
  return <div className="microphone-help">
    <p className="microphone-help-reason">{microphoneReason(reason)}</p>
    <ul>
      {(reason === 'permission' || reason === 'unknown') && <li>{t(permissionHelp)}</li>}
      {['missing', 'device', 'constraints', 'unknown'].includes(reason) && <li>{t(desktop ? 'In Windows Settings, open System → Sound → Input. Select your microphone and check the input meter.' : 'Connect your microphone and verify that the device detects it.')}</li>}
      {reason === 'device' && <li>{t('Close other apps using the microphone, then reconnect your headset or microphone.')}</li>}
      {reason === 'unsupported' && <li>{t(desktop ? 'Update Microsoft Edge WebView2 Runtime, then restart Dorham.' : 'Open Dorham in a current browser over HTTPS.')}</li>}
      {!android && reason !== 'unsupported' && <li>{t('In Dorham, open Settings → Audio → Advanced audio and try System default or another microphone.')}</li>}
    </ul>
    {!android && <div className="microphone-help-actions">
      {desktop?.openMicrophoneSettings && <button type="button" className="secondary" disabled={busy} onClick={() => {
        setResult('');
        void desktop.openMicrophoneSettings?.(reason === 'missing' || reason === 'device' || reason === 'constraints').catch(() => setResult('Open Windows Settings from the Start menu.'));
      }}>{t('Open Windows settings')}</button>}
      {reason !== 'unsupported' && <button type="button" className="secondary" disabled={busy} onClick={() => void check()}>{t('Check microphone access')}</button>}
      {desktop?.resetMicrophonePermission && reason === 'permission' && <button type="button" className="secondary" disabled={busy} onClick={() => void check(true)}>{t('Ask for microphone permission again')}</button>}
    </div>}
    {result && <p role="status">{t(result)}</p>}
  </div>;
}
