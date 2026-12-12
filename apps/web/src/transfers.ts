import { useSyncExternalStore } from 'react';
import { downloadAttachment } from './api';
import { storageScope, subscribeStorage } from './offline-storage';

export type Transfer = {
  key: string; conversation: string; name: string; upload: boolean; progress: number;
  state: 'active' | 'paused' | 'done' | 'failed'; pause?: () => void; cancel?: () => void; retry?: () => void;
};
let owner = storageScope(), rows: Transfer[] = [];
const listeners = new Set<() => void>();
function subscribe(listener: () => void) { listeners.add(listener); return () => { listeners.delete(listener); }; }
function publish(next: Transfer[]) { rows = next; for (const listener of listeners) listener(); }
subscribeStorage(() => {
  if (storageScope() === owner) return;
  owner = storageScope();
  for (const row of rows) row.pause?.();
  publish([]);
});
export function useTransfers() { return useSyncExternalStore(subscribe, () => rows); }
export function forget(key: string) { publish(rows.filter(row => row.key !== key)); }
export function record(scope: string, value: Transfer) {
  if (scope !== storageScope()) return;
  let completed = 0;
  publish([value, ...rows.filter(row => row.key !== value.key && (row.state !== 'done' || ++completed < 30))]);
}
export function browserDownload(id: string, name: string, conversation: string, error?: (cause: unknown) => void) {
  const key = 'download:' + id, scope = storageScope();
  const running = rows.find(row => row.key === key && row.state === 'active');
  if (running) { running.pause?.(); return; }
  const controller = new AbortController();
  const job = { key, name, conversation, upload: false };
  const progress = (progress: number) => record(scope, { ...job, state: 'active', progress, pause: () => controller.abort() });
  progress(0);
  void downloadAttachment(id, name, conversation, progress, controller.signal).then(() => {
    record(scope, { ...job, state: 'done', progress: 1 });
  }).catch(cause => {
    if (scope !== storageScope()) return;
    record(scope, { ...job, state: controller.signal.aborted ? 'paused' : 'failed', progress: rows.find(row => row.key === key)?.progress || 0,
      retry: () => browserDownload(id, name, conversation) });
    if (!controller.signal.aborted) error?.(cause);
  });
}
