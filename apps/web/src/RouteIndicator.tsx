import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { createPortal } from 'react-dom';
import { ArrowRightLeft, Clock3, RadioTower, RotateCw, Signal, SignalZero, X } from 'lucide-react';
import { useConnectionLatency } from './LiveStatus';
import { draftStore } from './useConversationDraft';
import { t } from './i18n';
import { onBackup, switchRoute } from './launch-route';
import './route-indicator.css';

type InboundAudioRow = { type?: string; kind?: string; packetsLost?: number; packetsReceived?: number };
type RouteStatsShape = Record<string, unknown> & {
  connectionQuality?: { audioPacketsReceived?: number; audioPacketsLost?: number };
};

export function packetLoss(stats: Record<string, unknown>) {
  const typed = stats as RouteStatsShape;
  let received = typed.connectionQuality?.audioPacketsReceived ?? 0;
  let lost = typed.connectionQuality?.audioPacketsLost ?? 0;
  for (const entry of Object.values(stats)) {
    const tracks = (entry as { tracks?: Array<{ values?: () => Iterable<InboundAudioRow> }> } | null | undefined)?.tracks;
    for (const report of tracks ?? []) {
      for (const row of report?.values?.() ?? []) {
        if (row.type !== 'inbound-rtp' || row.kind !== 'audio' || !Number.isFinite(row.packetsLost)) continue;
        received += row.packetsReceived ?? 0;
        lost += Math.max(0, row.packetsLost!);
      }
    }
  }
  return received + lost > 0 ? 100 * lost / (received + lost) : null;
}

export function elapsedTime(ms:number) {
  const seconds = Math.max(0,Math.floor(ms / 1000));
  return [Math.floor(seconds / 3600), Math.floor(seconds/60)%60, seconds%60].map(n=>String(n).padStart(2,'0')).join(':');
}

type Props = { id:string; connected:boolean; busy:boolean; inCall:boolean; prefix:string; open:boolean; toggle:(value:boolean)=>void; stats:Record<string,unknown> };
export function RouteIndicator({ id, connected, busy, inCall, prefix, open, toggle, stats }: Props) {
  const [online,setOnline] = useState(navigator.onLine);
  const [since,start] = useState(Date.now);
  const [now,tick] = useState(Date.now);
  const dialog = useRef<HTMLDialogElement>(null);
  const editing = useSyncExternalStore(draftStore().watchUpdates, () => draftStore().pending(prefix).some(([,d]) => Boolean(d.editing || d.pending)));
  const sample = useConnectionLatency(id);
  const relay = onBackup();
  const live = connected;
  const offline = !online && !live;
  useEffect(()=>{
    const update = () => setOnline(navigator.onLine);
    window.addEventListener('online',update); window.addEventListener('offline',update);
    return ()=>{window.removeEventListener('online',update);window.removeEventListener('offline',update);};
  },[]);
  useEffect(()=>{ if (live) start(Date.now()); },[live,id]);
  useEffect(()=>{
    if(!open) return;
    const el = dialog.current!;
    el.showModal();
    tick(Date.now());
    const timer=setInterval(()=>tick(Date.now()),1000);
    return ()=>{ clearInterval(timer); el.close(); };
  },[open]);
  const status = offline ? 'offline' : !connected ? 'reconnecting' : relay ? 'relay' : 'direct';
  const label = offline ? t('Offline') : !connected ? t('Reconnecting') : relay ? t('Relay') : t('Direct');
  const ping = live && sample?.milliseconds != null ? sample.milliseconds+' ms' : '—';
  const loss = live && inCall && open ? packetLoss(stats) : null;
  const Icon = offline ? SignalZero : !connected ? RotateCw : relay ? RadioTower : Signal;
  const blocked = inCall || busy || editing;
  const title = t('Connection details');
  return <>
    <button className={'route-signal route-'+status} title={title+' · '+label+' · '+ping} aria-label={title+' · '+label+' · '+ping} type="button" aria-haspopup="dialog" aria-expanded={open} onClick={()=>toggle(true)}>
      <Icon size={14} aria-hidden="true"/><bdi>{ping === '—' ? label : ping}</bdi>
    </button>
    {open && createPortal(<dialog className={'route-dialog route-'+status} ref={dialog} aria-label={title} onCancel={()=>toggle(false)} onClick={e=>{if(e.target===e.currentTarget)toggle(false)}}>
      <section>
        <header><span><Icon size={18}/>{label}</span><button aria-label={t('Close dialog')} onClick={()=>toggle(false)}><X size={18}/></button></header>
        <h2>{relay ? 'Botkeep → TehranGaming' : 'TehranGaming'}</h2>
        <dl>
          <div><dt>{t('Latency')}</dt><dd>{ping}</dd></div>
          <div><dt>{t('Voice packet loss')}</dt><dd>{loss == null ? '—' : loss.toFixed(1)+'%'}</dd></div>
          <div><dt><Clock3 size={14}/>{t('Connected for')}</dt><dd>{live ? elapsedTime(now-since) : '—'}</dd></div>
        </dl>
        <p>{inCall ? t('Leave the call before switching routes.') : blocked ? t('Finish edits, transfers and queued messages first.') : t('Switching reloads Dorham. The other route is tried if needed.')}</p>
        <button className="route-switch" disabled={blocked} onClick={()=>switchRoute(!relay)}>{relay ? <RotateCw size={16}/> : <ArrowRightLeft size={16}/>}{relay ? t('Retry direct connection') : t('Switch to relay')}</button>
      </section>
    </dialog>,document.body)}
  </>;
}
