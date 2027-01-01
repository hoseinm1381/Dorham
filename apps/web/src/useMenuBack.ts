import { useLayoutEffect, useRef, type RefObject } from 'react';

// Only the last opened popup in the active dialog may consume Back.
const menus: Array<() => boolean> = [];

function dismiss(event: Event) {
  if (event.defaultPrevented || (event instanceof KeyboardEvent && event.key !== 'Escape')) return;
  for (let i = menus.length - 1; i >= 0; i--) {
    if (menus[i]()) {
      event.preventDefault();
      event.stopImmediatePropagation();
      return;
    }
  }
}

export function useMenuBack(root: RefObject<HTMLElement | null>, open: boolean, back: () => void) {
  const latest = useRef(back);
  useLayoutEffect(() => { latest.current = back; });
  useLayoutEffect(() => {
    if (!open) return;
    const handle = () => {
      const node = root.current;
      if (!node?.isConnected || !node.getClientRects().length) return false;
      const active = document.activeElement?.closest('dialog[open]') ?? Array.from(document.querySelectorAll('dialog[open]')).at(-1) ?? null;
      if (node.closest('dialog[open]') !== active) return false;
      latest.current();
      return true;
    };
    menus.push(handle);
    window.addEventListener('dorham-menu-back', dismiss);
    window.addEventListener('keydown', dismiss, true);
    return () => {
      menus.splice(menus.indexOf(handle), 1);
      if (!menus.length) {
        window.removeEventListener('dorham-menu-back', dismiss);
        window.removeEventListener('keydown', dismiss, true);
      }
    };
  }, [open, root]);
}
