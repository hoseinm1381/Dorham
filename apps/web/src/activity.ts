import { normalizePeopleSearch } from '../../../packages/contracts/src/persian';

export type AlertRule = { mode: 'all' | 'important' | 'silent'; until: number };
export type Reading = { id: string; offset: number };
type Activity = { recent: string[]; reading: Record<string, Reading>; flagged: Record<string, string>; alerts: Record<string, AlertRule> };
const cache = new Map<string, Activity>();
const prefix = 'dorham-activity-v1:';
export function activity(scope: string): Activity {
  let data = cache.get(scope);
  if (!data) {
    data = { recent: [], reading: {}, flagged: {}, alerts: {} };
    try {
      const raw = JSON.parse(localStorage.getItem(prefix + scope) || 'null');
      if (Array.isArray(raw?.recent) && raw.reading && raw.flagged && raw.alerts) data = raw;
    } catch { /* Local storage may be unavailable. */ }
    cache.set(scope, data!);
  }
  return data!;
}
if (typeof window !== 'undefined') window.addEventListener('storage', e => {
  if (e.key?.startsWith(prefix)) cache.delete(e.key.slice(prefix.length));
});
export function changeActivity(scope: string, update: (data: Activity) => void) {
  if (!scope) return;
  const data = activity(scope);
  update(data);
  try { localStorage.setItem(prefix + scope, JSON.stringify(data)); } catch { /* Keep session preference. */ }
}
export function alertAllowed(rule: AlertRule | undefined, important: boolean, now = Date.now()) {
  return !rule ? important : rule.until <= now && (rule.mode === 'all' || rule.mode === 'important' && important);
}
export function matches(text: string, query: string) {
  const name = normalizePeopleSearch(text);
  return query.trim().split(/\s+/).every(part => name.includes(normalizePeopleSearch(part)));
}
const terms: Record<string, string> = {
  audio: 'mic microphone input output speakers volume noise push to talk hotkeys headset میکروفون صدا نویز هدفون کلید',
  overlay: 'windows overlay scale shape position بازی اندازه مکان پوشش',
  security: 'password recovery codes reset login رمز عبور بازیابی ورود',
  notifications: 'notifications alert sound mute اعلان هشدار بی صدا',
  storage: 'download folder media cache data files دانلود فایل حافظه پوشه',
  profile: 'avatar picture name bio عکس نام پروفایل', appearance: 'theme dark light legacy discord layout تم ظاهر رنگ',
  privacy: 'block blocked مسدود حریم خصوصی', language: 'english persian فارسی زبان', updates: 'updates version changelog نسخه تغییرات',
  permissions: 'roles access اجازه دسترسی نقش', invites: 'invite link public id دعوت عمومی شناسه',
  members: 'users ban kick mute کاربران اعضا اخراج', channels: 'voice text category کانال دسته'
};
export function settingsMatch(id: string, label: string, translated: string, query: string) {
  return matches([id, label, translated, terms[id]].join(' '), query);
}
