import type { Message } from '@dorham/contracts';

export function inboxMatch(message: Pick<Message, 'mentions'>, direct: boolean, me: string, filter: string) {
  if (direct) return filter === 'Unread' || filter === 'Direct messages';
  return (filter === 'Unread' || filter === 'Mentions') && !!message.mentions?.some(user => user.userId === me);
}

export function inboxVisible(message: Pick<Message, 'id' | 'mentions' | 'author' | 'sequence'>,
  direct: boolean, me: string, filter: string, read: number, marked: string) {
  if (message.id === marked && filter === 'Unread') return true;
  return message.author.id !== me && (message.id === marked || message.sequence > read) &&
    inboxMatch(message, direct, me, filter);
}
