// Isolated release-candidate packaging. No upload, feed switch, application
// launch or install step. Run in a disposable Windows packaging workspace.
import { spawnSync } from 'node:child_process';
import { createPrivateKey, createPublicKey } from 'node:crypto';
import { existsSync } from 'node:fs';
import { lstat, mkdir, mkdtemp, readFile, readdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import {
  appId, fileName, guid, helpers, publicFeed, releaseVersion, rollbackPackage,
  sha256, signCandidate, validatePayload
} from './contract.mjs';

const home = fileURLToPath(new URL('.', import.meta.url));
const root = path.resolve(home, '../../..');
const { values } = parseArgs({options: {
  'build-candidate': {type: 'boolean'},
  payload: {type: 'string'},
  'rollback-installer': {type: 'string'},
  'rollback-manifest': {type: 'string'},
  'rollback-sha256': {type: 'string'}
}});
if (process.platform !== 'win32' || !values.payload || !values['rollback-installer'] || !values['rollback-manifest']) {
  throw Error('On Windows pass --payload <folder> --rollback-installer <file> --rollback-manifest <file>.');
}

async function regular(file, max = 300 * 1024 * 1024) {
  const info = await lstat(file);
  if (!info.isFile() || info.isSymbolicLink() || info.size > max) throw Error('Expected a bounded ordinary input file.');
  return readFile(file);
}
async function runtimeFiles(source) {
  const files = new Map();
  for (const prefix of ['', 'native/']) {
    const dir = path.join(source, prefix);
    const info = await lstat(dir);
    if (!info.isDirectory() || info.isSymbolicLink()) throw Error('Runtime directories cannot be reparse links.');
    const names = await readdir(dir);
    const allowed = prefix ? helpers.map(p => path.basename(p)) : ['Dorham.exe', 'native'];
    if (names.length !== allowed.length || names.some(n => !allowed.includes(n))) {
      throw Error('Use a clean GPUI runtime folder with only the executable and native capture helpers.');
    }
    for (const name of names) {
      if (!prefix && name === 'native') continue;
      files.set(prefix + name, await regular(path.join(dir, name)));
    }
  }
  return files;
}
function run(file, args, env) {
  const result = spawnSync(file, args, {cwd: root, env, windowsHide: true, stdio: 'inherit'});
  if (result.error || result.status !== 0) throw Error('Candidate build or signature verification failed.');
}
const version = releaseVersion(await readFile(path.resolve(home, '../Cargo.toml'), 'utf8'));
const publicHex = process.env.DORHAM_WINDOWS_MANIFEST_P256;
const publicKey = publicFeed(publicHex);
const files = await runtimeFiles(path.resolve(values.payload));
validatePayload(files, version, publicHex);
const previousBytes = await regular(values['rollback-installer']);
const priorFeed = JSON.parse((await regular(values['rollback-manifest'], 16 * 1024)).toString('utf8'));
const previous = rollbackPackage(previousBytes, priorFeed, version, publicHex, values['rollback-sha256']);
if (!values['build-candidate']) {
  console.log('Runtime and rollback inputs passed static checks. No packaging or signing was performed.');
  process.exit(0);
}

if (!process.env.DORHAM_WINDOWS_MANIFEST_KEY) throw Error('Candidate signing requires the Windows feed signing key.');
async function protectedKeyInput() {
  const parts = [];
  let size = 0;
  try {
    for await (const part of process.stdin) {
      parts.push(part);
      size += part.length;
      if (size > 65536) throw Error('Invalid signing key length.');
    }
    return Buffer.concat(parts);
  } finally { for (const part of parts) part.fill(0); }
}
const fromPipe = process.env.DORHAM_WINDOWS_MANIFEST_KEY === '-';
const signingKeyBytes = fromPipe ? await protectedKeyInput() : await regular(process.env.DORHAM_WINDOWS_MANIFEST_KEY, 64 * 1024);
let privateKey;
try {
  privateKey = createPrivateKey(fromPipe ? {key: signingKeyBytes, format:'der', type:'pkcs8'} : signingKeyBytes);
} finally {
  signingKeyBytes.fill(0);
}
const spki = {type: 'spki', format: 'der'};
if (!createPublicKey(privateKey).export(spki).equals(publicKey.export(spki))) {
  throw Error('Signing key and installed updater public key do not match.');
}

const stage = path.join(root, 'artifacts/gpui-candidates');
await mkdir(stage, {recursive: true});
const session = await mkdtemp(path.join(stage, version + '-'));
const payload = path.join(session, 'payload');
const resources = path.join(session, 'resources');
const output = path.join(session, 'windows');
await mkdir(path.join(payload, 'native'), {recursive: true});
await mkdir(resources);
await mkdir(output);

const env = { ...process.env, CSC_IDENTITY_AUTO_DISCOVERY: 'false' };
for (const name of ['DORHAM_WINDOWS_MANIFEST_KEY','CSC_LINK','CSC_KEY_PASSWORD','WIN_CSC_LINK','WIN_CSC_KEY_PASSWORD','GH_TOKEN','GITHUB_TOKEN']) {
  delete env[name];
}
const bundle = path.resolve(process.env.DORHAM_NSIS_BUNDLE || path.join(root, '.tools/nsis/nsis-bundle'));
if (existsSync(path.join(bundle, 'makensis.cmd'))) {
  env.ELECTRON_BUILDER_NSIS_DIR = bundle;
  env.ELECTRON_BUILDER_NSIS_RESOURCES_DIR = bundle;
}
function signWindowsFile(stagedFile) {
  const signer = process.env.DORHAM_WINDOWS_SIGNER_THUMBPRINT;
  if (!signer) return;
  const tool = process.env.DORHAM_WINDOWS_SIGNTOOL;
  const timestamp = process.env.DORHAM_WINDOWS_TIMESTAMP_URL;
  if (!/^[0-9a-f]{40}$/i.test(signer) || !tool || !path.isAbsolute(tool) || !existsSync(tool) ||
      !timestamp || !/^https?:\/\//.test(timestamp)) throw Error('Incomplete Authenticode configuration.');
  run(tool, ['sign','/sha1',signer,'/fd','SHA256','/tr',timestamp,'/td','SHA256',stagedFile], env);
  run(tool, ['verify','/pa','/tw',stagedFile], env);
}
for (const [name, bytes] of files) {
  const target = path.join(payload, name);
  await writeFile(target, bytes, {flag: 'wx'});
  signWindowsFile(target);
}
const checked = await runtimeFiles(payload);
validatePayload(checked, version, publicHex);
const hashes = Object.fromEntries([...checked].map(([name,bytes]) => [name,sha256(bytes)]));
const defines = {
  DORHAM_RECOVERY_FILE: fileName(previous.version), DORHAM_RECOVERY_HASH: previous.sha256,
  DORHAM_CLIENT_HASH: hashes['Dorham.exe'], DORHAM_VIDEO_HASH: hashes[helpers[0]], DORHAM_AUDIO_HASH: hashes[helpers[1]]
};
const header = Object.entries(defines).map(([k,v]) => '!define ' + k + ' "' + v + '"').join('\n') + '\n';
await writeFile(path.join(resources, 'rollback.exe'), previousBytes, {flag:'wx'});
await writeFile(path.join(resources, 'preflight.nsh'), header + await readFile(path.join(home, 'preflight.nsh'),'utf8'), {flag:'wx'});

// electron-builder uses NSIS only. Its temporary uninstaller generator runs
// during packaging. The generated full installer is never executed here.
run(process.execPath, [
  path.join(root, 'node_modules/electron-builder/cli.js'),
  '--config', path.join(home, 'electron-builder.yml'), '--prepackaged', payload,
  '--win', 'nsis', '--x64', '--publish', 'never',
  '--config.directories.output=' + output, '--config.directories.buildResources=' + resources,
  '--config.extraMetadata.version=' + version
], env);
for (const [name,bytes] of await runtimeFiles(payload)) {
  if (sha256(bytes) !== hashes[name]) throw Error('A staged runtime file changed while packaging.');
}
const binary = path.join(output, fileName(version));
signWindowsFile(binary);
const release = signCandidate(await regular(binary), version, privateKey, publicHex);
const inventory = {version, runtime: 'rust-gpui', appId, nsisGuid: guid, files: hashes, previous,
  authenticode: Boolean(process.env.DORHAM_WINDOWS_SIGNER_THUMBPRINT)};
const saveJson = (name, value) => writeFile(path.join(session,name), JSON.stringify(value,null,2) + '\n',{flag:'wx'});
await saveJson('RUST-PAYLOAD.json', inventory);
await saveJson('windows.json', release);
await saveJson('previous-windows.json', priorFeed);
console.log('Staged an isolated, unpublished candidate in ' + session);
