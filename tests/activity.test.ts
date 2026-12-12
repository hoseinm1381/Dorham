import { expect, it } from 'vitest';
import { alertAllowed, matches, settingsMatch } from '../apps/web/src/activity';
import { DraftStore } from '../apps/web/src/drafts';

it('matches normalized bilingual settings and unordered channel keywords', () => {
  expect(settingsMatch('audio','Audio','صدا','ميكروفون')).toBe(true);
  expect(settingsMatch('security','Account','حساب','recovery')).toBe(true);
  expect(matches('#Game ۱۲ · Friends', 'friends game12')).toBe(true);
  expect(matches('Friends','unknown')).toBe(false);
});
it('respects timed mutes and restores the underlying preference', () => {
  expect(alertAllowed(undefined,false)).toBe(false);
  expect(alertAllowed(undefined,true)).toBe(true);
  expect(alertAllowed({mode:'all',until:50},true,49)).toBe(false);
  expect(alertAllowed({mode:'all',until:50},false,50)).toBe(true);
  expect(alertAllowed({mode:'important',until:0},false)).toBe(false);
  expect(alertAllowed({mode:'silent',until:0},true)).toBe(false);
});
it('preserves independent edits and explicit clears across old tabs', () => {
  let value: string | null = null;
  const store = {getItem:()=>value,setItem:(_:string,s:string)=>{value=s;},removeItem:()=>{value=null;}};
  const a = new DraftStore(store), b = new DraftStore(store);
  const x = a.key('user','origin','first'), y = a.key('user','origin','second');
  a.set(x,{...a.get(x),text:'keep me'}); a.flush();
  b.flush();
  expect(new DraftStore(store).get(x).text).toBe('keep me');
  b.set(y,{...b.get(y),text:'another'}); b.flush();
  a.set(x,{...a.get(x),text:''}); a.flush();
  expect(new DraftStore(store).get(y).text).toBe('another');
  expect(new DraftStore(store).get(x).text).toBe('');
  a.clear('user','origin');
  expect(value).toBeNull();
});
