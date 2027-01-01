import type { Channel, ConversationEvent, VoiceRoom } from '@dorham/contracts';
import type { Socket } from 'socket.io-client';
import { ack } from '../../../packages/media/src/signaling';
import { request } from './api';
import type { Snapshot } from './app-types';
import { translatedError } from './i18n';
import { confirmMessageDelivery } from './message-delivery';
import { playCue } from './notifications';
import { OutboxStorageError, storageScope } from './offline-storage';
import { draftStore, type useConversationDraftActions } from './useConversationDraft';

type DraftActions = ReturnType<typeof useConversationDraftActions>;

export type OutboxAdder = {
  add: (entry: {
    conversationId: string;
    requestId: string;
    content: string;
    tts: boolean;
    speech?: { channelId: string; epoch: string; sentAt: number };
    replyTo: string | null;
    attachmentIds: string[];
    createdAt: number;
  }) => Promise<void>;
};

export function parseSpeechDraft(
  rawDraft: string,
  allowSpeechCommand: boolean,
): { content: string; speechCommand: boolean } {
  const trimmed = rawDraft.trim();
  const speechCommand = Boolean(allowSpeechCommand && /^\/tts(?:\s|$)/i.test(trimmed));
  const content = speechCommand ? trimmed.slice(4).trim() : trimmed;
  return { content, speechCommand };
}

export async function sendConversationMessage({
  conversationId,
  snapshot,
  snapshotRef,
  activeChannel,
  room,
  senderEpoch,
  ttsSend,
  retry,
  draftActions,
  outbox,
  socket,
  currentConversation,
  onSendingChange,
  onApplyEvent,
  onHistoryJump,
  onError,
}: {
  conversationId: string;
  snapshot: Snapshot;
  snapshotRef: { current: Snapshot | null };
  activeChannel: Channel | undefined;
  room: VoiceRoom | null;
  senderEpoch: string | undefined;
  ttsSend: boolean;
  retry: boolean;
  draftActions: DraftActions;
  outbox: OutboxAdder;
  socket: Socket | null;
  currentConversation: () => string | null;
  onSendingChange: (sending: boolean) => void;
  onApplyEvent: (event: ConversationEvent) => void;
  onHistoryJump: () => void;
  onError: (e: unknown) => void;
}): Promise<void> {
  const { read: readDraft, setDraft, setReply, setEditing, setPendingFiles, setPendingSend } =
    draftActions;
  const original = readDraft();
  const { text: draft, reply, editing, files: pendingFiles, pending: pendingSend } = original;

  if (
    snapshot.dms.some(dm => dm.id === conversationId && dm.user.deleted) ||
    (!retry && !draft.trim() && !pendingFiles.length)
  ) {
    return;
  }

  const cv = conversationId;
  const account = snapshot.me.id;
  const now = Date.now();
  const { content, speechCommand } = parseSpeechDraft(draft, Boolean(activeChannel && !editing));
  if (!retry && !content && !pendingFiles.length) return;

  const same =
    pendingSend &&
    pendingSend.content === content &&
    pendingSend.replyTo === (reply?.id || null) &&
    JSON.stringify(pendingSend.attachmentIds) === JSON.stringify(pendingFiles.map(f => f.id)) &&
    pendingSend.editMessageId === editing?.id;

  const speech =
    activeChannel && room && senderEpoch && !editing && (ttsSend || speechCommand)
      ? { channelId: room.channelId, epoch: senderEpoch, sentAt: now }
      : undefined;

  const pending =
    (retry || same) && pendingSend
      ? pendingSend
      : {
          requestId: crypto.randomUUID(),
          content,
          tts: false,
          speech,
          replyTo: reply?.id || null,
          attachmentIds: pendingFiles.map(f => f.id),
          createdAt: now,
          status: 'sending' as const,
          editMessageId: editing?.id,
        };

  if (Date.now() - pending.createdAt >= 86400000) {
    onError(new Error('Retry expired. Check the conversation before sending again.'));
    return;
  }

  if (!pending.editMessageId && !pendingSend && !retry && storageScope()) {
    const owner = storageScope();
    onSendingChange(true);
    try {
      await outbox.add({
        conversationId: cv,
        requestId: pending.requestId,
        content: pending.content,
        tts: Boolean(pending.tts),
        speech: pending.speech,
        replyTo: pending.replyTo,
        attachmentIds: pending.attachmentIds,
        createdAt: pending.createdAt,
      });
      const latest = readDraft();
      if (
        latest === original ||
        (latest.text === original.text &&
          latest.reply?.id === original.reply?.id &&
          latest.editing?.id === original.editing?.id &&
          latest.files === original.files)
      ) {
        setDraft('');
        setReply(null);
        setPendingFiles([]);
        draftStore().flush();
      }
      if (currentConversation() === cv) onHistoryJump();
      onSendingChange(false);
      return;
    } catch (cause) {
      // Only a failed storage transaction may bypass the queue. Keep the same
      // request ID and the normal explicit-retry path for uncertain delivery.
      if (!(cause instanceof OutboxStorageError) || storageScope() !== owner ||
          snapshotRef.current?.me.id !== account || (!socket?.connected && navigator.onLine === false)) {
        onError(cause);
        onSendingChange(false);
        return;
      }
    }
  }

  onSendingChange(true);
  setPendingSend({ ...pending, status: 'sending', error: undefined });
  draftStore().flush();
  try {
    if (pending.editMessageId) {
      await request(
        `/messages/${pending.editMessageId}`,
        { requestId: pending.requestId, content: pending.content },
        'PATCH',
      );
    } else {
      const body = {
        conversationId: cv,
        requestId: pending.requestId,
        content: pending.content,
        tts: Boolean(pending.tts),
        speech: pending.speech,
        replyTo: pending.replyTo,
        attachmentIds: pending.attachmentIds,
      };
      const event = socket?.connected
        ? await ack<ConversationEvent>(socket, 'message:send', body)
        : await request<ConversationEvent>('/messages', body);
      if (snapshotRef.current?.me.id !== account) return;
      onApplyEvent(confirmMessageDelivery(event, cv, account, pending.requestId));
      if (snapshotRef.current?.dms.some(dm => dm.id === cv)) {
        playCue('sent', snapshotRef.current?.me.status === 'busy');
      }
    }
    if (snapshotRef.current?.me.id !== account) return;
    const latest = readDraft();
    const sentOriginal =
      content === pending.content &&
      (original.reply?.id || null) === pending.replyTo &&
      original.editing?.id === pending.editMessageId &&
      JSON.stringify(original.files.map(f => f.id)) === JSON.stringify(pending.attachmentIds);
    if (
      sentOriginal &&
      latest.text === original.text &&
      latest.reply?.id === original.reply?.id &&
      latest.editing?.id === original.editing?.id &&
      JSON.stringify(latest.files.map(f => f.id)) === JSON.stringify(original.files.map(f => f.id))
    ) {
      if (pending.editMessageId) setEditing(null);
      else {
        setDraft('');
        setReply(null);
        setPendingFiles([]);
      }
    }
    setPendingSend(null);
    draftStore().flush();
    if (currentConversation() === cv) onHistoryJump();
    if (socket?.connected) {
      void ack(socket, 'typing', { conversationId: cv, active: false });
    }
  } catch (e: unknown) {
    if (snapshotRef.current?.me.id !== account) return;
    setPendingSend({ ...pending, status: 'failed', error: translatedError(e) });
    draftStore().flush();
    if (currentConversation() === cv) onError(e);
  } finally {
    onSendingChange(false);
  }
}
