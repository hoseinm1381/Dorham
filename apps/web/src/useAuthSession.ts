import {
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from 'react';
import type { PublicUser, ServerMember } from '@dorham/contracts';
import { syncQuietTimes } from './AndroidNotifications';
import { restoringAndroidAccount } from './android-return';
import { forgetSession, initialize, request, serverUrl, signOut } from './api';
import type { Snapshot, UnchangedSnapshot } from './app-types';
import { setLanguage } from './i18n';
import { launchRoute, routeState } from './launch-route';
import { acceptLatencies } from './LiveStatus';
import {
  activateStorage,
  readLocal,
  rememberedAccount,
  retainLocalConversations,
  saveLocalSession,
  signOutStorage,
  storageAccountChanged,
  storageScope,
} from './offline-storage';
import { draftStore } from './useConversationDraft';

export function errorCode(cause: unknown): string | undefined {
  if (typeof cause === 'object' && cause !== null && 'code' in cause) {
    const code = (cause as { code?: unknown }).code;
    return typeof code === 'string' ? code : undefined;
  }
  return undefined;
}

export function errorStatus(cause: unknown): number | undefined {
  if (typeof cause === 'object' && cause !== null && 'status' in cause) {
    const status = (cause as { status?: unknown }).status;
    return typeof status === 'number' ? status : undefined;
  }
  return undefined;
}

export function useAuthSession({
  serverId,
  setServerId,
  setConversationId,
  onError,
  onSnapshotUpdated,
  onSessionCleared,
}: {
  serverId: string | null;
  setServerId: Dispatch<SetStateAction<string | null>>;
  setConversationId: Dispatch<SetStateAction<string | null>>;
  onError: (e: unknown) => void;
  onSnapshotUpdated: (data: Snapshot, users: Map<string, PublicUser>, deleted: Set<string>) => void;
  onSessionCleared: () => void;
}) {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [online, setOnline] = useState<Set<string>>(new Set());
  const [authReady, setAuthReady] = useState(false);
  const [cachedView, setCachedView] = useState(false);
  const [restoringSession, setRestoringSession] = useState(restoringAndroidAccount);
  const [memberState, setMemberState] = useState<{ serverId: string | null; rows: ServerMember[] }>({
    serverId: null,
    rows: [],
  });
  const [memberRevision, setMemberRevision] = useState(0);

  const snapshotRef = useRef<Snapshot | null>(null);
  snapshotRef.current = snapshot;
  const sessionGeneration = useRef(0);
  const restoring = useRef<{ generation: number; done: Promise<void> } | null>(null);
  const refreshPromise = useRef<Promise<void> | null>(null);
  const refreshPending = useRef(false);
  const callbacksRef = useRef({ onError, onSnapshotUpdated, onSessionCleared });
  callbacksRef.current = { onError, onSnapshotUpdated, onSessionCleared };

  const userId = snapshot?.me.id;

  function rememberSnapshot(data: Snapshot) {
    const origin = serverUrl() || location.origin;
    const old = rememberedAccount(origin);
    if (old && old !== data.me.id) void signOutStorage(origin, old).catch(() => {});
    const scope = activateStorage(origin, data.me.id);
    void syncQuietTimes(data.me.id, data.channels, data.dms).catch(() => {});
    const allowed = new Set([
      ...data.channels.map(channel => channel.conversationId).filter(Boolean),
      ...data.dms.map(dm => dm.id),
    ] as string[]);
    draftStore().retain(data.me.id, origin, allowed);
    const {
      me,
      servers,
      channels,
      dms,
      users,
      unread,
      mediaTransport,
      blockedUsers,
      deletedUserIds,
      directCalls,
      screenPolicy,
      bootstrapVersion,
    } = data;
    void saveLocalSession(scope, {
      me,
      servers,
      channels,
      dms,
      users,
      unread,
      mediaTransport,
      blockedUsers,
      deletedUserIds,
      directCalls,
      screenPolicy,
      bootstrapVersion,
    }).catch(() => {});
    void retainLocalConversations(scope, allowed).catch(() => {});
    setAuthReady(true);
    setRestoringSession(false);
    setSnapshot(data);
  }

  async function refresh() {
    if (refreshPromise.current) {
      refreshPending.current = true;
      return refreshPromise.current;
    }
    const generation = sessionGeneration.current;
    refreshPromise.current = (async () => {
      do {
        refreshPending.current = false;
        let response: Snapshot | UnchangedSnapshot;
        const known = snapshotRef.current?.bootstrapVersion || '';
        try {
          response = await request<Snapshot | UnchangedSnapshot>(
            `/bootstrap?sync=1&known=${encodeURIComponent(known)}`,
          );
        } catch (e: unknown) {
          if (errorCode(e) !== 'PASSWORD_CHANGE_REQUIRED') throw e;
          const identity = await request('/auth/me');
          if (generation === sessionGeneration.current) {
            rememberSnapshot({
              me: identity.user,
              servers: [],
              channels: [],
              dms: [],
              users: [],
              unread: {},
              mediaTransport: 'livekit',
            });
          }
          return;
        }
        if (generation !== sessionGeneration.current) return;
        if ('unchanged' in response) {
          const retained = response;
          setSnapshot(previous =>
            previous?.bootstrapVersion === retained.bootstrapVersion
              ? { ...previous, voicePresence: retained.voicePresence }
              : previous,
          );
          setAuthReady(true);
          setRestoringSession(false);
          void request('/presence')
            .then(presence => {
              if (generation === sessionGeneration.current) {
                setOnline(new Set(presence.online));
                acceptLatencies(presence.latencies);
              }
            })
            .catch(() => {});
          continue;
        }
        const data = response;
        rememberSnapshot(data);
        setServerId(previous => {
          if (previous && !data.servers.some(s => s.id === previous)) {
            setConversationId(null);
            return null;
          }
          return previous;
        });
        setConversationId(previous =>
          previous &&
          !data.channels.some(c => c.conversationId === previous) &&
          !data.dms.some(d => d.id === previous)
            ? null
            : previous,
        );
        const users = new Map(data.users.map(u => [u.id, u]));
        users.set(data.me.id, data.me);
        const deleted = new Set(data.deletedUserIds);
        callbacksRef.current.onSnapshotUpdated(data, users, deleted);
        if (data.me.language) setLanguage(data.me.language);
        void request('/presence')
          .then(presence => {
            if (generation === sessionGeneration.current) {
              setOnline(new Set(presence.online));
              acceptLatencies(presence.latencies);
            }
          })
          .catch(() => {});
      } while (refreshPending.current);
    })();
    try {
      await refreshPromise.current;
    } finally {
      refreshPromise.current = null;
    }
  }

  async function refreshMemberState() {
    const generation = sessionGeneration.current;
    try {
      await refresh();
    } finally {
      if (generation === sessionGeneration.current) setMemberRevision(value => value + 1);
    }
  }

  async function logout(onLeaveMedia: () => void) {
    const account = snapshotRef.current?.me.id;
    const origin = serverUrl() || location.origin;
    sessionGeneration.current++;
    setAuthReady(false);
    if (account) {
      draftStore().clear(account, origin);
      await signOutStorage(origin, account).catch(() => {});
    }
    onLeaveMedia();
    try {
      await signOut();
    } finally {
      setSnapshot(null);
      setServerId(null);
      setConversationId(null);
      callbacksRef.current.onSessionCleared();
    }
  }

  // Startup, online events and the polling timer may all fire during one slow
  // identity check. Never attach a new account to an earlier session's work.
  function restoreIdentity() {
    const generation = sessionGeneration.current;
    if (restoring.current?.generation === generation) return restoring.current.done;
    const done = request('/auth/me')
      .then(() => {
        if (generation === sessionGeneration.current) return refresh();
      })
      .finally(() => {
        if (restoring.current?.done === done) restoring.current = null;
      });
    restoring.current = { generation, done };
    return done;
  }

  // Initial session hydration from offline storage + remote /auth/me check.
  useEffect(() => {
    let active = true;
    const resume = () => {
      if (routeState()?.phase === 'failed') {
        window.location.reload();
        return;
      }
      if (!routeState() || routeState()?.phase === 'connected') {
        void restoreIdentity().catch(() => {});
      }
    };
    void initialize()
      .then(async () => {
        if (!active) return;
        const connection = launchRoute(serverUrl());
        const origin = serverUrl() || location.origin;
        const account = rememberedAccount(origin);
        const generation = sessionGeneration.current;
        if (account) {
          if (active) setRestoringSession(true);
          const cached = await readLocal<Snapshot>(
            JSON.stringify([origin, account]),
            'session',
            'bootstrap',
          ).catch(() => undefined);
          if (
            active &&
            generation === sessionGeneration.current &&
            cached?.me.id === account &&
            !cached.me.mustChangePassword &&
            rememberedAccount(origin) === account
          ) {
            activateStorage(origin, account);
            setSnapshot(cached);
            setCachedView(true);
            setLoading(false);
            if (cached.me.language) setLanguage(cached.me.language);
            const last = localStorage.getItem(`dorham-last-chat:${storageScope()}`);
            const channel = cached.channels.find(item => item.conversationId === last);
            if (!location.search && last && (channel || cached.dms.some(dm => dm.id === last))) {
              setServerId(channel?.serverId || null);
              setConversationId(last);
            }
          }
        }
        if (!(await connection) || !active || generation !== sessionGeneration.current) return;
        try {
          await restoreIdentity();
        } catch (cause: unknown) {
          if (active && generation === sessionGeneration.current) {
            setRestoringSession(
              !(errorStatus(cause) === 401 && errorCode(cause) === 'UNAUTHENTICATED'),
            );
          }
        }
      })
      .catch(() => {})
      .finally(() => {
        if (active) setLoading(false);
      });
    window.addEventListener('online', resume);
    return () => {
      active = false;
      sessionGeneration.current++;
      window.removeEventListener('online', resume);
    };
  }, []);

  // Poll /auth/me every 8s while restoring an offline/reconnecting session.
  useEffect(() => {
    if (authReady || (!restoringSession && !userId)) return;
    const timer = setInterval(() => {
      if (
        (!routeState() || routeState()?.phase === 'connected') &&
        navigator.onLine !== false &&
        document.visibilityState === 'visible'
      ) {
        const generation = sessionGeneration.current;
        void restoreIdentity()
          .catch((cause: unknown) => {
            if (generation === sessionGeneration.current && errorStatus(cause) === 401 && errorCode(cause) === 'UNAUTHENTICATED') {
              setRestoringSession(false);
            }
          });
      }
    }, 8000);
    return () => clearInterval(timer);
  }, [authReady, restoringSession, userId]);

  // Listen for session revocation and cross-tab account changes.
  useEffect(() => {
    const revoked = () => {
      const origin = serverUrl() || location.origin;
      const account = snapshotRef.current?.me.id || rememberedAccount(origin);
      if (account) {
        draftStore().clear(account, origin);
        void signOutStorage(origin, account).catch(() => {});
      }
      sessionGeneration.current++;
      setAuthReady(false);
      setCachedView(false);
      setRestoringSession(false);
      void forgetSession();
      setSnapshot(null);
      setServerId(null);
      setConversationId(null);
      callbacksRef.current.onSessionCleared();
    };
    const accountChanged = (event: StorageEvent) => {
      const account = snapshotRef.current?.me.id;
      if (account && storageAccountChanged(event, serverUrl() || location.origin, account)) {
        revoked();
      }
    };
    window.addEventListener('dorham-session-revoked', revoked);
    window.addEventListener('storage', accountChanged);
    return () => {
      window.removeEventListener('dorham-session-revoked', revoked);
      window.removeEventListener('storage', accountChanged);
    };
  }, []);

  // Fetch server roster whenever active server or membership changes.
  useEffect(() => {
    if (!serverId || !userId) {
      setMemberState(prev => (prev.serverId === null && prev.rows.length === 0 ? prev : { serverId: null, rows: [] }));
      return;
    }
    let cancelled = false;
    void request<ServerMember[]>(`/servers/${serverId}/members`)
      .then(rows => {
        if (!cancelled) setMemberState({ serverId, rows });
      })
      .catch((cause: unknown) => {
        if (cancelled) return;
        const status = errorStatus(cause);
        if (status === 403 || status === 404) setMemberState({ serverId: null, rows: [] });
        callbacksRef.current.onError(cause);
      });
    return () => {
      cancelled = true;
    };
  }, [serverId, userId, snapshot?.users, snapshot?.servers, memberRevision]);

  const members = memberState.serverId === serverId ? memberState.rows : [];
  const membersServer = memberState.serverId === serverId ? serverId : null;

  return {
    snapshot,
    setSnapshot,
    snapshotRef,
    loading,
    online,
    setOnline,
    authReady,
    cachedView,
    setCachedView,
    restoringSession,
    members,
    membersServer,
    refresh,
    refreshMemberState,
    logout,
  };
}
