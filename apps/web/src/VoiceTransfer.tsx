import { useEffect, useState, type RefObject } from 'react';
import { ArrowLeftRight, X } from 'lucide-react';
import type { Socket } from 'socket.io-client';
import { ack } from '../../../packages/media/src/signaling';
import { t } from './i18n';

export type VoiceTransferTarget = { channelId: string; name: string; epoch: string; muted: boolean; deafened: boolean };

export function VoiceTransfer({ socket, connected, inCall, busy, move }: { socket: RefObject<Socket | null>; connected: boolean; inCall: boolean; busy: boolean; move: (target: VoiceTransferTarget) => void }) {
  const [target, setTarget] = useState<VoiceTransferTarget | null>(null);
  const [dismissed, setDismissed] = useState('');
  useEffect(() => {
    const connection = socket.current;
    if (!connected || inCall || !connection) { setTarget(null); return; }
    let active = true, pending = false;
    const sync = async () => {
      if (pending || !connection.connected || document.hidden) return;
      pending = true;
      try {
        const result = await ack<{ target: VoiceTransferTarget | null }>(connection, 'voice:transfer-target', {});
        if (active) setTarget(result.target);
      } catch { if (active) setTarget(null); }
      finally { pending = false; }
    };
    void sync();
    const timer = setInterval(sync, 15000);
    connection.on('voice:directory', sync);
    document.addEventListener('visibilitychange', sync);
    return () => { active = false; clearInterval(timer); connection.off('voice:directory', sync); document.removeEventListener('visibilitychange', sync); };
  }, [socket, connected, inCall]);
  if (!connected || inCall || !target || dismissed === target.epoch) return null;
  return <div className="invite-voice-landing voice-transfer" aria-label={t('Call on another device')}>
    <ArrowLeftRight size={17} aria-hidden="true"/>
    <span>{t('In {name} on another device', { name: target.name })}</span>
    <button type="button" className="primary" disabled={busy} onClick={() => move(target)}>{t(busy ? 'Moving call…' : 'Move call here')}</button>
    <button type="button" className="icon-button" disabled={busy} aria-label={t('Dismiss notification')} onClick={() => setDismissed(target.epoch)}><X size={16}/></button>
  </div>;
}
