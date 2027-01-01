import { record, forget } from './transfers';
import { AttachmentCard } from './AttachmentMedia';
import { compressPicture } from './image-compression';
import { t as tr, formatFileSize } from './i18n';
import { useEffect, useRef, useState, type MouseEvent, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import type { Attachment, Channel, PublicUser, Tag, VoiceRoom } from '@dorham/contracts';
import { readAndroidShare, type AndroidShare, cancelAttachmentUpload, request, uploadAttachment, type UploadDraft } from './api';
import { readLocal, saveUpload, storageScope, subscribeStorage } from './offline-storage';
import { FolderOpen, Images, Paperclip, Upload, X } from 'lucide-react';
import { UploadAllowance } from './UploadAllowance';
import { useChatFileDrop } from './file-drop';
import './android-attachments.css';

type AndroidPicker = { open: boolean; close: () => void; setPending: (pending: boolean) => void };
const activeUploads = new Map<string, { scope: string; controller: AbortController; draft: UploadDraft; uploaded: number; cancelRequested: boolean }>();
const announceUpload = (key: string) => window.dispatchEvent(new CustomEvent('dorham-upload-state', { detail: key }));
subscribeStorage(() => {
  const current = storageScope();
  for (const upload of activeUploads.values()) {
    if (upload.scope !== current) upload.controller.abort();
  }
});

export function FileComposer({
  conversationId,
  files,
  change,
  error,
  androidPicker,
  fileInput,
  setPending,
  sending = false,
  incomingShare,
  clearShare,
  appendText,
}: {
  conversationId: string;
  files: Attachment[];
  change: (files: Attachment[] | ((previous: Attachment[]) => Attachment[])) => void;
  error: (e: unknown) => void;
  androidPicker?: AndroidPicker;
  fileInput?: RefObject<HTMLInputElement | null>;
  setPending?: (pending: boolean) => void;
  sending?: boolean;
  incomingShare?: AndroidShare;
  clearShare?: (id: string) => void;
  appendText?: (text: string) => boolean;
}) {
  const [busy, setBusy] = useState(false), [abort, setAbort] = useState<AbortController | null>(null), [picture, setPicture] = useState<{ original: File; compressed: File; url: string } | null>(null);
  const [usageRevision, setUsageRevision] = useState(0);
  const [paused, setPaused] = useState<UploadDraft>();
  const [uploaded, setUploaded] = useState(0);
  const [queued, setQueued] = useState(0);
  const [cancelling, setCancelling] = useState(false);
  const scope = storageScope();
  const transferKey = JSON.stringify([scope, conversationId]);
  const element = useRef<HTMLDivElement>(null), locked = useRef(false), mounted = useRef(true);
  const dialog = useRef<HTMLDialogElement>(null), galleryInput = useRef<HTMLInputElement>(null), filesInput = useRef<HTMLInputElement>(null);
  const queue = useRef<{ items: File[]; gallery: boolean }>({ items: [], gallery: false });
  const updatePending = setPending ?? androidPicker?.setPending;
  const pending = busy || Boolean(picture || paused) || queued > 0;
  const dropTarget = useChatFileDrop(element, !androidPicker, dropped => {
    if (dropped.length) selectFiles(dropped, false, true);
    else error(new Error(tr('Drop individual files to attach them.')));
  });
  useEffect(() => { updatePending?.(pending); return () => updatePending?.(false); }, [pending, updatePending]);
  useEffect(() => {
    const sheet = dialog.current;
    if (!sheet || !androidPicker?.open) return;
    sheet.showModal();
    return () => sheet.close();
  }, [androidPicker?.open]);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  useEffect(() => { let active = true; void readLocal<UploadDraft>(scope, 'upload', conversationId).then(draft => { if (active && !locked.current) setPaused(draft); }); return () => { active = false; }; }, [scope, conversationId]);
  useEffect(() => {
    const adopt = () => {
      const running = activeUploads.get(transferKey);
      setAbort(running?.controller ?? null);
      setBusy(Boolean(running));
      setCancelling(Boolean(running?.cancelRequested));
      if (running) { setPaused(running.draft); setUploaded(running.uploaded); }
      else void readLocal<UploadDraft>(scope, 'upload', conversationId).then(draft => {
        if (mounted.current && !activeUploads.has(transferKey)) setPaused(draft);
      });
    };
    const listener = (event: Event) => {
      if ((event as CustomEvent).detail === transferKey) adopt();
    };
    if (activeUploads.has(transferKey)) adopt();
    window.addEventListener('dorham-upload-state', listener);
    return () => window.removeEventListener('dorham-upload-state', listener);
  }, [transferKey, scope, conversationId]);
  useEffect(() => () => { if (picture) URL.revokeObjectURL(picture.url); }, [picture]);
  const chooseRef = useRef(choose);
  chooseRef.current = choose;
  useEffect(() => {
    const composer = element.current?.closest('.composer-wrap');
    const paste = (event: Event) => {
      const e = event as ClipboardEvent;
      if (!(e.target instanceof HTMLTextAreaElement) || e.target.disabled) return;
      const item = [...(e.clipboardData?.items || [])].find(
        entry => entry.kind === 'file' && /^image\/(png|jpeg|webp|gif)$/.test(entry.type),
      );
      const file = item?.getAsFile();
      if (!file) return;
      e.preventDefault();
      void chooseRef.current(file);
    };
    composer?.addEventListener('paste', paste);
    return () => composer?.removeEventListener('paste', paste);
  }, []);
  function transfer(file: File, draft: UploadDraft = { file, requestId: crypto.randomUUID() }) {
    if (storageScope() !== scope || activeUploads.has(transferKey)) return;
    const controller = new AbortController(); setAbort(controller); setBusy(true); setPicture(null);
    locked.current = true; setPaused(draft);
    const upload = { scope, controller, draft, uploaded: 0, cancelRequested: false };
    const job = { key: transferKey, name: file.name, conversation: conversationId, upload: true };
    const progress = () => record(scope, { ...job, state: 'active', progress: upload.uploaded / file.size, pause: () => controller.abort(), cancel: cancelActiveUpload });
    activeUploads.set(transferKey, upload);
    progress();
    announceUpload(transferKey);
    let advance = false, rejected = false;
    void uploadAttachment(file, conversationId, controller.signal, bytes => {
      upload.uploaded = bytes; progress(); announceUpload(transferKey);
    }, draft).then(value => {
      if (storageScope() !== scope || upload.cancelRequested) return;
      advance = true;
      change(previous => previous.length < 4 && !previous.some(file => file.id === value.id) ? [...previous, value] : previous);
    }).catch(async cause => {
      if (storageScope() !== scope || upload.cancelRequested) return;
      if (!draft.reserved && cause.status >= 400 && cause.status < 500 && cause.status !== 408) {
        // A rejected reservation has no server progress to resume.
        await cancelAttachmentUpload(conversationId, draft);
        rejected = true;
        if (mounted.current) setPaused(undefined);
      } else if (cause.status === 410 || draft.reserved && !draft.reserved.resumable) {
        await cancelAttachmentUpload(conversationId, draft).catch(() => {});
        const restart = { file, requestId: crypto.randomUUID() };
        await saveUpload(scope, conversationId, restart).catch(() => {});
      }
      if (!controller.signal.aborted) error(cause);
    }).finally(async () => {
      if (upload.cancelRequested && storageScope() === scope) {
        try {
          await cancelAttachmentUpload(conversationId, draft);
          if (mounted.current) setPaused(undefined);
          advance = true;
        } catch (cause) {
          if (mounted.current) error(cause);
        }
      }
      if (upload.cancelRequested && advance) forget(transferKey);
      else record(scope, { ...job, state: advance ? 'done' : controller.signal.aborted ? 'paused' : 'failed', progress: advance ? 1 : upload.uploaded / file.size });
      activeUploads.delete(transferKey);
      locked.current = false;
      announceUpload(transferKey);
      if (mounted.current) { setBusy(false); setAbort(null); setCancelling(false); setUploaded(0); setUsageRevision(value => value + 1); }
      if ((advance || rejected) && storageScope() === scope) void nextQueuedFile();
    });
  }
  function cancelActiveUpload() {
    const upload = activeUploads.get(transferKey);
    if (!upload || upload.cancelRequested) return;
    upload.cancelRequested = true;
    upload.controller.abort();
    announceUpload(transferKey);
  }
  async function cancelPausedUpload(draft: UploadDraft) {
    if (locked.current) return;
    locked.current = true;
    setCancelling(true);
    setBusy(true);
    let advance = false;
    try {
      await cancelAttachmentUpload(conversationId, draft);
      forget(transferKey);
      if (mounted.current) { setPaused(undefined); setUploaded(0); setUsageRevision(value => value + 1); }
      advance = true;
    } catch (cause) { if (mounted.current) error(cause); }
    finally {
      locked.current = false;
      if (mounted.current) { setBusy(false); setCancelling(false); }
      if (advance && storageScope() === scope) void nextQueuedFile();
    }
  }
  async function nextQueuedFile() {
    const file = queue.current.items.shift();
    if (mounted.current) setQueued(queue.current.items.length);
    if (!file) return;
    locked.current = true;
    if (mounted.current) { setBusy(true); updatePending?.(true); }
    const upload = queue.current.gallery ? await compressPicture(file).catch(() => null) || file : file;
    if (storageScope() === scope) transfer(upload);
  }
  function selectFiles(picked: File[], gallery: boolean, reviewSingle = false) {
    if (!picked.length) return;
    if (locked.current || pending || sending || activeUploads.has(transferKey)) {
      error(new Error(tr('Finish or cancel the current attachment first.')));
      return;
    }
    const valid = picked.filter(file => file.size > 0 && file.size <= 100 * 1048576);
    const remaining = Math.max(0, 4 - files.length);
    if (picked.length === 1 && !valid.length) {
      const file = picked[0];
      const label = file.size > 100 * 1048576 ? 'Files must be at most 100 MiB.'
        : 'This file is empty.';
      error(new Error(tr(label)));
      return;
    }
    if (valid.length !== picked.length) error(new Error(tr('Some files were skipped. Choose non-empty files up to 100 MiB.')));
    if (valid.length > remaining) error(new Error(tr('You can attach up to four files to one message.')));
    if (reviewSingle && picked.length === 1 && valid.length === 1 && remaining) {
      void choose(valid[0]);
      return;
    }
    queue.current = { items: valid.slice(0, remaining), gallery };
    void nextQueuedFile();
  }
  function pickFiles(input: HTMLInputElement, gallery: boolean, reviewSingle = false) {
    const picked = Array.from(input.files || []);
    input.value = '';
    selectFiles(picked, gallery, reviewSingle);
  }
  function showPicker(input: HTMLInputElement | null) {
    dialog.current?.close();
    androidPicker?.close();
    input?.click();
  }
  async function choose(file: File) {
    if (locked.current || picture || paused) { error(new Error(tr('Finish or cancel the current attachment first.'))); return; }
    if (files.length >= 4) { error(new Error(tr('You can attach up to four files to one message.'))); return; }
    if (file.size > 100 * 1048576) { error(new Error('Files must be at most 100 MiB.')); return; }
    locked.current = true;
    setBusy(true);
    try { const compressed = await compressPicture(file); if (!mounted.current) return; if (compressed) { setPicture({ original: file, compressed, url: URL.createObjectURL(compressed) }); setBusy(false); } else transfer(file); }
    catch { if (mounted.current) transfer(file); }
  }
  const [importing, setImporting] = useState(false);
  const importJob = useRef<AbortController | null>(null);
  const latest = useRef({ appendText, files, sending, pending });
  latest.current = { appendText, files, sending, pending };
  useEffect(() => {
    setImporting(false);
    return () => { importJob.current?.abort(); importJob.current = null; };
  }, [incomingShare?.id]);
  async function attachShare(share: AndroidShare) {
    if (pending || sending || importJob.current || locked.current) return;
    if (share.names.length + files.length > 4) return error(new Error(tr('You can attach up to four files to one message.')));
    const job = new AbortController();
    importJob.current = job;
    setImporting(true);
    try {
      const picked = await readAndroidShare(share, job.signal);
      if (!mounted.current || job.signal.aborted || storageScope() !== scope) return;
      const current = latest.current;
      if (current.sending || current.pending || locked.current || current.files.length !== files.length || activeUploads.has(transferKey))
        return error(new Error(tr('Finish or cancel the current attachment first.')));
      if (share.text && !current.appendText?.(share.text))
        return error(new Error(tr('The draft and shared text exceed 4000 characters.')));
      if (picked.length) selectFiles(picked, false);
      clearShare?.(share.id);
    } catch {
      if (!job.signal.aborted) error(new Error(tr('Check file permissions and size (1 byte to 100 MiB).')));
    } finally {
      if (importJob.current === job) { importJob.current = null; setImporting(false); }
    }
  }
  return <div className="file-composer" ref={element}>
    {dropTarget &&
      createPortal(
        <div className="chat-file-drop" role="status">
          <div>
            <Upload size={24} aria-hidden="true" />
            <strong>
              {tr(
                pending || sending
                  ? 'Finish or cancel the current attachment first.'
                  : files.length >= 4
                    ? 'You can attach up to four files to one message.'
                    : 'Drop to attach files',
              )}
            </strong>
            {!pending && !sending && files.length < 4 && (
              <small>{tr('Review your files, then send your message.')}</small>
            )}
          </div>
        </div>,
        dropTarget,
      )}
    {incomingShare && <div className="incoming-share">
      <div><strong>{tr('Shared from another app')}</strong>
        <span dir="auto">{[...incomingShare.names, incomingShare.text].filter(Boolean).join(' · ')}</span>
      </div>
      <button type="button" disabled={pending || sending || importing} onClick={() => void attachShare(incomingShare)}>
        {tr(importing ? 'Preparing…' : 'Add to draft')}
      </button>
      <button type="button" className="icon-button" aria-label={tr('Dismiss')} onClick={() => { importJob.current?.abort(); clearShare?.(incomingShare.id); }}><X size={17}/></button>
    </div>}
    <div className="upload-tools">
      {!androidPicker && (
        <label className="upload-attach" title={tr('Attach file')}>
          <Paperclip size={16} />
          <span className="upload-label">{tr('Attach file')}</span>
          <input
            ref={fileInput}
            type="file"
            multiple
            disabled={pending || sending || files.length >= 4}
            onChange={e => pickFiles(e.currentTarget, false, true)}
          />
        </label>
      )}
      {!androidPicker && !pending && files.length < 4 && (
        <span className="upload-drop-hint">{tr('Drop files in this chat')}</span>
      )}
      <UploadAllowance revision={usageRevision} />
    </div>
    {androidPicker && <>
      <input ref={galleryInput} type="file" hidden multiple accept="image/*,video/*" onChange={e => pickFiles(e.currentTarget, true)}/>
      <input ref={filesInput} type="file" hidden multiple onChange={e => pickFiles(e.currentTarget, false)}/>
      <dialog ref={dialog} className="android-attachment-sheet" aria-label={tr('Add attachments')}
        onCancel={e => { e.preventDefault(); androidPicker.close(); }}
        onClick={e => { if (e.target === e.currentTarget) androidPicker.close(); }}>
        <div className="android-attachment-panel">
          <header><h2>{tr('Add attachments')}</h2><button type="button" className="icon-button" aria-label={tr('Close dialog')} onClick={androidPicker.close}><X size={20}/></button></header>
          {pending && <p role="status">{tr('Finish or cancel the current attachment first.')}</p>}
          <div className="android-attachment-options">
            <button type="button" disabled={pending} onClick={() => showPicker(galleryInput.current)}><Images size={23}/><span><strong>{tr('Gallery')}</strong><small>{tr('Photos and videos')}</small></span></button>
            <button type="button" disabled={pending} onClick={() => showPicker(filesInput.current)}><FolderOpen size={23}/><span><strong>{tr('Files')}</strong><small>{tr('Documents and original media')}</small></span></button>
          </div>
        </div>
      </dialog>
    </>}
    {queued > 0 && <div className="attachment-queue">
      <span role="status">{tr('{count} attachments waiting', { count: String(queued) })}</span>
      <button type="button" className="secondary" onClick={() => { queue.current.items = []; setQueued(0); }}>{tr('Clear queue')}</button>
    </div>}
    {paused && (
      <div className="compression-preview">
        <strong dir="auto">{paused.file.name}</strong>
        <progress aria-label={tr("Upload progress")} max={paused.file.size} value={uploaded} />
        {cancelling && <small role="status">{tr("Cancelling upload…")}</small>}
        {busy && abort && !cancelling && (
          <>
            <button type="button" className="secondary" onClick={() => abort.abort()}>
              {tr("Pause upload")}
            </button>
            <button type="button" className="secondary" onClick={cancelActiveUpload}>
              {tr("Cancel upload")}
            </button>
          </>
        )}
        {!busy && (
          <>
            <button type="button" className="secondary" onClick={() => transfer(paused.file, paused)}>
              {tr("Resume upload")}
            </button>
            <button type="button" className="secondary" onClick={() => { void cancelPausedUpload(paused); }}>
              {tr("Cancel upload")}
            </button>
          </>
        )}
      </div>
    )}
    {picture && (
      <div className="compression-preview">
        <img src={picture.url} alt={tr('Compressed picture preview')} />
        <p>{tr('Picture compressed on this device. Review quality before uploading.')}</p>
        <p className="compression-sizes">
          <span>{tr("Original: {size}", { size: formatFileSize(picture.original.size) })}</span>
          <br />
          <span>{tr("Compressed: {size}", { size: formatFileSize(picture.compressed.size) })}</span>
        </p>
        <button type="button" className="secondary" onClick={() => transfer(picture.compressed)}>
          {tr('Upload compressed picture')}
        </button>
        <button type="button" className="secondary" onClick={() => transfer(picture.original)}>
          {tr('Upload original')}
        </button>
        <button
          type="button"
          className="secondary"
          onClick={() => {
            locked.current = false;
            setPicture(null);
          }}
        >
          {tr('Cancel upload')}
        </button>
      </div>
    )}
    {files.map(a => (
      <span className="attachment-draft" key={a.id}>
        {a.name}
        <button
          type="button"
          aria-label={tr('Remove attachment')}
          onClick={() => {
            void request(`/attachments/${a.id}`, {}, 'DELETE')
              .then(() => change(previous => previous.filter(f => f.id !== a.id)))
              .catch(error);
          }}
        >
          ×
        </button>
      </span>
    ))}
  </div>;
}
export function MessageAttachments({ files, conversation, error }: { files?: Attachment[]; conversation: string; error: (e: unknown) => void }) {
  return <div className="message-attachments">{files?.map(file => <AttachmentCard key={file.id} file={file} conversation={conversation} error={error}/>)}</div>;
}
export function Tags({ tags }: { tags?: Tag[] }) { return <span className="user-tags">{tags?.map(t => <span key={t.id} style={{ borderColor: t.color }} dir="auto">{t.name}</span>)}</span>; }
export function VoicePolicy({ channel, refresh, error }: { channel: Channel; refresh: () => Promise<void>; error: (e: unknown) => void }) {
  const [locked, setLocked] = useState(Boolean(channel.locked)), [limit, setLimit] = useState(channel.userLimit || 16), [mode, setMode] = useState(channel.tagMode || 'ANY'), [required, setRequired] = useState<string[]>(channel.requiredTags || []), [tags, setTags] = useState<Tag[]>([]);
  useEffect(() => {
    let active = true;
    void request(`/servers/${channel.serverId}/tags`)
      .then(v => {
        if (active) setTags(v.tags);
      })
      .catch(cause => {
        if (active) error(cause);
      });
    return () => {
      active = false;
    };
  }, [channel.serverId]);
  if (channel.kind !== 'voice' || !channel.permissions.manageChannels) return null;
  return (
    <form
      className="settings-voice-policy"
      onSubmit={e => {
        e.preventDefault();
        void request(`/voice/${channel.id}/policy`, { locked, userLimit: limit, tagMode: mode, requiredTags: required }, 'PATCH')
          .then(refresh)
          .catch(error);
      }}
    >
      <label className="check-row">
        <input type="checkbox" checked={locked} onChange={e => setLocked(e.target.checked)} />
        {tr("Lock new joins")}
      </label>
      <label>
        {tr("User limit")}
        <input type="number" min={1} max={16} required value={limit} onChange={e => setLimit(Number(e.target.value))} />
      </label>
      <label>
        {tr("Required tags")}
        <select value={mode} onChange={e => setMode(e.target.value as typeof mode)}>
          <option value="ANY">{tr("Any selected tag")}</option>
          <option value="ALL">{tr("All selected tags")}</option>
        </select>
      </label>
      {tags.map(t => (
        <label className="check-row" key={t.id}>
          <input
            type="checkbox"
            checked={required.includes(t.id)}
            onChange={e => setRequired(old => (e.target.checked ? [...old, t.id] : old.filter(id => id !== t.id)))}
          />
          {t.name}
        </label>
      ))}
      <p>
        {tr("No selected tags means normal role permissions apply. Owners retain access. Removing a required member tag disconnects that member immediately.")}
      </p>
      <button className="secondary">{tr("Save voice settings")}</button>
    </form>
  );
}
export function VoiceModeration({ room, channels, account, open }: {
  room: VoiceRoom;
  channels: Channel[];
  account: string;
  open: (user: PublicUser, event: MouseEvent<HTMLButtonElement>) => void;
}) {
  const channel = channels.find(c => c.id === room.channelId);
  const members = room.members.filter(member => member.user.id !== account && member.user.kind !== 'music');
  if (!channel?.permissions.moderate || members.length === 0) return null;
  return <details><summary>{tr('Voice moderation')}</summary>
    <div className="voice-moderation">
      {members.map(({ user }) => <button key={user.id} className="secondary" aria-haspopup="menu" onClick={event => open(user, event)}>
        <bdi>{user.displayName}</bdi>
      </button>)}
    </div>
  </details>;
}
