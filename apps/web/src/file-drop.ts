import { useEffect, useRef, useState, type RefObject } from 'react';

function isFileDrag(event: DragEvent) {
  const transfer = event.dataTransfer;
  return Boolean(transfer && (transfer.types.includes('Files') || transfer.files.length));
}

export function preventFileNavigation(event: DragEvent) {
  if (isFileDrag(event) && !(event.target instanceof HTMLInputElement && event.target.type === 'file')) {
    event.preventDefault();
  }
}

export function useChatFileDrop(
  composer: RefObject<HTMLDivElement | null>,
  enabled: boolean,
  receive: (files: File[]) => void,
) {
  const [target, setTarget] = useState<HTMLElement | null>(null);
  const receiveRef = useRef(receive);
  receiveRef.current = receive;
  useEffect(() => {
    const chat = composer.current?.closest('main');
    if (!chat || !enabled) return;
    let leave: ReturnType<typeof setTimeout>;
    const reset = () => { clearTimeout(leave); setTarget(null); };
    const accepts = (event: DragEvent) => isFileDrag(event) && composer.current?.getClientRects().length &&
      (event.target instanceof Element && !event.target.closest('dialog:modal, [role="dialog"]'));
    const hover = (event: DragEvent) => {
      if (!accepts(event)) { reset(); return; }
      event.preventDefault();
      event.dataTransfer!.dropEffect = 'copy';
      setTarget(chat);
      clearTimeout(leave);
      leave = setTimeout(reset, 1200);
    };
    const exit = (event: DragEvent) => {
      if (!isFileDrag(event) || (event.relatedTarget instanceof Node && chat.contains(event.relatedTarget))) return;
      clearTimeout(leave);
      // A move between chat children can report no related target.
      leave = setTimeout(reset, 80);
    };
    const drop = (event: DragEvent) => {
      reset();
      if (!accepts(event)) return;
      event.preventDefault();
      receiveRef.current(Array.from(event.dataTransfer!.files));
    };
    chat.addEventListener('dragover', hover);
    chat.addEventListener('dragleave', exit);
    chat.addEventListener('drop', drop);
    window.addEventListener('dragend', reset);
    window.addEventListener('blur', reset);
    return () => {
      clearTimeout(leave);
      chat.removeEventListener('dragover', hover);
      chat.removeEventListener('dragleave', exit);
      chat.removeEventListener('drop', drop);
      window.removeEventListener('dragend', reset);
      window.removeEventListener('blur', reset);
    };
  }, [composer, enabled]);
  return enabled ? target : null;
}
