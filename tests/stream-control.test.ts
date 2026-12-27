import { afterEach, expect, it, vi } from 'vitest';
import { EventEmitter } from 'node:events';
import type { Socket } from 'socket.io-client';
import { bindViewerControl } from '../apps/web/src/StreamControl';

const available = { id: 'lease', state: 'available', rev: 1 };
const pending = { id: 'lease', userId: 'viewer', token: 'grant', state: 'pending', rev: 2 };
const active = { ...pending, state: 'active', rev: 3 };
const click = { kind: 'click', x: .1, y: .9 } as const;

async function fixture() {
  vi.useFakeTimers();
  vi.stubGlobal('document', Object.assign(new EventTarget(), { hidden: false }));
  vi.stubGlobal('window', new EventTarget());
  const events = new EventEmitter();
  type Reply = (err: null, response: {ok: boolean; data: unknown}) => void;
  const calls: {event: string; body: Record<string, unknown>; reply: (data: unknown) => void}[] = [];
  const socket = Object.assign(events, {
    connected: true,
    timeout: () => ({ emit(event: string, body: Record<string, unknown>, callback: Reply) {
      calls.push({ event, body, reply: (data: unknown) => callback(null, { ok: true, data }) });
    } }),
  });
  Object.assign(socket, { volatile: socket });
  const commands: Parameters<typeof bindViewerControl>[3] = { current: null };
  const status = vi.fn();
  const dispose = bindViewerControl(socket as unknown as Socket, 'lease', 'viewer', commands, status, vi.fn());
  const output = () => calls.filter(c => c.event === 'share:input').map(c => c.body);
  const push = (s: object) => events.emit('share:control', s);
  const start = () => { commands.current!.request(); push(pending); };
  calls[0].reply(available);
  await Promise.resolve();
  return { calls, output, start, push, socket, commands: commands.current!, status, dispose };
}
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });

it('rejects unsolicited control and grants for a different viewer or lease', async () => {
  const f = await fixture();
  f.push(active);
  f.commands.send(click);
  f.start();
  for (const mismatch of [{ id: 'other' }, { userId: 'other' }, { token: 'wrong' }]) {
    f.push({ ...active, ...mismatch });
    f.commands.send(click);
  }
  expect(f.output()).toEqual([]);
  f.push(active);
  f.commands.send(click);
  expect(f.output()[0]).toMatchObject({ ...click, id: 'lease', token: 'grant' });
  f.dispose();
});

it('does not send typing without explicit keyboard access, or reuse a revoked grant', async () => {
  const f = await fixture();
  f.start(); f.push(active);
  f.commands.send({ kind: 'text', text: 'پ' });
  f.commands.send({ kind: 'key', key: 'Enter' });
  expect(f.output()).toEqual([]);
  f.push({ ...available, rev: 4 });
  f.push({ ...active, keyboard: true });
  f.commands.send(click);
  expect(f.output()).toEqual([]);
  expect(f.status).toHaveBeenLastCalledWith({ ...available, rev: 4 });
  f.dispose();
});

it('stops locally before a delayed heartbeat and never resumes from stale acknowledgements', async () => {
  const f = await fixture();
  f.start(); f.push({ ...active, keyboard: true });
  f.commands.send({ kind: 'text', text: 'س' });
  expect(f.output()).toHaveLength(1);
  await vi.advanceTimersByTimeAsync(3000);
  const heartbeat = f.calls.at(-1)!;
  expect(heartbeat.body).toMatchObject({ token: 'grant', action: 'heartbeat' });
  f.commands.stop();
  expect(f.calls.at(-1)!.body).toMatchObject({ action: 'stop', token: 'grant' });
  heartbeat.reply(active);
  await Promise.resolve();
  f.commands.send(click);
  expect(f.output()).toHaveLength(1);
  f.dispose();
});

it('cancels a request even when its token arrives after unmount', async () => {
  const f = await fixture();
  f.commands.request();
  const request = f.calls.at(-1)!;
  f.dispose(); request.reply(pending);
  await Promise.resolve();
  expect(f.calls.at(-1)!.body).toMatchObject({ action: 'stop', token: 'grant' });
  expect(f.socket.listenerCount('share:control')).toBe(0);
});

it.each(['hidden','disconnect','timeout'])('fails closed on %s', async mode => {
  const f = await fixture();
  f.start(); f.push(active);
  if (mode === 'hidden') {
    Object.assign(document, { hidden: true });
    document.dispatchEvent(new Event('visibilitychange'));
  } else if (mode === 'disconnect') {
    f.socket.connected = false; f.socket.emit('disconnect');
    f.socket.connected = true; f.socket.emit('connect');
  } else await vi.advanceTimersByTimeAsync(9100);
  f.push(active);
  f.commands.send(click);
  expect(f.output()).toEqual([]);
  f.dispose();
});
