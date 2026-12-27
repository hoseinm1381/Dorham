import { useEffect, useState, type RefObject } from 'react';
import { Eye } from 'lucide-react';
import type { Socket } from 'socket.io-client';
import { ack } from '../../../packages/media/src/signaling';
import { formatNumber, t } from './i18n';

type Audience = { shareId: string; viewers: string[]; roomViewers?: Record<string, string[]>; pointers?: string[] };
export type StreamPointer = { leaseId: string; x: number; y: number; name: string };
const nobody: string[] = [];

export function useStreamAudience(socket: RefObject<Socket | null>, connected: boolean, channel: string | undefined, ownShare: string | undefined, watching: readonly string[], hasShares: boolean) {
  const [audience, setAudience] = useState<{ channel: string; data: Audience }>();
  const [policy, setPolicy] = useState<string[]>([]);
  const [marker, setMarker] = useState<StreamPointer>();
  const watchedKey = JSON.stringify(watching);
  useEffect(() => {
    const connection = socket.current;
    if (!connected || !channel || !connection?.connected) return;
    const watched = JSON.parse(watchedKey) as string[];
    let active = true;
    let timer: ReturnType<typeof setTimeout>, clearMarker: ReturnType<typeof setTimeout>;
    let policyRevision = 0;
    const updatePolicy = ({ leaseId, enabled }: { leaseId: string; enabled: boolean }) => {
      policyRevision++;
      setPolicy(old => enabled ? [...new Set([...old, leaseId])] : old.filter(id => id !== leaseId));
      if (!enabled) setMarker(old => old?.leaseId === leaseId ? undefined : old);
    };
    const draw = (event: StreamPointer) => {
      if (event.leaseId !== ownShare && !watched.includes(event.leaseId)) return;
      setMarker(event);
      clearTimeout(clearMarker);
      clearMarker = setTimeout(() => setMarker(undefined), 2100);
    };
    const localPointer = (event: Event) => draw((event as CustomEvent<StreamPointer>).detail);
    connection.on('share:pointer-policy', updatePolicy);
    connection.on('share:pointer', draw);
    window.addEventListener('dorham-local-pointer', localPointer);
    async function sync() {
      const revision = policyRevision;
      try {
        const result = await ack<Audience>(connection!, 'share:audience', { watching: watched });
        if (active) setAudience({ channel: channel!, data: result });
        if (active && revision === policyRevision) setPolicy(result.pointers || []);
      } catch {
        if (active) setAudience(undefined);
      } finally {
        if (active && (hasShares || watched.length)) timer = setTimeout(sync, ownShare ? 3000 : 5000);
      }
    }
    void sync();
    return () => {
      active = false;
      clearTimeout(timer);
      clearTimeout(clearMarker);
      connection.off('share:pointer-policy', updatePolicy);
      connection.off('share:pointer', draw);
      window.removeEventListener('dorham-local-pointer', localPointer);
      setMarker(undefined);
    };
  }, [socket, connected, channel, ownShare, watchedKey, hasShares]);
  const current = connected && audience?.channel === channel ? audience?.data : undefined;
  return {
    socket: connected ? socket : undefined,
    viewersFor: (leaseId: string) => current?.roomViewers?.[leaseId] ?? (current?.shareId === leaseId ? current.viewers : undefined),
    policy: connected ? policy : nobody,
    marker: connected ? marker : undefined,
    enable: async (leaseId: string, enabled: boolean) => {
      const connection = socket.current;
      if (!connection?.connected) throw new Error('Reconnect to continue.');
      const result = await ack<{leaseId: string; enabled: boolean}>(connection, 'share:pointer-policy', { leaseId, enabled });
      setPolicy(old => result.enabled ? [...new Set([...old, result.leaseId])] : old.filter(id => id !== result.leaseId));
      if (!result.enabled) setMarker(old => old?.leaseId === leaseId ? undefined : old);
    },
    point: async (leaseId: string, x: number, y: number) => {
      const connection = socket.current;
      if (!connection?.connected) throw new Error('Reconnect to continue.');
      const event = await ack<StreamPointer>(connection, 'share:pointer', { leaseId, x, y });
      window.dispatchEvent(new CustomEvent('dorham-local-pointer', { detail: event }));
    },
  };
}

export function StreamAudience({ names }: { names: string[] }) {
  return <details className="stream-audience">
    <summary aria-label={t('Stream viewers') + ' · ' + formatNumber(names.length)}><Eye size={15}/><span>{formatNumber(names.length)}</span></summary>
    <div className="stream-audience-list"><strong>{t('Stream viewers')}</strong>{names.length ? <ul>{names.map((name, index) => <li key={index}><bdi>{name}</bdi></li>)}</ul> : <small>{t('Nobody is watching yet')}</small>}</div>
  </details>;
}
