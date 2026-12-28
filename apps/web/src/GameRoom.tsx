import { CallStrip } from './CallTools';
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import type { Socket } from 'socket.io-client';
import type { PublicUser, VoiceRoom } from '@dorham/contracts';
import { definition, isQuickGame, type CanvasEvent, type GameKind, type GameSettings, type GameSummary, type GameView } from '../../../packages/contracts/src/games';
import { request } from './api';
import { clientVersion, gameApiRoute } from './client-version';
import { gameText } from './game-text';
import { GameCountdown, GameGuide, TurnPrompt, useArcadeCue } from './game-experience';
import { GameSoundButton, GameSoundSettings, type GameSound } from './game-sound';
import { t as tr } from './i18n';
import { PlayerBadge } from './GamesHub';
const QuickGamePanel = lazy(() => import('./games/QuickGamePanel'));
const panels = {
  poker: lazy(() => import('./games/PokerPanel')),
  domino: lazy(() => import('./games/DominoPanel')),
  telephone: lazy(() => import('./games/TelephonePanel')),
  drawing: lazy(() => import('./games/DrawingPanel')),
  words: lazy(() => import('./games/WordsPanel')),
  ludo: lazy(() => import('./games/LudoPanel')),
  four: lazy(() => import('./games/FourPanel')),
};

export default function GameRoom({
  me,
  room,
  connected,
  socket,
  kind,
  initialGameId,
  arcade,
  close,
  onCatalog,
  sound,
}: {
  me: PublicUser;
  room: VoiceRoom | null;
  connected: boolean;
  socket: Socket | null;
  kind: GameKind;
  initialGameId: string | null;
  arcade: GameSummary[];
  close: () => void;
  onCatalog: () => void;
  sound: GameSound;
}) {
  const meta = definition(kind);
  const dialog = useRef<HTMLDialogElement>(null);
  const alive = useRef(true);
  const current = useRef(initialGameId);
  const latest = useRef<GameView | null>(null);
  const receivedAt = useRef(performance.now());
  const serial = useRef(Promise.resolve(true));
  const queued = useRef(0);
  const blocked = useRef(false);
  const createKey = useRef<{ key: string; id: string } | null>(null);
  const pending = useRef<{
    route: string;
    body: { requestId: string; revision: number; kind: string; action?: Record<string, unknown> };
  } | null>(null);
  const generation = useRef(0);
  const [view, setView] = useState<GameView | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [settings, setSettings] = useState<GameSettings>({
    maxPlayers: meta.max,
    seconds: kind === 'telephone' || kind === 'words' ? 90 : 60,
    rounds: 1,
    language: me.language === 'fa-IR' ? 'fa' : 'en',
    domino: 'draw',
    chips: 1000,
    blind: 20,
  });

  const accept = useCallback((v: GameView) => {
    if (!alive.current || v.id !== current.current) return;
    if (
      latest.current?.id === v.id &&
      (latest.current.revision > v.revision ||
        (latest.current.revision === v.revision && latest.current.serverNow > v.serverNow))
    ) {
      return;
    }
    latest.current = v;
    receivedAt.current = performance.now();
    setView(v);
  }, []);

  const load = useCallback(async () => {
    const id = current.current;
    if (!id) return;
    const revision = ++generation.current;
    const v = await request<GameView>(gameApiRoute(`/games/${id}`));
    if (generation.current === revision) accept(v);
  }, [accept]);

  useEffect(() => {
    const el = dialog.current!;
    const previous = document.activeElement as HTMLElement;
    alive.current = true;
    el.showModal();
    if (initialGameId) void load().catch(e => setError(e.message));
    return () => {
      alive.current = false;
      generation.current++;
      el.close();
      previous?.focus();
    };
  }, []);

  useEffect(() => {
    const changed = (event: {
      id: string;
      revision?: number;
      delta?: { from: number; changed: Partial<GameView>; removed: string[]; state: Record<string, unknown>; stateRemoved: string[] };
    }) => {
      if (event.id !== current.current) return;
      const prior = latest.current;
      const delta = event.delta;
      if (prior && event.revision !== undefined && event.revision <= prior.revision) return;
      if (prior && delta && delta.from === prior.revision && event.revision === prior.revision + 1) {
        const next = { ...prior, ...delta.changed, state: { ...prior.state, ...delta.state } };
        for (const key of delta.removed) delete (next as Record<string, unknown>)[key];
        for (const key of delta.stateRemoved) delete next.state[key];
        accept(next);
        return;
      }
      void load().catch(cause => {
        if (alive.current) setError(cause.message);
      });
    };
    const reconnect = () => {
      blocked.current = false;
      void load().catch(e => {
        if (alive.current) setError(e.message);
      });
    };
    socket?.on('game:changed', changed);
    socket?.on('connect', reconnect);
    return () => {
      socket?.off('game:changed', changed);
      socket?.off('connect', reconnect);
    };
  }, [socket, load, accept]);

  useEffect(() => {
    const id = view?.id;
    if (!id || !socket || !connected) return;
    socket.timeout(10000).emit(
      'game:watch',
      { id, clientVersion, deltas: true },
      (err: unknown, reply: { ok?: boolean; data?: GameView } | undefined) => {
        if (!err && reply?.ok && reply.data) accept(reply.data);
      },
    );
    return () => {
      socket.emit('game:unwatch', { id });
    };
  }, [view?.id, socket, connected, accept]);

  useEffect(() => {
    const canvas = (event: CanvasEvent) => {
      const v = latest.current;
      if (!v || v.id !== event.id || event.revision <= v.revision || v.state.token !== event.token) return;
      if (event.revision !== v.revision + 1 || !v.state.picture) {
        void load().catch(() => {});
        return;
      }
      const picture =
        event.type === 'clear'
          ? { strokes: [], points: 0 }
          : {
              strokes: [...v.state.picture.strokes, event.stroke!],
              points: v.state.picture.points + event.stroke!.points.length,
            };
      accept({ ...v, revision: event.revision, serverNow: event.serverNow, state: { ...v.state, picture } });
    };
    socket?.on('game:canvas', canvas);
    return () => {
      socket?.off('game:canvas', canvas);
    };
  }, [socket, load, accept]);

  useEffect(() => {
    if (current.current) {
      void load().catch(e => {
        if (alive.current) setError(e.message);
      });
    }
  }, [room?.channelId, load]);

  async function perform(
    route: string,
    body: { requestId: string; revision: number; kind: string; action?: Record<string, unknown> },
  ) {
    pending.current = { route, body };
    try {
      const v = await request<GameView>(route, body);
      if (body.kind === 'leave') {
        onCatalog();
        return true;
      }
      accept(v);
      pending.current = null;
      blocked.current = false;
      if (alive.current) setError('');
      return true;
    } catch (e: unknown) {
      const err = e as { status?: number; message?: string } | null | undefined;
      if (err?.status) pending.current = null;
      await load().catch(() => {});
      const actionType = typeof body.action?.type === 'string' ? body.action.type : '';
      if (['stroke', 'clear', 'undo'].includes(actionType) && body.action?.token !== latest.current?.state.token) {
        blocked.current = false;
        return false;
      }
      blocked.current = !err?.status || err.status >= 500;
      if (alive.current) setError(err?.message || tr('Connection lost. Retry to recover.'));
      return false;
    }
  }

  async function command(commandKind: string, action?: Record<string, unknown>) {
    if (!current.current || !connected) return false;
    queued.current++;
    setBusy(true);
    const work = serial.current.then(async () => {
      if (!alive.current || blocked.current) return false;
      return perform(gameApiRoute(`/games/${current.current}`), {
        requestId: crypto.randomUUID(),
        revision: latest.current!.revision,
        kind: commandKind,
        ...(action ? { action } : {}),
      });
    });
    serial.current = work;
    try {
      return await work;
    } finally {
      queued.current--;
      if (alive.current) setBusy(queued.current > 0);
    }
  }

  async function create(options: GameSettings = settings) {
    if (!room || busy || !connected) return;
    const body = { channelId: room.channelId, kind, settings: options };
    const key = JSON.stringify(body);
    if (createKey.current?.key !== key) createKey.current = { key, id: crypto.randomUUID() };
    setBusy(true);
    setError('');
    try {
      const v = await request<GameView>(gameApiRoute('/games'), { ...body, requestId: createKey.current.id });
      if (!alive.current) return;
      current.current = v.id;
      latest.current = null;
      pending.current = null;
      blocked.current = false;
      accept(v);
      dialog.current?.scrollTo(0, 0);
      createKey.current = null;
    } catch (e: unknown) {
      if (alive.current) setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (alive.current) setBusy(false);
    }
  }

  async function retry() {
    blocked.current = false;
    setBusy(true);
    try {
      if (pending.current) await perform(pending.current.route, pending.current.body);
      else {
        await load();
        setError('');
      }
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (alive.current) setBusy(false);
    }
  }

  const own = arcade.find(g => g.seated);
  const inRoom = !view || room?.channelId === view.channelId;
  const disabled =
    !connected || !inRoom || Boolean(view?.pausedUntil) || view?.status !== 'playing' || view?.self === -1 || blocked.current;
  const Panel = isQuickGame(kind) ? QuickGamePanel : panels[kind];
  const quickWin = isQuickGame(kind) && view?.result?.match(/^Player (\d+) wins( by departure)?$/);
  const winner = quickWin && view?.seats[Number(quickWin[1]) - 1];
  const winningMessage = winner && quickWin && tr(quickWin[2] ? '{name} wins by departure' : '{name} wins', { name: winner.name });
  useArcadeCue(view, sound, connected && inRoom);

  function setting<K extends keyof GameSettings>(key: K, value: GameSettings[K]) {
    setSettings(s => ({ ...s, [key]: value }));
  }

  const seats = view && (
    <ol className="game-seats">
      {view.seats.map((seat, i) => (
        <li key={seat.id + '-' + i} className={`${seat.left ? 'left' : ''} ${view.self === i ? 'self' : ''}`}>
          <span
            className={`seat-dot seat-${
              kind === 'ludo' && view.state.offsets
                ? view.state.offsets[i] / 13
                : kind === 'four'
                  ? i === 1
                    ? 3
                    : 0
                  : kind === 'words'
                    ? i % 2
                    : i % 4
            }`}
          />
          <span>
            {seat.name}
            {seat.id === view.hostId ? ` · ${tr('Host')}` : ''}
          </span>
          {(view.status === 'waiting' || seat.left || seat.missingAt > 0) && (
            <small>{tr(seat.left ? 'Left' : seat.missingAt ? 'Reconnecting' : 'Joined')}</small>
          )}
        </li>
      ))}
    </ol>
  );

  return (
    <dialog
      ref={dialog}
      onClickCapture={sound.unlock}
      className={`arcade-dialog ${!view ? 'game-setup-dialog' : 'game-playing-dialog'}`}
      aria-label={tr(meta.name)}
      onCancel={e => {
        e.preventDefault();
        close();
      }}
    >
      <header>
        <div>
          <h2>{tr(meta.name)}</h2>
          <PlayerBadge min={meta.min} max={meta.max} />
        </div>
        <nav className="game-nav">
          <GameSoundButton sound={sound} />
          <GameSoundSettings sound={sound} />
          <button className="secondary" onClick={onCatalog}>
            {tr('All games')}
          </button>
          <button className="secondary" onClick={close}>
            {tr('Back to chat')}
          </button>
        </nav>
      </header>
      <CallStrip close={close} />
      {!connected && <p className="game-error" role="status">{tr('Reconnecting. Game controls will return when connected.')}</p>}
      {!inRoom && <p className="game-error" role="status">{tr('Return to the original voice channel to continue this game.')}</p>}
      {error && (
        <p className="game-error" role="alert">
          {tr(error)}{' '}
          <button disabled={busy || !connected} onClick={() => { void retry(); }}>
            {tr('Retry')}
          </button>
        </p>
      )}
      {!view ? (
        current.current ? (
          <p role="status">{tr(error ? 'Game unavailable. Return to Games or retry.' : 'Loading game…')}</p>
        ) : (
          <form
            className="games-settings"
            onSubmit={e => {
              e.preventDefault();
              void create(settings);
            }}
          >
            <p>{tr(meta.description)}</p>
            <GameGuide kind={kind} expanded />
            <p className="game-muted">{tr('Create a lobby, let people press Play, then start when everyone is ready.')}</p>
            <label>
              {tr('Player limit')}
              <select
                aria-label={tr('Player limit')}
                disabled={busy}
                value={settings.maxPlayers}
                onChange={e => setting('maxPlayers', Number(e.target.value))}
              >
                {Array.from({ length: meta.max - meta.min + 1 }, (_, i) => i + meta.min).map(n => (
                  <option key={n}>{n}</option>
                ))}
              </select>
            </label>
            {kind === 'domino' && (
              <label>
                {tr('Game mode')}
                <select
                  aria-label={tr('Game mode')}
                  value={settings.domino}
                  disabled={busy}
                  onChange={e => setting('domino', e.target.value as 'draw' | 'block')}
                >
                  <option value="draw">{tr('Draw dominoes')}</option>
                  <option value="block">{tr('Block dominoes')}</option>
                </select>
              </label>
            )}
            {['telephone', 'drawing', 'words'].includes(kind) && (
              <>
                <label>
                  {tr('Round time')}
                  <select
                    aria-label={tr('Round time')}
                    value={settings.seconds}
                    disabled={busy}
                    onChange={e => setting('seconds', Number(e.target.value))}
                  >
                    {[45, 60, 90].map(n => (
                      <option key={n} value={n}>
                        {tr(n === 45 ? 'Fast · 45 seconds' : n === 60 ? 'Standard · 60 seconds' : 'Relaxed · 90 seconds')}
                      </option>
                    ))}
                  </select>
                </label>
                {kind !== 'telephone' && (
                  <label>
                    {tr('Word language')}
                    <select
                      aria-label={tr('Word language')}
                      disabled={busy}
                      value={settings.language}
                      onChange={e => setting('language', e.target.value as 'en' | 'fa')}
                    >
                      <option value="en">English</option>
                      <option value="fa">فارسی</option>
                    </select>
                  </label>
                )}
                {kind === 'drawing' && (
                  <label>
                    {tr('Rounds per player')}
                    <select
                      aria-label={tr('Rounds per player')}
                      disabled={busy}
                      value={settings.rounds}
                      onChange={e => setting('rounds', Number(e.target.value))}
                    >
                      {[1, 2, 3].map(n => (
                        <option key={n}>{n}</option>
                      ))}
                    </select>
                  </label>
                )}
              </>
            )}
            {kind === 'poker' && (
              <>
                <p className="game-notice">{tr('Play chips only. No purchases, cash value, or payouts.')}</p>
                <label>
                  {tr('Starting chips')}
                  <select
                    aria-label={tr('Starting chips')}
                    disabled={busy}
                    value={settings.chips}
                    onChange={e => setting('chips', Number(e.target.value))}
                  >
                    {[1000, 2000].map(n => (
                      <option key={n}>{n}</option>
                    ))}
                  </select>
                </label>
                <label>
                  {tr('Big blind')}
                  <select
                    aria-label={tr('Big blind')}
                    disabled={busy}
                    value={settings.blind}
                    onChange={e => setting('blind', Number(e.target.value))}
                  >
                    {[10, 20, 50].map(n => (
                      <option key={n}>{n}</option>
                    ))}
                  </select>
                </label>
              </>
            )}
            {own ? (
              <button
                type="button"
                className="primary"
                onClick={() => {
                  if (own.kind !== kind) {
                    onCatalog();
                    return;
                  }
                  current.current = own.id;
                  void load().catch(e => setError(e.message));
                }}
              >
                {tr('Resume your game')}
              </button>
            ) : (
              <button className="primary" disabled={busy || !room || !connected}>
                {tr(busy ? 'Creating game…' : 'Create game')}
              </button>
            )}
          </form>
        )
      ) : (
        <>
          <div
            className={`game-status${view.status === 'finished' ? ' game-result' : view.pausedUntil ? ' game-paused' : ''}`}
            role="status"
          >
            <strong>
              {winningMessage ||
                gameText(
                  view.result ||
                    (view.pausedUntil
                      ? 'Paused for reconnection'
                      : view.status === 'waiting'
                        ? 'Waiting for players'
                        : view.state.phase === 'between'
                          ? 'Round complete'
                          : 'Game in progress'),
                )}
            </strong>
            <span>
              {tr('{joined}/{max} joined', { joined: view.players, max: view.maxPlayers })} ·{' '}
              {view.self < 0 ? tr('Spectating') : tr('You are Player {number}', { number: view.self + 1 })}
            </span>
          </div>
          <GameCountdown view={view} receivedAt={receivedAt.current} sound={sound} connected={connected && inRoom} />
          <TurnPrompt view={view} />
          {(!isQuickGame(kind) || view.status === 'waiting') && seats}
          {view.status === 'waiting' ? (
            <p className="game-muted">
              {tr(
                view.canPlay
                  ? 'Select Play to take a seat. You can also watch.'
                  : 'Choose Games in this voice channel to find this lobby.',
              )}{' '}
              {tr('Minimum {count} players', { count: view.minPlayers })}
            </p>
          ) : (
            view.state.phase !== 'lobby' && (
              <Suspense fallback={<p role="status">{tr('Loading game…')}</p>}>
                <Panel
                  view={view}
                  state={view.state}
                  disabled={disabled}
                  busy={busy}
                  audioSilenced={sound.silenced || !connected || !inRoom || Boolean(view.pausedUntil)}
                  audioVolume={sound.volume}
                  act={action => command('action', action)}
                />
              </Suspense>
            )
          )}
          <div className="game-actions">
            {view.status === 'finished' && (
              <button
                className="primary"
                disabled={busy || !connected || !inRoom || Boolean(own)}
                onClick={() => {
                  void create(view.settings);
                }}
              >
                {tr(busy ? 'Creating game…' : 'Play again')}
              </button>
            )}
            {view.canPlay && (
              <button
                className="primary"
                disabled={busy || !connected || !inRoom || blocked.current}
                onClick={() => {
                  void command('join');
                }}
              >
                {tr('Play')}
              </button>
            )}
            {view.status === 'waiting' && view.hostId === me.id && (
              <button
                className="primary"
                disabled={!view.canStart || busy || !connected || !inRoom || blocked.current}
                onClick={() => {
                  void command('start');
                }}
              >
                {tr('Start game')}
              </button>
            )}
            {view.self >= 0 && view.status !== 'finished' && (
              <button
                className="secondary"
                disabled={busy || !connected}
                onClick={() => {
                  if (view.status === 'waiting' || window.confirm(tr('Leave this game? Your seat will be forfeited.'))) {
                    void command('leave');
                  }
                }}
              >
                {tr('Leave game')}
              </button>
            )}
            {view.status === 'waiting' && view.hostId === me.id && (
              <button
                className="secondary"
                disabled={busy || !connected}
                onClick={() => {
                  void command('close');
                }}
              >
                {tr('Close lobby')}
              </button>
            )}
          </div>
          {view.self < 0 && !view.canPlay && view.status === 'playing' && (
            <p className="game-muted">
              {tr(
                kind === 'poker'
                  ? 'Seats can be claimed between hands.'
                  : 'This round is underway. You can watch and join the next game.',
              )}
            </p>
          )}
          {isQuickGame(kind) && view.status !== 'waiting' && (
            <details className="game-guide">
              <summary>{tr('Players')}</summary>
              {seats}
            </details>
          )}
          <GameGuide kind={kind} />
        </>
      )}
    </dialog>
  );
}
