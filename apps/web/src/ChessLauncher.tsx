import { Component, createContext, lazy, Suspense, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from 'react';
import type { Socket } from 'socket.io-client';
import type { PublicUser, VoiceRoom } from '@dorham/contracts';
import { definition, gameCatalog, type GameKind, type GameSummary } from '../../../packages/contracts/src/games';
import type { VoiceGame } from '../../../packages/contracts/src/chess';
import { request } from './api';
import type { ClientFeature } from '../../../packages/contracts/src/client-features';
import { gameApiRoute } from './client-version';
import { t as tr } from './i18n';
import './games.css';
const GamesHub = lazy(() => import('./GamesHub'));
const Games = createContext<{
  room: VoiceRoom | null;
  games: VoiceGame[];
  arcade: GameSummary[];
  error: boolean;
  connected: boolean;
  launch: (id?: string, kind?: GameKind | 'chess') => void;
  refresh: () => void;
} | null>(null);

class GameLoadBoundary extends Component<{ children: ReactNode; close: () => void }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    return this.state.failed ? (
      <div role="alert" className="games-load-error">
        <p>{tr('Games could not load. Close this window and try again, or reload Dorham.')}</p>
        <button onClick={this.props.close}>{tr('Back to chat')}</button>
        <button onClick={() => location.reload()}>{tr('Reload Dorham')}</button>
      </div>
    ) : (
      this.props.children
    );
  }
}

export function GamesProvider({
  me,
  room,
  serverId,
  socket,
  gameAudioSilenced,
  children,
}: {
  me: PublicUser;
  room: VoiceRoom | null;
  serverId: string | null;
  socket: Socket | null;
  gameAudioSilenced: boolean;
  children: ReactNode;
}) {
  const [games, setGames] = useState<VoiceGame[]>([]);
  const [arcade, setArcade] = useState<GameSummary[]>([]);
  const [clientFeatures, setClientFeatures] = useState<ClientFeature[]>([]);
  const [error, setError] = useState(false);
  const [opened, setOpened] = useState<{ id?: string; kind?: GameKind | 'chess' } | null>(null);
  const [connected, setConnected] = useState(Boolean(socket?.connected));
  const returnFocus = useRef<HTMLElement | null>(null);
  const close = () => {
    setOpened(null);
    requestAnimationFrame(() => returnFocus.current?.focus());
  };
  const generation = useRef(0);
  const channelId = room?.channelId || null;

  const refresh = useCallback(async () => {
    const version = ++generation.current;
    if (!channelId) {
      setGames([]);
      setArcade([]);
      setClientFeatures([]);
      return;
    }
    try {
      const result = await request<{ games: GameSummary[]; chess: VoiceGame[]; clientFeatures?: ClientFeature[] }>(
        gameApiRoute(`/games?channelId=${encodeURIComponent(channelId)}`),
      );
      if (generation.current === version) {
        setGames(result.chess);
        setArcade(result.games.filter(summary => gameCatalog.some(game => game.id === summary.kind)));
        setClientFeatures(result.clientFeatures ?? []);
        setError(false);
      }
    } catch {
      if (generation.current === version) {
        setGames([]);
        setArcade([]);
        setError(true);
      }
    }
  }, [channelId]);

  useEffect(() => {
    setGames([]);
    setArcade([]);
    setClientFeatures([]);
    setError(false);
    void refresh();
    return () => {
      generation.current++;
    };
  }, [refresh]);

  useEffect(() => {
    const change = (e: { channelId?: string; directoryChanged?: boolean }) => {
      if ((!e.channelId || e.channelId === channelId) && e.directoryChanged !== false) void refresh();
    };
    const connect = () => {
      setConnected(true);
      void refresh();
    };
    const disconnect = () => setConnected(false);
    setConnected(Boolean(socket?.connected));
    socket?.on('chess:changed', change);
    socket?.on('game:changed', change);
    socket?.on('connect', connect);
    socket?.on('disconnect', disconnect);
    return () => {
      socket?.off('chess:changed', change);
      socket?.off('game:changed', change);
      socket?.off('connect', connect);
      socket?.off('disconnect', disconnect);
    };
  }, [socket, channelId, refresh]);

  return (
    <Games.Provider
      value={{
        room,
        games,
        arcade,
        error,
        connected,
        launch: (id, kind) => {
          returnFocus.current = document.activeElement as HTMLElement;
          setOpened(id ? { id, kind: kind || 'chess' } : {});
        },
        refresh: () => {
          void refresh();
        },
      }}
    >
      {children}
      {opened && (
        <GameLoadBoundary close={close}>
          <Suspense
            fallback={
              <div className="games-load-error" role="status">
                {tr('Loading games…')}
                <button onClick={close}>{tr('Back to chat')}</button>
              </div>
            }
          >
            <GamesHub
              gameAudioSilenced={gameAudioSilenced}
              me={me}
              room={room}
              serverId={serverId}
              initialGameId={opened.id || null}
              initialKind={opened.kind || null}
              arcade={arcade}
              clientFeatures={clientFeatures}
              socket={socket}
              connected={connected}
              games={games}
              close={close}
            />
          </Suspense>
        </GameLoadBoundary>
      )}
    </Games.Provider>
  );
}

export function GamesButton() {
  const g = useContext(Games);
  if (!g) return null;
  return (
    <button
      type="button"
      className="icon-button games-launch-button"
      aria-label={tr("Games")}
      title={tr("Games")}
      disabled={!g.room || !g.connected}
      onClick={() => g.launch()}
    >
      <span aria-hidden="true">♟</span>
    </button>
  );
}

export function VoiceGames({ channelId }: { channelId: string }) {
  const g = useContext(Games);
  if (!g || g.room?.channelId !== channelId) return null;
  return (
    <div className="voice-games" aria-label={tr('Voice channel games')}>
      {g.error ? (
        <button className="voice-game-entry" onClick={g.refresh}>
          {tr('Games unavailable. Retry')}
        </button>
      ) : (
        <>
          {g.games.map(game => (
            <button
              className="voice-game-entry"
              aria-label={game.legacy ? tr("Resume your game") : tr("Join {name}'s game", { name: game.hostName })}
              key={game.id}
              disabled={!g.connected}
              onClick={() => g.launch(game.id)}
            >
              <span className="voice-game-icon" aria-hidden="true">♟</span>
              <span>
                <strong>
                  {game.legacy ? tr("Resume your game") : tr("Join {name}'s game", { name: game.hostName })}
                </strong>
                <small>
                  {tr('Chess')} · {tr(game.paused ? 'Reconnecting' : game.openSeat ? 'Seat open' : 'Watch game')}
                </small>
              </span>
            </button>
          ))}
          {g.arcade.map(game => (
            <button
              className="voice-game-entry"
              key={game.id}
              aria-label={tr("Join {name}'s game", { name: game.hostName })}
              disabled={!g.connected}
              onClick={() => g.launch(game.id, game.kind)}
            >
              <span className="voice-game-icon" aria-hidden="true">{definition(game.kind).icon}</span>
              <span>
                <strong>{tr("Join {name}'s game", { name: game.hostName })}</strong>
                <small>
                  {tr(definition(game.kind).name)} ·{' '}
                  {tr('{joined}/{max} joined', { joined: game.players, max: game.maxPlayers })} ·{' '}
                  {tr(game.paused ? 'Reconnecting' : game.status === 'waiting' ? 'Seats open' : 'Watch game')}
                </small>
              </span>
            </button>
          ))}
        </>
      )}
    </div>
  );
}
