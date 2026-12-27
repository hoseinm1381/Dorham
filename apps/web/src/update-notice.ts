import { useEffect, useState } from 'react';

export type ReleasePlatform = 'Web' | 'Android' | 'Windows';

declare const __APP_VERSION__: string;
const noticeKey = 'dorham.whats-new-seen';
const seenVersions = new Set<string>();

export function useUpdateNotice(ready: boolean, platform: ReleasePlatform) {
  const [open, setOpen] = useState(false);
  const [notes, setNotes] = useState<string[]>(['Dorham was updated.']);
  const version = __APP_VERSION__;

  useEffect(() => {
    if (!ready || seenVersions.has(version)) return;
    try {
      const previous = localStorage.getItem(noticeKey);
      if (previous && previous.localeCompare(version, undefined, { numeric: true }) >= 0) return;
      localStorage.setItem(noticeKey, version);
    } catch {
      /* Fall back to remembering the notice until the app closes. */
    }
    seenVersions.add(version);
    setOpen(true);
  }, [ready, version]);

  useEffect(() => {
    if (!open) return;
    let active = true;
    void import('./WhatsNew')
      .then(mod => {
        if (active) setNotes(mod.releaseNotesFor(platform, version));
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [open, platform, version]);

  return { open: open && ready, close: () => setOpen(false), version, notes };
}
