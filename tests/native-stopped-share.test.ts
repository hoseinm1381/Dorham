import { EventEmitter } from 'node:events';
import { it, expect, vi } from 'vitest';
import { NativeTransport } from '../packages/media/src/native';

const plugin = vi.hoisted(() => ({
  prepare: async () => ({}), join: async () => ({}), setState: async () => {},
  updateRoom: async () => {}, leave: async () => {}, stopShare: vi.fn(async () => {}),
  startShare: async () => {}, addListener: vi.fn(async (_event: string, _fn: () => void) => ({ remove: async () => {} })),
}));
vi.mock('@capacitor/core', () => ({ registerPlugin: () => plugin }));

it('releases a retained server lease after Android stops projection while offline', async () => {
  vi.stubGlobal('window', new EventTarget());
  vi.stubGlobal('MediaStream', class {});
  const lease = { id: 'share', userId: 'me' };
  const room = { channelId: 'voice', members: [], shares: [] as typeof lease[] };
  const events: string[] = [];
  const socket = Object.assign(new EventEmitter(), {
    connected: true,
    timeout: () => ({ emit(name: string, _: unknown, reply: (error: null, result: unknown) => void) {
      events.push(name);
      if (name === 'share:start' || name === 'share:stop') {
        room.shares = name === 'share:start' ? [lease] : [];
        socket.emit('voice:room', { ...room });
      }
      reply(null, { ok: true, data: { room: { ...room }, lease, epoch: 'session', resumeToken: 'ticket' } });
    } }),
  });
  const transport = new NativeTransport({ socket: socket as any, userId: 'me', emit: vi.fn() });
  try {
    await transport.join('voice');
    await transport.startShare();
    socket.connected = false;
    socket.emit('disconnect', 'transport close');
    plugin.addListener.mock.calls.find(([event]) => event === 'captureStopped')![1]();
    await Promise.resolve();
    expect(plugin.stopShare).toHaveBeenCalled();
    expect(events).not.toContain('share:stop');
    socket.connected = true;
    socket.emit('connect');
    await vi.waitFor(() => expect(transport.room?.shares).toHaveLength(0));
    expect(events.filter(event => event === 'share:stop')).toHaveLength(1);
    await transport.startShare();
    expect(transport.room?.shares).toHaveLength(1);
  } finally {
    await transport.destroy();
    vi.unstubAllGlobals();
  }
});
