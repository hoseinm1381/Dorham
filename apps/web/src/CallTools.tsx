declare const __APP_VERSION__: string;
import { createContext, useContext, useEffect, useState } from 'react';
import { PhoneOff, Mic, MicOff, Headphones, HeadphoneOff, Radio, Activity } from 'lucide-react';
import { t } from './i18n';
import { readAudioChoices } from './audio-choices';

type Controls = { title: string; muted: boolean; deafened: boolean; sharing: boolean; disabled: boolean;
  mute: () => void; deafen: () => void; leave: () => void; back: () => void; inspect: () => void };
export const CallContext = createContext<Controls | null>(null);
export function CallStrip({close}: {close?: () => void}) {
  const call = useContext(CallContext);
  if (!call) return null;
  const {muted,deafened,sharing} = call;
  return <div className="call-strip" role="group" aria-label={t('Call controls')}>
    <button className="strip-title" aria-label={t('Return to call')} onClick={() => { close?.(); call.back(); }}><Radio size={16}/><bdi>{call.title}</bdi>{sharing && <strong>LIVE</strong>}</button>
    <button disabled={call.disabled} aria-pressed={muted} aria-label={t(muted?'Unmute microphone':'Mute microphone')} onClick={() => { if (deafened && muted) close?.(); call.mute(); }}>{muted?<MicOff/>:<Mic/>}</button>
    <button aria-pressed={deafened} aria-label={t(deafened?'Undeafen':'Deafen')} onClick={call.deafen}>{deafened?<HeadphoneOff/>:<Headphones/>}</button>
    <button aria-label={t('Connection diagnostics')} onClick={() => { close?.(); call.inspect(); }}><Activity/></button>
    <button className="strip-leave" aria-label={t('Disconnect voice')} onClick={call.leave}><PhoneOff/></button>
  </div>;
}

type StatsReportRow = {
  type?: string;
  frameWidth?: number;
  frameHeight?: number;
  framesPerSecond?: number;
  state?: string;
  nominated?: boolean;
  currentRoundTripTime?: number;
  values?: Record<string, unknown>;
};
type MediaStatsShape = Record<string, unknown> & {
  publisherVideo?: StatsReportRow;
  reports?: StatsReportRow[];
  connectionQuality?: { roundTripMs?: number; speechLoss?: number; streamFreezes?: number };
};

export function ScreenMetrics({stats, requested, sound, still}: {stats:Record<string,unknown>; requested:string; sound:boolean; still:boolean}) {
  const typed = stats as MediaStatsShape;
  const rows: StatsReportRow[] = Object.values(stats).flatMap(entry => {
    if (Array.isArray(entry)) {
      return entry.map(r => {
        const row = r as StatsReportRow;
        return { ...(row.values || {}), type: row.type } as StatsReportRow;
      });
    }
    const reports = (entry as { reports?: StatsReportRow[] } | null | undefined)?.reports;
    return Array.isArray(reports) ? reports : [];
  });
  const video = typed.publisherVideo?.frameWidth ? typed.publisherVideo : [...(typed.reports || []), ...rows].find(r => r.type === 'outbound-rtp' && r.frameWidth);
  return <section className="activity-block">
    <strong>{t('Live share quality')}</strong>
    <span>{t('Requested')} · {requested}</span>
    <span>{t('Encoded video')} · <bdi>{video?.frameWidth && video?.frameHeight ? video.frameWidth + ' × ' + video.frameHeight + (typeof video.framesPerSecond === 'number' && Number.isFinite(video.framesPerSecond) ? ' · ' + Math.round(video.framesPerSecond) + ' FPS' : '') : t('Waiting for measurements')}</bdi></span>
    <small>{t(sound?'Sharing sound':'No shared sound')} · {t(still?'Preview visible to this call':'Preview off')}</small>
  </section>;
}

export function VoiceCheck({active,account,connected,muted,reason,deafened,serverMuted,mode,stats}: {
  active:boolean; account:string; connected:boolean; muted:boolean; reason?:string; deafened:boolean; serverMuted:boolean; mode:string; stats:Record<string,unknown>;
}) {
  const [devices,set] = useState<MediaDeviceInfo[]>([]);
  const [result,notice] = useState('');
  useEffect(() => {
    const media = navigator.mediaDevices;
    const update = () => { void media?.enumerateDevices?.().then(set).catch(() => {}); };
    update(); media?.addEventListener('devicechange', update);
    return () => media?.removeEventListener('devicechange', update);
  },[]);
  const selected = readAudioChoices(account);
  function route(kind:string, id:string) {
    if (!id) return t('System default');
    const device = devices.find(d => d.kind === kind && d.deviceId === id);
    return device ? device.label || t('Selected device') : t('Saved device unavailable');
  }
  const problem = !active ? t('Not in a call') : reason || (serverMuted ? t('A moderator has muted your microphone.') : !connected ? t('Reconnecting') : muted ? t('Microphone muted') : t('Microphone enabled'));
  const typed = stats as MediaStatsShape;
  const counters: StatsReportRow[] = Object.values(stats).flatMap(entry => {
    const reports = (entry as { reports?: StatsReportRow[] } | null | undefined)?.reports;
    return Array.isArray(reports) ? reports : [];
  });
  const pair = counters.find(row => row.type === 'candidate-pair' && row.state === 'succeeded' && row.nominated);
  const rtt = typed.connectionQuality?.roundTripMs ?? (typeof pair?.currentRoundTripTime === 'number' ? pair.currentRoundTripTime * 1000 : NaN);
  const loss = typed.connectionQuality?.speechLoss;
  const freezes = typed.connectionQuality?.streamFreezes;
  const report = { version: __APP_VERSION__, active, connected, muted, serverMuted, deafened, mode, speechLoss: loss, streamFreezes: freezes, micBlocked: Boolean(reason), roundTripMs: Number.isFinite(rtt) ? Math.round(rtt) : undefined };
  return <section className="activity-block">
    <strong>{problem}</strong>
    <span>{t('Voice input mode')} · {t(mode === 'push' ? 'Push to talk' : mode === 'toggle' ? 'Toggle mute' : 'Open microphone')}</span>
    <span>{t('Preferred input')} · {route('audioinput',selected.input)}</span>
    <span>{t('Preferred output')} · {route('audiooutput',selected.output)}</span>
    <small>{t(connected?'Connected':'Reconnecting')} {Number.isFinite(rtt) && ' · '+Math.round(rtt)+' ms'} {deafened && ' · '+t('Deafened')}</small>
    {active && typeof loss === 'number' && Number.isFinite(loss) && <small>{t('Concealed audio')} · <bdi>{(100 * loss).toFixed(1)}%</bdi></small>}
    {active && typeof freezes === 'number' && Number.isFinite(freezes) && <small>{t('Video freezes')} · {freezes}</small>}
    <button className="secondary" onClick={async () => {
      try { await navigator.clipboard.writeText(JSON.stringify(report)); notice(t('Copied')); }
      catch { notice(JSON.stringify(report)); }
    }}>{t('Copy private diagnostics')}</button>
    {result && <small role="status">{result}</small>}
  </section>;
}
