import { inboxVisible } from './inbox-match';
import type { OutgoingMessage } from './outbox';
import { syncQuietTimes } from './AndroidNotifications';
import { useEffect, useRef, useState } from 'react';
import { ArrowDownToLine, ArrowUpFromLine, Bell, Inbox, Search, X, ArrowLeftRight } from 'lucide-react';
import type { Message, PublicUser, Channel, Server } from '@dorham/contracts';
import { activity, changeActivity, matches, type AlertRule } from './activity';
import { request, serverUrl } from './api';
import { savedUploads, storageScope } from './offline-storage';
import { draftStore } from './useConversationDraft';
import { useTransfers, forget } from './transfers';
import { AndroidDownloadStatus } from './AndroidDownloadStatus';
import { useAndroidDownloads } from './android-transfer-queue';
import { formatMessageTime, t } from './i18n';
import './activity.css';

type Snapshot = { me: PublicUser; channels: Channel[]; users: PublicUser[]; servers: Server[];
  dms: { id: string; user: PublicUser; blocked?: boolean }[]; unread: Record<string,{ sequence: number; readSequence: number }>; blockedUsers?: PublicUser[] };
type Destination = { id: string; name: string; space: string; direct?: boolean };
const pages = [['Switch', Search], ['Inbox', Inbox], ['Transfers', ArrowLeftRight], ['Alerts', Bell]] as const;
export type Page = typeof pages[number][0];
export function ActivityCenter({ page, select, close, snapshot, current, open, person, enter, settings, diagnostics, flag, failedMessages, dismissMessage }: {
  failedMessages: OutgoingMessage[]; dismissMessage: (id: string) => void;
  page: Page; select: (page: Page) => void; close: () => void; snapshot: Snapshot; current: string | null;
  open: (id: string, message?: string) => void; person: (user: PublicUser) => void; enter: (server: Server) => void;
  settings: () => void; diagnostics: () => void; flag: (id: string, message?: string) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const scope = storageScope(), local = activity(scope);
  const [query, search] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const [index, highlight] = useState(0);
  const blocked = new Set(snapshot.blockedUsers?.map(user => user.id));
  const spaces = new Map(snapshot.servers.map(server => [server.id, server.name]));
  const destinations: Destination[] = snapshot.channels.filter(c => c.conversationId && c.permissions.view).map(c => ({
    id: c.conversationId!, name: (c.kind === 'voice' ? '♫ ' : '#') + c.name, space: spaces.get(c.serverId) || ''
  }));
  for (const dm of snapshot.dms) if (!dm.blocked && !dm.user.deleted) destinations.push({ id: dm.id, name: dm.user.displayName, space: '@' + dm.user.username, direct: true });
  const byId = new Map(destinations.map(d => [d.id,d]));
  const recent = (id: string) => local.recent.includes(id) ? local.recent.indexOf(id) : Infinity;
  const drafts = new Set(draftStore().pending(snapshot.me.id + '\n' + (serverUrl() || location.origin) + '\n').map(([key]) => key.split('\n').at(-1)));
  const results = destinations.sort((a,b) => recent(a.id) - recent(b.id)).map(d => ({
    title: d.name, subtitle: d.space + (drafts.has(d.id) ? ' · ' + t('Draft') : ''), go: () => open(d.id)
  }));
  for (const server of snapshot.servers) results.push({ title: server.name, subtitle: t('Server'), go: () => enter(server) });
  for (const user of snapshot.users) if (!user.deleted && user.id !== snapshot.me.id && !blocked.has(user.id) && !snapshot.dms.some(dm => dm.user.id === user.id))
    results.push({ title: user.displayName, subtitle: '@' + user.username, go: () => person(user) });
  results.push({ title: t('Account settings'), subtitle: t('Search settings'), go: settings }, { title: t('Voice & connection'), subtitle: t('Connection diagnostics'), go: diagnostics });
  const found = results.filter(r => matches(r.title + ' ' + r.subtitle, query));
  useEffect(() => {
    const node = dialog.current!, before = document.activeElement;
    node.showModal();
    return () => { node.close(); if (before instanceof HTMLElement && before.isConnected) before.focus(); };
  }, []);
  useEffect(() => { if (page === 'Switch') input.current?.focus(); }, [page]);
  useEffect(() => { dialog.current?.querySelector('[data-current=true]')?.scrollIntoView({block:'nearest'}); }, [index, query]);
  return <dialog className="activity-center" ref={dialog} aria-label={t('Activity center')} onCancel={e => { e.preventDefault(); close(); }} onClick={e => { if (e.target === e.currentTarget) close(); }}>
    <div className="activity-shell">
      <header><strong>{t('Activity center')}</strong><button type="button" aria-label={t('Close dialog')} onClick={close}><X size={18}/></button></header>
      <nav>{pages.map(([key,Icon]) => <button key={key} aria-pressed={page === key} onClick={() => select(key)}><Icon size={17}/>{t(key)}</button>)}</nav>
      {page === 'Switch' && <input type="search" ref={input} value={query} aria-label={t('Quick switcher')} placeholder={t('Search people, channels and servers')} onChange={e => { search(e.target.value); highlight(0); }}
        onKeyDown={e => {
          if (e.nativeEvent.isComposing || !found.length) return;
          if (e.key === 'Enter') { e.preventDefault(); found[index]?.go(); }
          if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); highlight((index + (e.key === 'ArrowDown' ? 1 : -1) + found.length) % found.length); }
        }}/>}
      <div className="activity-list" key={page}>
        {page === 'Switch' && <>{!found.length && <p>{t('No results')}</p>}{found.map((r,i) => <button className="activity-item" key={i} data-current={i===index} onClick={r.go}><bdi>{r.title}</bdi><small><bdi>{r.subtitle}</bdi></small></button>)}</>}
        {page === 'Inbox' && <CatchUp snapshot={snapshot} places={byId} open={open} flag={flag}/>}
        {page === 'Alerts' && <Alerts snapshot={snapshot} scope={scope} spaces={snapshot.servers} current={current} places={byId} channels={snapshot.channels}/>}
        {page === 'Transfers' && <>
          {failedMessages.map(row => <section key={row.requestId} className="activity-block">
            <strong>{t('Message delivery failed')} · {byId.get(row.conversationId)?.name || t('That conversation is no longer available.')}</strong>
            <bdi>{row.content.slice(0, 180) || t('Attachment')}</bdi>
            <div className="activity-filters"><button onClick={() => dismissMessage(row.requestId)}>{t('Dismiss')}</button></div>
          </section>)}
          <Transfers places={byId} open={open} hasFailures={failedMessages.length > 0}/>
        </>}
      </div>
    </div>
  </dialog>;
}

function CatchUp({ snapshot, places, open, flag }: { snapshot: Snapshot; places: Map<string,Destination>; open: (id: string, message?: string) => void; flag: (id: string, message?: string) => void }) {
  const [filter, choose] = useState('Unread');
  const [limit, expand] = useState(25);
  const [items, set] = useState<Record<string,Message[] | null>>({});
  const [attempt, retry] = useState(0);
  const flags = activity(storageScope()).flagged;
  // Prioritize DMs first so busy server channels without mentions never starve direct messages.
  const pending: [string, number, number, string][] = [...places.keys()]
    .filter(id => snapshot.unread[id]?.sequence > snapshot.unread[id]?.readSequence || flags[id])
    .sort(
      (a, b) =>
        Number(Boolean(places.get(b)?.direct)) - Number(Boolean(places.get(a)?.direct)) ||
        a.localeCompare(b),
    )
    .map(id => [
      id,
      snapshot.unread[id]?.sequence || 0,
      snapshot.unread[id]?.readSequence || 0,
      flags[id] || '',
    ]);
  const key = pending.map(row => row.join('\u0000')).join('\u0001');
  const pendingRef = useRef(pending);
  pendingRef.current = pending;
  useEffect(() => {
    const cancel = new AbortController();
    const queue = pendingRef.current.slice(0, limit);
    set({});
    async function worker() {
      while (queue.length && !cancel.signal.aborted) {
        const [id,,read,marked] = queue.shift()!;
        const route = '/conversations/' + encodeURIComponent(id) + '/messages';
        const load = (suffix: string) => request<{messages: Message[]; hasMore: boolean}>(route + suffix, undefined, 'GET', true, {signal:cancel.signal});
        try {
          let page = await load(''), rows = page.messages;
          while (page.hasMore && rows.length && rows[0].sequence > read + 1 && rows.length < 500) {
            page = await load('?before=' + rows[0].sequence);
            if (!page.messages.length || page.messages[0].sequence >= rows[0].sequence) break;
            rows = [...page.messages, ...rows];
          }
          if (marked && !rows.some(m => m.id === marked)) {
            const extra = await load('?around=' + encodeURIComponent(marked)).catch(() => null);
            const target = extra?.messages.find(m => m.id === marked);
            if (target) rows.unshift(target);
          }
          if (!cancel.signal.aborted) set(old => ({ ...old, [id]: rows }));
        } catch { if (!cancel.signal.aborted) set(old => ({ ...old, [id]: null })); }
      }
    }
    void worker(); void worker();
    return () => cancel.abort();
  }, [key,limit,attempt]);
  const list = pending.slice(0,limit);
  const rows = list.flatMap(([id,,read,marked]) => {
    const messages = items[id] || [];
    return messages.filter(m => !m.deleted && !snapshot.blockedUsers?.some(user => user.id === m.author.id))
      .filter(m => inboxVisible(m, !!places.get(id)?.direct, snapshot.me.id, filter, read, marked))
      .map(m => ({m,id}));
  }).sort((a,b) => b.m.createdAt - a.m.createdAt);
  const loading = list.some(([id]) => items[id] === undefined);
  const grouped = new Map<string, { place: Destination | undefined; items: Message[] }>();
  for (const { m, id } of rows) {
    let bucket = grouped.get(id);
    if (!bucket) { bucket = { place: places.get(id), items: [] }; grouped.set(id, bucket); }
    bucket.items.push(m);
  }
  return <>
    <div className="activity-filters">{['Unread','Mentions','Direct messages'].map(name => <button key={name} aria-pressed={name === filter} onClick={() => choose(name)}>{t(name)}</button>)}</div>
    {loading && <p role="status">{t('Loading…')}</p>}
    {list.some(([id]) => items[id] === null) && <button onClick={() => retry(attempt+1)}>{t('Some chats could not load. Retry')}</button>}
    {Array.from(grouped, ([id, group]) => <section className="inbox-group-card" key={id}>
      <header className="inbox-group-head">
        <span className={`inbox-kind-pill ${group.place?.direct ? 'is-dm' : 'is-mention'}`}>
          {group.place?.direct ? 'DM' : '@'}
        </span>
        <strong><bdi>{group.place?.direct ? group.place?.name : `${group.place?.space || ''} · #${group.place?.name || ''}`}</bdi></strong>
        <span className="inbox-group-count">{group.items.length}</span>
      </header>
      <div className="inbox-group-rows">
        {group.items.map(m => <button className="activity-item inbox-message" key={m.id} onClick={() => open(id,m.id)}>
          <div className="inbox-msg-top">
            <strong><bdi>{m.author.displayName}</bdi></strong>
            <small>{formatMessageTime(m.createdAt)}</small>
          </div>
          <bdi>{m.content.slice(0,180) || m.attachments?.[0]?.name}</bdi>
        </button>)}
      </div>
    </section>)}
    {!loading && !rows.length && <p>{t('No matching unread messages')}</p>}
    {list.map(([id,,,marked]) => marked && filter === 'Unread' && <button key={id} onClick={() => flag(id)}>{t('Clear unread marker')} · {places.get(id)?.name}</button>)}
    {pending.length > limit && <button onClick={() => expand(limit+15)}>{t('Load more chats')}</button>}
    {list.some(([id]) => (items[id]?.length || 0) >= 500) && <p>{t('Showing the latest 500 messages per chat.')}</p>}
  </>;
}

function Alerts({snapshot,scope, spaces, current, places, channels}: {snapshot:Snapshot; scope:string; spaces:Server[]; current:string|null; places:Map<string,Destination>; channels:Channel[]}) {
  const [failed, failure] = useState(false);
  const [now, tick] = useState(Date.now);
  const rules = activity(scope).alerts;
  const hasActiveMute = Object.values(rules).some(rule => rule.until > now);
  useEffect(() => {
    if (!hasActiveMute) return;
    const timer = setInterval(() => {
      if (!document.hidden) tick(Date.now());
    }, 15000);
    return () => clearInterval(timer);
  }, [hasActiveMute]);
  const update = (id:string, value?:AlertRule) => {
    changeActivity(scope, data => { if (value) data.alerts[id] = value; else delete data.alerts[id]; });
    tick(Date.now());
    void syncQuietTimes(snapshot.me.id,channels,snapshot.dms).then(() => failure(false)).catch(() => failure(true));
  };
  const chat = current && places.get(current);
  const space = channels.find(c => c.conversationId === current)?.serverId;
  return <>{failed && <p role="alert">{t('Chat notification settings could not be saved.')}</p>}<p>{t('In-app alerts on this device. Background alerts on Android are limited to mentions and direct messages.')}</p>
    {[...(chat ? [{id:current!,name:chat.name}] : []), ...spaces].map(({id,name}) => {
      const rule = rules[id] || (id === current && space && rules[space]) || { mode: 'important', until:0 };
      return <section className="activity-block" key={id}><strong>{name}</strong>
        <select aria-label={name} value={rule.mode} onChange={e => update(id,{...rule,mode:e.target.value as AlertRule['mode']})}>
          <option value="important">{t('Mentions and direct messages')}</option><option value="all">{t('All messages')}</option><option value="silent">{t('Silent')}</option>
        </select>
        {rule.until > now && <small>{t('Muted until')} {formatMessageTime(rule.until)}</small>}
        <div className="activity-filters">{[15,60,480].map(n => <button key={n} onClick={() => update(id,{...rule,until:Date.now()+n*60000})}>{t('Mute')} {n===15?t('15 min'):n===60?t('1 hour'):t('8 hours')}</button>)}
        {rule.until > now && <button onClick={() => update(id,{...rule,until:0})}>{t('Unmute')}</button>}
        {rules[id] && <button onClick={() => update(id)}>{t('Reset')}</button>}</div>
      </section>;
    })}
    {!chat && !spaces.length && <p>{t('Open a chat to customize alerts.')}</p>}</>;
}

function Transfers({places,open,hasFailures}: {places:Map<string,Destination>; open:(id:string)=>void; hasFailures:boolean}) {
  const items = useTransfers().filter(row => places.has(row.conversation)), android = useAndroidDownloads();
  const [paused, restore] = useState<{conversation:string; name:string}[]>([]);
  useEffect(() => {
    let live = true;
    void savedUploads(storageScope()).then(rows => { if (live) restore(rows); }).catch(() => {});
    return () => { live = false; };
  },[]);
  const saved = paused.filter(row => places.has(row.conversation) && !items.some(item => item.upload && item.conversation === row.conversation));
  return <>{!hasFailures && !items.length && !android.length && !saved.length && <p>{t('No transfers this session')}</p>}
    <AndroidDownloadStatus/>
    {saved.map(row => <button key={row.conversation} className="activity-item" onClick={() => open(row.conversation)}><bdi>{row.name}</bdi><small>{t('Resume in chat')} · {places.get(row.conversation)?.name}</small></button>)}
    {items.map(row => <section key={row.key} className="activity-block">
      <strong>{row.upload ? <ArrowUpFromLine size={16}/> : <ArrowDownToLine size={16}/>} <bdi>{row.name}</bdi></strong>
      <small>{places.get(row.conversation)?.name} · {t(row.state === 'active' ? row.upload ? 'Uploading…' : 'Downloading file' : row.state === 'done' ? row.upload ? 'Uploaded' : 'Sent to downloads' : row.state === 'paused' ? 'Paused' : 'Transfer failed')}</small>
      <progress max={1} value={row.progress}/>
      <div className="activity-filters">
        {row.pause && <button onClick={row.pause}>{t('Pause')}</button>}
        {row.cancel && <button onClick={row.cancel}>{t('Cancel upload')}</button>}
        {row.retry && <button onClick={row.retry}>{t('Retry')}</button>}
        {places.has(row.conversation) && <button onClick={() => open(row.conversation)}>{t(row.upload && row.state === 'paused' ? 'Resume in chat' : 'Open chat')}</button>}
        {row.state !== 'active' && <button onClick={() => forget(row.key)}>{t('Dismiss')}</button>}
      </div>
    </section>)}</>;
}
