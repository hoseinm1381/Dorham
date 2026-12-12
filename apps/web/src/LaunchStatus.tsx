import { useEffect, useState, useSyncExternalStore } from 'react';
import { ChevronUp, Minus, RotateCw } from 'lucide-react';
import { formatNumber, t, useLanguage } from './i18n';
import { routeDuration, showAfter, routeState, watchRoute } from './launch-route';
import './launch-status.css';

export function LaunchStatus() {
  const state = useSyncExternalStore(watchRoute, routeState);
  const [started] = useState(Date.now);
  const [mini, setMini] = useState(false);
  const [now, tick] = useState(Date.now);
  useLanguage();
  useEffect(() => {
    if (!state || state.phase === 'connected') return;
    if (state.phase === 'failed') { setMini(false); return; }
    const timer = setInterval(() => tick(Date.now()), 100);
    return () => clearInterval(timer);
  }, [state]);
  if (!state || state.phase === 'connected') return null;
  const primary = state.phase === 'primary', failed = state.phase === 'failed';
  const elapsed = Math.max(0, now - state.since);
  if (!failed && now - started < showAfter) return null;
  const progress = failed ? 1 : Math.min(1, elapsed / routeDuration);
  const seconds = formatNumber(Math.ceil((1-progress)*routeDuration/1000));
  const title = failed ? t('Connection failed') : primary ? t('Checking the main connection') : t('Trying the backup connection');
  const message = failed ? t('Check your internet or VPN and try again.') : t('{seconds}s left', { seconds });
  const mood = failed ? '😤' : (primary ? ['😊','🙂','😅'] : ['😮‍💨','😬','😠'])[Math.min(2,Math.floor(progress*3))];
  const dial = <span className="launch-dial" aria-hidden="true">
    <svg viewBox="0 0 64 64"><circle cx="32" cy="32" r="29" /><circle cx="32" cy="32" r="29" pathLength="100" strokeDasharray="100" strokeDashoffset={100-progress*100} /></svg>
    <span key={mood}>{mood}</span>
  </span>;
  return <aside className={'launch-status ' + state.phase + (mini ? ' mini' : '')} aria-label={title}>
    {mini ? <button type="button" aria-label={t('Show connection status')} title={title} onClick={() => setMini(false)}>
      {dial}<b>{failed ? title : seconds}</b><ChevronUp size={16}/></button> :
      <div className="launch-card">
        <button type="button" className="launch-hide" aria-label={t('Minimize connection status')} onClick={() => setMini(true)}><Minus size={19}/></button>
        {dial}
        <strong role="status">{title}</strong>
        <span>{message}</span>
        {failed && <button className="launch-retry" type="button" onClick={() => window.location.reload()}><RotateCw size={16}/>{t('Retry')}</button>}
      </div>}
  </aside>;
}
