import { useMenuBack } from './useMenuBack';
import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react';
import { Download, ArrowUpCircle, X } from 'lucide-react';
import { RELEASE_ORIGIN, releaseDownloads, type ReleaseManifest } from '../../../packages/contracts/src/releases';
import { useRelease, releasePlatform } from './ReleaseProvider';
import { t } from './i18n';
import './releases.css';
import { draftStore } from './useConversationDraft';

const DISMISSED_UPDATE_KEY = 'dorham.update-prompt-dismissed';

export function ReleaseActions({ inCall = false, pending = false, draftPrefix }: { inCall?: boolean; pending?: boolean; draftPrefix?: string }) {
  const { info, status, autoUpdate, setAutoUpdate, refresh, install, prepare, cancel } = useRelease();
  const editing = useSyncExternalStore(draftStore().watchUpdates, () => !!draftPrefix && draftStore().pending(draftPrefix).some(([,d]) => Boolean(d.editing || d.pending)));
  const blocked = inCall || pending || editing;
  const [wake, setWake] = useState(0);
  const [scheduled, schedule] = useState(() => { try { return JSON.parse(localStorage.getItem('dorham-update-reminder') || 'null') as { version:string; at:number } | null; } catch { return null; } });
  function remind(minutes: number) {
    if (!info) return;
    const value = { version:info.latest, at: Date.now() + minutes * 60000 };
    try { localStorage.setItem('dorham-update-reminder', JSON.stringify(value)); localStorage.removeItem(DISMISSED_UPDATE_KEY); } catch { /* Current session */ }
    schedule(value); setPromptOpen(false); setOpen(false);
  }
  useEffect(() => {
    const review = () => setOpen(true);
    window.addEventListener('dorham-review-update',review);
    return () => window.removeEventListener('dorham-review-update',review);
  }, []);
  const windows = releasePlatform === 'windows';
  const downloading = ['downloading', 'verifying'].includes(status.state);
  const [open, setOpen] = useState(false), [manifest, setManifest] = useState<Pick<ReleaseManifest, 'windows' | 'android' | 'androidArm64'> | null>(null), [error, setError] = useState(''), [busy, setBusy] = useState(false);
  const [promptOpen, setPromptOpen] = useState(false);
  const [checkMessage, setCheckMessage] = useState('');
  const promptDialog = useRef<HTMLDialogElement>(null);
  const container = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!releasePlatform || !info?.available || blocked) { setPromptOpen(false); return; }
    if (scheduled?.version === info.latest && scheduled.at > Date.now()) {
      const timer = setTimeout(() => setWake(n => n+1), scheduled.at - Date.now());
      return () => clearTimeout(timer);
    }
    try {
      if (localStorage.getItem(DISMISSED_UPDATE_KEY) === info.latest) return;
    } catch { /* ignore */ }
    if ([...document.querySelectorAll('dialog[open]')].some(node => node !== promptDialog.current)) {
      const timer = setTimeout(() => setWake(n => n+1), 2000);
      return () => clearTimeout(timer);
    }
    setPromptOpen(true);
  }, [info?.available, info?.latest, blocked, scheduled, wake]);

  useLayoutEffect(() => {
    const node = promptDialog.current;
    if (!node) return;
    if (promptOpen && !node.open) node.showModal();
    else if (!promptOpen && node.open) node.close();
  }, [promptOpen]);

  useMenuBack(container, open, () => setOpen(false));

  function dismissPrompt() {
    if (info?.latest) {
      try { localStorage.setItem(DISMISSED_UPDATE_KEY, info.latest); } catch { /* ignore */ }
    }
    setPromptOpen(false);
  }

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => { if (!container.current?.contains(e.target as Node)) setOpen(false); };
    document.addEventListener('click', close);
    return () => { document.removeEventListener('click', close); };
  }, [open]);

  async function checkUpdates() {
    setCheckMessage(''); setBusy(true);
    try {
      const checked = await refresh();
      setCheckMessage(checked ? 'Update check complete.' : 'Update check unavailable. Try again later.');
    } finally { setBusy(false); }
  }

  async function load() {
    setOpen(true); setError(''); setCheckMessage(''); setBusy(true);
    try {
      const response = await fetch(`${RELEASE_ORIGIN}/downloads/releases.json`, { credentials: 'omit', cache: 'no-store', signal: AbortSignal.timeout(15000) });
      if (!response.ok) throw Error('Downloads are temporarily unavailable.');
      const value: unknown = await response.json(); setManifest(releaseDownloads(value));
      if (!await refresh()) setCheckMessage('Update check unavailable. Try again later.');
    } catch { setError('Downloads are temporarily unavailable.'); } finally { setBusy(false); }
  }

  async function update() {
    setOpen(true); setError('');
    if (blocked) return;
    if (windows && status.state !== 'ready' && window.desktop?.prepareUpdate) {
      void prepare().catch(() => {});
      return;
    }
    setBusy(true);
    try { await install(); } catch (e) { const message = e instanceof Error ? e.message : ''; setError(message.includes('Allow Dorham to install updates') ? 'Allow Dorham to install updates, then tap Update again.' : 'The update could not be started. Try again later.'); } finally { setBusy(false); }
  }

  return (
    <div className="release-actions" ref={container}>
      {info?.available && (
        <button
          type="button"
          className="release-update"
          disabled={busy || status.state === 'installing' || (downloading && !windows)}
          title={t(inCall ? 'Disconnect voice before installing an update.' : 'Install update')}
          onClick={() => {
            if (blocked || downloading) setOpen(true);
            else void update();
          }}
        >
          <ArrowUpCircle size={14} />
          {t(downloading ? 'Downloading update' : status.state === 'ready' ? 'Install update' : 'Update')}{' '}
          <b>{downloading ? `${status.progress}%` : info.latest}</b>
        </button>
      )}
      <button
        type="button"
        className="release-trigger"
        aria-label={t('Download apps')}
        aria-expanded={open}
        onClick={() => {
          if (open) setOpen(false);
          else void load();
        }}
      >
        <Download size={14} />
        <span>{t('Get apps')}</span>
      </button>
      {open && (
        <section className="release-menu" role="dialog" aria-label={t('Download apps')}>
          <header>
            <strong>{t('Dorham apps')}</strong>
            <button type="button" aria-label={t('Close downloads')} onClick={() => setOpen(false)}>
              <X size={14} />
            </button>
          </header>
          {busy && <p role="status">{t('Please wait…')}</p>}
          {info?.available && blocked && (
            <p role="status">
              {t(inCall ? 'Update after the call ends' : 'Finish edits, transfers and queued messages before updating.')}
            </p>
          )}
          {info?.available && (
            <button type="button" onClick={() => remind(blocked ? 0 : 60)}>
              {t(blocked ? 'Remind me when idle' : 'Remind me in an hour')}
            </button>
          )}
          {windows && status.installFailed && (
            <p role="status">{t('The previous Windows update did not finish. Try installing it again.')}</p>
          )}
          {windows && info?.available && (
            <div className="android-update-status">
              {downloading && (
                <>
                  <progress aria-label={t('Update download progress')} max={100} value={status.progress} />
                  <span>{status.progress}%</span>
                  <button type="button" onClick={() => { void cancel(); }}>
                    {t('Cancel download')}
                  </button>
                </>
              )}
              {status.state === 'error' && <p role="status">{t('Update download failed. Retry when connected.')}</p>}
              {status.state === 'ready' && <p role="status">{t('Update verified and ready to install.')}</p>}
              {!downloading && status.state !== 'installing' && (
                <button disabled={busy || blocked} onClick={() => { void update(); }}>
                  {t(status.state === 'ready' ? 'Install update' : status.state === 'error' ? 'Try again' : 'Download update')}
                </button>
              )}
            </div>
          )}
          {releasePlatform === 'android' && info?.available && (
            <div className="android-update-status">
              <p role="status">
                {t(
                  status.state === 'ready'
                    ? 'Update verified and ready to install.'
                    : status.state === 'waiting-wifi'
                      ? 'Waiting for Wi-Fi to download the update.'
                      : status.state === 'paused'
                        ? 'Update download paused.'
                        : status.state === 'error'
                          ? 'Update download failed. Retry when connected.'
                          : downloading
                            ? 'Downloading update'
                            : 'An update is available.',
                )}
              </p>
              {downloading && (
                <>
                  <progress aria-label={t('Update download progress')} max={100} value={status.progress} />
                  <span>{status.progress}%</span>
                  <button type="button" onClick={() => { void cancel(); }}>
                    {t('Cancel download')}
                  </button>
                </>
              )}
              {!downloading && status.state !== 'ready' && (
                <button
                  disabled={inCall}
                  onClick={() => {
                    void prepare().catch(() => setError('The update could not be started. Try again later.'));
                  }}
                >
                  {t('Download update')}
                </button>
              )}
            </div>
          )}
          {releasePlatform && (
            <label
              className="check-row"
              style={{ flexDirection: 'row', alignItems: 'center', gap: 8, padding: '6px 0', fontSize: 12 }}
            >
              <input
                type="checkbox"
                style={{ width: 15, height: 15 }}
                checked={autoUpdate}
                onChange={e => setAutoUpdate(e.target.checked)}
              />
              {t('Automatic updates')}
            </label>
          )}
          {manifest && !busy && (
            <>
              <a href={manifest.windows.url} target="_blank" rel="noopener noreferrer">
                Windows <small>{manifest.windows.version}</small>
              </a>
              <a href={manifest.android.url} target="_blank" rel="noopener noreferrer">
                Android <small>{manifest.android.version}</small>
              </a>
              {manifest.androidArm64 && (
                <a href={manifest.androidArm64.url} target="_blank" rel="noopener noreferrer">
                  {t('Android for ARM64 phones')} <small>{manifest.androidArm64.version}</small>
                </a>
              )}
            </>
          )}
          {releasePlatform && !busy && (
            <button type="button" className="release-check" onClick={() => { void checkUpdates(); }}>
              {t('Check for updates')}
            </button>
          )}
          {checkMessage && <p role="status">{t(checkMessage)}</p>}
          {error && (
            <p role="status">
              {t(error)}{' '}
              <button type="button" onClick={() => { void load(); }}>
                {t('Try again')}
              </button>
            </p>
          )}
        </section>
      )}
      {promptOpen && info?.available && (
        <dialog
          ref={promptDialog}
          aria-modal="true"
          aria-label={t('Update available')}
          className="modal-backdrop"
          onCancel={e => {
            e.preventDefault();
            dismissPrompt();
          }}
          onMouseDown={e => {
            if (e.target === e.currentTarget) dismissPrompt();
          }}
        >
          <div className="modal">
            <header>
              <div>
                <span className="eyebrow">{t('UPDATE AVAILABLE')}</span>
                <h2>{t('Dorham {version} is available', { version: info.latest })}</h2>
              </div>
              <button type="button" className="icon-button" aria-label={t('Close dialog')} onClick={dismissPrompt}>
                <X />
              </button>
            </header>
            <p style={{ marginBottom: 16 }}>
              {t(
                status.state === 'ready'
                  ? 'The update is downloaded and ready to install. Would you like to update now?'
                  : downloading
                    ? 'Downloading the update in the background. You can cancel or disable automatic updates below.'
                    : 'A new version of Dorham is ready. Would you like to download and install it now?',
              )}
            </p>
            {downloading && (
              <div className="android-update-status" style={{ marginBottom: 16 }}>
                <progress aria-label={t('Update download progress')} max={100} value={status.progress} />
                <span>{status.progress}%</span>
              </div>
            )}
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 10 }}>
              {!downloading && (
                <button
                  type="button"
                  className="primary"
                  disabled={busy || blocked || status.state === 'installing'}
                  onClick={() => {
                    dismissPrompt();
                    void update();
                  }}
                >
                  <ArrowUpCircle size={16} /> {t(status.state === 'ready' ? 'Install update' : 'Update now')}
                </button>
              )}
              {downloading && (
                <button
                  type="button"
                  className="secondary"
                  onClick={() => {
                    void cancel();
                    dismissPrompt();
                  }}
                >
                  {t('Cancel download')}
                </button>
              )}
              <button type="button" className="secondary" onClick={() => remind(60)}>
                {t('Remind me in an hour')}
              </button>
              <button type="button" className="secondary" onClick={dismissPrompt}>
                {t('Later')}
              </button>
              <button
                type="button"
                className="secondary"
                onClick={() => {
                  setAutoUpdate(false);
                  dismissPrompt();
                }}
              >
                {t('Disable auto-update')}
              </button>
            </div>
          </div>
        </dialog>
      )}
    </div>
  );
}
