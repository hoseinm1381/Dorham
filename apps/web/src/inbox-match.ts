import type { Message } from '@dorham/contracts';

export function inboxMatch(message: Pick<Message, 'mentions'>, direct: boolean, me: string, filter: string) {
  if (direct) return filter === 'Unread' || filter === 'Direct messages';
  return (filter === 'Unread' || filter === 'Mentions') && !!message.mentions?.some(user => user.userId === me);
}
