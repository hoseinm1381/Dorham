import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Compass, Hash, Ticket, Volume2 } from 'lucide-react';
import type { PublicChannel, ChannelInvitation } from '@dorham/contracts';
import { assetUrl, request } from './api';
import { t } from './i18n';
import './channel-discovery.css';

type Destination = { id: string; channelId?: string | null };
type OpenDestination = (destination: Destination) => Promise<void>;

export function ChannelDiscovery({ open, error }: { open: OpenDestination; error: (cause: unknown) => void }) {
  const [query, setQuery] = useState('');
  const [results, setResults] = useState<PublicChannel[]>();
  const [busy, setBusy] = useState(false);
  const [joining, setJoining] = useState<string>();
  const search = useRef<AbortController | null>(null);
  useEffect(() => () => search.current?.abort(), []);

  async function find(event: FormEvent) {
    event.preventDefault();
    search.current?.abort();
    const controller = new AbortController();
    search.current = controller;
    setBusy(true);
    setResults(undefined);
    try {
      const channels = await request<PublicChannel[]>(`/discovery/channels?q=${encodeURIComponent(query.trim())}`, undefined, 'GET', true, { signal: controller.signal });
      if (!controller.signal.aborted) setResults(channels);
    } catch (cause) {
      if (!controller.signal.aborted) error(cause);
    } finally {
      if (!controller.signal.aborted) setBusy(false);
    }
  }

  async function join(publicId: string) {
    setJoining(publicId);
    try {
      await open(await request<Destination>('/discovery/channels/join', { publicId }));
    } catch (cause) {
      error(cause);
    } finally {
      setJoining(undefined);
    }
  }

  return <section className="channel-discovery">
    <h3><Compass size={18}/>{t('Discover public channels')}</h3>
    <p>{t('Join a public channel to become a member of its server.')}</p>
    <form onSubmit={event => { void find(event); }}>
      <label>{t('Channel name or public ID')}
        <input type="search" dir="auto" maxLength={64} value={query} onChange={event => setQuery(event.target.value)} />
      </label>
      <button className="secondary" disabled={busy || Boolean(joining)}>{t(busy ? 'Searching…' : 'Find channels')}</button>
    </form>
    {results?.length === 0 && <p role="status">{t('No public channels found.')}</p>}
    {!!results?.length && <ul aria-label={t('Public channels')}>{results.map(channel => <li key={channel.publicId}>
      <ChannelIcon kind={channel.kind} icon={channel.serverIcon}/>
      <div className="channel-card-names"><strong dir="auto">{channel.name}</strong><small dir="auto">{channel.serverName} · <bdi dir="ltr">{channel.publicId}</bdi></small></div>
      <button className="secondary" disabled={Boolean(joining)} onClick={() => { void join(channel.publicId); }}>{t(joining === channel.publicId ? 'Opening…' : channel.joined ? 'Open' : 'Join channel')}</button>
    </li>)}</ul>}
  </section>;
}

function ChannelIcon({ kind, icon }: { kind?: 'voice' | 'text'; icon?: string | null }) {
  const Glyph = kind === 'voice' ? Volume2 : kind === 'text' ? Hash : Ticket;
  return <span className="channel-card-icon" aria-hidden="true">{icon ? <img src={assetUrl(icon)} alt="" /> : <Glyph size={19}/>}</span>;
}

const loadingPreviews = new Map<string, Promise<ChannelInvitation>>();
function fetchPreview(code: string, scope: string) {
  const key = JSON.stringify([scope, code]);
  const pending = loadingPreviews.get(key);
  if (pending) return pending;
  const load = request<ChannelInvitation>(`/invites/${encodeURIComponent(code)}/preview`).finally(() => loadingPreviews.delete(key));
  loadingPreviews.set(key, load);
  return load;
}

export function InlineChannelInvite({ code, open, scope }: { code: string; scope: string; open: OpenDestination }) {
  const card = useRef<HTMLSpanElement>(null);
  const [preview, setPreview] = useState<ChannelInvitation>();
  const [failure, setFailure] = useState('');
  const [joining, setJoining] = useState(false);
  const [refresh, setRefresh] = useState(0);

  useEffect(() => {
    let alive = true;
    const element = card.current;
    const observer = new IntersectionObserver(entries => {
      if (!entries.some(entry => entry.isIntersecting)) return;
      observer.disconnect();
      void fetchPreview(code, scope).then(result => { if (alive) setPreview(result); }).catch(cause => {
        if (alive) setFailure(cause instanceof Error ? cause.message : 'This invitation is unavailable.');
      });
    });
    if (element) observer.observe(element);
    return () => { alive = false; observer.disconnect(); };
  }, [code, scope, refresh]);

  useEffect(() => {
    if (!preview) return;
    const timer = setTimeout(() => {
      setPreview(undefined);
      setFailure('This invitation has expired.');
    }, Math.max(0, preview.expiresAt - Date.now()));
    return () => clearTimeout(timer);
  }, [preview]);

  async function accept() {
    setJoining(true);
    try {
      await open(await request<Destination>('/invites/join', { code }));
      setPreview(old => old && { ...old, joined: true });
    } catch (cause) {
      if ((cause as { code?: string } | null)?.code === 'INVITE_EXPIRED') setPreview(undefined);
      setFailure(cause instanceof Error ? cause.message : 'This invitation is unavailable.');
    } finally {
      setJoining(false);
    }
  }

  return <span className="inline-channel-invite" ref={card}>
    <ChannelIcon kind={preview?.kind} icon={preview?.serverIcon}/>
    <span className="channel-card-names">
      <small>{t('Dorham invite')}</small>
      <strong dir="auto">{preview?.channelName || preview?.serverName || t(failure ? 'Invite unavailable' : 'Loading invite…')}</strong>
      {preview?.channelName && <small dir="auto">{preview.serverName}</small>}
      {failure && <small role="status">{t(failure)}</small>}
    </span>
    {preview && <button className="primary" type="button" disabled={joining} onClick={() => { setFailure(''); void accept(); }}>
      {t(joining ? 'Opening…' : preview.joined ? 'Open' : 'Accept invite')}
    </button>}
    {failure && !preview && <button className="secondary" type="button" onClick={() => { setFailure(''); setRefresh(count => count + 1); }}>{t('Retry')}</button>}
  </span>;
}
