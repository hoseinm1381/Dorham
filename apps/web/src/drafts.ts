import type { Attachment, Message } from '@dorham/contracts';
export type SpeechTarget = { channelId: string; epoch: string; sentAt: number };
export type PendingSend = { requestId: string; content: string; replyTo: string | null; attachmentIds: string[]; createdAt: number; status: 'sending' | 'failed'; error?: string; editMessageId?: string; tts?: boolean; speech?: SpeechTarget };
export type Draft = { text: string; reply: Message | null; editing: Message | null; editText?: string; files: Attachment[]; pending: PendingSend | null; updatedAt: number };
export function composeDraft(draft: Draft): Draft {
  return draft.editing ? { ...draft, text: draft.editText ?? '', reply: null, files: [] } : draft;
}
const storageKey = 'dorham-drafts-v1', maximumBytes = 1048576, maximumAge = 7 * 86400000;
const empty = (): Draft => ({ text: '', reply: null, editing: null, files: [], pending: null, updatedAt: Date.now() });
function target(id: string | undefined, conversationId: string): Message | null {
  return id ? { id, conversationId, sequence: 0, author: { id: '', username: '', displayName: '', bio: '', avatar: null, status: 'offline' }, content: '', replyTo: null, createdAt: 0, editedAt: null, deleted: false, reactions: [] } : null;
}
export class DraftStore {
  private updates = new Set<() => void>();
  watchUpdates = (fn: () => void) => { this.updates.add(fn); return () => { this.updates.delete(fn); }; };
  private dirty = new Set<string>();
  private data = new Map<string, Draft>();
  private listeners = new Map<string, Set<() => void>>();
  constructor(private storage?: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>) {
    try { const serialized = storage?.getItem(storageKey) || '[]'; if (new TextEncoder().encode(serialized).length > maximumBytes) { storage?.removeItem(storageKey); return; } const raw = JSON.parse(serialized);
      if (Array.isArray(raw)) for (const [key, value] of raw.slice(-200)) {
        if (typeof key !== 'string' || !value || typeof value.text !== 'string' || value.text.length > 4000 || !Number.isFinite(value.updatedAt) || value.updatedAt > Date.now() + 60000 || Date.now() - value.updatedAt > maximumAge) continue;
        const conversation = key.split('\n').at(-1)!;
        const files = Array.isArray(value.files) ? value.files.filter((f: Attachment) => f && typeof f.id === 'string' && typeof f.name === 'string' && Number(f.expiresAt) > Date.now()).slice(0, 4) : [];
        const p = value.pending;
        const voice = p?.speech;
        const speech = voice && typeof voice.channelId === 'string' && voice.channelId.length <= 80 &&
          typeof voice.epoch === 'string' && voice.epoch.length <= 80 && Number.isSafeInteger(voice.sentAt) ? voice : undefined;
        const pending: PendingSend | null =
          p &&
          typeof p.requestId === 'string' &&
          p.requestId.length <= 100 &&
          typeof p.content === 'string' &&
          p.content.length <= 4000 &&
          Number.isFinite(p.createdAt) &&
          p.createdAt <= Date.now() + 60000 &&
          (p.replyTo === null || typeof p.replyTo === 'string') &&
          Array.isArray(p.attachmentIds) &&
          p.attachmentIds.length <= 4 &&
          p.attachmentIds.every((id: unknown) => typeof id === 'string' && id.length <= 100)
            ? {
                requestId: p.requestId,
                content: p.content,
                tts: p.tts === true,
                createdAt: p.createdAt,
                replyTo: p.replyTo,
                attachmentIds: p.attachmentIds,
                editMessageId: typeof p.editMessageId === 'string' ? p.editMessageId : undefined,
                status: 'failed',
                error: 'Delivery was interrupted. Retry explicitly.',
              }
            : null;
        const editing = target(value.editingId, conversation);
        const editText = typeof value.editText === 'string' ? value.editText.slice(0, 4000) : undefined;
        this.data.set(key, { text: editing && editText === undefined ? '' : value.text, files, reply: target(value.replyId, conversation), editing, editText: editing ? editText ?? value.text : undefined, pending: pending && { ...pending, speech }, updatedAt: value.updatedAt });
      }
    } catch { /* Storage is optional; malformed records are never sent. */ }
  }
  key(account: string, origin: string, conversation: string) { return [account, origin, conversation].join('\n'); }
  get(key: string): Draft { const existing = this.data.get(key); if (existing && Date.now() - existing.updatedAt <= maximumAge) return existing; const value = empty(); this.data.set(key, value); return value; }
  pending(prefix: string) {
    return [...this.data].filter(([key, value]) => key.startsWith(prefix) && (value.editing || value.pending || value.files.length || value.text.trim()) && Date.now() - value.updatedAt <= maximumAge);
  }
  subscribe(key: string, listener: () => void) { let group = this.listeners.get(key); if (!group) this.listeners.set(key, group = new Set()); group.add(listener); return () => { group.delete(listener); if (!group.size) this.listeners.delete(key); }; }
  private notify(key: string) { for (const fn of this.updates) fn(); for (const listener of this.listeners.get(key) || []) listener(); }
  set(key: string, value: Draft) { this.dirty.add(key); this.data.set(key, { ...value, updatedAt: Date.now() }); this.notify(key); }
  retain(account: string, origin: string, allowed: Set<string>) {
    const prefix = `${account}\n${origin}\n`; for (const key of [...this.data.keys()]) if (key.startsWith(prefix) && !allowed.has(key.slice(prefix.length))) { this.dirty.add(key); this.data.delete(key); this.notify(key); }
    this.flush();
  }
  clear(account: string, origin: string) { const prefix = `${account}\n${origin}\n`; for (const key of new Set([...this.data.keys(), ...new DraftStore(this.storage).data.keys()])) if (key.startsWith(prefix)) { this.dirty.add(key); this.data.delete(key); this.notify(key); } this.flush(); }
  flush() {
    try {
      if (!this.dirty.size) return;
      // Only replace keys edited in this tab, including explicit deletions.
      const merged = new DraftStore(this.storage);
      for (const key of this.dirty) {
        const draft = this.data.get(key);
        if (draft) merged.data.set(key, draft); else merged.data.delete(key);
      }
      const records = [...merged.data].filter(([, v]) => Date.now() - v.updatedAt <= maximumAge && (v.text || v.files.length || v.reply || v.editing || v.pending)).sort((a, b) => a[1].updatedAt - b[1].updatedAt).slice(-200)
        .map(([key, v]) => [key, { text: v.text, replyId: v.reply?.id, editingId: v.editing?.id, editText: v.editText, files: v.files, pending: v.pending, updatedAt: v.updatedAt }]);
      let serialized = JSON.stringify(records);
      while (records.length && new TextEncoder().encode(serialized).length > maximumBytes) { const removed = records.shift()!; this.data.delete(removed[0] as string); serialized = JSON.stringify(records); }
      if (records.length) this.storage?.setItem(storageKey, serialized); else this.storage?.removeItem(storageKey);
      this.dirty.clear();
    } catch { /* A private/low-space browser keeps drafts in memory. */ }
  }
}
