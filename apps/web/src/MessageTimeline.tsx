import type { ReactNode, RefObject } from 'react';
import { Hash, Mail, MessageCircle, Pencil, Pin, Reply, Trash2 } from 'lucide-react';
import type { Channel, ConversationEvent, Message, PublicUser } from '@dorham/contracts';
import { reactionEmojiId, reactionValue } from '../../../packages/contracts/src/emoji-reactions';
import { changeActivity } from './activity';
import { request, serverUrl } from './api';
import { IconButton } from './AppPrimitives';
import { messageLink } from './app-types';
import { CopyMessageButton } from './CopyMessageButton';
import { EmojiGlyph, EmojiPicker } from './EmojiPicker';
import { MessageAttachments } from './ExpansionControls';
import { formatMessageTime, t as tr } from './i18n';
import { MessageContent } from './MessageContent';
import { MessageHistory } from './MessageHistory';
import { Avatar } from './UserAvatar';
import { MAX_VISIBLE_MESSAGES } from './conversation-events';

export function MessageTimeline({
  conversationId,
  conversationServer,
  userId,
  activeChannel,
  activeDM,
  authReady,
  cachedView,
  messages,
  authors,
  hasMore,
  historyBusy,
  historyDetached,
  historyJump,
  revealMessage,
  unreadStartSequence,
  isUnread,
  scrollRef,
  bottomRef,
  onLoadHistory,
  onVisibleRead,
  onOpenMessage,
  onSelectProfile,
  onFlagMessage,
  onToast,
  onError,
  onRun,
  onApplyEvent,
  onReply,
  onEdit,
  onEnterInvitedServer,
  onNavigateChannel,
  pingFor,
  bindModeration,
}: {
  conversationId: string;
  conversationServer: string;
  userId: string;
  activeChannel: Channel | undefined;
  activeDM: { id: string; user: PublicUser; blocked?: boolean } | undefined;
  authReady: boolean;
  cachedView: boolean;
  messages: Message[];
  authors: Map<string, PublicUser>;
  hasMore: boolean;
  historyBusy: boolean;
  historyDetached: boolean;
  historyJump: number;
  revealMessage: { id: string; offset?: number } | undefined;
  unreadStartSequence: number;
  isUnread: boolean;
  scrollRef: RefObject<HTMLDivElement | null>;
  bottomRef: RefObject<HTMLDivElement | null>;
  onLoadHistory: (cv: string, older?: boolean) => Promise<void>;
  onVisibleRead: (seq: number) => void;
  onOpenMessage: (conversation: string, id: string) => void;
  onSelectProfile: (user: PublicUser) => void;
  onFlagMessage: (conversationId: string, messageId: string) => void;
  onToast: (message: string) => void;
  onError: (e: unknown) => void;
  onRun: (fn: () => Promise<unknown>) => Promise<void>;
  onApplyEvent: (event: ConversationEvent) => void;
  onReply: (message: Message) => void;
  onEdit: (message: Message) => void;
  onEnterInvitedServer: (result: { id: string; channelId?: string | null }, enterVoice?: boolean) => Promise<void>;
  onNavigateChannel: (target: { serverId: string; channelId: string }) => Promise<void>;
  pingFor: (user: PublicUser) => ReactNode;
  bindModeration: (user: PublicUser) => Record<string, unknown>;
}) {
  return (
    <div className="message-scroll" ref={scrollRef}>
      {(!authReady || cachedView) && (
        <p className="preview-status" role="status">
          {tr('Showing messages saved on this device')}
        </p>
      )}
      {(hasMore || (!historyDetached && messages.length === MAX_VISIBLE_MESSAGES)) && (
        <button
          className="load-more"
          disabled={historyBusy}
          onClick={() => {
            void onLoadHistory(conversationId, true);
          }}
        >
          {tr('Load earlier messages')}
        </button>
      )}
      <div className="conversation-start">
        <span>{activeDM ? <MessageCircle size={32} /> : <Hash size={32} />}</span>
        <h1>
          {activeDM
            ? tr('Say hello to {name}', { name: activeDM.user.displayName })
            : tr('Welcome to #{name}', { name: activeChannel?.name || '' })}
        </h1>
        <p>
          {activeDM
            ? tr('This is the beginning of your direct conversation.')
            : tr('This is where your conversation begins. Make yourself at home.')}
        </p>
        <div>
          <i />
          <span>{tr('THE START OF SOMETHING GOOD')}</span>
          <i />
        </div>
      </div>

      <MessageHistory
        key={conversationId}
        remember={position =>
          changeActivity(JSON.stringify([serverUrl() || location.origin, userId]), data => {
            if (position) data.reading[conversationId] = position;
            else delete data.reading[conversationId];
          })
        }
        messages={messages}
        scroll={scrollRef}
        jump={historyJump}
        reveal={revealMessage}
        visible={onVisibleRead}
        renderMessage={(storedMessage, index) => {
          const message = {
            ...storedMessage,
            author: authors.get(storedMessage.author.id) || storedMessage.author,
          };
          const previous = index > 0 ? messages[index - 1] : undefined;
          const grouped =
            Boolean(previous) &&
            previous!.author.id === message.author.id &&
            message.createdAt - previous!.createdAt < 300000 &&
            !message.replyTo;
          const showUnreadDivider =
            !message.deleted &&
            message.sequence > unreadStartSequence &&
            (!previous || previous.sequence <= unreadStartSequence);
          const authorBindings = !message.author.deleted ? bindModeration(message.author) : {};
          const mentionedMe = message.mentions?.some(m => m.userId === userId);
          const canPin = Boolean(activeChannel?.permissions.moderate || (activeDM && !activeDM.blocked));

          return (
            <>
              {showUnreadDivider && <div className="unread-divider">{tr('New messages')}</div>}
              <article
                className={`message ${grouped ? 'grouped' : ''} ${message.deleted ? 'deleted' : ''} ${mentionedMe ? 'mentioned' : ''}`}
                data-testid="message"
                key={message.id}
              >
                {!grouped ? (
                  <button
                    {...authorBindings}
                    className="message-avatar"
                    disabled={message.author.deleted}
                    onClick={() => onSelectProfile(message.author)}
                  >
                    <Avatar user={message.author} />
                  </button>
                ) : (
                  <span className="mini-time">{formatMessageTime(message.createdAt, true)}</span>
                )}

                <div className="message-body">
                  {message.replyTo && (
                    <button
                      type="button"
                      className="reply-preview"
                      title={tr('Jump to replied message')}
                      onClick={() => onOpenMessage(message.conversationId, message.replyTo!)}
                    >
                      <Reply size={13} />
                      <span>
                        {messages.find(m => m.id === message.replyTo)?.content.slice(0, 90) ||
                          tr('Earlier message')}
                      </span>
                    </button>
                  )}

                  {!grouped && (
                    <div className="message-byline">
                      <button
                        {...authorBindings}
                        disabled={message.author.deleted}
                        onClick={() => onSelectProfile(message.author)}
                      >
                        <bdi>{message.author.displayName}</bdi>
                      </button>
                      {pingFor(message.author)}
                      <time dateTime={new Date(message.createdAt).toISOString()}>
                        {formatMessageTime(message.createdAt)}
                      </time>
                    </div>
                  )}

                  <p dir="auto" className={message.content.length > 1000 ? 'long-message' : undefined}>
                    {message.deleted ? (
                      tr('Message deleted')
                    ) : (
                      <MessageContent
                        messageId={message.id}
                        content={message.content}
                        mentions={message.mentions}
                        me={userId || undefined}
                        origin={serverUrl() || location.origin}
                        openInvite={target => onEnterInvitedServer(target, true)}
                        navigate={target => {
                          void onRun(() => onNavigateChannel(target));
                        }}
                      />
                    )}
                    {message.editedAt && !message.deleted && <small> {tr('(edited)')}</small>}
                  </p>

                  {!message.deleted && (
                    <MessageAttachments
                      files={message.attachments}
                      conversation={message.conversationId}
                      error={onError}
                    />
                  )}

                  {message.reactions.length > 0 && (
                    <div className="reactions">
                      {message.reactions.map(r => (
                        <button
                          key={r.emoji}
                          aria-pressed={r.userIds.includes(userId)}
                          disabled={activeDM?.user.deleted}
                          className={r.userIds.includes(userId) ? 'selected' : ''}
                          onClick={() => {
                            void onRun(() =>
                              request(
                                `/messages/${message.id}`,
                                { emoji: r.emoji, removeReaction: r.userIds.includes(userId) },
                                'PATCH',
                              ),
                            );
                          }}
                        >
                          <EmojiGlyph value={r.emoji} />
                          <span>{r.userIds.length}</span>
                        </button>
                      ))}
                    </div>
                  )}

                  {!message.deleted && message.content && (
                    <CopyMessageButton text={message.content} touch error={onError} />
                  )}
                </div>

                {!message.deleted && !activeDM?.user.deleted && (
                  <div className="message-actions">
                    <IconButton
                      title={tr('Mark unread')}
                      onClick={() => {
                        onFlagMessage(message.conversationId, message.id);
                        onToast(tr('Marked unread in Inbox'));
                      }}
                    >
                      <Mail size={15} />
                    </IconButton>
                    <CopyMessageButton text={messageLink(message)} link error={onError} />
                    {canPin && (
                      <IconButton
                        title={tr('Pin message')}
                        onClick={() => {
                          void onRun(async () => {
                            await request(
                              `/conversations/${message.conversationId}/pins/${message.id}`,
                              { pinned: true },
                              'PATCH',
                            );
                            onToast(tr('Message pinned'));
                          });
                        }}
                      >
                        <Pin size={15} />
                      </IconButton>
                    )}
                    {message.content && <CopyMessageButton text={message.content} error={onError} />}
                    <EmojiPicker
                      reaction
                      serverId={conversationServer}
                      disabled={false}
                      selected={message.reactions
                        .filter(r => r.userIds.includes(userId))
                        .map(
                          r =>
                            reactionEmojiId(r.emoji) ||
                            (r.emoji.startsWith(':dx-') ? r.emoji.slice(1, -1) : ''),
                        )}
                      pick={async emoji => {
                        try {
                          const value = emoji.id.startsWith('dx-')
                            ? `:${emoji.id}:`
                            : reactionValue(emoji.id);
                          const changed = await request(
                            `/messages/${message.id}`,
                            {
                              emoji: value,
                              removeReaction: message.reactions.some(
                                r => r.emoji === value && r.userIds.includes(userId),
                              ),
                            },
                            'PATCH',
                          );
                          onApplyEvent(changed);
                          return true;
                        } catch (e) {
                          onError(e);
                          return false;
                        }
                      }}
                    />
                    <IconButton title={tr('Reply to message')} onClick={() => onReply(message)}>
                      <Reply />
                    </IconButton>
                    {message.author.id === userId && (
                      <IconButton title={tr('Edit message')} onClick={() => onEdit(message)}>
                        <Pencil />
                      </IconButton>
                    )}
                    {(message.author.id === userId || activeChannel?.permissions.moderate) && (
                      <IconButton
                        title={tr('Delete message')}
                        danger
                        onClick={() => {
                          void onRun(() =>
                            request(`/messages/${message.id}`, { delete: true }, 'PATCH'),
                          );
                        }}
                      >
                        <Trash2 />
                      </IconButton>
                    )}
                  </div>
                )}
              </article>
            </>
          );
        }}
      />

      {(historyDetached || isUnread) && (
        <button
          className="jump-latest"
          onClick={() => {
            void onLoadHistory(conversationId);
          }}
        >
          {tr('New messages · Jump to latest')}
        </button>
      )}
      <div ref={bottomRef} />
    </div>
  );
}
