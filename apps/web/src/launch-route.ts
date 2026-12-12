import { Capacitor, registerPlugin } from '@capacitor/core';

export const showAfter = 2500;
export const routeDuration = 11000;
export type Phase = 'primary' | 'backup' | 'failed' | 'connected';
type State = { phase: Phase; since: number };
let state: State | null = null;
const listeners = new Set<() => void>();
export const routeState = () => state;
export const watchRoute = (fn: () => void) => { listeners.add(fn); return () => { listeners.delete(fn); }; };
const update = (phase: Phase) => {
  state = { phase, since: Date.now() };
  listeners.forEach(fn => fn());
};

const bridge = registerPlugin<{ select(options: { alternate: boolean }): Promise<{ port: number }> }>('DorhamRoute');
let relayPort = 0;
export const onBackup = () => relayPort > 0;
const origin = 'https://dorhamapp.ir';

export function relayConfig(config: RTCConfiguration | undefined, port: number) {
  if (!port || !config?.iceServers) return config;
  const relays = config.iceServers.filter(server => server.username && server.credential &&
    [server.urls].flat().some(url => /^turns?:turn\.dorhamapp\.ir(?::\d+)?(?:\?|$)/i.test(url)));
  if (!relays.length) return config;
  return { ...config, iceTransportPolicy: 'relay' as const, iceServers: relays.map(({ username, credential }) =>
    ({ urls: 'turn:127.0.0.1:' + port + '?transport=tcp', username, credential })) };
}

// LiveKit delivers short-lived TURN credentials with its join and reconnect replies.
// Retain those credentials, redirect only Dorham TURN, and leave all other calls alone.
let installed = false;
function installRelay() {
  if (installed || !window.RTCPeerConnection) return;
  const Peer = window.RTCPeerConnection;
  window.RTCPeerConnection = class extends Peer {
    constructor(config?: RTCConfiguration) { super(relayConfig(config, relayPort)); }
    override setConfiguration(config?: RTCConfiguration) { super.setConfiguration(relayConfig(config, relayPort)); }
  };
  installed = true;
}

async function select(alternate: boolean) {
  const port = window.desktop ? await window.desktop.selectRoute?.(alternate)
    : (await bridge.select({ alternate }))?.port;
  if (alternate && !port) throw Error('Backup unavailable');
  relayPort = alternate ? Number(port) : 0;
  if (alternate) installRelay();
}

async function check(signal: AbortSignal) {
  const response = await fetch(origin + '/ready', { signal, redirect: 'error', cache: 'no-store', credentials: 'omit' });
  return response.ok && (await response.json()).status === 'ready';
}

export function switchRoute(backup: boolean) {
  sessionStorage.setItem('dorham.next-route', backup ? 'relay' : 'direct');
  window.location.reload();
}
export async function tryRoutes(setRoute = select, probe = check, report = update, relayFirst = false) {
  for (const alternate of (relayFirst ? [true, false] : [false, true])) {
    report(alternate ? 'backup' : 'primary');
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), routeDuration);
    try {
      const result = await Promise.race([
        new Promise<boolean>(resolve => controller.signal.addEventListener('abort', () => resolve(false), { once: true })),
        (async () => {
          await setRoute(alternate);
          while (!controller.signal.aborted) {
            try { if (await probe(controller.signal)) return true; } catch { /* Transient network failure */ }
            if (!controller.signal.aborted) await new Promise(resolve => setTimeout(resolve, 900));
          }
          return false;
        })(),
      ]);
      if (result) { report('connected'); return true; }
    } catch { /* Unsupported native routing. */ }
    finally { clearTimeout(timeout); controller.abort(); }
  }
  report('failed');
  return false;
}

let attempt: Promise<boolean> | undefined;
export function launchRoute(server: string) {
  if ((!window.desktop?.selectRoute && Capacitor.getPlatform() !== 'android') || server !== origin) return Promise.resolve(true);
  if (!attempt) {
    const relayFirst = sessionStorage.getItem('dorham.next-route') === 'relay';
    sessionStorage.removeItem('dorham.next-route');
    attempt = tryRoutes(select, check, update, relayFirst).then(ok => { if (!ok) attempt = undefined; return ok; });
  }
  return attempt;
}
