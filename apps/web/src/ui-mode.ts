import { useSyncExternalStore } from 'react';

export type UiMode = 'discord' | 'legacy';
export type DiscordTheme = 'dark' | 'ash' | 'onyx' | 'light';

const UI_MODE_KEY = 'dorham.ui-mode';
const UI_CHOICE_V2_KEY = 'dorham.ui-choice-v2';
const DISCORD_THEME_KEY = 'dorham.discord-theme';
const WHATS_NEW_KEY = 'dorham.whats-new-seen';

const listeners = new Set<() => void>();
function emit() {
  for (const fn of listeners) fn();
}

function readStorage(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStorage(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* ignore in private mode */
  }
}

function hasLegacyFootprint(): boolean {
  const seen = readStorage(WHATS_NEW_KEY);
  if (seen && seen.localeCompare('2.0.0', undefined, { numeric: true }) < 0) {
    return true;
  }
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (!k) continue;
      if (
        k === 'dorham.palette' ||
        k === 'dorham-members-collapsed' ||
        k === 'dorham.language' ||
        k.startsWith('dorham.drafts.') ||
        k.startsWith('dorham.session')
      ) {
        return true;
      }
    }
  } catch {
    /* ignore */
  }
  return false;
}

let currentMode: UiMode = (() => {
  const stored = readStorage(UI_MODE_KEY);
  if (stored === 'discord' || stored === 'legacy') return stored;
  // If this device has a pre-2.0.0 footprint and hasn't chosen yet, keep legacy until they answer the popup
  if (readStorage(UI_CHOICE_V2_KEY) !== 'done' && hasLegacyFootprint()) {
    return 'legacy';
  }
  return 'discord';
})();

let currentDiscordTheme: DiscordTheme = (() => {
  const stored = readStorage(DISCORD_THEME_KEY);
  if (stored === 'dark' || stored === 'ash' || stored === 'onyx' || stored === 'light') return stored;
  return 'dark';
})();

let promptPending = readStorage(UI_CHOICE_V2_KEY) !== 'done' && hasLegacyFootprint();

export function applyUiAttributes() {
  if (typeof document === 'undefined') return;
  document.documentElement.dataset.ui = currentMode;
  document.documentElement.dataset.discordTheme = currentDiscordTheme;
}

export function getUiMode(): UiMode {
  return currentMode;
}

export function getDiscordTheme(): DiscordTheme {
  return currentDiscordTheme;
}

export function isUiMigrationPromptPending(): boolean {
  return promptPending;
}

export function setUiMode(mode: UiMode, markChosen = true) {
  currentMode = mode;
  writeStorage(UI_MODE_KEY, mode);
  if (markChosen) {
    promptPending = false;
    writeStorage(UI_CHOICE_V2_KEY, 'done');
  }
  applyUiAttributes();
  emit();
}

export function setDiscordTheme(theme: DiscordTheme) {
  currentDiscordTheme = theme;
  writeStorage(DISCORD_THEME_KEY, theme);
  applyUiAttributes();
  emit();
}

export function markNewUserUiDefault() {
  currentMode = 'discord';
  promptPending = false;
  writeStorage(UI_MODE_KEY, 'discord');
  writeStorage(UI_CHOICE_V2_KEY, 'done');
  applyUiAttributes();
  emit();
}

export function dismissUiMigrationPrompt(choice: UiMode) {
  setUiMode(choice, true);
}

function subscribe(cb: () => void) {
  listeners.add(cb);
  return () => {
    listeners.delete(cb);
  };
}

export function useUiMode(): UiMode {
  return useSyncExternalStore(subscribe, getUiMode, () => 'discord');
}

export function useDiscordTheme(): DiscordTheme {
  return useSyncExternalStore(subscribe, getDiscordTheme, () => 'dark');
}

export function useUiMigrationPrompt(): boolean {
  return useSyncExternalStore(subscribe, isUiMigrationPromptPending, () => false);
}
