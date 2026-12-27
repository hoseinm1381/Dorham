import type { ConversationEvent, Message, PublicUser } from '@dorham/contracts';
import { deletedAuthor } from './app-types';

export const MAX_VISIBLE_MESSAGES = 2000;

export type EventApplication =
  | { action: 'ignore' }
  | { action: 'sync' }
  | {
      action: 'apply';
      nextSequence: number;
      detach: boolean;
      append: boolean;
    };

/**
 * Pure decision logic for incoming real-time conversation events on the active
 * conversation. Preserves exact sequence ordering, gap-triggered resync, and
 * detached-history protection when reading older messages at the 2000 cap.
 */
export function classifyActiveConversationEvent(params: {
  event: ConversationEvent;
  lastSequence: number;
  visibleCount: number;
  readingOlder: boolean;
  detached: boolean;
}): EventApplication {
  const { event, lastSequence, visibleCount, readingOlder, detached } = params;
  if (event.sequence <= lastSequence) return { action: 'ignore' };
  if (event.sequence > lastSequence + 1) return { action: 'sync' };

  const message = event.payload as Message;
  const created = event.kind === 'message' && message.sequence === event.sequence && !message.deleted;
  const detach = detached || (created && visibleCount >= MAX_VISIBLE_MESSAGES && readingOlder);
  const append = created && !detach;

  return {
    action: 'apply',
    nextSequence: event.sequence,
    detach,
    append,
  };
}

export function applyMessageUpdate(
  previous: Message[],
  incoming: Message,
  append: boolean,
): Message[] {
  if (previous.some(old => old.id === incoming.id)) {
    return previous.map(old => (old.id === incoming.id ? incoming : old));
  }
  if (!append) return previous;
  const next = [...previous, incoming];
  return next.length > MAX_VISIBLE_MESSAGES ? next.slice(-MAX_VISIBLE_MESSAGES) : next;
}

export function mergeOlderMessages(previous: Message[], older: Message[]): Message[] {
  const olderIds = new Set(older.map(m => m.id));
  const combined = [...older, ...previous.filter(m => !olderIds.has(m.id))];
  return combined.length > MAX_VISIBLE_MESSAGES
    ? combined.slice(0, MAX_VISIBLE_MESSAGES)
    : combined;
}

export function reconcileMessagesWithUsers(
  messages: Message[],
  users: Map<string, PublicUser>,
  deletedUserIds: Set<string>,
): Message[] {
  return messages.map(m => {
    const author = deletedUserIds.has(m.author.id)
      ? deletedAuthor(m.author.id)
      : users.get(m.author.id) || m.author;
    const mentions = m.mentions?.some(mention => deletedUserIds.has(mention.userId))
      ? m.mentions.filter(mention => !deletedUserIds.has(mention.userId))
      : m.mentions;
    const reactions = m.reactions.some(reaction =>
      reaction.userIds.some(id => deletedUserIds.has(id)),
    )
      ? m.reactions
          .map(reaction => ({
            ...reaction,
            userIds: reaction.userIds.filter(id => !deletedUserIds.has(id)),
          }))
          .filter(reaction => reaction.userIds.length > 0)
      : m.reactions;
    return { ...m, author, mentions, reactions };
  });
}
