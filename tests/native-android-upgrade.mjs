// Run from the repo root with node --import tsx tests/native-android-upgrade.mjs.
// Only synthetic accounts and the isolated Go fixture are used. Android Keystore
// and OS installation still require a separate device test.
import {spawn} from 'node:child_process';
import {completeRecovery} from './browser/recovery-helper.ts';
import {chromium, expect} from '@playwright/test';
import zip from 'yauzl';
import {readFile} from 'node:fs/promises';

const origin = 'http://127.0.0.1:3101';
const nonce = crypto.randomUUID();
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const ready = () => fetch(origin + '/ready', { signal: AbortSignal.timeout(1000) })
  .then(r => r.ok).catch(() => false);

async function assets() {
  const data = new Map();
  return new Promise((resolve, reject) => {
    zip.open('artifacts/v264/android/Dorham-2.6.4-Android.apk', {lazyEntries:true}, (err, apk) => {
      if (err) return reject(err);
      apk.on('error', reject);
      apk.on('end', () => resolve(data));
      apk.on('entry', entry => {
        if (!/^assets\/public\/(index\.html|assets\/.*\.(js|css))$/.test(entry.fileName)) return apk.readEntry();
        apk.openReadStream(entry, (error, stream) => {
          if (error) return reject(error);
          const chunks = [];
          stream.on('error', reject);
          stream.on('data', bytes => chunks.push(bytes));
          stream.on('end', () => {
            data.set(entry.fileName.slice('assets/public'.length), Buffer.concat(chunks));
            apk.readEntry();
          });
        });
      });
      apk.readEntry();
    });
  });
}

const bundle = await assets();
if (await ready()) throw Error('Port 3101 is already in use');
const fixture = spawn(process.execPath, ['tests/e2e-go-server.mjs'], {
  env: {...process.env, DORHAM_GO_FIXTURE_BINARY:'artifacts/v270/fixture.exe', DORHAM_FIXTURE_NONCE:nonce},
  windowsHide:true, stdio:'inherit'
});
const stopped = new Promise(resolve => fixture.once('exit', resolve));
let browser;
try {
  for (let i = 0; i < 60 && fixture.exitCode === null && !(await ready()); i++) await sleep(200);
  if (fixture.exitCode !== null || !(await ready())) throw Error('Local fixture unavailable');
  browser = await chromium.launch({channel:'chrome'});
  const ctx = await browser.newContext({viewport:{width:390,height:844},isMobile:true,hasTouch:true});
  await ctx.addInitScript(() => {
    if (location.origin !== 'http://127.0.0.1:3101') return;
    localStorage.setItem('dorham.server', location.origin);
    window.androidBridge = {};
    const methods = {
      DorhamSecrets:['get','set'], DorhamFiles:['pendingShare','readShare','dismissShare','addListener'],
      DorhamNotifications:['status','addListener'], DorhamUpdates:['info','check','addListener']
    };
    window.Capacitor = {
      PluginHeaders: Object.entries(methods).map(([name, ms]) => ({
        name, methods:ms.map(name => ({name, rtype:'promise'}))
      })),
      nativeCallback: () => 1,
      nativePromise: async (name, method, args) => {
        if (name === 'DorhamSecrets') {
          if (method === 'get') return {value:sessionStorage.getItem('test-only')};
          if (args.value) sessionStorage.setItem('test-only',args.value);
          else sessionStorage.removeItem('test-only');
        }
        return {};
      }
    };
  });
  await ctx.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    const key = url.pathname === '/' ? '/index.html' : url.pathname;
    if (!bundle.has(key)) return route.continue();
    const contentType = key.endsWith('html') ? 'text/html' : key.endsWith('js') ? 'application/javascript' : 'text/css';
    return route.fulfill({body:bundle.get(key), contentType});
  });
  const page = await ctx.newPage();
  const user = `Mob${Date.now().toString().slice(-6)}`;
  await page.goto(origin);
  await page.getByRole('button', { name: 'Create an account', exact: true }).click();
  await page.getByLabel('Display name', { exact: true }).fill(user);
  await page.getByLabel('Username', { exact: true }).fill(user);
  await page.getByLabel('Password', { exact: true }).fill('correct-horse-123');
  await page.getByRole('button', { name: 'Create account', exact: true }).click();
  await completeRecovery(page);
  const whatsNew = page.getByRole('dialog', { name: /What’s new/ });
  if (await whatsNew.isVisible({ timeout: 2500 }).catch(() => false)) {
    await whatsNew.getByRole('button', { name: 'Continue', exact: true }).click();
  }

  // Verify full-width main area and visible bottom nav
  const mainBox = await page.locator('.main').boundingBox();
  expect(mainBox.width).toBeGreaterThanOrEqual(380);
  await expect(page.locator('.discord-mobile-nav')).toBeVisible();


  // Open slide-out drawer and create a server
  await page.getByRole('button', { name: 'Servers', exact: true }).click();
  await expect(page.locator('.app')).toHaveClass(/nav-open/);


  await page.getByRole('button', { name: 'Create a server', exact: true }).click();
  await page.getByLabel('Server name', { exact: true }).fill('Mobile Squad');
  await page.getByRole('button', { name: 'Create space', exact: true }).click();
  await page.getByRole('button', { name: 'Open Mobile Squad', exact: true }).click();
  await page.locator('.discord-channel-main').first().click();

  const composer = page.locator('.composer textarea');
  await composer.fill('Hello from Discord Mobile 2.0.2!');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.locator('[data-testid="message"]').last()).toContainText('Hello from Discord Mobile 2.0.2!');


  await composer.fill('Draft 264 before upgrading');
  await page.waitForFunction(() => localStorage.getItem('dorham-drafts-v1')?.includes('Draft 264 before upgrading'));
  const migration = await readFile('apps/android/android/native/src/main/kotlin/com/dorham/chat/LegacyReader.kt','utf8');
  const source=migration.split('const val LEGACY_READ = """')[1].split('"""')[0];
  const owner=await page.evaluate(() => localStorage.getItem('dorham-account:'+location.origin));
  expect(owner).toBeTruthy();
  await page.evaluate(async () => {
    const uid=localStorage.getItem('dorham-account:'+location.origin);
    const scope=JSON.stringify([location.origin,uid]);
    const db=await new Promise((ok,fail)=>{
      const req=indexedDB.open('dorham-local-content');
      req.onerror=fail;req.onsuccess=()=>ok(req.result);
    });
    const tx=db.transaction('content','readwrite');
    const blob=new File([new Uint8Array(140000)],'offline.txt');
    const records=[['upload','chat',{file:blob,requestId:'upload-test'}],['media','full:'+crypto.randomUUID(),blob],
      ['outbox','messages',[{conversationId:'chat',requestId:'request1',content:'Confirm before sending'}]]];
    for(const [kind,id,data] of records)tx.objectStore('content').put({key:JSON.stringify([scope,kind,id]),scope,kind,id,data});
    await new Promise((ok,fail)=>{tx.oncomplete=ok;tx.onerror=fail});
    db.close();
  });
  async function extract(uid) {
    await page.evaluate(source+'('+JSON.stringify(uid)+','+JSON.stringify(origin)+')');
    const rows=[];
    for(let i=0;i<100;i++){
      await page.waitForFunction(()=>window.row!=null);
      const row=await page.evaluate(()=>window.row);
      if(row.kind==='done')return rows;
      expect(row.kind).not.toBe('error');
      rows.push(row);
      await page.evaluate(()=>window.nextRecord());
    }
    throw Error('Legacy reader did not finish');
  }
  expect(await extract('different-user')).toEqual([]);
  const rows=await extract(owner);
  expect(rows.some(r=>r.kind==='draft' && r.draft.text==='Draft 264 before upgrading')).toBeTruthy();
  expect(rows.some(r=>r.kind==='outbox' && r.message.requestId==='request1')).toBeTruthy();
  expect(rows.some(r=>r.kind==='upload' && r.meta.name==='offline.txt')).toBeTruthy();
  expect(rows.filter(r=>r.kind==='bytes').reduce((n,r)=>n+Buffer.from(r.value,'base64').length,0)).toBeGreaterThanOrEqual(280000);
  console.log('2.6.4 scoped storage extraction passed');
  const seed = await page.evaluate(() => sessionStorage.getItem('test-only'));
  expect(seed).toBeTruthy();
  await ctx.close();
  await browser.close();
  browser=undefined;
  const ui = process.argv.includes('--ui');
  const gradle = spawn('cmd.exe', ['/d','/c','.tools\\gradle\\gradle-8.14.3\\bin\\gradle.bat',
    '-p','apps/android/android','--offline','--daemon','--max-workers=1','-Pkotlin.compiler.execution.strategy=in-process',
    '-PnativeOnly', ...(ui ? ['-PnativeUiTests'] : []), ':native:testDebugUnitTest',
    ...(ui ? ['--tests', 'com.dorham.chat.NativeUiTest', '--tests', 'com.dorham.chat.GameParityUiTest', '--tests', 'com.dorham.chat.RestorationUiTest'] : [])], {
      env:{...process.env,DORHAM_NATIVE_TEST:'1',DORHAM_TEST_264_USER:user,DORHAM_TEST_264_SEED:seed},
      stdio:'inherit', windowsHide:true
    });
  const code = await new Promise(resolve => gradle.once('exit', resolve));
  if (code !== 0) throw Error('Kotlin verification failed');
} finally {
  await browser?.close();
  await fetch(origin + '/__fixture/' + nonce, {
    method:'POST', headers:{'Content-Type':'application/json'},
    body:JSON.stringify({op:'shutdown'}), signal:AbortSignal.timeout(3000)
  }).catch(() => fixture.kill());
  if (await stopped !== 0) process.exitCode = 1;
}
