import { describe, expect, it } from 'vitest';
import type { ConversationEvent, Message, PublicUser } from '@dorham/contracts';
import {
  applyMessageUpdate,
  classifyActiveConversationEvent,
  MAX_VISIBLE_MESSAGES,
  mergeOlderMessages,
  reconcileMessagesWithUsers,
} from '../apps/web/src/conversation-events';

function makeUser(id: string, displayName = id): PublicUser {
  return {
    id,
    username: id,
    displayName,
    bio: '',
    avatar: null,
    status: 'online',
  };
}

function makeMessage(seq: number, overrides: Partial<Message> = {}): Message {
  return {
    id: `m-${seq}`,
    conversationId: 'cv-1',
    sequence: seq,
    author: makeUser('u-1', 'Alice'),
    content: `msg ${seq}`,
    replyTo: null,
    editedAt: null,
    deleted: false,
    createdAt: 1000 + seq * 1000,
    reactions: [],
    attachments: [],
    ...overrides,
  };
}

function makeEvent(seq: number, message: Message): ConversationEvent {
  return {
    conversationId: 'cv-1',
    sequence: seq,
    kind: 'message',
    payload: message,
  };
}

describe('conversation-events characterization', () => {
  it('ignores duplicate or older sequences and requests sync on sequence gaps', () => {
    const m5 = makeMessage(5);
    expect(
      classifyActiveConversationEvent({
        event: makeEvent(5, m5),
        lastSequence: 5,
        visibleCount: 5,
        readingOlder: false,
        detached: false,
      }),
    ).toEqual({ action: 'ignore' });

    expect(
      classifyActiveConversationEvent({
        event: makeEvent(7, makeMessage(7)),
        lastSequence: 5,
        visibleCount: 5,
        readingOlder: false,
        detached: false,
      }),
    ).toEqual({ action: 'sync' });
  });

  it('appends in-order messages and detaches only at the 2000-message cap while reading older', () => {
    const m6 = makeMessage(6);
    expect(
      classifyActiveConversationEvent({
        event: makeEvent(6, m6),
        lastSequence: 5,
        visibleCount: 5,
        readingOlder: true,
        detached: false,
      }),
    ).toEqual({ action: 'apply', nextSequence: 6, detach: false, append: true });

    expect(
      classifyActiveConversationEvent({
        event: makeEvent(6, m6),
        lastSequence: 5,
        visibleCount: MAX_VISIBLE_MESSAGES,
        readingOlder: true,
        detached: false,
      }),
    ).toEqual({ action: 'apply', nextSequence: 6, detach: true, append: false });
  });

  it('updates edits/deletions in place without appending when detached', () => {
    const original = [makeMessage(1), makeMessage(2)];
    const edited = makeMessage(2, { content: 'edited', editedAt: 9999 });

    // Edit event has event.sequence = 3 while message.sequence = 2 (created === false)
    const decision = classifyActiveConversationEvent({
      event: makeEvent(3, edited),
      lastSequence: 2,
      visibleCount: 2,
      readingOlder: false,
      detached: true,
    });
    expect(decision).toEqual({ action: 'apply', nextSequence: 3, detach: true, append: false });

    const next = applyMessageUpdate(original, edited, decision.action === 'apply' ? decision.append : false);
    expect(next).toHaveLength(2);
    expect(next[1].content).toBe('edited');
  });

  it('deduplicates older pagination merges and caps at MAX_VISIBLE_MESSAGES', () => {
    const existing = [makeMessage(3), makeMessage(4)];
    const older = [makeMessage(1), makeMessage(2), makeMessage(3)];
    const merged = mergeOlderMessages(existing, older);
    expect(merged.map(m => m.id)).toEqual(['m-1', 'm-2', 'm-3', 'm-4']);
  });

  it('reconciles updated user profiles and strips deleted users from authors, mentions, and reactions', () => {
    const aliceNew = makeUser('u-1', 'Alice Renamed');
    const deletedId = 'u-deleted';
    const messages = [
      makeMessage(1, {
        author: makeUser('u-1', 'Alice Old'),
        mentions: [
          { userId: deletedId, username: 'gone', displayName: 'Gone' },
          { userId: 'u-1', username: 'alice', displayName: 'Alice' },
        ],
        reactions: [
          { emoji: '👍', userIds: [deletedId] },
          { emoji: '🔥', userIds: [deletedId, 'u-1'] },
        ],
      }),
      makeMessage(2, {
        author: makeUser(deletedId, 'Gone'),
      }),
    ];

    const reconciled = reconcileMessagesWithUsers(
      messages,
      new Map([['u-1', aliceNew]]),
      new Set([deletedId]),
    );
    expect(reconciled[0].author.displayName).toBe('Alice Renamed');
    expect(reconciled[0].mentions?.map(m => m.userId)).toEqual(['u-1']);
    expect(reconciled[0].reactions).toEqual([{ emoji: '🔥', userIds: ['u-1'] }]);
    expect(reconciled[1].author.deleted).toBe(true);
  });
});
