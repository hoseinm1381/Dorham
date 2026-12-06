import { useEffect, useState } from 'react';
import { t } from './i18n';
import './voice-duration.css';

export function VoiceDuration({ startedAt }: { startedAt?: number }) {
  return startedAt && Number.isFinite(startedAt) && startedAt > 0 ? <ElapsedTime key={startedAt} startedAt={startedAt}/> : null;
}

function ElapsedTime({ startedAt }: { startedAt: number }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  const elapsed = Math.max(0, Math.floor((now - startedAt) / 1000));
  const minutes = Math.floor(elapsed / 60) % 60;
  const seconds = String(elapsed % 60).padStart(2, '0');
  const hours = Math.floor(elapsed / 3600);
  const label = hours ? `${hours}:${String(minutes).padStart(2, '0')}:${seconds}` : `${minutes}:${seconds}`;
  return <time className="voice-duration" dir="ltr" title={t('Voice session duration')} dateTime={`PT${elapsed}S`}>{label}</time>;
}
