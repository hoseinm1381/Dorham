import { useEffect, useRef, useState } from 'react';
import type { ConversationEvent } from '@dorham/contracts';
import { request } from './api';
import { readLocal, storageScope, updateOutbox } from './offline-storage';
import { t } from './i18n';
import { confirmMessageDelivery } from './message-delivery';
import { OutboxRetries } from './outbox-retry';
import type { SpeechTarget } from './drafts';

export type OutgoingMessage = { conversationId: string; requestId: string; content: string; tts?: boolean; speech?: SpeechTarget; replyTo: string | null; attachmentIds: string[]; createdAt: number; state?: 'failed'; error?: string };
const day = 24 * 60 * 60 * 1000;

export function useOutbox(scope: string, ready: boolean, accepted: (event: ConversationEvent) => void, socketConnected = false) {
  const [rows, setRows] = useState<OutgoingMessage[]>([]);
  const [sending, setSending] = useState<string>();
  const [wake, setWake] = useState(0);
  const reference = useRef<OutgoingMessage[]>([]);
  const loaded = useRef<{ scope: string; done: Promise<void> }>(undefined);
  const running = useRef(false);
  const retries = useRef(new OutboxRetries());
  const commitTail = useRef(Promise.resolve());
  const broadcasts = useRef<BroadcastChannel>(undefined);
  const active = useRef({ scope, ready, accepted }); active.current = { scope, ready, accepted };

  useEffect(() => {
    let current = true;
    setRows([]); setSending(undefined); reference.current = []; retries.current = new OutboxRetries();
    const load = () => readLocal<OutgoingMessage[]>(scope, 'outbox', 'messages').then(saved => {
      if (!current) return;
      reference.current = Array.isArray(saved) ? saved : [];
      setRows(reference.current); setWake(value => value + 1);
    });
    loaded.current = { scope, done: load() };
    const pipe = scope && typeof BroadcastChannel !== 'undefined' ? new BroadcastChannel('dorham-outbox:' + scope) : undefined;
    broadcasts.current = pipe;
    if (pipe) pipe.onmessage = () => { void load(); };
    return () => { current = false; pipe?.close(); };
  }, [scope]);

  useEffect(() => {
    const resume = () => {
      if (document.hidden) return;
      retries.current.resume();
      setWake(value => value + 1);
    };
    if (socketConnected) resume();
    document.addEventListener('visibilitychange', resume);
    return () => document.removeEventListener('visibilitychange', resume);
  }, [socketConnected]);

  function change(update: (current: OutgoingMessage[]) => OutgoingMessage[]) {
    const owner = active.current.scope;
    const work = commitTail.current.then(async () => {
      if (loaded.current?.scope === owner) await loaded.current.done;
      if (!owner || storageScope() !== owner || owner !== active.current.scope) return;
      const next = await updateOutbox(owner, update);
      if (owner !== active.current.scope) return;
      reference.current = next; setRows(next);
      broadcasts.current?.postMessage('changed');
    });
    commitTail.current = work.catch(() => {});
    return work;
  }

  useEffect(() => {
    if (!scope || !ready || running.current) return;
    const next = retries.current.next(rows, Date.now());
    if (!next) return;
    const { item, delay } = next;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const onOnline = () => { retries.current.resume(); setWake(value => value + 1); };
    window.addEventListener('online', onOnline);
    // A VPN can leave WebView reporting offline even with a working Dorham socket.
    if (socketConnected || navigator.onLine !== false) {
      const deliver = async () => {
        if (!active.current.ready || active.current.scope !== scope || storageScope() !== scope || !reference.current.some(row => row.requestId === item.requestId)) return;
        if (Date.now() - item.createdAt >= day) {
          await change(current => current.map(row => row.requestId === item.requestId ? { ...row, state: 'failed', error: 'This message expired. Check the conversation before sending it again.' } : row));
          return;
        }
        running.current = true; setSending(item.requestId);
        try {
          const { createdAt: _createdAt, state: _state, error: _error, ...body } = item;
          const [, account] = JSON.parse(scope) as [string, string];
          const response = await request<unknown>(`/messages?sender=${encodeURIComponent(account)}`, body);
          const delivery = confirmMessageDelivery(response, item.conversationId, account, item.requestId);
          if (storageScope() !== scope || active.current.scope !== scope) return;
          active.current.accepted(delivery);
          await change(current => current.filter(row => row.requestId !== item.requestId));
        } catch (cause: unknown) {
          if (storageScope() !== scope || active.current.scope !== scope) return;
          if (!retries.current.defer(item.requestId, cause, Date.now())) {
            const err = cause as { code?: string; message?: string } | null;
            const error = err?.code === 'INVALID_RESPONSE'
              ? 'Delivery could not be confirmed. Check the conversation before retrying.'
              : err?.message || String(cause);
            await change(current => current.map(row => row.requestId === item.requestId ? { ...row, state: 'failed', error } : row));
          }
        } finally {
          running.current = false; setSending(undefined);
          setWake(value => value + 1);
        }
      };
      timer = setTimeout(() => void deliver().catch(() => {}), delay);
    }
    return () => { clearTimeout(timer); window.removeEventListener('online', onOnline); };
  }, [scope, ready, rows, wake, socketConnected]);

  return {
    rows, sending,
    add: (message: OutgoingMessage) => change(current => {
      if (current.length >= 100) throw new Error('The message queue is full. Wait for a connection before adding more messages.');
      return [...current, message];
    }),
    remove: (id: string) => change(current => current.filter(row => row.requestId !== id)),
    retry: (id: string) => change(current => current.map(row => row.requestId === id ? { ...row, state: undefined, error: undefined } : row)),
  };
}

export function QueuedMessages({ rows, sending, cancel, retry }: { rows: OutgoingMessage[]; sending?: string; cancel: (id: string) => void; retry: (id: string) => void }) {
  return rows.length > 0 && <div aria-label={t('Outgoing messages')} className="composer-wrap queued-messages">{rows.map(row => <div className="pending-send" key={row.requestId}>
    <span role="status">{t(row.state ? 'Message delivery failed' : row.requestId === sending ? 'Sending…' : 'Queued')}{row.content && <> · <bdi>{row.content}</bdi></>}</span>
    {row.error && <small>{t(row.error)}</small>}
    {row.state === 'failed' && Date.now() - row.createdAt < day && <button type="button" onClick={() => retry(row.requestId)}>{t('Retry message')}</button>}
    {row.requestId !== sending && <button type="button" onClick={() => cancel(row.requestId)}>{t(row.state ? 'Dismiss' : 'Cancel send')}</button>}
  </div>)}</div>;
}
