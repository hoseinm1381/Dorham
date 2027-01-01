import { useEffect, useRef, useState, type Dispatch, type RefObject, type SetStateAction } from 'react';
import type { ConversationEvent, Message } from '@dorham/contracts';
import type { Socket } from 'socket.io-client';
import { activity, changeActivity } from './activity';
import { request } from './api';
import type { Snapshot } from './app-types';
import {
  applyMessageUpdate,
  classifyActiveConversationEvent,
  mergeOlderMessages,
} from './conversation-events';
import {
  readLocal,
  removeLocal,
  saveHistory,
  storageScope,
  type OfflineHistory,
} from './offline-storage';

function httpErrorStatus(error: unknown): number | undefined {
  if (typeof error === 'object' && error !== null && 'status' in error) {
    const status = (error as { status?: unknown }).status;
    return typeof status === 'number' ? status : undefined;
  }
  return undefined;
}

export function useConversationHistory({
  conversationId,
  authReady,
  cachedView,
  setCachedView,
  snapshot,
  snapshotRef,
  setSnapshot,
  socketRef,
  scrollRef,
  readObscuredRef,
  routedMessageRef,
  setMessageFinder,
  onError,
  onRefresh,
}: {
  conversationId: string | null;
  authReady: boolean;
  cachedView: boolean;
  setCachedView: Dispatch<SetStateAction<boolean>>;
  snapshot: Snapshot | null;
  snapshotRef: RefObject<Snapshot | null>;
  setSnapshot: Dispatch<SetStateAction<Snapshot | null>>;
  socketRef: RefObject<Socket | null>;
  scrollRef: RefObject<HTMLDivElement | null>;
  readObscuredRef: RefObject<boolean>;
  routedMessageRef: RefObject<{ conversation: string; message: string } | null>;
  setMessageFinder: Dispatch<SetStateAction<'search' | 'pins' | undefined>>;
  onError: (e: unknown) => void;
  onRefresh: () => Promise<void>;
}) {
  const [messages, setMessages] = useState<Message[]>([]);
  const [hasMore, setHasMore] = useState(false);
  const [historyBusy, setHistoryBusy] = useState(false);
  const [historyJump, setHistoryJump] = useState(0);
  const [historyDetached, setHistoryDetached] = useState(false);
  const [revealMessage, setRevealMessage] = useState<{ id: string; offset?: number }>();
  const [typing, setTyping] = useState<Record<string, number>>({});

  const currentRef = useRef<string | null>(conversationId);
  currentRef.current = conversationId;
  const openedHistory = useRef('');
  const sequence = useRef<Record<string, number>>({});
  const synchronizing = useRef(new Set<string>());
  // Live events can arrive after the server took a snapshot but before HTTP returns.
  const observedSequence = useRef(0);
  const historyRequest = useRef<AbortController | null>(null);
  const historyRetry = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const historyDetachedRef = useRef(false);
  const messagesRef = useRef<Message[]>(messages);
  messagesRef.current = messages;
  const visibleMessageCount = useRef(0);
  visibleMessageCount.current = messages.length;

  const unreadStart = useRef({ key: '', sequence: 0 });
  const unreadKey = `${snapshot?.me.id}:${conversationId}`;
  if (unreadStart.current.key !== unreadKey) {
    unreadStart.current = {
      key: unreadKey,
      sequence: snapshot?.unread[conversationId || '']?.readSequence || 0,
    };
  }

  const readPending = useRef<Record<string, number>>({});
  const readTimer = useRef<ReturnType<typeof setTimeout>>(undefined);

  useEffect(() => () => clearTimeout(readTimer.current), []);

  function scheduleHistoryRetry(cv: string) {
    clearTimeout(historyRetry.current);
    historyRetry.current = setTimeout(() => {
      if (currentRef.current === cv && document.visibilityState === 'visible') {
        resumeHistory(cv);
      }
    }, 5000);
  }

  async function loadHistory(cv: string, older = false, around?: string, retries = 2): Promise<void> {
    if (older && historyRequest.current) return;
    setHistoryBusy(true);
    historyRequest.current?.abort();
    const controller = new AbortController();
    historyRequest.current = controller;
    try {
      const currentMessages = messagesRef.current;
      const query = around
        ? `?around=${encodeURIComponent(around)}`
        : older && currentMessages.length
          ? `?before=${currentMessages[0].sequence}`
          : '';
      const data = await request(
        `/conversations/${encodeURIComponent(cv)}/messages${query}`,
        undefined,
        'GET',
        true,
        { signal: controller.signal },
      );
      if (currentRef.current !== cv || controller.signal.aborted) return;
      if (!Array.isArray(data.messages) || !Number.isSafeInteger(data.sequence)) {
        throw new Error('The server returned an invalid response.');
      }
      if (data.sequence < observedSequence.current) {
        // Never restore deleted content or rewind the event cursor. Bound retries on busy channels.
        if (retries > 0) {
          historyRequest.current = null;
          return await loadHistory(cv, older, around, retries - 1);
        }
        scheduleHistoryRetry(cv);
        return;
      }
      if (!older || messagesRef.current.length + data.messages.length > 2000) {
        const detached = older || Boolean(around && data.hasNewer);
        historyDetachedRef.current = detached;
        setHistoryDetached(detached);
      }
      setMessages(previous =>
        older ? mergeOlderMessages(previous, data.messages as Message[]) : (data.messages as Message[]),
      );
      setHasMore(Boolean(data.hasMore));
      if (!older) {
        openedHistory.current = cv;
        sequence.current[cv] = data.sequence;
        setCachedView(false);
        if (around) {
          const saved = activity(storageScope()).reading[cv];
          setRevealMessage(saved?.id === around ? saved : { id: around });
        } else {
          setRevealMessage(undefined);
          setHistoryJump(n => n + 1);
        }
        if ((snapshotRef.current?.unread[cv]?.sequence ?? 0) > data.sequence) {
          scheduleHistoryRetry(cv);
        }
      }
    } catch (e: unknown) {
      if (!controller.signal.aborted && currentRef.current === cv) {
        const status = httpErrorStatus(e);
        if (around) {
          onError(e);
          if (openedHistory.current !== cv) scheduleHistoryRetry(cv);
        } else if (status === 403 || status === 404) {
          setMessages([]);
          openedHistory.current = '';
          setCachedView(false);
          void removeLocal(storageScope(), 'history', cv).catch(() => {});
          onError(e);
        } else if (!older) {
          scheduleHistoryRetry(cv);
        } else {
          onError(e);
        }
      }
    } finally {
      if (historyRequest.current === controller) {
        historyRequest.current = null;
        setHistoryBusy(false);
      }
    }
  }

  async function markRead(cv: string, seq: number) {
    if (
      document.visibilityState !== 'visible' ||
      !document.hasFocus() ||
      readObscuredRef.current ||
      document.querySelector('dialog[open]')
    ) {
      return;
    }
    if (seq <= (snapshotRef.current?.unread[cv]?.readSequence || 0)) return;
    await request(`/conversations/${cv}/read`, { sequence: seq });
    setSnapshot(s =>
      s
        ? {
            ...s,
            unread: {
              ...s.unread,
              [cv]: {
                sequence: s.unread[cv]?.sequence || seq,
                readSequence: Math.max(seq, s.unread[cv]?.readSequence || 0),
              },
            },
          }
        : s,
    );
  }

  function visibleRead(seq: number) {
    const cv = currentRef.current;
    if (
      readObscuredRef.current ||
      document.querySelector('dialog[open]') ||
      !cv ||
      seq <= (snapshotRef.current?.unread[cv]?.readSequence || 0)
    ) {
      return;
    }
    readPending.current[cv] = Math.max(seq, readPending.current[cv] || 0);
    if (!readTimer.current) {
      readTimer.current = setTimeout(() => {
        readTimer.current = undefined;
        const pending = readPending.current;
        readPending.current = {};
        if (document.hasFocus() && document.visibilityState === 'visible' && currentRef.current) {
          const value = pending[currentRef.current];
          if (value) void markRead(currentRef.current, value).catch(onError);
        }
      }, 500);
    }
  }

  function applyEvent(event: ConversationEvent) {
    const cv = event.conversationId;
    if (cv === currentRef.current) observedSequence.current = Math.max(observedSequence.current, event.sequence);
    const m = event.payload as Message;
    const created = event.kind === 'message' && m.sequence === event.sequence && !m.deleted;

    if (cv === currentRef.current && openedHistory.current === cv) {
      const readingOlder = Boolean(
        scrollRef.current &&
          scrollRef.current.scrollHeight -
            scrollRef.current.scrollTop -
            scrollRef.current.clientHeight >
            100,
      );
      const decision = classifyActiveConversationEvent({
        event,
        lastSequence: sequence.current[cv] || 0,
        visibleCount: visibleMessageCount.current,
        readingOlder,
        detached: historyDetachedRef.current,
      });
      if (decision.action === 'ignore') return;
      if (decision.action === 'sync') {
        void synchronize(cv);
        return;
      }
      sequence.current[cv] = decision.nextSequence;
      if (event.kind === 'message') {
        if (decision.detach && !historyDetachedRef.current) {
          historyDetachedRef.current = true;
          setHistoryDetached(true);
        }
        setMessages(previous => applyMessageUpdate(previous, m, decision.append));
      }
    }

    if (
      event.kind === 'message' &&
      m.createdAt &&
      (event.direct || snapshotRef.current?.dms.some(dm => dm.id === cv))
    ) {
      setSnapshot(s =>
        s
          ? {
              ...s,
              dms: s.dms.map(dm =>
                dm.id === cv
                  ? { ...dm, lastMessageAt: Math.max(dm.lastMessageAt || 0, m.createdAt) }
                  : dm,
              ),
            }
          : s,
      );
      if (!snapshotRef.current?.dms.some(dm => dm.id === cv)) {
        void onRefresh().catch(onError);
      }
    }

    if (created) {
      setSnapshot(s =>
        s
          ? {
              ...s,
              unread: {
                ...s.unread,
                [cv]: {
                  sequence: Math.max(event.sequence, s.unread[cv]?.sequence || 0),
                  readSequence: s.unread[cv]?.readSequence || 0,
                },
              },
            }
          : s,
      );
    }
  }

  function resumeHistory(cv: string) {
    if ((!socketRef.current?.connected && navigator.onLine === false) || historyRequest.current) {
      return;
    }
    if (openedHistory.current === cv) void synchronize(cv);
    else void loadHistory(cv);
  }

  async function synchronize(cv: string) {
    if (synchronizing.current.has(cv)) return;
    synchronizing.current.add(cv);
    try {
      let after = sequence.current[cv] || 0;
      for (let page = 0; page < 10; page++) {
        const result = await request(`/conversations/${cv}/messages?after=${after}`);
        if (currentRef.current !== cv) return;
        if (result.reset) {
          await loadHistory(cv);
          return;
        }
        for (const event of result.events) applyEvent(event);
        if (observedSequence.current > result.sequence) {
          after = sequence.current[cv] || 0;
          continue;
        }
        if (!result.events.length || result.events.at(-1).sequence >= result.sequence) {
          setCachedView(false);
          return;
        }
        after = result.events.at(-1).sequence;
      }
      await loadHistory(cv);
    } catch (e: unknown) {
      if (currentRef.current !== cv) return;
      const status = httpErrorStatus(e);
      if (status === 403 || status === 404) await loadHistory(cv);
      else scheduleHistoryRetry(cv);
    } finally {
      synchronizing.current.delete(cv);
    }
  }

  // Load cached and/or remote conversation history when active conversation or account changes.
  useEffect(() => {
    let disposed = false;
    const scope = storageScope();
    observedSequence.current = 0;
    historyDetachedRef.current = false;
    setHistoryDetached(false);
    setTyping({});
    setMessages([]);
    setHasMore(false);
    setHistoryBusy(false);
    setRevealMessage(undefined);
    setMessageFinder(undefined);
    setCachedView(false);
    openedHistory.current = '';

    if (conversationId && scope) {
      const id = conversationId;
      changeActivity(scope, data => {
        data.recent = [id, ...data.recent.filter(x => x !== id)].slice(0, 100);
      });
      const position = activity(scope).reading[id];
      try {
        localStorage.setItem(`dorham-last-chat:${scope}`, id);
      } catch {
        /* The cache is optional. */
      }
      if (authReady && routedMessageRef.current?.conversation === id) {
        const target = routedMessageRef.current;
        routedMessageRef.current = null;
        void loadHistory(id, false, target.message);
        return () => {
          clearTimeout(historyRetry.current);
          historyRequest.current?.abort();
          historyRequest.current = null;
        };
      }
      void readLocal<OfflineHistory>(scope, 'history', id).then(async saved => {
        if (disposed || currentRef.current !== id || storageScope() !== scope) return;
        if (openedHistory.current === id) return;
        if (
          position &&
          !saved?.messages.some(m => m.id === position.id) &&
          authReady &&
          (socketRef.current?.connected || navigator.onLine !== false)
        ) {
          await loadHistory(id, false, position.id);
          if (!disposed && openedHistory.current !== id) await loadHistory(id);
          return;
        }
        if (saved) {
          openedHistory.current = id;
          sequence.current[id] = saved.sequence;
          setMessages(saved.messages);
          setHasMore(saved.hasMore);
          setCachedView(true);
          if (position && saved.messages.some(m => m.id === position.id)) {
            setRevealMessage(position);
          } else {
            setHistoryJump(n => n + 1);
          }
          if (authReady && (socketRef.current?.connected || navigator.onLine !== false)) {
            await synchronize(id);
          }
        } else if (authReady && (socketRef.current?.connected || navigator.onLine !== false)) {
          await loadHistory(id);
        }
      });
    }

    return () => {
      disposed = true;
      clearTimeout(historyRetry.current);
      historyRequest.current?.abort();
      historyRequest.current = null;
    };
  }, [conversationId, snapshot?.me.id]);

  // Resume history once auth finishes initializing.
  useEffect(() => {
    if (authReady && conversationId) resumeHistory(conversationId);
  }, [authReady]);

  // Single consolidated online + visibilitychange resume listener (only resumes when visible).
  useEffect(() => {
    if (!authReady || !conversationId) return;
    const resume = () => {
      if (document.visibilityState === 'visible') resumeHistory(conversationId);
    };
    window.addEventListener('online', resume);
    document.addEventListener('visibilitychange', resume);
    return () => {
      window.removeEventListener('online', resume);
      document.removeEventListener('visibilitychange', resume);
    };
  }, [authReady, conversationId]);

  // Persist live non-detached history to offline IndexedDB storage.
  useEffect(() => {
    const scope = storageScope();
    if (
      !scope ||
      !conversationId ||
      openedHistory.current !== conversationId ||
      cachedView ||
      historyDetachedRef.current
    ) {
      return;
    }
    void saveHistory(scope, conversationId, {
      messages,
      hasMore,
      sequence: sequence.current[conversationId] || 0,
    }).catch(() => {});
  }, [messages, hasMore, cachedView, conversationId]);

  return {
    messages,
    setMessages,
    hasMore,
    historyBusy,
    historyJump,
    setHistoryJump,
    historyDetached,
    revealMessage,
    setRevealMessage,
    typing,
    setTyping,
    unreadStartSequence: unreadStart.current.sequence,
    loadHistory,
    visibleRead,
    applyEvent,
    resumeHistory,
    synchronize,
  };
}
