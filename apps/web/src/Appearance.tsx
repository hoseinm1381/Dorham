import { useState } from 'react';
import { Check, Sparkles, History } from 'lucide-react';
import { t } from './i18n';
import {
  applyUiAttributes,
  setDiscordTheme,
  setUiMode,
  useDiscordTheme,
  useUiMode,
  type DiscordTheme,
} from './ui-mode';
import './appearance.css';

const palettes = { default: 'Dorham', ocean: 'Ocean', forest: 'Forest', ember: 'Ember', dusk: 'Dusk', contrast: 'High contrast' } as const;
type Palette = keyof typeof palettes;
const key = 'dorham.palette';

const discordThemes: Record<DiscordTheme, { label: string; rail: string; side: string; main: string; accent: string }> = {
  dark: { label: 'Dark', rail: '#121214', side: '#1a1a1e', main: '#202025', accent: '#5865f2' },
  ash: { label: 'Ash', rail: '#1c1d22', side: '#23242a', main: '#2b2d31', accent: '#5865f2' },
  onyx: { label: 'Onyx', rail: '#060608', side: '#0d0d10', main: '#121215', accent: '#5865f2' },
  light: { label: 'Light', rail: '#e3e5e8', side: '#f2f3f5', main: '#ffffff', accent: '#5865f2' },
};

function storedPalette(): Palette {
  try {
    const value = localStorage.getItem(key);
    if (value && Object.hasOwn(palettes, value)) return value as Palette;
  } catch { /* Storage can be unavailable in private sessions. */ }
  return 'default';
}

const textKey = 'dorham.large-text';
function largeText() { try { return localStorage.getItem(textKey) === 'true'; } catch { return false; } }

export function initializeAppearance() {
  document.documentElement.dataset.palette = storedPalette();
  document.documentElement.dataset.largeText = String(largeText());
  applyUiAttributes();
}

export function AppearanceSettings() {
  const [active, setActive] = useState(storedPalette);
  const [large, setLarge] = useState(largeText);
  const uiMode = useUiMode();
  const discordTheme = useDiscordTheme();

  return (
    <div className="appearance-settings-wrap">
      <fieldset className="app-palettes ui-mode-selector">
        <legend>{t('Interface style')}</legend>
        <div className="ui-mode-grid">
          <button
            type="button"
            className={`ui-mode-option ${uiMode === 'discord' ? 'selected' : ''}`}
            data-testid="settings-ui-discord"
            aria-pressed={uiMode === 'discord'}
            onClick={() => setUiMode('discord')}
          >
            <Sparkles size={18} />
            <span>
              <strong>{t('Discord 2.0 (New)')}</strong>
              <small>{t('Modern Discord-style layout, floating user dock, voice grid, and profile cards.')}</small>
            </span>
            {uiMode === 'discord' && <Check size={16} className="ui-mode-check" />}
          </button>
          <button
            type="button"
            className={`ui-mode-option ${uiMode === 'legacy' ? 'selected' : ''}`}
            data-testid="settings-ui-legacy"
            aria-pressed={uiMode === 'legacy'}
            onClick={() => setUiMode('legacy')}
          >
            <History size={18} />
            <span>
              <strong>{t('Legacy (1.x)')}</strong>
              <small>{t('Classic Dorham interface and original color palettes.')}</small>
            </span>
            {uiMode === 'legacy' && <Check size={16} className="ui-mode-check" />}
          </button>
        </div>
      </fieldset>

      {uiMode === 'discord' ? (
        <fieldset className="app-palettes">
          <legend>{t('Discord theme')}</legend>
          <div className="palette-grid">
            {(Object.keys(discordThemes) as DiscordTheme[]).map(id => {
              const sw = discordThemes[id];
              return (
                <label key={id} className="palette-choice">
                  <input
                    type="radio"
                    name="discord-theme"
                    checked={discordTheme === id}
                    onChange={() => setDiscordTheme(id)}
                  />
                  <span
                    className="palette-preview discord-swatch"
                    style={{
                      ['--sw-rail' as string]: sw.rail,
                      ['--sw-side' as string]: sw.side,
                      ['--sw-main' as string]: sw.main,
                      ['--sw-accent' as string]: sw.accent,
                    }}
                    aria-hidden="true"
                  >
                    <span className="palette-preview-rail" style={{ background: sw.rail }}>
                      <i style={{ background: sw.accent }} />
                      <i />
                    </span>
                    <span className="palette-preview-sidebar" style={{ background: sw.side }}>
                      <i />
                      <i />
                      <i />
                    </span>
                    <span className="palette-preview-chat" style={{ background: sw.main }}>
                      <i className="palette-preview-heading" />
                      <i className="palette-preview-message" />
                      <i className="palette-preview-message" />
                      <i className="palette-preview-composer" />
                    </span>
                  </span>
                  <span className="palette-name">
                    {t(sw.label)}
                    <span className="palette-selected" aria-hidden="true">
                      <Check size={13} />
                    </span>
                  </span>
                </label>
              );
            })}
          </div>
        </fieldset>
      ) : (
        <fieldset className="app-palettes">
          <legend>{t('Color palette')}</legend>
          <div className="palette-grid">
            {(Object.keys(palettes) as Palette[]).map(id => (
              <label key={id} className="palette-choice">
                <input
                  type="radio"
                  name="color-palette"
                  checked={active === id}
                  onChange={() => {
                    setActive(id);
                    document.documentElement.dataset.palette = id;
                    try { localStorage.setItem(key, id); } catch { /* The palette still applies for this session. */ }
                  }}
                />
                <span className="palette-preview" data-swatch={id} aria-hidden="true">
                  <span className="palette-preview-rail"><i /><i /></span>
                  <span className="palette-preview-sidebar"><i /><i /><i /></span>
                  <span className="palette-preview-chat">
                    <i className="palette-preview-heading" /><i className="palette-preview-message" />
                    <i className="palette-preview-message" /><i className="palette-preview-composer" />
                  </span>
                </span>
                <span className="palette-name">
                  {t(palettes[id])}
                  <span className="palette-selected" aria-hidden="true"><Check size={13} /></span>
                </span>
              </label>
            ))}
          </div>
        </fieldset>
      )}

      <label className="check-row">
        <input
          type="checkbox"
          checked={large}
          onChange={event => {
            const value = event.target.checked;
            setLarge(value);
            document.documentElement.dataset.largeText = String(value);
            try { localStorage.setItem(textKey, String(value)); } catch { /* Use the setting for this session. */ }
          }}
        />
        {t('Larger chat text')}
      </label>
    </div>
  );
}
