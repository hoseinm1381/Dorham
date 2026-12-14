// Synthetic PE data only. This suite never runs the packager or an installer.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { generateKeyPairSync } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import {
  appId, guid, helpers, releaseVersion, rollbackPackage, sha256, signCandidate,
  validateNative, validatePayload, verifyPackage
} from './contract.mjs';

const freshKey = () => {
  const {publicKey, privateKey} = generateKeyPairSync('ec', {namedCurve:'prime256v1'});
  const {x,y} = publicKey.export({format:'jwk'});
  const publicHex = Buffer.concat([Buffer.from(x,'base64url'),Buffer.from(y,'base64url')]).toString('hex');
  return {publicHex,privateKey};
};
const keys = freshKey();
const other = freshKey();

function fakePE() {
  const bytes = Buffer.alloc(4096);
  const u16 = (offset,n) => bytes.writeUInt16LE(n,offset);
  const u32 = (offset,n) => bytes.writeUInt32LE(n,offset);
  const pe=0x80, image=pe+24, table=image+240, root=512, rva=0x1000;
  bytes.write('MZ'); u32(60,pe); u32(pe,0x4550);
  u16(pe+4,0x8664); u16(pe+6,1); u16(pe+20,240); u16(pe+22,0x22);
  u16(image,0x20b); u16(image+68,2); u32(image+108,16); u32(image+128,rva); u32(image+132,1536);
  u32(table+12,rva); u32(table+16,1536); u32(table+20,root);
  for (const [pos,id,pointer] of [[0,16,24],[24,1,48],[48,1033,72]]) {
    u16(root+pos+14,1); u32(root+pos+16,id); u32(root+pos+20,pointer + (pos === 48 ? 0 : 0x80000000));
  }
  u32(root+72,rva+88); u32(root+76,1100);
  const base=root+88;
  u16(base,1100); u16(base+2,52);
  bytes.write('VS_VERSION_INFO\0',base+6,'utf16le');
  u32(base+40,0xfeef04bd);
  u32(base+48,0x20005); u32(base+56,0x20005);
  let index=base+104;
  for (const [label,value] of [
    ['ProductName','Dorham'],['FileVersion','2.5.0'],['ProductVersion','2.5.0'],
    ['InternalName','dorham-native'],['OriginalFilename','Dorham.exe']
  ]) {
    index+=bytes.write(label+'\0',index,'utf16le');
    index=(index+3)&~3;
    index+=bytes.write(value+'\0',index,'utf16le');
    index=(index+3)&~3;
  }
  bytes.write('DORHAM_GPUI_INSTALLED_V1|com.dorham.chat|x64|2.5.0|',2500);
  bytes.write(keys.publicHex,2750);
  return bytes;
}

test('reject preview, stale, x86 and incomplete runtime inputs', () => {
  assert.equal(releaseVersion('[package]\nname = "dorham-native"\nversion = "2.5.0"\n[other]\n'), '2.5.0');
  for (const bad of ['2.5.0-alpha.2','2.05.0','2.5.0+build','2.5.0.0','2.65536.0']) {
    assert.throws(() => releaseVersion('[package]\nversion = "' + bad + '"'));
  }
  const bytes=fakePE();
  const files=new Map(['Dorham.exe',...helpers].map(k=>[k,bytes]));
  validatePayload(files,'2.5.0',keys.publicHex);
  assert.throws(()=>validateNative(bytes,'2.5.1',keys.publicHex));
  assert.throws(()=>validateNative(bytes,'2.5.0',other.publicHex));
  for (const offset of [0,0x80+4,0x80+24+68,512+88+48,512+88+56,512+88+68,2500]) {
    const changed=Buffer.from(bytes);
    changed[offset]^=1;
    assert.throws(()=>validateNative(changed,'2.5.0',keys.publicHex));
  }
  files.delete(helpers[0]);
  assert.throws(()=>validatePayload(files,'2.5.0',keys.publicHex));
  files.set('native/VoiceHotkey.exe',bytes);
  assert.throws(()=>validatePayload(files,'2.5.0',keys.publicHex));
});

test('feed signing uses the exact P-256 P1363 fields accepted by Windows', () => {
  const bytes=fakePE();
  const release=signCandidate(bytes,'2.5.0',keys.privateKey,keys.publicHex);
  assert.equal(release.signature.length,128);
  assert.equal(release.windows.url,'https://dorhamapp.ir/downloads/2.5.0/Dorham-2.5.0-Windows-x64.exe');
  assert.equal(verifyPackage(bytes,release,keys.publicHex).sha256,sha256(bytes));
  assert.throws(()=>signCandidate(bytes,'2.5.0',other.privateKey,keys.publicHex));
  for(const [field,value] of [['appId','different'],['version','2.5.1'],['url','https://invalid.test'],['size',1234],['sha256','a'.repeat(64)]]) {
    const invalid=structuredClone(release);
    invalid.windows[field]=value;
    assert.throws(()=>verifyPackage(bytes,invalid,keys.publicHex));
  }
  const tampered=Buffer.from(bytes);
  tampered[99]^=1;
  assert.throws(()=>verifyPackage(tampered,release,keys.publicHex));
});

test('rollback requires the prior authenticated Windows installer', () => {
  const bytes=fakePE();
  const previous=signCandidate(bytes,'2.3.1',keys.privateKey,keys.publicHex);
  rollbackPackage(bytes,previous,'2.5.0',keys.publicHex);
  assert.throws(()=>rollbackPackage(bytes,previous,'2.3.1',keys.publicHex));
  const unsupported=signCandidate(bytes,'1.2.8',keys.privateKey,keys.publicHex);
  assert.throws(()=>rollbackPackage(bytes,unsupported,'2.5.0',keys.publicHex));
  const wrongKey=signCandidate(bytes,'2.3.1',other.privateKey,other.publicHex);
  assert.throws(()=>rollbackPackage(bytes,wrongKey,'2.5.0',keys.publicHex,sha256(bytes)));
  delete previous.signature;
  assert.throws(()=>rollbackPackage(bytes,previous,'2.5.0',keys.publicHex));
  rollbackPackage(bytes,previous,'2.5.0',keys.publicHex,sha256(bytes));
});

test('existing identity, current-only packaging and profile preservation are explicit', async()=>{
  const text=file=>readFile(new URL(file,import.meta.url),'utf8');
  const current=await text('./electron-builder.yml');
  const previous=await text('../../windows-rust/installer/electron-builder.yml');
  for(const line of ['appId: '+appId,'guid: '+guid,'perMachine: false','oneClick: true',
    'deleteAppDataOnUninstall: false','productName: Dorham','executableName: Dorham']) {
    assert.ok(current.includes(line)&&previous.includes(line));
  }
  const hook=await text('./preflight.nsh');
  assert.doesNotMatch(hook, /DORHAM_RECOVERY|rollback\.exe/i);
  assert.match(hook, /StdUtils\.HashFile/);
  for (const hash of ['CLIENT', 'VIDEO', 'AUDIO']) {
    assert.ok(hook.includes('DORHAM_' + hash + '_HASH'));
  }
  assert.match(hook,/resources\\app\.asar/);
  assert.doesNotMatch(hook,/KillProcess|Stop-Process|taskkill|Webview2Setup|--delete-app-data/i);
  const packageSource=await text('./package.mjs');
  assert.match(packageSource,/'--publish', 'never'/);
  assert.match(packageSource,/rollbackPackage\(/);
  assert.doesNotMatch(packageSource, /rollback\.exe|DORHAM_RECOVERY|writeFile\([^;]*previousBytes/i);
  assert.match(packageSource,/signCandidate\(/);
});
