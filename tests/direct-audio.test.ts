import { EventEmitter } from 'node:events';
import { expect, it, vi } from 'vitest';
import { useDirectCall } from '../apps/web/src/DirectCall';
import { DeferredTransport } from '../packages/media/src/deferred';
import { VoiceInputState } from '../packages/contracts/src/voice-hotkeys';

const rtc = vi.hoisted(() => ({
  loseMedia: (_reason: number) => {},
  ack: vi.fn(async (_socket: unknown, _event: string, message: any) => message.action === 'resume' ? { id: message.id, phase: 'active' } : {}),
  publishTrack: vi.fn(), setVolume: vi.fn(), switchActiveDevice: vi.fn(),
  setGain: vi.fn(), setNoiseRemoval: vi.fn(async (_mode: string) => {}),
  track: {
    muted: false, async mute() { this.muted = true; }, async unmute() { this.muted = false; },
    stop: vi.fn(), setProcessor: vi.fn(), setAudioContext: vi.fn(),
  },
}));
vi.mock('react', () => ({
  useRef: (current: unknown) => ({ current }), useEffect: vi.fn(), useState: () => [null, vi.fn()],
}));
vi.mock('../apps/web/src/notifications', () => ({ playCue: vi.fn() }));
vi.mock('../apps/web/src/i18n', () => ({}));
vi.mock('../apps/web/src/MicrophoneHelp', () => ({}));
vi.mock('../apps/web/src/audio-choices', () => ({ readAudioChoices: () => ({}) }));
vi.mock('../apps/web/src/AudioProcessingControls', () => ({ readAudioProcessingPreferences: () => ({}) }));
vi.mock('../packages/media/src/network-pressure', () => ({ reportMediaPressure: vi.fn() }));
vi.mock('../packages/media/src/signaling', () => ({ ack: rtc.ack }));
vi.mock('../packages/media/src/microphone-gain', () => ({
  MicrophoneGain: class {
    setEnabled() {} setClarity() {} setNoiseFilter() {} destroy() {}
    setGain = rtc.setGain;
    setNoiseRemoval = rtc.setNoiseRemoval;
  },
}));
vi.mock('livekit-client', () => ({
  RoomEvent: { Disconnected: 'disconnected' }, DisconnectReason: { MEDIA_FAILURE: 15, PARTICIPANT_REMOVED: 4 },
  Track: { Source: {} }, ConnectionQuality: {}, createLocalAudioTrack: async () => rtc.track,
  Room: class {
    remoteParticipants = new Map([['peer', { setVolume: rtc.setVolume }]]);
    localParticipant = { publishTrack: rtc.publishTrack };
    switchActiveDevice = rtc.switchActiveDevice;
    on(event: string, callback: (reason: number) => void) {
      if (event === 'disconnected') rtc.loseMedia = callback;
    }
    async connect() {} async disconnect() {}
  },
}));

it('preserves manual mute, protects private tests and routes changes to the active DM', async () => {
  vi.stubGlobal('window', new EventTarget());
  vi.stubGlobal('AudioContext', class { async close() {} });
  const socket = new EventEmitter(), input = new VoiceInputState();
  input.configure('open');
  input.manual();
  input.release();
  const error = vi.fn();
  const direct = useDirectCall(error, () => input.muted);
  const detach = direct.attach(socket as any, 'me');
  const media = new DeferredTransport('livekit', {} as any, direct);
  try {
    socket.emit('dm:call-state', { id: 'dm', phase: 'outgoing' });
    socket.emit('dm:call-state', { id: 'dm', phase: 'active' });
    await vi.waitFor(() => expect(rtc.publishTrack).toHaveBeenCalled());
    expect(rtc.track.muted).toBe(true);
    await direct.setMuted(false);
    expect(rtc.track.muted).toBe(false);
    const finish = await media.beginAudioTest();
    expect(rtc.track.muted).toBe(true);
    expect(rtc.setVolume).toHaveBeenLastCalledWith(0);
    await direct.setMuted(false);
    expect(rtc.track.muted).toBe(true);
    await finish();
    expect(rtc.track.muted).toBe(false);
    expect(rtc.setVolume).toHaveBeenLastCalledWith(1);
    await media.setDevice('mic');
    await media.setOutputDevice('phones');
    expect(rtc.switchActiveDevice.mock.calls).toEqual([['audioinput', 'mic'], ['audiooutput', 'phones']]);
    window.dispatchEvent(new CustomEvent('dorham-microphone-gain', { detail: 1.5 }));
    expect(rtc.setGain).toHaveBeenCalledWith(1.5);
    expect(rtc.setNoiseRemoval).toHaveBeenCalledWith('strong');
    expect(error).not.toHaveBeenCalled();
  } finally { detach(); await media.destroy(); vi.unstubAllGlobals(); }
});

async function activeCall() {
  vi.stubGlobal('window', new EventTarget());
  vi.stubGlobal('AudioContext', class { async close() {} });
  rtc.publishTrack.mockClear();
  rtc.ack.mockClear();
  const socket = Object.assign(new EventEmitter(), { connected: true });
  const error = vi.fn();
  const direct = useDirectCall(error, () => false);
  const detach = direct.attach(socket as any, 'me');
  socket.emit('dm:call-state', { id: 'dm', phase: 'outgoing' });
  socket.emit('dm:call-state', { id: 'dm', phase: 'active', resumeToken: 'ticket' });
  await vi.waitFor(() => expect(rtc.publishTrack).toHaveBeenCalledOnce());
  return {
    socket, error, direct,
    down() { socket.connected = false; socket.emit('disconnect', 'transport close'); },
    up() { socket.connected = true; socket.emit('connect'); },
    cleanup() { detach(); vi.useRealTimers(); vi.unstubAllGlobals(); },
  };
}

it('holds mic until the DM socket is rebound and preserves mute across retries', async () => {
  const f = await activeCall();
  try {
    vi.useFakeTimers();
    f.down();
    expect(rtc.track.muted).toBe(true);
    expect(f.direct.isActive()).toBe(true);
    rtc.ack.mockRejectedValueOnce(new Error('lost reply'));
    f.up();
    await vi.advanceTimersByTimeAsync(100);
    expect(rtc.track.muted).toBe(true);
    await f.direct.setMuted(true);
    await vi.advanceTimersByTimeAsync(1000);
    expect(rtc.ack).toHaveBeenLastCalledWith(f.socket, 'dm:call', {action:'resume', id:'dm', resumeToken:'ticket'});
    expect(rtc.track.muted).toBe(true);
    await f.direct.setMuted(false);
    expect(rtc.track.muted).toBe(false);
    expect(rtc.publishTrack).toHaveBeenCalledOnce();
    expect(f.error).not.toHaveBeenCalled();
  } finally { f.cleanup(); }
});

it('does not resume a DM ended offline or refused by the server', async () => {
  const f = await activeCall();
  try {
    f.down();
    await f.direct.finish(f.socket as any, 'dm');
    f.up();
    expect(rtc.ack).toHaveBeenLastCalledWith(f.socket, 'dm:call', { action:'end', id:'dm', resumeToken:'ticket' });
    expect(f.direct.isActive()).toBe(false);
  } finally { f.cleanup(); }
  const g = await activeCall();
  try {
    vi.useFakeTimers();
    g.down();
    rtc.ack.mockRejectedValueOnce(Object.assign(new Error('ended'), {code:'CALL_ENDED'}));
    g.up();
    await vi.advanceTimersByTimeAsync(31000);
    expect(g.direct.isActive()).toBe(false);
    expect(g.error).toHaveBeenCalledOnce();
    expect(rtc.ack.mock.calls.filter(([, , body]) => body.action === 'resume')).toHaveLength(1);
  } finally { g.cleanup(); }
});

it('expires a DM after prolonged control loss and ignores stale success', async () => {
  const f = await activeCall();
  try {
    vi.useFakeTimers();
    let late!: (value: any) => void;
    f.down();
    rtc.ack.mockImplementationOnce(() => new Promise(resolve => { late = resolve; }));
    f.up();
    f.down();
    late({ id:'dm', phase:'active' });
    await vi.advanceTimersByTimeAsync(1000);
    expect(rtc.track.muted).toBe(true);
    await vi.advanceTimersByTimeAsync(30000);
    expect(f.direct.isActive()).toBe(false);
    expect(f.error).toHaveBeenCalledOnce();
  } finally { f.cleanup(); }
});

it('recreates the media after a transient DM failure but respects participant removal', async () => {
  const f = await activeCall();
  try {
    await f.direct.setMuted(true);
    rtc.loseMedia(15);
    await vi.waitFor(() => expect(rtc.publishTrack).toHaveBeenCalledTimes(2), { timeout: 2500 });
    expect(rtc.track.muted).toBe(true);
    expect(f.direct.isActive()).toBe(true);
    rtc.loseMedia(4);
    expect(f.direct.isActive()).toBe(false);
    expect(rtc.ack.mock.calls.filter(([, , body]) => body.action === 'resume')).toHaveLength(1);
  } finally { f.cleanup(); }
});
