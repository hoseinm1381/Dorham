import { describe, expect, it, vi } from 'vitest';
import { parseSpeechDraft, sendConversationMessage } from '../apps/web/src/message-sender';
import type { Snapshot } from '../apps/web/src/app-types';

function makeSnapshot(): Snapshot {
  return {
    me: { id: 'u-1', username: 'alice', displayName: 'Alice', bio: '', avatar: null, status: 'online' },
    servers: [],
    channels: [],
    dms: [
      {
        id: 'dm-deleted',
        user: { id: 'u-2', username: '', displayName: 'Deleted', bio: '', avatar: null, status: 'offline', deleted: true },
      },
    ],
    users: [],
    unread: {},
    mediaTransport: 'livekit',
  };
}

describe('message-sender', () => {
  it('parses /tts slash commands only when speech commands are allowed', () => {
    expect(parseSpeechDraft('  /tts hello world  ', true)).toEqual({
      content: 'hello world',
      speechCommand: true,
    });
    expect(parseSpeechDraft('/TTS   سلام', true)).toEqual({
      content: 'سلام',
      speechCommand: true,
    });
    expect(parseSpeechDraft('/tts hello', false)).toEqual({
      content: '/tts hello',
      speechCommand: false,
    });
    expect(parseSpeechDraft('normal text', true)).toEqual({
      content: 'normal text',
      speechCommand: false,
    });
  });

  it('skips sending to deleted DM recipients and ignores empty drafts', async () => {
    const onError = vi.fn();
    const outboxAdd = vi.fn();
    const snapshot = makeSnapshot();

    await sendConversationMessage({
      conversationId: 'dm-deleted',
      snapshot,
      snapshotRef: { current: snapshot },
      activeChannel: undefined,
      room: null,
      senderEpoch: undefined,
      ttsSend: false,
      retry: false,
      draftActions: {
        read: () => ({ text: 'hello', reply: null, editing: null, files: [], pending: null, updatedAt: 0 }),
        setDraft: vi.fn(),
        setReply: vi.fn(),
        setEditing: vi.fn(),
        setPendingFiles: vi.fn(),
        setPendingSend: vi.fn(),
      },
      outbox: { add: outboxAdd },
      socket: null,
      currentConversation: () => 'dm-deleted',
      onSendingChange: vi.fn(),
      onApplyEvent: vi.fn(),
      onHistoryJump: vi.fn(),
      onError,
    });

    expect(outboxAdd).not.toHaveBeenCalled();
    expect(onError).not.toHaveBeenCalled();
  });

  it('rejects expired retries older than 24 hours without dispatching', async () => {
    const onError = vi.fn();
    const outboxAdd = vi.fn();
    const snapshot = makeSnapshot();

    await sendConversationMessage({
      conversationId: 'cv-1',
      snapshot,
      snapshotRef: { current: snapshot },
      activeChannel: undefined,
      room: null,
      senderEpoch: undefined,
      ttsSend: false,
      retry: true,
      draftActions: {
        read: () => ({
          text: 'stale message',
          reply: null,
          editing: null,
          files: [],
          updatedAt: 0,
          pending: {
            requestId: 'req-old',
            content: 'stale message',
            tts: false,
            replyTo: null,
            attachmentIds: [],
            createdAt: Date.now() - 86400001,
            status: 'failed',
          },
        }),
        setDraft: vi.fn(),
        setReply: vi.fn(),
        setEditing: vi.fn(),
        setPendingFiles: vi.fn(),
        setPendingSend: vi.fn(),
      },
      outbox: { add: outboxAdd },
      socket: null,
      currentConversation: () => 'cv-1',
      onSendingChange: vi.fn(),
      onApplyEvent: vi.fn(),
      onHistoryJump: vi.fn(),
      onError,
    });

    expect(outboxAdd).not.toHaveBeenCalled();
    expect(onError).toHaveBeenCalledOnce();
    expect((onError.mock.calls[0][0] as Error).message).toContain('Retry expired');
  });
});
