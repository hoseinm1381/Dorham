import { afterEach, expect, it, vi } from 'vitest';
import type { ConversationEvent, Message } from '@dorham/contracts';
import { useConversationHistory } from '../apps/web/src/useConversationHistory';
import { activateStorage, cachedHistory, detachStorage, updateOutbox } from '../apps/web/src/offline-storage';
import { sendConversationMessage } from '../apps/web/src/message-sender';
import { inboxVisible } from '../apps/web/src/inbox-match';

const { request, ack, state } = vi.hoisted(() => ({ request: vi.fn(), ack: vi.fn(), state: [] as unknown[] }));
vi.mock('../apps/web/src/api', () => ({ request }));
vi.mock('../packages/media/src/signaling', () => ({ ack }));
vi.mock('../apps/web/src/i18n', () => ({ translatedError: String }));
vi.mock('../apps/web/src/notifications', () => ({ playCue: vi.fn() }));
vi.mock('../apps/web/src/useConversationDraft', () => ({ draftStore: () => ({ flush: vi.fn() }) }));
// Exercise the real history callbacks with controlled HTTP ordering, without DOM listeners.
vi.mock('react', async importOriginal => ({
  ...await importOriginal<typeof import('react')>(),
  useRef: (current: unknown) => ({ current }),
  useEffect: () => {},
  useState: (initial: unknown) => {
    const i = state.push(initial) - 1;
    return [initial, (value: unknown) => { state[i] = typeof value === 'function' ? value(state[i]) : value; }];
  },
}));

afterEach(() => {
  state.length = 0;
  detachStorage();
  vi.resetAllMocks();
  vi.unstubAllGlobals();
});

function message(sequence: number): Message {
  return { id: String(sequence), conversationId: 'cv', sequence, author: { id: 'me' },
    content: 'hello', deleted: false, createdAt: 100, reactions: [] } as unknown as Message;
}
function event(sequence: number, payload = message(sequence)): ConversationEvent {
  return { conversationId: 'cv', sequence, kind: 'message', payload };
}
async function opened() {
  const history = useConversationHistory({
    conversationId: 'cv', snapshotRef: { current: { unread: {}, dms: [] } },
    scrollRef: { current: null }, setSnapshot: vi.fn(), setCachedView: vi.fn(),
  } as unknown as Parameters<typeof useConversationHistory>[0]);
  request.mockResolvedValueOnce({ messages: [message(1)], sequence: 1 });
  await history.loadHistory('cv');
  return history;
}

it('fetches a missing live event received while reconnect sync was in flight', async () => {
  const history = await opened();
  request.mockResolvedValueOnce({ sequence: 2, events: [event(2)] })
    .mockResolvedValueOnce({ sequence: 3, events: [event(3)] });
  const pending = history.synchronize('cv');
  history.applyEvent(event(3));
  await pending;
  expect(request).toHaveBeenLastCalledWith('/conversations/cv/messages?after=2');
  expect(state[0]).toEqual([message(1), message(2), message(3)]);
});

it('never displays the stale HTTP copy of a message deleted during jump to latest', async () => {
  const history = await opened();
  const deleted = { ...message(1), deleted: true, content: '' };
  request.mockResolvedValueOnce({ messages: [message(1)], sequence: 1 })
    .mockImplementationOnce(async () => {
      expect(state[0]).toEqual([deleted]);
      return { messages: [deleted], sequence: 2 };
    });
  const pending = history.loadHistory('cv');
  history.applyEvent(event(2, deleted));
  await pending;
  expect(request).toHaveBeenCalledTimes(3);
  expect(state[0]).toEqual([deleted]);
});

it('retries opening a failed database and sends online with the original idempotency key', async () => {
  const open = vi.fn(() => { throw new Error('Storage disabled'); });
  vi.stubGlobal('indexedDB', { open });
  const scope = activateStorage('home', 'me');
  const snapshot = { me: { id: 'me' }, dms: [] };
  const add = vi.fn((row: unknown) => updateOutbox(scope, rows => [...rows, row]).then(() => {}));
  const onApplyEvent = vi.fn(), onError = vi.fn();
  ack.mockResolvedValue(event(1));
  for (let i = 0; i < 2; i++) {
    await sendConversationMessage({
      conversationId: 'cv', snapshot, snapshotRef: { current: snapshot }, socket: { connected: true },
      draftActions: { read: () => ({ text: 'hello', files: [] }), setPendingSend: vi.fn(),
        setDraft: vi.fn(), setReply: vi.fn(), setPendingFiles: vi.fn() },
      outbox: { add }, currentConversation: () => 'cv', onError, onApplyEvent,
      onHistoryJump: vi.fn(), onSendingChange: vi.fn(),
    } as unknown as Parameters<typeof sendConversationMessage>[0]);
  }
  expect(open).toHaveBeenCalledTimes(2);
  expect(onError).not.toHaveBeenCalled();
  expect(onApplyEvent).toHaveBeenCalledTimes(2);
  expect(ack.mock.calls.filter(call => call[1] === 'message:send').map(call => call[2].requestId))
    .toEqual(add.mock.calls.map(([row]) => (row as {requestId: string}).requestId));
});

it('exposes older pages when the cache drops the first 21 messages', () => {
  const messages = Array.from({ length: 121 }, (_, i) => message(i + 1));
  const saved = cachedHistory({ messages, sequence: 121, hasMore: false });
  expect(saved.messages[0].sequence).toBe(22);
  expect(saved.hasMore).toBe(true);
  expect(cachedHistory({ messages: [message(1)], sequence: 1, hasMore: false }).hasMore).toBe(false);
});

it('allows explicit unread markers without filling the mentions feed with ordinary messages', () => {
  const own = message(1), other = { ...own, author: { ...own.author, id: 'someone' } };
  for (const row of [own, other]) {
    expect(inboxVisible(row, false, 'me', 'Unread', 2, '1')).toBe(true);
    expect(inboxVisible(row, false, 'me', 'Unread', 0, '')).toBe(false);
    expect(inboxVisible(row, false, 'me', 'Mentions', 2, '1')).toBe(false);
  }
});
