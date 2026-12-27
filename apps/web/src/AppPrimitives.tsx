import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { ArrowRight, X } from 'lucide-react';
import { t as tr } from './i18n';

export function IconButton({
  title,
  children,
  onClick,
  active = false,
  danger = false,
  disabled = false,
  popup,
}: {
  title: string;
  children: ReactNode;
  onClick?: () => void;
  active?: boolean;
  danger?: boolean;
  disabled?: boolean;
  popup?: 'dialog';
}) {
  return (
    <button
      type="button"
      aria-haspopup={popup}
      title={title}
      aria-label={title}
      className={`icon-button ${active ? 'active' : ''} ${danger ? 'danger' : ''}`}
      onClick={onClick}
      disabled={disabled}
    >
      {children}
    </button>
  );
}

export function Modal({
  title,
  children,
  close,
  wide = false,
}: {
  title: string;
  children: ReactNode;
  close: () => void;
  wide?: boolean;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const closeRef = useRef(close);
  closeRef.current = close;

  useLayoutEffect(() => {
    const node = dialog.current!;
    const previous = document.activeElement as HTMLElement | null;
    node.showModal();
    return () => {
      node.close();
      if (previous?.isConnected) previous.focus();
    };
  }, []);

  return (
    <dialog
      ref={dialog}
      aria-modal="true"
      aria-label={title}
      className="modal-backdrop"
      onCancel={e => {
        e.preventDefault();
        closeRef.current();
      }}
      onMouseDown={e => {
        if (e.target === e.currentTarget) closeRef.current();
      }}
    >
      <div className={`modal ${wide ? 'wide' : ''}`}>
        <header>
          <div>
            <span className="eyebrow">{tr('YOUR SPACE')}</span>
            <h2>{title}</h2>
          </div>
          <IconButton title={tr('Close dialog')} onClick={close}>
            <X />
          </IconButton>
        </header>
        {children}
      </div>
    </dialog>
  );
}

export function SimpleForm({
  label,
  placeholder,
  button,
  submit,
  error,
}: {
  label: string;
  placeholder: string;
  button: string;
  submit: (value: string) => Promise<unknown>;
  error: (e: unknown) => void;
}) {
  const [value, setValue] = useState('');
  const [busy, setBusy] = useState(false);

  return (
    <form
      className="simple-form"
      onSubmit={e => {
        e.preventDefault();
        setBusy(true);
        void submit(value).catch(error).finally(() => setBusy(false));
      }}
    >
      <label>
        {label}
        <input
          required
          value={value}
          placeholder={placeholder}
          onChange={e => setValue(e.target.value)}
          maxLength={500}
        />
      </label>
      <button className="primary" disabled={busy}>
        {busy ? tr('Working…') : button}
        <ArrowRight size={17} />
      </button>
    </form>
  );
}
