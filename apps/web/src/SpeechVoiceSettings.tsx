import { Check, Globe2, Mic, Sparkles, UserRound, X } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { SpeechVoiceOption } from '../../../packages/contracts/src/tts';
import { assetUrl, request } from './api';
import { useFeatures } from './Features';
import { currentLanguage, t } from './i18n';
import './speech-voice-settings.css';

const fallbackVoices: SpeechVoiceOption[] = [
  { id: 'female', label: 'Female', labelFa: 'زن', description: 'Natural Persian voice', descriptionFa: 'صدای طبیعی فارسی', gender: 'female', previewUrl: '/api/v1/speech/previews/female.wav' },
  { id: 'male', label: 'Male', labelFa: 'مرد', description: 'Clear broadcast-style Persian voice', descriptionFa: 'صدای مردانه و واضح فارسی', gender: 'male', previewUrl: '/api/v1/speech/previews/male.wav' },
  { id: 'khadijah', label: 'Khadijah', labelFa: 'خدیجه', description: 'Bilingual Persian & English voice', descriptionFa: 'صدای دوزبانه فارسی و انگلیسی', badge: 'FA/EN', gender: 'female', bilingual: true, default: true, previewUrl: '/api/v1/speech/previews/khadijah.wav' },
  { id: 'seyed_mohamad', label: 'Seyed Mohamad', labelFa: 'سیدمحمد', description: 'Cloned friend voice · just for fun', descriptionFa: 'صدای کلون‌شده دوستان · برای شوخی', badge: 'Fake', gender: 'male', previewUrl: '/api/v1/speech/previews/seyed_mohamad.wav' },
];

export function SpeechVoiceSettings({ error }: { error: (cause: unknown) => void }) {
  const { speechVoices, selectedSpeechVoice, voices, plusSelected, refresh } = useFeatures();
  const [busy, setBusy] = useState<string>();
  const [saved, setSaved] = useState<string>();
  const fa = currentLanguage() === 'fa-IR';

  const items: SpeechVoiceOption[] = speechVoices?.length
    ? speechVoices
    : [
        ...fallbackVoices,
        ...voices.map(voice => ({
          id: voice.id as SpeechVoiceOption['id'],
          label: voice.label,
          labelFa: voice.label,
          description: 'AI-generated voice via external speech provider.',
          descriptionFa: 'صدای هوش مصنوعی از سرویس خارجی گفتار.',
          badge: 'Plus',
          plus: true,
        })),
      ];
  const active = selectedSpeechVoice || (plusSelected ? 'plus' : 'khadijah');

  const audio = useRef<HTMLAudioElement | null>(null);
  const [playing, setPlaying] = useState('');
  useEffect(() => () => {
    audio.current?.pause();
    audio.current = null;
  }, []);
  function preview(voice: SpeechVoiceOption) {
    audio.current?.pause();
    audio.current = null;
    setPlaying('');
    if (playing === voice.id) return;
    const local = fallbackVoices.some(v => v.id === voice.id) ? './speech-previews/' + voice.id + '.wav' : '';
    const remote = voice.previewUrl && (assetUrl(voice.previewUrl) || voice.previewUrl);
    const play = (src: string, fallback?: string) => {
      const player = new Audio(src);
      audio.current = player;
      setPlaying(voice.id);
      const finish = () => {
        if (audio.current !== player) return;
        audio.current = null;
        setPlaying('');
      };
      const failed = () => {
        if (audio.current !== player) return;
        player.pause();
        if (fallback) return play(fallback);
        finish();
        error(new Error(fa ? 'پخش نمونه ممکن نشد.' : 'Could not play this sample.'));
      };
      player.onended = finish;
      player.onerror = failed;
      void player.play().catch(failed);
    };
    if (remote) play(remote, local);
    else if (local) play(local);
  }

  async function choose(id: string) {
    if (busy || id === active) return;
    setBusy(id);
    setSaved(undefined);
    try {
      await request('/features/speech', { voice: id }, 'PUT');
      setSaved(id);
      refresh();
    } catch (cause) {
      error(cause);
    } finally {
      setBusy(undefined);
    }
  }

  return <section className="speech-voice-settings" aria-label={t('Speech voices')}>
    <div className="speech-voice-hero">
      <div className="speech-voice-hero-icon" aria-hidden="true"><Mic size={20}/></div>
      <div>
        <strong>{t('Choose how Dorham reads your /tts messages')}</strong>
        <p>{t('English words inside Persian messages are automatically spoken smoothly by Khadijah.')}</p>
      </div>
    </div>

    <div className="speech-voice-grid" role="radiogroup" aria-label={t('Speech voice')}>
      {items.map(voice => {
        const selected = active === voice.id;
        const isFake = voice.badge?.toLowerCase() === 'fake';
        const isBilingual = Boolean(voice.bilingual || voice.badge === 'FA/EN');
        const label = (fa && voice.labelFa) ? voice.labelFa : voice.label;
        const desc = (fa && voice.descriptionFa) ? voice.descriptionFa : (voice.description || '');
        const Icon = voice.plus ? Sparkles : isBilingual ? Globe2 : isFake ? Sparkles : UserRound;
        return <div className="speech-option" key={voice.id}>
          <button
          type="button"
          role="radio"
          aria-checked={selected}
          data-voice={voice.id}
          disabled={Boolean(busy)}
          className={`speech-voice-card${selected ? ' is-selected' : ''}${isFake ? ' is-fake' : ''}${voice.plus ? ' is-plus' : ''}`}
          onClick={() => { void choose(voice.id); }}>
          <div className="speech-voice-card-top">
            <span className={`speech-voice-avatar gender-${voice.gender || 'neutral'}`} aria-hidden="true">
              <Icon size={18}/>
            </span>
            <span className="speech-voice-check" aria-hidden="true">
              {selected ? <Check size={14} strokeWidth={3}/> : null}
            </span>
          </div>
          <div className="speech-voice-title-row">
            <strong dir="auto">{label}</strong>
            {voice.default && <span className="speech-voice-badge is-default">{t('Default')}</span>}
            {voice.badge && <span className={`speech-voice-badge${isFake ? ' is-fake' : isBilingual ? ' is-bilingual' : voice.plus ? ' is-plus' : ''}`} dir="ltr">{voice.badge}</span>}
          </div>
          {desc && <small dir="auto">{desc}</small>}
          {busy === voice.id && <span className="speech-voice-saving" role="status">{t('Saving…')}</span>}
          {saved === voice.id && selected && !busy && <span className="speech-voice-saved" role="status">{t('Saved')}</span>}
        </button>
        {!voice.plus && (voice.previewUrl || ['khadijah', 'female', 'male', 'seyed_mohamad'].includes(voice.id)) &&
          <button type="button" className="speech-preview" aria-pressed={playing === voice.id}
            aria-label={(fa ? 'نمونه صدای ' : 'Preview ') + label} onClick={() => preview(voice)}>
            {playing === voice.id ? (fa ? '■ توقف' : '■ Stop') : (fa ? '▶ پخش نمونه' : '▶ Preview')}
          </button>}
        </div>;
      })}
    </div>

    {active === 'plus' && <p className="speech-voice-disclosure" role="note">
      {t('TTS Plus sends the selected message text to the configured speech provider and plays AI-generated audio.')}
    </p>}
  </section>;
}

const speechPromptSeenKey = (accountId: string) => `dorham.speech-voice-prompt-seen.v1:${accountId}`;
const seenSpeechPrompts = new Set<string>();

function readSpeechPromptSeen(accountId: string): boolean {
  if (seenSpeechPrompts.has(accountId)) return true;
  try {
    return localStorage.getItem(speechPromptSeenKey(accountId)) === '1';
  } catch {
    return false;
  }
}

export function useSpeechVoicePrompt(ready: boolean, accountId: string | undefined, speechVoices?: SpeechVoiceOption[]) {
  const [open, setOpen] = useState(false);
  const loaded = Boolean(speechVoices?.length);

  useEffect(() => {
    if (!ready || !accountId || !loaded) {
      setOpen(false);
      return;
    }
    setOpen(!readSpeechPromptSeen(accountId));
  }, [ready, accountId, loaded]);

  function close() {
    if (accountId) {
      seenSpeechPrompts.add(accountId);
      try { localStorage.setItem(speechPromptSeenKey(accountId), '1'); } catch { /* in-memory fallback */ }
    }
    setOpen(false);
  }

  return { open: Boolean(open && ready && accountId && loaded), close };
}

export function SpeechVoicePrompt({ close, error }: { close: () => void; error: (cause: unknown) => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const closeRef = useRef(close);
  closeRef.current = close;

  useLayoutEffect(() => {
    const node = dialog.current!;
    const previous = document.activeElement as HTMLElement | null;
    if (!node.open) node.showModal();
    return () => {
      if (node.open) node.close();
      if (previous?.isConnected) previous.focus();
    };
  }, []);

  return <dialog
    ref={dialog}
    aria-modal="true"
    aria-label={t('Choose your speech voice')}
    className="modal-backdrop speech-voice-prompt-backdrop"
    onCancel={e => { e.preventDefault(); closeRef.current(); }}
    onMouseDown={e => { if (e.target === e.currentTarget) closeRef.current(); }}
  >
    <div className="modal wide speech-voice-prompt-modal">
      <header>
        <div>
          <span className="eyebrow">{t('SPEECH VOICES')}</span>
          <h2>{t('Choose your speech voice')}</h2>
        </div>
        <button type="button" title={t('Close dialog')} aria-label={t('Close dialog')} className="icon-button" onClick={close}><X/></button>
      </header>
      <p className="speech-voice-prompt-lead">
        {t('Everyone was reset to Khadijah. Listen to a preview and pick the voice you prefer — you can change it anytime in Settings → Speech voices.')}
      </p>
      <SpeechVoiceSettings error={error}/>
      <div className="speech-voice-prompt-actions">
        <button type="button" className="primary" onClick={close}>{t('Done')}</button>
      </div>
    </div>
  </dialog>;
}
