import { Capacitor, registerPlugin } from '@capacitor/core';
import { io, type Socket } from 'socket.io-client';
import instance from './instance.json';
import { installNativeVisibility } from './native-visibility';
import { setDesktopCaptureCapabilities } from '../../../packages/media/src/screen-capture';
import { pauseBulkRequest, reserveSpeechBandwidth, waitForBulkTransfer } from '../../../packages/media/src/network-pressure';
import { localMediaBytes, readLocal, removeLocal, saveMedia, savePartialMedia, saveUpload, storageScope, storageSettings } from './offline-storage';
import { prepareBrowserDownload, writeBrowserDownload } from './download-folder';
declare global {
  interface Window {
    desktop?: {
      selectRoute?(alternate: boolean): Promise<number>;
      openMicrophoneSettings?(soundInput: boolean): Promise<void>;
      resetMicrophonePermission?(): Promise<void>;
      getDownloadFolder?(): Promise<string | null>;
      chooseDownloadFolder?(): Promise<string | null>;
      resetDownloadFolder?(): Promise<void>;
      onOverlayPreferences?(listener: (preferences: import('./WindowsVoiceOverlay').OverlayPreferences) => void): () => void;
      onVisibility?(listener: (visible: boolean) => void): () => void;
      getOverlay?(): Promise<import('./WindowsVoiceOverlay').OverlayPreferences>;
      configureOverlay?(value: import('./WindowsVoiceOverlay').OverlayPreferences): Promise<import('./WindowsVoiceOverlay').OverlayPreferences>;
      updateOverlay?(value: import('./WindowsVoiceOverlay').OverlayState): void;
      getServer(): Promise<string>;
      setServer(url: string): Promise<void>;
      getSecret(): Promise<string | null>;
      setSecret(secret: string | null): Promise<void>;
      setInCall(active: boolean): void;
      setMiniWindow?(active: boolean): Promise<void>;
      setLanguage?(value: string): Promise<void>;
      version?: string;
      getAppInfo?(): Promise<{ version: string; platform: string }>;
      checkUpdate?(): Promise<{ current: string; latest: string; available: boolean }>;
      installUpdate?(): Promise<{ started: boolean }>;
      getUpdateState?(): Promise<import('./ReleaseProvider').WindowsUpdateState>;
      onUpdateState?(listener: (state: import('./ReleaseProvider').WindowsUpdateState) => void): () => void;
      prepareUpdate?(): Promise<void>;
      cancelUpdate?(): Promise<void>;
      setAutoUpdate?(enabled: boolean): Promise<void>;
      getCaptureCapabilities?(): Promise<{ sharedAudio: boolean }>;
      captureNativeVideo?(
        settings: import('../../../packages/media/src/screen-capture').ScreenCaptureSettings,
        audio: boolean,
        replacing?: boolean,
      ): Promise<import('../../../packages/media/src/screen-capture').NativeVideo>;
      getCaptureSelection?(): Promise<{ sourceName: string; audioScope: 'none' | 'application' | 'system' } | null>;
      startCaptureAudio?(captureId?: number): Promise<{ id: string; sourceName: string; audioScope: 'application' | 'system' }>;
      stopCaptureAudio?(id: string): void;
      acknowledgeCaptureAudio?(id: string): void;
      onCaptureAudio?(listener: (packet: { id: string; pcm?: Uint8Array; error?: string }) => void): () => void;
      systemAudioSafe?: boolean;
      configureVoiceHotkey(
        value: import('../../../packages/contracts/src/voice-hotkeys').VoiceInputPreferences,
      ): Promise<{ supported: boolean }>;
      onVoiceHotkey(
        listener: (event: { type: 'down' | 'up' | 'release' | 'error' | 'ready'; message?: string; background?: boolean }) => void,
      ): () => void;
    };
  }
}
interface DorhamSecretsPlugin {
  get(): Promise<{ value: string | null }>;
  set(options: { value: string | null }): Promise<void>;
}
interface DorhamFilesPlugin {
  addListener(
    eventName: 'download',
    listener: (state: { active: boolean; progress: number }) => void,
  ): Promise<{ remove(): Promise<void> }>;
  cancel(): Promise<void>;
  download(options: {
    url: string;
    name: string;
    accessToken: string;
    scope: string;
    limit: number;
    gallery: boolean;
    cachedData?: string;
  }): Promise<{ saved: boolean; handle?: string }>;
  openSaved(options: { handle: string }): Promise<void>;
  pendingShare(): Promise<AndroidShare | null | undefined>;
  dismissShare(options: { id: string }): Promise<void>;
  readShare(options: { id: string; index: number; offset: number }): Promise<{ data?: string; done?: boolean }>;
}
const store = registerPlugin<DorhamSecretsPlugin>('DorhamSecrets');
const files = registerPlugin<DorhamFilesPlugin>('DorhamFiles');
export const native = Capacitor.isNativePlatform() || (typeof window !== 'undefined' && Boolean(window.desktop));
let base = '', csrf = '', access = '', accessExpires = 0, refreshPromise: Promise<boolean> | null = null;
let webSessionUserId: string | null = null;
let webProofPromise: Promise<{ csrf: string; user: { id: string } }> | null = null;
let nativeSessionGeneration = 0;
export async function initialize() {
  const defaultServer = import.meta.env.VITE_DEFAULT_SERVER_URL || instance.defaultServerUrl;
  if (window.desktop) {
    installNativeVisibility();
    base = await window.desktop.getServer() || defaultServer;
    if (window.desktop.getCaptureCapabilities) {
      setDesktopCaptureCapabilities(await window.desktop.getCaptureCapabilities());
    }
  } else if (native) {
    base = localStorage.getItem('dorham.server') || defaultServer;
  }
}
export const serverUrl = () => base;
export async function setServer(value: string) {
  const url = new URL(value);
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && ['localhost', '127.0.0.1', '10.0.2.2'].includes(url.hostname))) {
    throw new Error('Use HTTPS for your server address.');
  }
  if (base !== url.origin) {
    access = '';
    csrf = '';
    webSessionUserId = null;
    await setSecret(null);
  }
  base = url.origin;
  if (window.desktop) await window.desktop.setServer(base);
  else localStorage.setItem('dorham.server', base);
}
export const assetUrl = (value: string | null) => value ? `${base}${value}` : undefined;
async function getSecret() { if (window.desktop) return window.desktop.getSecret(); if (native) return (await store.get()).value as string | null; return null; }
async function setSecret(value: string | null) { if (!value) nativeSessionGeneration++; if (window.desktop) await window.desktop.setSecret(value); else if (native) await store.set({ value }); }
type NativeCredential = { token: string; rotation?: { id: string; proof: string } };
function credential(raw: string): NativeCredential {
  if (!raw.startsWith('{')) return { token: raw };
  const parsed = JSON.parse(raw);
  if (!parsed || typeof parsed.token !== 'string' || !parsed.token || (parsed.rotation !== undefined &&
      (typeof parsed.rotation?.id !== 'string' || !parsed.rotation.id ||
       typeof parsed.rotation.proof !== 'string' || !/^[a-zA-Z0-9_-]{43}$/.test(parsed.rotation.proof)))) {
    throw new Error('The saved sign-in is temporarily unavailable. Please retry.');
  }
  return parsed;
}
function requireNativeTokens(data: unknown): asserts data is { accessToken: string; refreshToken: string; csrf?: string } {
  const value = data as { accessToken?: unknown; refreshToken?: unknown } | null | undefined;
  if (typeof value?.accessToken !== 'string' || !value.accessToken.trim() ||
      typeof value?.refreshToken !== 'string' || !value.refreshToken.trim()) {
    throw new Error('The server returned an incomplete sign-in response. Please retry.');
  }
}
function newRotation() {
  const proof = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32)))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
  return { id: crypto.randomUUID(), proof };
}
async function refreshSession(): Promise<boolean> {
  if (!native) return false;
  if (refreshPromise) return refreshPromise;
  refreshPromise = (async () => {
    const generation = nativeSessionGeneration, origin = base;
    const stored = await getSecret(); if (!stored || generation !== nativeSessionGeneration || origin !== base) return false;
    const { token: refreshToken, rotation: saved } = credential(stored); if (!refreshToken) return false;
    const rotation = saved || newRotation();
    // Persist the exact request before sending, even after a previous failed disk commit.
    await setSecret(JSON.stringify({ token: refreshToken, rotation }));
    if (generation !== nativeSessionGeneration || origin !== base) return false;
    const send = (path: string, body: object) => fetch(`${origin}/api/v1/auth/${path}`, { method: 'POST', signal: AbortSignal.timeout(30000), headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
    let response = await send('refresh-safe', { refreshToken, requestId: rotation.id, retryProof: rotation.proof });
    if (generation !== nativeSessionGeneration || origin !== base) return false;
    if (response.status === 404 || response.status === 405) response = await send('refresh', { refreshToken, requestId: rotation.id });
    if (generation !== nativeSessionGeneration || origin !== base) return false;
    if (!response.ok) {
      const data = await response.json().catch(() => null);
      if (response.status === 401 && data?.error?.code === 'REFRESH_INVALID') {
        if (generation !== nativeSessionGeneration || origin !== base) return false;
        await forgetSession();
        window.dispatchEvent(new Event('dorham-session-revoked'));
        return false;
      }
      throw new Error('The server is temporarily unavailable. Try again.');
    }
    const data = await response.json(); if (generation !== nativeSessionGeneration || origin !== base) return false;
    requireNativeTokens(data);
    await setSecret(data.refreshToken);
    if (generation !== nativeSessionGeneration || origin !== base) return false;
    access = data.accessToken; accessExpires = Date.now() + 15 * 60000; csrf = data.csrf || ''; return true;
  })();
  try { return await refreshPromise; } finally { refreshPromise = null; }
}
let lastWebRenewal = 0, webCredentialGeneration = 0, webRenewal: Promise<void> | null = null;
// Browser tabs share the HttpOnly session cookie, but keep their proof in memory.
// Recover only for the same account; never resend an action as a different user.
async function synchronizeWebProof(expectedUser: string) {
  webProofPromise ||= (async () => {
    const response = await fetch(`${base}/api/v1/auth/me`, { credentials: 'include', signal: AbortSignal.timeout(15000) });
    const data = await response.json();
    if (!response.ok || !data.csrf || !data.user?.id) throw Object.assign(new Error(data.error?.message || 'Session expired. Sign in again.'), { status: response.status, code: data.error?.code });
    return data as { csrf: string; user: { id: string } };
  })().finally(() => { webProofPromise = null; });
  const proof = await webProofPromise;
  if (proof.user.id !== expectedUser || webSessionUserId !== expectedUser) {
    if (webSessionUserId === expectedUser) window.dispatchEvent(new Event('dorham-session-revoked'));
    throw Object.assign(new Error('Your account changed in another tab. Reload Dorham to continue.'), { code: 'SESSION_CHANGED' });
  }
  csrf = proof.csrf;
  webCredentialGeneration++;
}
export async function maintainSession() {
  if (native) {
    if (Date.now() >= accessExpires - 120000 && !await refreshSession()) throw new Error('Session expired. Sign in again.');
    return;
  }
  if (Date.now() - lastWebRenewal < 12 * 3600000) return;
  // The replacement cookie becomes authoritative only after its first use.
  // Never retire a working browser cookie if the renewal response is lost.
  webRenewal ||= request('/auth/renew', { confirmDelivery: true }).then(() => {
    lastWebRenewal = Date.now();
    webCredentialGeneration++;
  }).finally(() => { webRenewal = null; });
  await webRenewal;
}
export async function request<T = any>(route: string, body?: unknown, method = body === undefined ? 'GET' : 'POST', retry = true, options: { signal?: AbortSignal; timeoutMs?: number } = {}): Promise<T> {
  if (native && !base) throw new Error('Enter your server address to connect.');
  if (!native && route !== '/auth/renew' && webRenewal) await webRenewal;
  const credentialGeneration = webCredentialGeneration;
  const sentAccess = access, nativeGeneration = nativeSessionGeneration, requestOrigin = base;
  const headers: Record<string, string> = { ...(access ? { Authorization: `Bearer ${access}` } : {}), ...(csrf ? { 'X-CSRF-Token': csrf } : {}), ...(native ? { 'X-Dorham-Native': '1' } : {}) };
  const raw = body instanceof Blob;
  const payload = !raw && body && typeof body === 'object' && !(body instanceof FormData) ? { requestId: crypto.randomUUID(), ...body } : body;
  if (raw) headers['Content-Type'] = 'application/octet-stream';
  else if (payload && !(payload instanceof FormData)) headers['Content-Type'] = 'application/json';
  if (payload instanceof FormData) headers['X-Request-Id'] = crypto.randomUUID();
  const timeout = AbortSignal.timeout(options.timeoutMs ?? (route.startsWith('/auth/') ? 30000 : method === 'GET' ? 15000 : 20000));
  let response: Response;
  try {
    response = await fetch(`${base}/api/v1${route}`, {
      method,
      credentials: 'include',
      headers,
      signal: options.signal ? AbortSignal.any([timeout, options.signal]) : timeout,
      body: payload instanceof FormData || payload instanceof Blob ? payload : payload ? JSON.stringify(payload) : undefined,
    });
  } catch (e) {
    if (!options.signal?.aborted && requestOrigin === base) window.dispatchEvent(new Event('dorham-api-unavailable'));
    if (timeout.aborted) throw Object.assign(new Error('Connection timed out. Please try again.'), { code: 'TIMEOUT' });
    throw e;
  }
  if (response.status >= 500 && requestOrigin === base) window.dispatchEvent(new Event('dorham-api-unavailable'));
  // Requests already in flight can carry the cookie retired by a renewal.
  // Retry only that race once, retaining the mutation's idempotency identifier.
  if (!native && response.status === 401 && retry && route !== '/auth/renew' && (webRenewal || credentialGeneration !== webCredentialGeneration)) {
    await webRenewal; return request<T>(route, payload, method, false, options);
  }
  const data = await response.json().catch(e => {
    if (response.ok && !options.signal?.aborted && requestOrigin === base) window.dispatchEvent(new Event('dorham-api-unavailable'));
    if (timeout.aborted) throw Object.assign(new Error('Connection timed out. Please try again.'), { code: 'TIMEOUT' });
    if (options.signal?.aborted) throw e;
    if (response.ok) throw Object.assign(new Error('The server returned an invalid response.'), { code: 'INVALID_RESPONSE', status: response.status });
    return { error: { message: 'The server returned an invalid response.' } };
  });
  if (data === null) throw Object.assign(new Error('The server returned an invalid response.'), { code: response.ok ? 'INVALID_RESPONSE' : undefined, status: response.status });
  const identityRejected = response.status === 401 && data.error?.code === 'UNAUTHENTICATED';
  if (native && identityRejected && retry && !/^\/auth\/(login|register|guest|recover|logout)(\/|$)/.test(route) &&
      ((access && access !== sentAccess) || await refreshSession())) {
    options.signal?.throwIfAborted();
    return request<T>(route, payload, method, false, options);
  }
  if (!native && response.status === 403 && data.error?.code === 'CSRF' && retry && webSessionUserId) {
    await synchronizeWebProof(webSessionUserId);
    if (options.signal?.aborted) throw options.signal.reason;
    return request<T>(route, payload, method, false, options);
  }
  if (!native && identityRejected && route === '/auth/me' && credentialGeneration === webCredentialGeneration)
    window.dispatchEvent(new Event('dorham-session-revoked'));
  if (!response.ok) { const error = new Error(data.error?.message || 'Request failed.'); Object.assign(error, { status: response.status, code: data.error?.code }); throw error; }
  if (data.csrf) { csrf = data.csrf; if (!native && data.user?.id) webSessionUserId = data.user.id; }
  if (native && (data.accessToken || ['/auth/login', '/auth/register', '/auth/guest'].includes(route))) {
    requireNativeTokens(data);
    if (nativeGeneration !== nativeSessionGeneration || requestOrigin !== base) throw new Error('The active account changed.');
    await setSecret(data.refreshToken);
    if (nativeGeneration !== nativeSessionGeneration || requestOrigin !== base) throw new Error('The active account changed.');
    access = data.accessToken; accessExpires = Date.now() + 15 * 60000;
  }
  return data;
}
export async function signOut() {
  try {
    await request('/auth/logout', {});
  } catch (e: unknown) {
    if ((e as { status?: number })?.status !== 401) throw e;
  } finally {
    access = '';
    csrf = '';
    webSessionUserId = null;
    await setSecret(null);
    if ('caches' in window) {
      for (const key of await caches.keys()) await caches.delete(key);
    }
  }
}
export async function forgetSession() { access = ''; csrf = ''; webSessionUserId = null; await setSecret(null); }
export function connectSocket(): Socket {
  return io(base || window.location.origin, {
    withCredentials: true,
    auth: callback => {
      if (native) {
        void maintainSession().then(() => callback({ token: access || undefined, csrf }), () => callback({}));
      } else if (!webSessionUserId) callback({ csrf });
      else void synchronizeWebProof(webSessionUserId).then(() => callback({ csrf })).catch(() => callback({ csrf: '' }));
    },
    reconnectionDelay: 500, reconnectionDelayMax: 5000, transports: ['websocket', 'polling'], tryAllTransports: true,
  });
}

export type UploadDraft = { file: File; requestId: string; reserved?: { id: string; state: string; expiresAt: number; resumable?: boolean } };

export async function cancelAttachmentUpload(conversationId: string, draft: UploadDraft) {
  const scope = storageScope();
  if (draft.reserved) {
    for (let attempt = 0; ; attempt++) {
      if (storageScope() !== scope) throw new Error('Your account changed. Reopen the upload to continue.');
      try { await request(`/attachments/${draft.reserved.id}`, {}, 'DELETE'); break; }
      catch (cause) {
        // The server may still be unwinding the aborted PATCH.
        if ((cause as { code?: string }).code !== 'UPLOAD_BUSY' || attempt >= 5) throw cause;
        await new Promise(resolve => setTimeout(resolve, 200 * (attempt + 1)));
      }
    }
  }
  await removeLocal(scope, 'upload', conversationId).catch(() => {});
}

async function uploadPosition(route: string, scope: string, signal?: AbortSignal) {
  for (let attempt = 0; ; attempt++) {
    signal?.throwIfAborted();
    if (storageScope() !== scope) throw new Error('Your account changed. Reopen the upload to continue.');
    try {
      return await request<{ offset: number; state: string }>(`${route}/transfer`, undefined, 'GET', true, { signal });
    } catch (cause) {
      const status = (cause as { status?: number })?.status;
      if (signal?.aborted || attempt >= 2 || (status && status < 500 && ![408, 425, 429].includes(status))) throw cause;
      await new Promise(resolve => setTimeout(resolve, 900 * (attempt + 1)));
    }
  }
}

export async function uploadAttachment(file: File, conversationId: string, signal?: AbortSignal, onProgress?: (bytes: number) => void, saved?: UploadDraft) {
  const scope = storageScope(), draft = saved || { file, requestId: crypto.randomUUID() };
  await saveUpload(scope, conversationId, draft).catch(() => {});
  signal?.throwIfAborted();
  // Keep the reservation response so cancellation can release the server's
  // upload slot even when it happens while the reservation is being created.
  const reserved = draft.reserved ||= await request('/attachments', { name: file.name, size: file.size, conversationId, requestId: draft.requestId, resumable: true }, 'POST');
  await saveUpload(scope, conversationId, draft).catch(() => {});
  signal?.throwIfAborted();
  const finished = async () => {
    await removeLocal(scope, 'upload', conversationId).catch(() => {});
    return { id: reserved.id, name: file.name, size: file.size, expiresAt: reserved.expiresAt, available: true };
  };
  if (reserved.resumable) {
    const route = `/attachments/${reserved.id}`;
    let progress = await uploadPosition(route, scope, signal);
    onProgress?.(progress.offset);
    const minChunk = 128 * 1024, maxChunk = 1024 * 1024;
    let retries = 0, chunkSize = minChunk;
    while (progress.state !== 'ready') {
      signal?.throwIfAborted();
      await waitForBulkTransfer(signal);
      if (storageScope() !== scope) throw new Error('Your account changed. Reopen the upload to continue.');
      if (!Number.isSafeInteger(progress.offset) || progress.offset < 0 || progress.offset > file.size) throw new Error('The server returned an invalid upload position.');
      const offset = progress.offset, end = Math.min(offset + chunkSize, file.size);
      const bandwidth = pauseBulkRequest(signal);
      const started = performance.now();
      try {
        progress = await request(`${route}/content?offset=${offset}`, file.slice(offset, end), 'PATCH', true, { signal: bandwidth.signal, timeoutMs: 90000 });
        if (progress.offset !== end) throw new Error('The server returned an invalid upload position.');
        const elapsed = performance.now() - started;
        if (elapsed < 750) chunkSize = Math.min(maxChunk, chunkSize * 2);
        else if (elapsed > 2500) chunkSize = Math.max(minChunk, chunkSize / 2);
        retries = 0;
        onProgress?.(progress.offset);
      } catch (cause: unknown) {
        const err = cause as { status?: number; code?: string };
        if (err?.status === 413 && chunkSize > minChunk) { chunkSize = minChunk; continue; }
        if (signal?.aborted || (err?.status && err.status < 500 && ![408, 409, 429].includes(err.status) && err.code !== 'UPLOAD_INTERRUPTED') || retries++ >= 2) throw cause;
        chunkSize = Math.max(minChunk, chunkSize / 2);
        await new Promise(resolve => setTimeout(resolve, retries * 900));
        signal?.throwIfAborted();
        progress = await uploadPosition(route, scope, signal);
      } finally { bandwidth.release(); }
    }
    return finished();
  }
  try {
    const deadline = AbortSignal.timeout(15 * 60000);
    const response = await fetch(`${base}/api/v1/attachments/${reserved.id}/content`, {
      method: 'POST',
      credentials: 'include',
      signal: signal ? AbortSignal.any([deadline, signal]) : deadline,
      headers: {
        'Content-Type': 'application/octet-stream',
        'X-CSRF-Token': csrf,
        ...(access ? { Authorization: `Bearer ${access}` } : {}),
      },
      body: file,
    });
    const data = await response.json(); if (!response.ok) throw Object.assign(new Error(data.error?.message || 'File upload failed.'), { code: data.error?.code });
    return finished();
  } catch (e) { await request(`/attachments/${reserved.id}`, {}, 'DELETE').catch(() => {}); await removeLocal(scope, 'upload', conversationId).catch(() => {}); throw e; }
}
function encodeCachedDownload(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(',', 2)[1]);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}

export async function downloadAttachment(id: string, name: string, conversation?: string, onProgress?: (fraction: number) => void, signal?: AbortSignal, gallery = false) {
  const scope = storageScope(), mediaKey = `full:${id}`;
  const android = Capacitor.getPlatform() === 'android';
  const folder = android ? null : await prepareBrowserDownload();
  let blob = await readLocal<Blob>(scope, 'media', mediaKey);
  if (android) {
    const cachedData = blob && blob.size > 0 && blob.size <= 8 * 1024 * 1024 ? await encodeCachedDownload(blob) : undefined;
    if (!cachedData) await waitForBulkTransfer(signal);
    const bandwidth = cachedData ? undefined : pauseBulkRequest(signal);
    const transfer = bandwidth?.signal ?? signal;
    try {
      if (!cachedData) {
        try { await maintainSession(); } catch (cause) { if (navigator.onLine !== false) throw cause; }
      }
      const limit = Math.max(0, storageSettings(scope).limit * 1024 * 1024 - await localMediaBytes(scope).catch(() => 0));
      if (scope !== storageScope()) throw new Error('Your account changed. Reopen the download to continue.');
      const listener = await files.addListener('download', (state: { active: boolean; progress: number }) => { if (state.active) onProgress?.(state.progress / 100); });
      const pause = () => { void files.cancel().catch(() => {}); };
      try {
        transfer?.throwIfAborted();
        transfer?.addEventListener('abort', pause, { once: true });
        return await files.download({ url: `${base}/api/v1/attachments/${encodeURIComponent(id)}/download`, name, accessToken: access, scope, limit, gallery, cachedData }) as { saved: boolean; handle?: string };
      } finally { transfer?.removeEventListener('abort', pause); await listener.remove(); }
    } finally { bandwidth?.release(); }
  }
  if (!blob) {
    await waitForBulkTransfer(signal);
    const bandwidth = pauseBulkRequest(signal);
    const stalled = new AbortController();
    signal = AbortSignal.any([bandwidth.signal, stalled.signal]);
    let timer: ReturnType<typeof setTimeout> | undefined;
    const resetIdleTimer = () => {
      clearTimeout(timer);
      timer = setTimeout(() => stalled.abort(new Error('Download paused. Select Download to resume.')), 45000);
    };
    try {
    await maintainSession();
    const partialKey = `partial:${id}`;
    let partial = await readLocal<{ blob: Blob; etag: string }>(scope, 'media', partialKey);
    const headers: Record<string, string> = access ? { Authorization: `Bearer ${access}` } : {};
    if (partial?.blob.size && partial.etag) { headers.Range = `bytes=${partial.blob.size}-`; headers['If-Range'] = partial.etag; }
    resetIdleTimer();
    const response = await fetch(`${base}/api/v1/attachments/${encodeURIComponent(id)}/download`, { credentials: 'include', headers, signal });
    resetIdleTimer();
    if (!response.ok) {
      if ([403, 404, 410, 416].includes(response.status)) await removeLocal(scope, 'media', partialKey).catch(() => {});
      const data = await response.json().catch(() => ({})); throw Object.assign(new Error(data.error?.message || 'File download failed.'), { status: response.status, code: data.error?.code });
    }
    const etag = response.headers.get('ETag') || '';
    if (response.status !== 206) partial = undefined;
    if (response.status === 206 && (!partial || !response.headers.get('Content-Range')?.startsWith(`bytes ${partial.blob.size}-`) || etag !== partial.etag)) throw new Error('The server returned an invalid download position.');
    const pieces: BlobPart[] = partial ? [partial.blob] : [];
    let received = partial?.blob.size || 0;
    const total = received + Number(response.headers.get('Content-Length') || 0);
    if (folder && response.body && !partial) {
      const transfer = new TransformStream<Uint8Array, Uint8Array>({
        transform(piece, controller) {
          if (piece.byteLength) resetIdleTimer();
          if (scope !== storageScope()) throw new Error('Your account changed. Reopen the download to continue.');
          received += piece.byteLength;
          if (total) onProgress?.(received / total);
          controller.enqueue(piece);
        },
        flush() {
          clearTimeout(timer);
          if (total && received !== total) throw new Error('Download paused. Select Download to resume.');
        }
      });
      await writeBrowserDownload(folder, name, response.body.pipeThrough(transfer, { signal }), signal);
      await removeLocal(scope, 'media', partialKey).catch(() => {});
      return;
    }
    const reader = response.body?.getReader();
    let checkpoint = received;
    try {
      if (!reader) blob = await response.blob();
      else {
        for (;;) {
          const piece = await reader.read();
          if (piece.done) break;
          if (piece.value.byteLength) resetIdleTimer();
          pieces.push(new Uint8Array(piece.value)); received += piece.value.byteLength;
          if (total) onProgress?.(received / total);
          if (etag && received - checkpoint >= 8 * 1024 * 1024 && storageScope() === scope) {
            checkpoint = received;
            await savePartialMedia(scope, partialKey, new Blob(pieces), etag, conversation).catch(() => {});
          }
        }
        if (total && received !== total) throw new Error('Download paused. Select Download to resume.');
        blob = new Blob(pieces);
      }
    } catch (cause) {
      if (etag && received && storageScope() === scope) await savePartialMedia(scope, partialKey, new Blob(pieces), etag, conversation).catch(() => {});
      throw cause;
    } finally { reader?.releaseLock(); }
    clearTimeout(timer);
    await removeLocal(scope, 'media', partialKey).catch(() => {});
    if (storageScope() === scope) await saveMedia(scope, mediaKey, blob, conversation, /\.(jpg|jpeg|png|gif|webp)$/i.test(name) ? 'image' : /\.(mp4|webm)$/i.test(name) ? 'video' : 'file').catch(() => {});
    } finally { clearTimeout(timer); bandwidth.release(); }
  }
  if (scope !== storageScope()) return;
  signal?.throwIfAborted();
  if (folder) { await writeBrowserDownload(folder, name, blob, signal); return; }
  const url = URL.createObjectURL(blob); const link = document.createElement('a'); link.href = url; link.download = name; link.click(); setTimeout(() => URL.revokeObjectURL(url), 60000);
}

export async function openSavedAttachment(handle: string) { await files.openSaved({ handle }); }
export type AndroidShare = { id: string; names: string[]; text: string };
export async function pendingAndroidShare(): Promise<AndroidShare | undefined> {
  const value = await files.pendingShare();
  return value?.id ? value : undefined;
}
export function dismissAndroidShare(id: string) {
  void files.dismissShare({ id }).catch(() => {});
}
export async function readAndroidShare(share: AndroidShare, signal: AbortSignal): Promise<File[]> {
  const result: File[] = [];
  for (const [index, name] of share.names.entries()) {
    const chunks: Blob[] = [];
    let offset = 0;
    for (;;) {
      signal.throwIfAborted();
      const { data, done } = await files.readShare({ id: share.id, index, offset });
      signal.throwIfAborted();
      if (done && offset) break;
      if (!data) throw new Error('Empty shared file');
      const raw = atob(data);
      offset += raw.length;
      if (offset > 100 * 1048576) throw new Error('File too large');
      const bytes = new Uint8Array(raw.length);
      for (let n = 0; n < raw.length; n++) bytes[n] = raw.charCodeAt(n);
      chunks.push(new Blob([bytes]));
    }
    result.push(new File(chunks, name, { type: 'application/octet-stream' }));
  }
  return result;
}
export async function speechAudio(id: string, expiresAt: number, cancelled: AbortSignal) {
  const signal = AbortSignal.any([cancelled, AbortSignal.timeout(Math.max(0, expiresAt - Date.now()))]);
  let releaseBandwidth: (() => void) | undefined;
  // Small clips on a fast connection can finish without interrupting downloads.
  const priorityTimer = setTimeout(() => { if (!signal.aborted) releaseBandwidth = reserveSpeechBandwidth(); }, 750);
  try {
    for (let attempt = 0; ; attempt++) {
      signal.throwIfAborted();
      try {
        await maintainSession();
        signal.throwIfAborted();
        const response = await fetch(`${base}/api/v1/voice/tts/${encodeURIComponent(id)}/audio`, {
          credentials: 'include', headers: access ? { Authorization: `Bearer ${access}` } : {},
          cache: 'no-store', priority: 'high', signal,
        });
        if (!response.ok) {
          void response.body?.cancel().catch(() => {});
          throw Object.assign(new Error('Speech audio is unavailable.'), { status: response.status });
        }
        return await response.arrayBuffer();
      } catch (cause) {
        signal.throwIfAborted();
        const status = (cause as { status?: number })?.status;
        const temporary = cause instanceof TypeError || status === 408 || status === 429 || (status !== undefined && status >= 500);
        if (!temporary || attempt === 2) throw cause;
        await new Promise(resolve => setTimeout(resolve, 500 * (attempt + 1)));
      }
    }
  } finally {
    clearTimeout(priorityTimer);
    releaseBandwidth?.();
  }
}
