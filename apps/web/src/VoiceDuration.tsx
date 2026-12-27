import { useSyncExternalStore } from 'react';
import { t } from './i18n';
import './voice-duration.css';

// Single shared 1-second clock for all visible VoiceDuration timers; pauses when hidden or unused.
const subscribers = new Set<() => void>();
let currentNow = Date.now();
let clockTimer: number | undefined;

function subscribeSecondClock(listener: () => void) {
  subscribers.add(listener);
  if (clockTimer === undefined) {
    currentNow = Date.now();
    clockTimer = window.setInterval(() => {
      if (document.hidden) return;
      currentNow = Date.now();
      for (const notify of subscribers) notify();
    }, 1000);
  }
  return () => {
    subscribers.delete(listener);
    if (subscribers.size === 0 && clockTimer !== undefined) {
      window.clearInterval(clockTimer);
      clockTimer = undefined;
    }
  };
}

function getSecondClock() {
  return currentNow;
}

export function VoiceDuration({ startedAt }: { startedAt?: number }) {
  return startedAt && Number.isFinite(startedAt) && startedAt > 0 ? (
    <ElapsedTime key={startedAt} startedAt={startedAt} />
  ) : null;
}

function ElapsedTime({ startedAt }: { startedAt: number }) {
  const now = useSyncExternalStore(subscribeSecondClock, getSecondClock, getSecondClock);
  const elapsed = Math.max(0, Math.floor((now - startedAt) / 1000));
  const minutes = Math.floor(elapsed / 60) % 60;
  const seconds = String(elapsed % 60).padStart(2, '0');
  const hours = Math.floor(elapsed / 3600);
  const label = hours
    ? `${hours}:${String(minutes).padStart(2, '0')}:${seconds}`
    : `${minutes}:${seconds}`;
  return (
    <time
      className="voice-duration"
      dir="ltr"
      title={t('Voice session duration')}
      dateTime={`PT${elapsed}S`}
    >
      {label}
    </time>
  );
}
