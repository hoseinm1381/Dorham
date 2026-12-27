import { useEffect, useRef, useState, type RefObject } from 'react';
import { Check, ChevronDown, ChevronUp, Clock3, Keyboard, Mouse, MousePointerClick, Square, X } from 'lucide-react';
import type { Socket } from 'socket.io-client';
import { ack } from '../../../packages/media/src/signaling';
import { t } from './i18n';
import './stream-control.css';

type Status = { id: string; state: 'off' | 'available' | 'pending' | 'active' | 'busy'; userId?: string; token?: string; keyboard?: boolean; rev?: number };
type Point = { x: number; y: number };
type Input = ({ kind: 'move' | 'click' | 'right' } & Point) | ({ kind: 'scroll'; delta: number } & Point) | { kind: 'key'; key: string } | { kind: 'text'; text: string };
type Action = 'status' | 'heartbeat' | 'request' | 'stop';
type Commands = { send: (event: Input) => void; request: () => void; stop: () => void };
export type ViewerControl = { socket: RefObject<Socket | null>; userId: string };

export function bindViewerControl(connection: Socket, id: string, userId: string, commands: RefObject<Commands | null>, setStatus: (status?: Status) => void, setNotice: (message: string) => void) {
  let live = true, requested = false, revision = 0, lastMove = 0, lastScroll = 0;
  let current: Status | undefined;
  let highestRevision = -1;
  let timer: ReturnType<typeof setTimeout>;
  let expiry: ReturnType<typeof setTimeout>;
  function tell(message: string) {
    setNotice(message);
    clearTimeout(timer);
    timer = setTimeout(() => setNotice(''), 3500);
  }
  const call = (action: Action, token?: string) =>
    ack<Status>(connection, 'share:control', { id, action, ...(token ? { token } : {}) });
  const forget = () => {
    revision++;
    requested = false;
    current = undefined;
    clearTimeout(expiry);
    if (live) setStatus(undefined);
  };
  const stop = () => {
    const token = current?.token;
    forget();
    if (token && connection?.connected) void call('stop', token).catch(() => {});
  };
  const update = (next: Status) => {
    if (!live || !connection.connected || next?.id !== id) return;
    if (next.rev == null || next.rev < highestRevision || (next.rev === highestRevision && current && next.state !== current.state)) return;
    const owned = next.state === 'active' || next.state === 'pending';
    if (owned && (!requested || !next.token || next.userId !== userId || document.hidden)) return;
    if (next.state === 'active' && !current?.token) return;
    if (owned && current?.token && next.token !== current.token) return;
    if (current?.token && !owned) tell(current.state === 'pending' ? t('Control request ended') : t('Control ended'));
    if (!owned) requested = false;
    revision++;
    clearTimeout(expiry);
    current = next;
    highestRevision = next.rev;
    setStatus(next);
    if (owned) expiry = setTimeout(() => { stop(); tell(t('Control timed out')); }, next.state === 'pending' ? 27000 : 9000);
  };
  const sync = async () => {
    if (!live || !connection.connected || document.hidden || requested && !current?.token) return;
    const check = revision;
    try {
      const next = await call(current?.token ? 'heartbeat' : 'status', current?.token);
      if (live && check === revision) update(next);
    } catch {
      if (live && check === revision) forget();
    }
  };
  commands.current = {
    stop,
    request: async () => {
      if (!live || !connection.connected || current?.state !== 'available' || requested || document.hidden) return;
      requested = true;
      const check = ++revision;
      setStatus({ id, state: 'pending' });
      setNotice('');
      try {
        const result = await call('request');
        if (live && revision === check) update(result);
        else if ((!live || !requested) && result.token && connection.connected) void call('stop', result.token).catch(() => {});
      } catch {
        if (live && check === revision) { forget(); tell(t('Could not request control')); }
      }
    },
    send: event => {
      if (!live || !connection.connected || !current?.token || current.state !== 'active' || document.hidden) return;
      if ((event.kind === 'key' || event.kind === 'text') && !current.keyboard) return;
      if (event.kind === 'move') {
        if (performance.now() - lastMove < 50) return;
        lastMove = performance.now();
      }
      const token = current.token;
      if (event.kind === 'scroll') {
        if (performance.now() - lastScroll < 100) return;
        lastScroll = performance.now();
      }
      void ack(connection.volatile, 'share:input', { id, token, ...event }).catch(() => {
        if (!live || token !== current?.token || event.kind === 'move') return;
        tell(t('Input was not sent'));
      });
    },
  };
  const visibility = () => { if (document.hidden) stop(); else void sync(); };
  const disconnect = () => { highestRevision = -1; forget(); };
  connection.on('share:control', update);
  connection.on('disconnect', disconnect);
  connection.on('connect', sync);
  document.addEventListener('visibilitychange', visibility);
  window.addEventListener('pagehide', stop);
  const interval = setInterval(sync, 3000);
  void sync();
  return () => {
    live = false;
    commands.current = null;
    clearTimeout(timer);
    clearInterval(interval);
    connection.off('share:control', update);
    connection.off('disconnect', disconnect);
    connection.off('connect', sync);
    document.removeEventListener('visibilitychange', visibility);
    window.removeEventListener('pagehide', stop);
    stop();
  };
}

export function useViewerControl(viewer: ViewerControl | undefined, id: string | undefined) {
  const [status, setStatus] = useState<Status>();
  const [notice, setNotice] = useState('');
  const commands = useRef<Commands | null>(null);
  const connection = viewer?.socket.current;
  const userId = viewer?.userId;
  useEffect(() => {
    setStatus(undefined); setNotice('');
    if (!connection?.connected || !id || !userId) return;
    return bindViewerControl(connection, id, userId, commands, setStatus, setNotice);
  }, [connection, id, userId]);

  const state = id && status?.id === id && connection?.connected ? status.state : 'off';
  const active = state === 'active';
  const [secondary, setSecondary] = useState(false);
  const last = useRef<Point>({ x: .5, y: .5 });
  useEffect(() => { setSecondary(false); last.current = { x: .5, y: .5 }; }, [active, id]);
  const send = (event: Input) => commands.current?.send(event);
  const at = (x: number, y: number) => last.current = { x: x / 10000, y: y / 10000 };
  return {
    active, state, keyboard: active && status?.keyboard, notice, secondary, setSecondary,
    request: () => commands.current?.request(), stop: () => commands.current?.stop(), send,
    click: (x: number, y: number) => { send({ kind: secondary ? 'right' : 'click', ...at(x, y) }); setSecondary(false); },
    right: (x: number, y: number) => send({ kind: 'right', ...at(x, y) }),
    move: (x: number, y: number) => send({ kind: 'move', ...at(x, y) }),
    scroll: (delta: number, x?: number, y?: number) => send({ kind: 'scroll', delta, ...(x != null && y != null ? at(x, y) : last.current) }),
  };
}

type Controller = ReturnType<typeof useViewerControl>;
export function RequestControl({ control }: { control: Controller }) {
  if (control.state !== 'available' && control.state !== 'busy') return null;
  const busy = control.state === 'busy';
  const label = t(busy ? 'Someone else is controlling this screen' : 'Request control');
  return <button type="button" className="assist-request" title={label} aria-label={label} disabled={busy} onClick={control.request}>
    <MousePointerClick size={17}/><span>{busy ? t('In use') : label}</span>
  </button>;
}

const navigation = new Set(['Enter', 'Backspace', 'Tab', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Delete']);
export function ControlStrip({ control }: { control: Controller }) {
  const [typing, setTyping] = useState(false);
  const active = control.active;
  const pending = control.state === 'pending';
  useEffect(() => { if (!control.keyboard) setTyping(false); }, [control.keyboard]);
  if (!active && !pending && !control.notice) return null;
  const hint = control.secondary ? t('Tap to right-click') : t('You have control');
  const text = (value: string) => {
    if (value === ' ') control.send({ kind: 'key', key: 'Space' });
    else if (Array.from(value).length === 1 && !/\p{Cc}/u.test(value)) control.send({ kind: 'text', text: value });
  };
  return <div className="assist-strip" data-active={active}>
    {typing && control.keyboard ? <input autoFocus type="text" dir="auto" autoComplete="off" autoCorrect="off" autoCapitalize="off" spellCheck={false}
      aria-label={t('Type on the shared screen')} placeholder={t('Type on the shared screen')}
      onPaste={e => e.preventDefault()} onDrop={e => e.preventDefault()} onKeyDown={e => {
        e.stopPropagation();
        if (e.ctrlKey || e.metaKey || e.altKey) { e.preventDefault(); return; }
        if (e.nativeEvent.isComposing) return;
        if (e.key === 'Escape') { e.preventDefault(); setTyping(false); return; }
        if (navigation.has(e.key) && e.key !== 'Tab') {
          e.preventDefault();
          control.send({ kind: 'key', key: e.key });
        }
      }} onInput={e => {
        if (e.currentTarget !== document.activeElement || (e.nativeEvent as InputEvent).isComposing) return;
        text(e.currentTarget.value);
        e.currentTarget.value = '';
      }} onCompositionEnd={e => { if (e.currentTarget === document.activeElement) text(e.data); e.currentTarget.value = ''; }}/> :
      <span role="status">{pending ? <Clock3 size={15}/> : <Mouse size={15}/>}<span>{pending ? t('Waiting for approval') : control.notice || hint}</span></span>}
    {active && <>
      {!typing && <>
        <button type="button" aria-pressed={control.secondary} aria-label={t('Right-click next tap')} title={t('Right-click next tap')} onClick={() => control.setSecondary(!control.secondary)}><MousePointerClick size={17}/></button>
        <button type="button" aria-label={t('Scroll up')} title={t('Scroll up')} onClick={() => control.scroll(3)}><ChevronUp size={17}/></button>
        <button type="button" aria-label={t('Scroll down')} title={t('Scroll down')} onClick={() => control.scroll(-3)}><ChevronDown size={17}/></button>
      </>}
      {control.keyboard && <button type="button" aria-pressed={typing} aria-label={t('Type on the shared screen')} title={t('Type on the shared screen')} onClick={() => setTyping(!typing)}>{typing ? <Check size={17}/> : <Keyboard size={17}/>}</button>}
    </>}
    {(pending || active) && <button type="button" className="assist-stop" onClick={control.stop} aria-label={t(pending ? 'Cancel request' : 'Stop control')}>{pending ? <X size={15}/> : <Square size={11} fill="currentColor"/>}{pending ? t('Cancel') : t('Stop')}</button>}
  </div>;
}
