// Run from the repo root with node --import tsx tests/android-return-upgrade.mjs.
// Only synthetic accounts and the isolated Go fixture are used. Android Keystore
// and OS installation still require a separate device test.
import {spawn} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {chromium, expect} from '@playwright/test';
import zip from 'yauzl';


const origin = 'http://127.0.0.1:3101';
const nonce = crypto.randomUUID();
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const ready = () => fetch(origin + '/ready', { signal: AbortSignal.timeout(1000) })
  .then(r => r.ok).catch(() => false);

async function assets() {
  const data = new Map();
  return new Promise((resolve, reject) => {
    zip.open('artifacts/v280/Dorham-2.8.0-Android.apk', {lazyEntries:true}, (err, apk) => {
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
  const server = 'https://dorhamapp.ir', web = 'https://localhost';
  async function post(path, body) {
    const r = await fetch(origin+'/api/v1/auth/'+path, {
      method:'POST', headers:{Origin:web,'Content-Type':'application/json','X-Dorham-Native':'1'},
      body: JSON.stringify({requestId:crypto.randomUUID(), ...body})
    });
    if (!r.ok) throw Error(path+' failed '+r.status);
    return r.json();
  }
  for (const mode of ['plain','pending','signedOut']) {
    const username = 'Upgrade'+crypto.randomUUID().slice(0,8);
    const account = mode === 'signedOut' ? null : await post('register', {
      username,displayName:username,language:'en-US',password:'correct-horse-123'
    });
    let saved = account?.refreshToken || null;
    if (account && !saved) throw Error('Missing native token');
    if (mode === 'pending') {
      const rotation = {id:crypto.randomUUID(),proof:randomBytes(32).toString('base64url')};
      // Simulate the server committing the refresh just before 2.7.4 stops.
      await post('refresh-safe',{requestId:rotation.id,retryProof:rotation.proof,refreshToken:saved});
      saved = JSON.stringify({token:saved,rotation});
    }
    const ctx = await browser.newContext({viewport:{width:390,height:844},isMobile:true,hasTouch:true});
    let cleared = false, unexpected = false, renewals = 0;
    await ctx.exposeFunction('bridgeTest', async (name, method, args) => {
      if (name !== 'DorhamSecrets') return {};
      if (method === 'previousClient') return {nativeClient:true,signedIn:!!saved,autoUpdate:false};
      if (method === 'get') return {value:saved};
      if (method === 'set') { saved=args.value; if (!saved) cleared=true; }
      return {};
    });
    await ctx.addInitScript(() => {
      if (location.origin !== 'https://localhost') return;
      if (!localStorage.getItem('dorham.return-from-27')) {
        localStorage.setItem('dorham.server','https://old.invalid');
        localStorage.setItem('dorham-account:https://dorhamapp.ir','wrong-account');
      }
      window.androidBridge = {};
      const methods = {DorhamSecrets:['previousClient','get','set'],DorhamRoute:['select'],
        DorhamFiles:['pendingShare','readShare','dismissShare','addListener'],DorhamNotifications:['consumeLink','status','addListener'],
        DorhamUpdates:['info','check','addListener']};
      window.Capacitor = {
        PluginHeaders:Object.entries(methods).map(([name,ms])=>({name,methods:ms.map(name=>({name,rtype:'promise'}))})),
        nativeCallback:()=>1, nativePromise:window.bridgeTest
      };
    });
    await ctx.routeWebSocket('**/*', ws => ws.close());
    await ctx.route('**/*', async route => {
      const req=route.request(), url=new URL(req.url());
      if (url.origin === web) {
        const key=url.pathname==='/'?'/index.html':url.pathname;
        if (!bundle.has(key)) return route.fulfill({status:404});
        return route.fulfill({body:bundle.get(key),contentType:key.endsWith('html')?'text/html':key.endsWith('js')?'application/javascript':'text/css'});
      }
      if (url.origin==='https://old.invalid') unexpected=true;
      if (url.origin !== server || !(url.pathname.startsWith('/api/v1/') || url.pathname==='/ready')) return route.abort();
      if (url.pathname.endsWith('/refresh-safe')) renewals++;
      const response=await route.fetch({url:origin+url.pathname+url.search,maxRedirects:0});
      await route.fulfill({response,headers:{...response.headers(),'access-control-allow-origin':web,'access-control-allow-credentials':'true'}});
    });
    const page = await ctx.newPage();
    page.on('pageerror',e=>console.error(e.message.slice(0,140)));
    await page.goto(web);
    const current = () => page.evaluate(()=>localStorage.getItem('dorham-account:https://dorhamapp.ir'));
    if (account) {
      await expect.poll(current,{timeout:20000}).toBe(account.user.id);
      await page.getByRole('button',{name:'I already saved my codes'}).click({timeout:8000});

      await expect(page.locator('.discord-mobile-nav, .ui-choice-card.recommended').first()).toBeVisible();
      if (await page.locator('.ui-choice-card.recommended').isVisible())
        await page.locator('.ui-choice-card.recommended').click({timeout:5000});
      await expect(page.locator('.discord-mobile-nav')).toBeVisible();
      expect(!!saved && !saved.startsWith('{') && saved !== account.refreshToken).toBeTruthy();
      await page.reload();
      await expect.poll(()=>renewals,{timeout:15000}).toBe(2);
      await expect(page.locator('.discord-mobile-nav, .ui-choice-card.recommended').first()).toBeVisible();
      if (await page.locator('.ui-choice-card.recommended').isVisible())
        await page.locator('.ui-choice-card.recommended').click({timeout:5000});
      await expect(page.locator('.discord-mobile-nav')).toBeVisible();
      expect(await current()).toBe(account.user.id);
    } else {
      await expect(page.getByRole('button',{name:'Create an account',exact:true})).toBeVisible();
      expect(await current()).toBeNull();
      expect(renewals).toBe(0);
    }
    expect(await page.evaluate(()=>localStorage.getItem('dorham.auto-update'))).toBe('false');
    expect(cleared || unexpected).toBe(false);
    await ctx.close();
    console.log('Packaged 2.8.0 passed:',mode);
  }
} finally {
  await browser?.close();
  await fetch(origin + '/__fixture/' + nonce, {
    method:'POST', headers:{'Content-Type':'application/json'},
    body:JSON.stringify({op:'shutdown'}), signal:AbortSignal.timeout(3000)
  }).catch(() => fixture.kill());
  if (await stopped !== 0) process.exitCode = 1;
}
