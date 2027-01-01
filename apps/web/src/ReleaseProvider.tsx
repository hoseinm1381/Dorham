import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from 'react';
import { Capacitor, registerPlugin } from '@capacitor/core';

type UpdateInfo = { current: string; latest: string; available: boolean; sha256?: string };
type UpdateStatus = { state: string; progress: number; installFailed?: boolean; sha256?: string };
type ReviewedUpdate = { version: string; sha256: string };
function reviewed(value: UpdateInfo | null): ReviewedUpdate {
  if (!value?.available || !value.sha256) throw Error('Check for updates again.');
  return { version: value.latest, sha256: value.sha256 };
}
export type WindowsUpdateState = UpdateInfo & { phase: string; progress: number; installFailed?: boolean };

const AUTO_UPDATE_KEY = 'dorham.auto-update';
function readAutoUpdate(): boolean {
  try {
    return localStorage.getItem(AUTO_UPDATE_KEY) !== 'false';
  } catch {
    return true;
  }
}

const android = registerPlugin<{
  check(): Promise<UpdateInfo>;
  install(options: ReviewedUpdate & { cacheOnly: boolean }): Promise<{ started: boolean }>;
  prepare(options: ReviewedUpdate & { automatic: boolean }): Promise<unknown>;
  cancel(): Promise<void>;
  getStatus(): Promise<UpdateStatus>;
  addListener(name: string, listener: (status: UpdateStatus) => void): Promise<{ remove(): Promise<void> }>;
}>('DorhamUpdates');

export const releasePlatform = typeof window !== 'undefined' && window.desktop ? 'windows' : Capacitor.getPlatform() === 'android' ? 'android' : null;

const Releases = createContext<{
  info: UpdateInfo | null;
  status: UpdateStatus;
  autoUpdate: boolean;
  setAutoUpdate(enabled: boolean): void;
  refresh(): Promise<boolean>;
  install(): Promise<void>;
  prepare(): Promise<void>;
  cancel(): Promise<void>;
}>({
  info: null,
  status: { state: 'idle', progress: 0 },
  autoUpdate: true,
  setAutoUpdate: () => {},
  refresh: async () => false,
  install: async () => {},
  prepare: async () => {},
  cancel: async () => {},
});

export const useRelease = () => useContext(Releases);

export function ReleaseProvider({ children }: { children: ReactNode }) {
  const [info, setInfo] = useState<UpdateInfo | null>(null), last = useRef(0), checking = useRef<Promise<boolean> | null>(null);
  const [status, setStatus] = useState<UpdateStatus>({ state: 'idle', progress: 0 });
  const [autoUpdate, setAutoUpdateState] = useState<boolean>(readAutoUpdate);
  const autoUpdateRef = useRef(autoUpdate);
  autoUpdateRef.current = autoUpdate;

  const cancel = useCallback(async () => {
    if (releasePlatform === 'windows') await window.desktop?.cancelUpdate?.();
    else if (releasePlatform === 'android') await android.cancel();
  }, []);

  const setAutoUpdate = useCallback((enabled: boolean) => {
    autoUpdateRef.current = enabled;
    setAutoUpdateState(enabled);
    try {
      localStorage.setItem(AUTO_UPDATE_KEY, String(enabled));
    } catch { /* ignore */ }
    if (releasePlatform === 'windows') {
      void window.desktop?.setAutoUpdate?.(enabled).catch(() => {});
    }
    if (!enabled) {
      void cancel().catch(() => {});
    }
  }, [cancel]);

  useEffect(() => {
    if (releasePlatform === 'windows') {
      void window.desktop?.setAutoUpdate?.(autoUpdate).catch(() => {});
    }
  }, [autoUpdate]);

  const refresh = useCallback(() => {
    if (!releasePlatform) return Promise.resolve(true);
    if (checking.current) return checking.current;
    last.current = Date.now();
    checking.current = (async () => {
      const value = releasePlatform === 'windows' ? await window.desktop?.checkUpdate?.() : await android.check();
      if (value) {
        setInfo(value);
        if (releasePlatform === 'android' && value.available && autoUpdateRef.current) {
          void android.prepare({ ...reviewed(value), automatic: true }).catch(() => {});
        }
      }
      return !!value;
    })().catch(() => {
      if (releasePlatform === 'android') setInfo(null);
      return false;
    }).finally(() => { checking.current = null; });
    return checking.current;
  }, []);

  const visibleStatus = releasePlatform === 'android' && status.sha256 !== info?.sha256
    ? { state: 'idle', progress: 0 } : status;
  const install = useCallback(async () => {
    if (releasePlatform === 'windows') await window.desktop?.installUpdate?.();
    else if (releasePlatform === 'android') await android.install({ ...reviewed(info), cacheOnly: visibleStatus.state === 'ready' });
  }, [info, visibleStatus.state]);

  const prepare = useCallback(async () => {
    if (releasePlatform === 'windows') await window.desktop?.prepareUpdate?.();
    else if (releasePlatform === 'android') await android.prepare({ ...reviewed(info), automatic: false });
  }, [info]);

  useEffect(() => {
    const desktop = window.desktop;
    if (!desktop?.onUpdateState) return;
    let disposed = false, received = false;
    const update = (value: WindowsUpdateState) => {
      received = true;
      setInfo(value);
      setStatus({ state: value.phase, progress: value.progress, installFailed: value.installFailed });
    };
    const unsubscribe = desktop.onUpdateState(update);
    void desktop.getUpdateState?.().then(value => { if (!disposed && !received) update(value); }).catch(() => {});
    return () => { disposed = true; unsubscribe(); };
  }, []);

  useEffect(() => {
    if (releasePlatform !== 'android') return;
    let disposed = false, handle: { remove(): Promise<void> } | undefined;
    void android.getStatus().then(value => { if (!disposed) setStatus(value); }).catch(() => {});
    void android.addListener('progress', setStatus).then(value => { if (disposed) void value.remove(); else handle = value; });
    return () => { disposed = true; void handle?.remove(); };
  }, []);

  useEffect(() => {
    void refresh();
    const timer = setInterval(() => { void refresh(); }, 3600000);
    const resume = () => { if (document.visibilityState === 'visible' && Date.now() - last.current > 300000) void refresh(); };
    const callEnded = (event: Event) => { if (!(event as CustomEvent<boolean>).detail) void refresh(); };
    window.addEventListener('dorham-native-call', callEnded);
    window.addEventListener('online', resume);
    window.addEventListener('focus', resume);
    document.addEventListener('visibilitychange', resume);
    return () => {
      clearInterval(timer);
      window.removeEventListener('dorham-native-call', callEnded);
      window.removeEventListener('online', resume);
      window.removeEventListener('focus', resume);
      document.removeEventListener('visibilitychange', resume);
    };
  }, [refresh]);

  return (
    <Releases.Provider value={{ info, status: visibleStatus, autoUpdate, setAutoUpdate, refresh, install, prepare, cancel }}>
      {children}
    </Releases.Provider>
  );
}
