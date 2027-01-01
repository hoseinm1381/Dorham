import { useEffect, useRef, useState, type RefObject } from 'react';
import { allowedWhileTyping, bindingLabel, defaultVoiceInput, matchesBinding, validBinding, VoiceInputState, type VoiceInputPreferences } from '../../../packages/contracts/src/voice-hotkeys';
import type { MediaTransport } from '@dorham/media';
import { t } from './i18n';
import { Capacitor } from '@capacitor/core';
import { playCue } from './notifications';

export function readVoiceInput(): VoiceInputPreferences {
  try { const value = JSON.parse(localStorage.getItem('dorham-voice-input') || 'null'); if (Capacitor.getPlatform() === 'android') return defaultVoiceInput;
    if (value && ['open', 'push', 'toggle'].includes(value.mode) && validBinding(value.binding) && typeof value.background === 'boolean') return value; } catch { /* device defaults */ }
  return defaultVoiceInput;
}
function blocked(binding: VoiceInputPreferences['binding']) { const el = document.activeElement as HTMLElement | null; return Boolean(el?.closest('[data-hotkey-capture]') || ((el?.isContentEditable || el?.closest('input,textarea,select,[role=textbox]')) && !allowedWhileTyping(binding))); }

export function useVoiceInput(transport: RefObject<Pick<MediaTransport, 'setMuted'> | null>, active: boolean, error: (e: Error) => void, notice: (message: string) => void = () => {}, deafenedSession: () => string = () => '', micBlocked: () => boolean = () => false) {
  const state = useRef(new VoiceInputState()), prefs = useRef(readVoiceInput()), activeRef = useRef(active), onError = useRef(error), fault = useRef(false);
  const releaseTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined), operation = useRef(0);
  const [muted, setMuted] = useState(() => prefs.current.mode !== 'open'), [locked, setLocked] = useState(false), [preferences, setPreferences] = useState(prefs.current);
  const blockedMic = useRef(micBlocked); blockedMic.current = micBlocked;
  const guard = useRef(deafenedSession); guard.current = deafenedSession;
  const [pending, setPending] = useState('');
  const approvedPush = useRef('');
  const cancel = () => setPending('');
  const initialized = useRef(false); if (!initialized.current) { state.current.configure(prefs.current.mode); initialized.current = true; }
  const lastMuted = useRef(state.current.muted);
  activeRef.current = active; onError.current = error;
  const onNotice = useRef(notice); onNotice.current = notice;
  const updateMuted = (sound = true) => {
    const next = state.current.muted;
    setMuted(next);
    if (lastMuted.current !== next && sound && activeRef.current) playCue(next ? 'mute' : 'unmute');
    lastMuted.current = next;
  };
  const apply = () => {
    clearTimeout(releaseTimer.current);
    releaseTimer.current = undefined;
    const ticket = ++operation.current;
    setLocked(state.current.locked);
    updateMuted();
    void transport.current?.setMuted(state.current.muted).catch(e => {
      if (ticket !== operation.current) return;
      state.current.release();
      if (prefs.current.mode === 'open') state.current.locked = true;
      void transport.current?.setMuted(true).catch(() => {});
      setLocked(state.current.locked);
      updateMuted();
      onError.current(e);
    });
  };
  const request = (action: 'manual' | 'down' | 'mute' | 'unmute') => {
    if (action !== 'mute' && blockedMic.current()) return;
    const current = state.current;
    const next = Object.assign(new VoiceInputState(), current);
    if (action === 'down') next.down();
    else if (action === 'manual') next.manual();
    else if (action === 'mute' && !next.muted) next.manual();
    else if (action === 'unmute' && next.muted) next.manual();
    const key = guard.current();
    if (key && current.muted && (!next.muted || (current.mode === 'push' && action === 'manual'))) {
      if (action !== 'down' || approvedPush.current !== key) {
        setPending(key);
        return;
      }
      approvedPush.current = '';
    }
    state.current = next;
    apply();
    if (!current.muted && next.muted) { approvedPush.current = ''; cancel(); }
  };
  const input = useRef(request); input.current = request;
  const applyRef = useRef(apply); applyRef.current = apply;
  useEffect(() => {
    const releaseKey = () => {
      if (!state.current.held) return;
      if (prefs.current.mode !== 'push' || state.current.muted) { state.current.up(); applyRef.current(); return; }
      if (releaseTimer.current !== undefined) return;
      releaseTimer.current = setTimeout(() => { state.current.up(); applyRef.current(); }, 500);
    };
    const changed = () => {
      prefs.current = readVoiceInput();
      state.current.configure(prefs.current.mode);
      if (guard.current()) state.current.locked = true;
      approvedPush.current = '';
      setPending('');
      fault.current = false;
      setPreferences(prefs.current);
      applyRef.current();
      void window.desktop?.configureVoiceHotkey(prefs.current).catch(e => onError.current(e));
    };
    const native = window.desktop?.onVoiceHotkey(event => {
      if (event.type === 'ready') { fault.current = false; return; }
      if (event.type === 'error') { fault.current = true; state.current.release(); applyRef.current(); onError.current(new Error(event.message)); return; }
      if (event.type === 'release') state.current.release();
      else if (event.type === 'up') { releaseKey(); return; }
      else if (activeRef.current && !fault.current && ((event.background ?? !document.hasFocus()) || !blocked(prefs.current.binding))) { input.current('down'); return; }
      else return;
      applyRef.current();
    });
    const down = (e: KeyboardEvent) => {
      if (!activeRef.current || prefs.current.mode === 'open' || (window.desktop && prefs.current.background) || e.repeat || blocked(prefs.current.binding) || !matchesBinding(prefs.current.binding, e)) return;
      e.preventDefault(); input.current('down');
    };
    const up = (e: KeyboardEvent) => {
      if (window.desktop && prefs.current.background) return;
      const binding = prefs.current.binding;
      if (e.code === binding.code || (e.key === 'Control' && binding.ctrl) || (e.key === 'Alt' && binding.alt) || (e.key === 'Shift' && binding.shift)) releaseKey();
    };
    const release = () => { if (!window.desktop || !prefs.current.background) { state.current.blur(); applyRef.current(); } };
    const visible = () => { if (document.hidden) release(); };
    const nativeMuted = (event: Event) => { const value = (event as CustomEvent<boolean>).detail; input.current(value ? 'mute' : 'unmute'); };
    window.addEventListener('dorham-native-mute', nativeMuted);
    window.addEventListener('dorham-voice-input-changed', changed);
    window.addEventListener('keydown', down);
    window.addEventListener('keyup', up);
    window.addEventListener('blur', release);
    document.addEventListener('visibilitychange', visible);
    void window.desktop?.configureVoiceHotkey(prefs.current).catch(e => onError.current(e));
    return () => {
      ++operation.current;
      clearTimeout(releaseTimer.current);
      window.removeEventListener('dorham-native-mute', nativeMuted);
      native?.();
      window.removeEventListener('dorham-voice-input-changed', changed);
      window.removeEventListener('keydown', down);
      window.removeEventListener('keyup', up);
      window.removeEventListener('blur', release);
      document.removeEventListener('visibilitychange', visible);
    };
  }, []);
  useEffect(() => { if (!active) { state.current.release(); applyRef.current(); } }, [active]);
  async function prepare(transferMuted?: boolean) {
    clearTimeout(releaseTimer.current);
    approvedPush.current = ''; cancel();
    ++operation.current;
    state.current.release();
    if (transferMuted !== undefined && state.current.mode !== 'toggle') {
      state.current.locked = transferMuted;
      setLocked(transferMuted);
    }
    updateMuted(false);
    await transport.current?.setMuted(state.current.muted);
  }
  async function muteBeforeDeafen() {
    clearTimeout(releaseTimer.current);
    releaseTimer.current = undefined;
    ++operation.current;
    approvedPush.current = ''; cancel();
    state.current.release();
    state.current.locked = true;
    setLocked(true);
    updateMuted();
    await transport.current?.setMuted(true);
  }
  const warning = Boolean(pending && pending === deafenedSession());
  const confirm = () => {
    if (blockedMic.current() || !pending || pending !== guard.current() || !state.current.muted) { cancel(); return; }
    if (state.current.mode === 'push') {
      approvedPush.current = pending;
      onNotice.current(t('Hold {key} to talk.', { key: bindingLabel(prefs.current.binding) }));
    } else {
      state.current.manual();
      apply();
    }
    cancel();
  };
  return {
    muted,
    isMuted: () => state.current.muted,
    locked,
    preferences,
    prepare,
    muteBeforeDeafen,
    warning,
    cancel,
    confirm,
    toggle: () => {
      request('manual');
      if (!guard.current() && prefs.current.mode === 'push' && state.current.muted) {
        onNotice.current(
          t('Hold {key} to talk. Pressing the talk key also clears manual mute.', {
            key: bindingLabel(prefs.current.binding),
          }),
        );
      }
    },
  };
}

export function VoiceInputSettings() {
  const [prefs, setPrefs] = useState(readVoiceInput);
  const [recording, setRecording] = useState(false);
  const [notice, setNotice] = useState('');

  const save = (value: VoiceInputPreferences) => {
    setPrefs(value);
    try {
      localStorage.setItem('dorham-voice-input', JSON.stringify(value));
    } catch {
      setNotice('Device storage is unavailable.');
    }
    window.dispatchEvent(new Event('dorham-voice-input-changed'));
  };

  useEffect(() => {
    if (!recording) return;
    const record = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopImmediatePropagation();
      if (e.key === 'Escape') {
        setRecording(false);
        return;
      }
      const binding = { code: e.code, ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey };
      if (!e.metaKey && validBinding(binding)) {
        save({ ...prefs, binding });
        setRecording(false);
        setNotice('');
      } else {
        setNotice('Choose a letter, number, function key, Space or navigation key.');
      }
    };
    window.addEventListener('keydown', record, true);
    return () => window.removeEventListener('keydown', record, true);
  }, [recording, prefs]);

  if (Capacitor.getPlatform() === 'android') {
    return <p>{t('Use the microphone button in the call bar to mute or unmute.')}</p>;
  }

  return (
    <section className="voice-input-settings">
      <h3>{t('Voice input & hotkeys')}</h3>
      <label>
        {t('Input mode')}
        <select
          aria-label={t("Voice input mode")}
          value={prefs.mode}
          onChange={e => save({ ...prefs, mode: e.target.value as VoiceInputPreferences['mode'] })}
        >
          <option value="open">{t('Open microphone')}</option>
          <option value="push">{t('Push to talk')}</option>
          <option value="toggle">{t('Toggle to talk')}</option>
        </select>
      </label>
      {prefs.mode !== 'open' && (
        <>
          <label>
            {t('Talk key')}
            <button
              type="button"
              className="secondary"
              data-hotkey-capture
              aria-label={t("Record talk hotkey")}
              onClick={() => setRecording(true)}
              onBlur={() => setRecording(false)}
            >
              {recording ? t('Press a key combination · Esc to cancel') : bindingLabel(prefs.binding)}
            </button>
          </label>
          {window.desktop && (
            <label className="check-row">
              <input
                type="checkbox"
                checked={prefs.background}
                onChange={e => save({ ...prefs, background: e.target.checked })}
              />
              {t('Work while using games and other apps')}
            </label>
          )}
          {window.desktop && prefs.background && /^Numpad\d$/.test(prefs.binding.code) && (
            <p>{t('Turn on Num Lock to use a numpad digit as a Windows background talk key.')}</p>
          )}
          <p>
            {t(
              window.desktop && prefs.background
                ? 'Windows background talk keys work in other apps and the tray. Toggle-to-talk stays on when switching apps. Lock, sleep or helper failure mutes the microphone.'
                : 'Push-to-talk releases when this page loses focus. Toggle-to-talk stays on until toggled off or you leave the call. Function keys work while typing; letter keys do not. Website hotkeys cannot be pressed from other apps.',
            )}
          </p>
        </>
      )}
      {notice && <p role="status">{t(notice)}</p>}
    </section>
  );
}
