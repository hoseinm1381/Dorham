import { useLayoutEffect, useRef } from 'react';
import { Sparkles, Check, History } from 'lucide-react';
import { dismissUiMigrationPrompt, type UiMode } from './ui-mode';
import { t } from './i18n';

export function UiModePrompt({ open }: { open: boolean }) {
  const dialog = useRef<HTMLDialogElement>(null);

  useLayoutEffect(() => {
    const node = dialog.current;
    if (!node) return;
    if (open && !node.open) node.showModal();
    else if (!open && node.open) node.close();
  }, [open]);

  if (!open) return null;

  function choose(mode: UiMode) {
    dismissUiMigrationPrompt(mode);
  }

  return (
    <dialog
      ref={dialog}
      aria-modal="true"
      aria-label={t('Welcome to Dorham 2.0')}
      className="modal-backdrop ui-migration-backdrop"
      onCancel={e => {
        e.preventDefault();
      }}
    >
      <div className="modal wide ui-migration-modal">
        <div className="ui-migration-badge">
          <Sparkles size={15} />
          <span>{t('DORHAM 2.0.0')}</span>
        </div>
        <h2>{t('Welcome to the new Dorham 2.0 interface')}</h2>
        <p className="ui-migration-lead">
          {t(
            'We rebuilt Dorham from the ground up with a modern Discord-style experience, collapsible categories, voice text chat, and floating profile cards. Choose which look you prefer — you can switch anytime in Settings → Appearance.'
          )}
        </p>

        <div className="ui-migration-choices">
          <button
            type="button"
            className="ui-choice-card recommended"
            data-testid="choose-discord-ui"
            onClick={() => choose('discord')}
          >
            <div className="ui-choice-preview discord-preview" aria-hidden="true">
              <div className="prev-rail">
                <span className="prev-dot active" />
                <span className="prev-dot" />
                <span className="prev-dot" />
              </div>
              <div className="prev-side">
                <span className="prev-bar title" />
                <span className="prev-bar" />
                <span className="prev-bar active" />
                <span className="prev-bar" />
                <span className="prev-dock" />
              </div>
              <div className="prev-main">
                <span className="prev-head" />
                <span className="prev-msg" />
                <span className="prev-msg short" />
                <span className="prev-input" />
              </div>
            </div>
            <div className="ui-choice-info">
              <strong>
                {t('New Discord-style UI')}
                <span className="ui-choice-pill">{t('Recommended')}</span>
              </strong>
              <small>
                {t('Modern dark/ash/onyx/light themes, floating user dock, voice grid, and quick profile popouts.')}
              </small>
            </div>
            <span className="ui-choice-cta primary">
              <Check size={16} />
              {t('Switch to New UI')}
            </span>
          </button>

          <button
            type="button"
            className="ui-choice-card"
            data-testid="choose-legacy-ui"
            onClick={() => choose('legacy')}
          >
            <div className="ui-choice-preview legacy-preview" aria-hidden="true">
              <div className="prev-rail">
                <span className="prev-dot active" />
                <span className="prev-dot" />
              </div>
              <div className="prev-side">
                <span className="prev-bar title" />
                <span className="prev-bar active" />
                <span className="prev-bar" />
              </div>
              <div className="prev-main">
                <span className="prev-head" />
                <span className="prev-msg" />
                <span className="prev-msg short" />
                <span className="prev-input" />
              </div>
            </div>
            <div className="ui-choice-info">
              <strong>{t('Stay on Legacy UI (1.x)')}</strong>
              <small>
                {t('Keep the classic Dorham layout and color palettes you are already used to.')}
              </small>
            </div>
            <span className="ui-choice-cta secondary">
              <History size={16} />
              {t('Keep Legacy UI')}
            </span>
          </button>
        </div>
      </div>
    </dialog>
  );
}
