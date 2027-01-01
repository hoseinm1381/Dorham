import { Capacitor } from '@capacitor/core';
import { useRef, useState, type ReactNode } from 'react';
import { Plus, SlidersHorizontal, Reply, X, Send, ShieldCheck } from 'lucide-react';
import type { Channel, PublicUser, ServerMember, VoiceRoom } from '@dorham/contracts';
import { useConversationDraft } from './useConversationDraft';
import { serverUrl, type AndroidShare } from './api';
import { insertEmoji } from './emojis';
import { EmojiPicker } from './EmojiPicker';
import { useFeatures } from './Features';
import { MentionInput } from './MentionInput';
import { FileComposer } from './ExpansionControls';
import { t as tr, currentLanguage } from './i18n';
function IconButton({ title, children, onClick }: { title: string; children: ReactNode; onClick: () => void }) { return <button type="button" title={title} aria-label={title} className="icon-button" onClick={onClick}>{children}</button>; }
type Props = {
  compactWeb: boolean;
  me: PublicUser;
  conversationId: string;
  activeChannel?: Channel;
  activeDM?: { blocked?: boolean; user: PublicUser };
  members: ServerMember[];
  membersServer: string | null;
  serverId: string | null;
  blockedUsers?: PublicUser[];
  channels: Channel[];
  users: PublicUser[];
  room: VoiceRoom | null;
  typing: Record<string, number>;
  sending: boolean;
  ttsSend: boolean;
  setTtsSend: (value: boolean) => void;
  ttsEnabled: boolean;
  setTtsEnabled: (value: boolean) => void;
  error: (error: unknown) => void;
  send: (retry?: boolean) => Promise<void>;
  typingChanged: () => void;
  incomingShare?: AndroidShare;
  clearShare?: (id: string) => void;
};
export function MessageComposer({
  compactWeb,
  me,
  conversationId,
  activeChannel,
  activeDM,
  members,
  membersServer,
  serverId,
  blockedUsers,
  channels,
  users,
  room,
  typing,
  sending,
  ttsSend,
  setTtsSend,
  ttsEnabled,
  setTtsEnabled,
  error,
  send,
  typingChanged,
  incomingShare,
  clearShare,
}: Props) {
  const { draft, setDraft, reply, setReply, editing, setEditing, pendingFiles, setPendingFiles, pendingSend, setPendingSend } = useConversationDraft(me.id, serverUrl() || location.origin, conversationId);
  const composerInput = useRef<HTMLTextAreaElement>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const android = Capacitor.getPlatform() === 'android';
  const [tools, setTools] = useState(false);
  const [attachmentsPending, setAttachmentsPending] = useState(false);
  const [attachmentPickerOpen, setAttachmentPickerOpen] = useState(false);
  const canWrite = !activeDM?.blocked && (!activeChannel || activeChannel.permissions.write) &&
    (!activeChannel?.timeoutUntil || activeChannel.timeoutUntil <= Date.now());
  const canAttach = canWrite && !me.guest && !editing;
  const { shortcodes } = useFeatures();
  const displayDraft = shortcodes.display(draft);
  function saveDraft(text: string) {
    const encoded = shortcodes.encode(text);
    if (encoded.length > 4000) return false;
    setDraft(encoded);
    return true;
  }
  if (activeDM?.user.deleted) {
    return (
      <div className="composer-wrap">
        <p className="member-timeout-notice" role="status">
          {tr('This account was deleted. You can still read the conversation.')}
        </p>
      </div>
    );
  }
  return (
    <div className="composer-wrap" data-tools={compactWeb && tools}>
      {activeChannel?.timeoutUntil && activeChannel.timeoutUntil > Date.now() ? (
        <p className="member-timeout-notice" role="status">
          {tr('You are timed out until {time}. You can still read messages.', {
            time: new Date(activeChannel.timeoutUntil).toLocaleString(currentLanguage()),
          })}
        </p>
      ) : null}
      {(reply || editing) && (
        <div className="composer-context">
          <Reply size={14} />
          {editing
            ? tr("Editing your message")
            : tr('Replying to {name}', { name: reply?.author.displayName || tr('Earlier message') })}
          <IconButton
            title={tr("Cancel reply or edit")}
            onClick={() => {
              if (editing) setEditing(null);
              else setReply(null);
            }}
          >
            <X />
          </IconButton>
        </div>
      )}
      {pendingSend && (
        <div className="pending-send" role="status" data-testid="pending-send">
          <span>
            {tr(pendingSend.status === 'sending' ? 'Sending…' : 'Message delivery failed. Retry explicitly.')}
          </span>
          {pendingSend.status === 'failed' && (
            <>
              <button
                type="button"
                disabled={sending || Date.now() - pendingSend.createdAt >= 86400000}
                onClick={() => { void send(true); }}
              >
                {tr('Retry message')}
              </button>
              <button type="button" onClick={() => setPendingSend(null)}>
                {tr('Dismiss')}
              </button>
            </>
          )}
        </div>
      )}
      {canAttach && (
        <FileComposer
          key={conversationId}
          conversationId={conversationId!}
          files={pendingFiles}
          change={setPendingFiles}
          error={error}
          fileInput={fileInput}
          setPending={setAttachmentsPending}
          sending={sending}
          incomingShare={incomingShare}
          clearShare={clearShare}
          appendText={text => saveDraft([displayDraft, text].filter(Boolean).join('\n'))}
          androidPicker={
            android
              ? {
                  open: attachmentPickerOpen,
                  close: () => setAttachmentPickerOpen(false),
                  setPending: setAttachmentsPending,
                }
              : undefined
          }
        />
      )}
      {activeChannel && (
        <div className="tts-controls">
          <label title={tr('Use /tts or this checkbox to read your message to your voice channel.')}>
            <input
              type="checkbox"
              aria-label={tr('Send as TTS')}
              checked={ttsSend}
              disabled={Boolean(editing)}
              onChange={e => setTtsSend(e.target.checked)}
            />
            TTS
          </label>
          {(ttsSend || /^\/tts(?:\s|$)/i.test(draft.trim())) && (
            <small>
              {room
                ? tr('Speaks in {channel}', {
                    channel: channels.find(c => c.id === room.channelId)?.name || tr('Voice channel'),
                  })
                : tr('Outside voice: text only')}
            </small>
          )}
          {room && (
            <button type="button" aria-pressed={!ttsEnabled} onClick={() => setTtsEnabled(!ttsEnabled)}>
              {tr(ttsEnabled ? 'Mute TTS' : 'Unmute TTS')}
            </button>
          )}
        </div>
      )}
      <form
        className="composer"
        onSubmit={e => {
          e.preventDefault();
          if (canWrite && !attachmentsPending) void send();
        }}
      >
        <button
          type="button"
          className="composer-attach"
          aria-label={tr('Attach file')}
          aria-haspopup={android ? 'dialog' : undefined}
          aria-expanded={android ? canAttach && attachmentPickerOpen : undefined}
          disabled={!canAttach || pendingFiles.length >= 4 || sending || attachmentsPending}
          onClick={() => {
            if (android) setAttachmentPickerOpen(true);
            else fileInput.current?.click();
          }}
        >
          <Plus size={21} />
        </button>
        {compactWeb && (activeChannel || canAttach) && (
          <button type="button" className="phone-tools" aria-label={tr('Message tools')}
            aria-expanded={tools} data-tts={Boolean(activeChannel && ttsSend)} onClick={() => setTools(value => !value)}>
            <SlidersHorizontal size={18} />
          </button>
        )}
        <MentionInput
          key={`mention:${conversationId}`}
          inputRef={composerInput}
          value={displayDraft}
          members={
            activeChannel && membersServer === serverId
              ? members.map(m => m.user).filter(u => !blockedUsers?.some(b => b.id === u.id))
              : []
          }
          disabled={!canWrite}
          placeholder={tr('Message {name}', {
            name: activeDM ? activeDM.user.displayName : `#${activeChannel?.name || ''}`,
          })}
          change={text => {
            if (saveDraft(text)) typingChanged();
          }}
          send={() => {
            if (canWrite && !attachmentsPending) void send();
          }}
        />
        <EmojiPicker
          key={`emoji:${conversationId}`}
          serverId={activeChannel?.serverId}
          disabled={!canWrite}
          pick={emoji => {
            const input = composerInput.current;
            if (!input) return false;
            const next = insertEmoji(
              displayDraft,
              emoji.id,
              input.selectionStart,
              input.selectionEnd,
              shortcodes.code(emoji.id),
            );
            if (!next || !saveDraft(next.text)) return false;
            requestAnimationFrame(() => {
              input.focus();
              input.setSelectionRange(next.cursor, next.cursor);
            });
            return true;
          }}
        />
        <button
          className="send-button"
          aria-label={tr("Send message")}
          disabled={!canWrite || (!draft.trim() && !pendingFiles.length) || sending || attachmentsPending}
        >
          <Send size={18} />
        </button>
      </form>
      <div className="composer-footer">
        <span>
          {Object.keys(typing).length ? (
            tr('{names} is typing…', {
              names: Object.keys(typing)
                .map(id => users.find(u => u.id === id)?.displayName || tr("Someone"))
                .join(', '),
            })
          ) : (
            <>
              <strong>{tr("Enter")}</strong> {tr("to send ·")}{' '}
              <strong>{tr("Shift + Enter")}</strong> {tr("for a new line")}
            </>
          )}
        </span>
        <span>
          {draft.length > 3500 ? (
            `${draft.length}/4000`
          ) : (
            <>
              <ShieldCheck size={12} /> {tr("Your conversation, your space")}
            </>
          )}
        </span>
      </div>
    </div>
  );
}
