// Pure packaging checks. No process launches, shell calls or account access.
import { createHash, createPublicKey, sign, verify } from 'node:crypto';

export const appId = 'com.dorham.chat';
export const guid = '26094eeb-aead-5f8d-b988-ece04b473a4b';
export const helpers = ['native/CaptureVideo.exe', 'native/ShareAudio.exe'];
const origin = 'https://dorhamapp.ir';
const maxInstaller = 300 * 1024 * 1024;

function check(ok, message) {
  if (!ok) throw Error(message);
}

export function versionParts(value) {
  check(typeof value === 'string' && /^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/.test(value),
    'Only stable numeric versions are eligible for the installed channel.');
  const parts = value.split('.').map(Number);
  check(parts.every(n => n <= 65535), 'Version is outside Windows resource limits.');
  return parts;
}

export function releaseVersion(cargo) {
  const section = cargo.split(/^\s*\[package\]\s*$/m)[1]?.split(/^\s*\[/m)[0] || '';
  const version = section.match(/^version\s*=\s*"([^"]+)"\s*$/m)?.[1];
  versionParts(version);
  return version;
}

export function sha256(bytes) {
  return createHash('sha256').update(bytes).digest('hex');
}

export function publicFeed(hex) {
  check(typeof hex === 'string' && /^[a-f0-9]{128}$/i.test(hex),
    'The installed release needs the P-256 public key from its build.');
  const raw = Buffer.from(hex, 'hex');
  return createPublicKey({ format: 'jwk', key: {
    kty: 'EC', crv: 'P-256',
    x: raw.subarray(0, 32).toString('base64url'), y: raw.subarray(32).toString('base64url')
  }});
}

// Cross-check the PE file itself. A renamed portable build must never become
// eligible just because the staging directory or Cargo.toml was renamed.
function readPE(bytes) {
  check(Buffer.isBuffer(bytes) && bytes.length >= 1024 && bytes.toString('ascii', 0, 2) === 'MZ',
    'Expected a Windows executable.');
  const pe = bytes.readUInt32LE(0x3c);
  check(pe >= 64 && pe + 24 <= bytes.length && bytes.readUInt32LE(pe) === 0x4550,
    'Invalid Windows executable header.');
  const image = pe + 24;
  const optionalSize = bytes.readUInt16LE(pe + 20);
  const sections = bytes.readUInt16LE(pe + 6);
  const table = image + optionalSize;
  check(sections > 0 && sections <= 96 && table + 40 * sections <= bytes.length &&
    (bytes.readUInt16LE(pe + 22) & 0x2002) === 2, 'Expected a PE executable, not a DLL.');
  const machine = bytes.readUInt16LE(pe + 4);
  return { image, machine, sections, table };
}

function check64(bytes) {
  const pe = readPE(bytes);
  check(pe.machine === 0x8664 && bytes.readUInt16LE(pe.image) === 0x20b,
    'Expected the Windows x64 runtime.');
  return pe;
}

function readVersionResource(bytes, { image, table, sections }) {
  const offset = (rva, size) => {
    for (let i = 0; i < sections; i++) {
      const row = table + 40 * i;
      const delta = rva - bytes.readUInt32LE(row + 12);
      const data = bytes.readUInt32LE(row + 20) + delta;
      if (delta >= 0 && delta + size <= bytes.readUInt32LE(row + 16) && data + size <= bytes.length) return data;
    }
    throw Error('Missing PE version section.');
  };
  check(table - image >= 136 && bytes.readUInt32LE(image + 108) >= 3, 'Missing PE resource directory.');
  const size = bytes.readUInt32LE(image + 132);
  const root = offset(bytes.readUInt32LE(image + 128), size);
  const child = (relative, id, directory) => {
    check(relative + 16 <= size, 'Invalid PE resource tree.');
    const pos = root + relative;
    const count = bytes.readUInt16LE(pos + 12) + bytes.readUInt16LE(pos + 14);
    check(relative + 16 + 8 * count <= size, 'Invalid PE resources.');
    for (let i = 0; i < count; i++) {
      const entry = pos + 16 + 8 * i;
      if (id !== undefined && bytes.readUInt32LE(entry) !== id) continue;
      const pointer = bytes.readUInt32LE(entry + 4);
      check(Boolean(pointer >>> 31) === directory, 'Invalid version resource entry.');
      return pointer & 0x7fffffff;
    }
    throw Error('Missing RT_VERSION resource.');
  };
  const entry = child(child(child(0, 16, true), 1, true), undefined, false);
  check(entry + 16 <= size, 'Truncated version entry.');
  const length = bytes.readUInt32LE(root + entry + 4);
  const start = offset(bytes.readUInt32LE(root + entry), length);
  return bytes.subarray(start, start + length);
}

export function validateNative(bytes, version, publicHex) {
  const expected = [...versionParts(version), 0];
  publicFeed(publicHex);
  const pe = check64(bytes);
  check(bytes.readUInt16LE(pe.image + 68) === 2, 'Expected the Windows GUI subsystem.');
  check(bytes.includes(Buffer.from('DORHAM_GPUI_INSTALLED_V1|' + appId + '|x64|' + version + '|')),
    'Missing installed-release marker. Refusing preview, debug, fixture or stale executable.');
  check(bytes.includes(Buffer.from(publicHex)), 'The native executable does not embed this feed key.');
  const resource = readVersionResource(bytes, pe);
  check(resource.length >= 92 && resource.readUInt16LE(2) >= 52 &&
    resource.toString('utf16le', 6, 38) === 'VS_VERSION_INFO\0' &&
    resource.readUInt32LE(40) === 0xfeef04bd, 'Malformed fixed version information.');
  const numeric = base => [2, 0, 6, 4].map(n => resource.readUInt16LE(base + n));
  for (const v of [numeric(48), numeric(56)]) {
    check(v.every((n, i) => n === expected[i]), 'Numeric file and product version must match Cargo.');
  }
  check((resource.readUInt32LE(68) & 0x0b) === 0, 'Debug, prerelease and private builds are ineligible.');
  for (const [label, value] of [
    ['ProductName','Dorham'],['FileVersion',version],['ProductVersion', version],
    ['InternalName','dorham-native'],['OriginalFilename','Dorham.exe']
  ]) {
    const key = Buffer.from(label + '\0', 'utf16le');
    const index = resource.indexOf(key);
    const at = (index + key.length + 3) & ~3;
    const wanted = Buffer.from(value + '\0', 'utf16le');
    check(index >= 0 && resource.subarray(at, at + wanted.length).equals(wanted),
      'Unexpected Windows resource ' + label + '.');
  }
}

export function validatePayload(files, version, publicHex) {
  const names = ['Dorham.exe', ...helpers];
  check(files.size === names.length && names.every(n => files.has(n)),
    'Expected only Dorham.exe, native/CaptureVideo.exe and native/ShareAudio.exe.');
  validateNative(files.get('Dorham.exe'), version, publicHex);
  for (const file of helpers) check64(files.get(file));
}

export function fileName(version) {
  versionParts(version);
  return 'Dorham-' + version + '-Windows-x64.exe';
}

function signedFields(file) {
  return Buffer.from([file.version, file.appId, file.url, file.size, file.sha256, ''].join('\n'));
}

function metadata(bytes, version) {
  readPE(bytes);
  check(bytes.length <= maxInstaller, 'The installer exceeds the Windows updater limit.');
  return { version, appId, url: origin + '/downloads/' + version + '/' + fileName(version),
    size: bytes.length, sha256: sha256(bytes) };
}

export function verifyPackage(bytes, manifest, publicHex, trustedPreviousHash) {
  const { version, windows, schema, signature } = manifest;
  const expected = metadata(bytes, version);
  check(schema === 1 && windows && Object.entries(expected).every(([k, value]) => windows[k] === value),
    'Installer and release manifest do not match.');
  if (signature !== undefined) {
    check(typeof signature === 'string' && /^[0-9a-f]{128}$/i.test(signature) &&
      verify('sha256', signedFields(expected), { key: publicFeed(publicHex), dsaEncoding: 'ieee-p1363' },
        Buffer.from(signature, 'hex')), 'Invalid Windows feed signature.');
  } else {
    check(Boolean(trustedPreviousHash) && trustedPreviousHash === expected.sha256,
      'Unsigned rollback requires an independently trusted SHA-256 digest.');
  }
  return expected;
}

export function rollbackPackage(bytes, manifest, target, publicHex, trustedPreviousHash) {
  const current = versionParts(target);
  const prior = versionParts(manifest.version);
  const different = prior.findIndex((n,i) => n !== current[i]);
  check(different >= 0 && prior[different] < current[different] &&
    (prior[0] > 1 || prior[0] === 1 && prior[1] >= 3) &&
    (target !== '2.5.0' || manifest.version === '2.3.1'),
    'Expected the previous Windows release. The 2.5.0 migration requires 2.3.1.');
  return verifyPackage(bytes, manifest, publicHex, trustedPreviousHash);
}

export function signCandidate(bytes, version, privateKey, publicHex) {
  const windows = metadata(bytes, version);
  check(privateKey.asymmetricKeyType === 'ec' && privateKey.asymmetricKeyDetails?.namedCurve === 'prime256v1',
    'Expected the Windows P-256 signing key.');
  const signature = sign('sha256', signedFields(windows), {key: privateKey, dsaEncoding: 'ieee-p1363'}).toString('hex');
  const manifest = {schema: 1, version, publishedAt: new Date().toISOString(), windows, signature};
  verifyPackage(bytes, manifest, publicHex);
  return manifest;
}
