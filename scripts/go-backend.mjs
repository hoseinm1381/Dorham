import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import path from 'node:path';

const root = process.cwd(), moduleDir = path.join(root, 'apps/api-go');
const action = process.argv[2] || 'build', args = process.argv.slice(3);
const localGo = path.join(root, '.tools/go-toolchain/go/bin', process.platform === 'win32' ? 'go.exe' : 'go');
const compiler = process.env.DORHAM_GO || (existsSync(localGo) ? localGo : 'go');
const run = (command, argv, options = {}) => {
  const result = spawnSync(command, argv, { cwd: root, stdio: 'inherit', windowsHide: true, ...options });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
};
const env = {
  ...process.env, GOTOOLCHAIN: 'local', CGO_ENABLED: '0',
  GOMODCACHE: process.env.GOMODCACHE || path.join(root, '.tools/go-modules'),
  GOCACHE: process.env.GOCACHE || path.join(root, '.tools/go-build-cache'),
  GOPATH: process.env.GOPATH || path.join(root, '.tools/go-path'),
};
if (action === 'test') {
  run(compiler, ['test', '-mod=readonly', './...', ...args], { cwd: moduleDir, env });
} else if (action === 'build' || action === 'fixture') {
  const linux = args.includes('--linux');
  if (args.some(value => value !== '--linux')) throw Error('Supported build option: --linux');
  const os = linux ? 'linux' : process.platform === 'win32' ? 'windows' : process.platform;
  const binName = action === 'fixture' ? 'dorham-fixture' : 'dorham';
  const output = path.join(moduleDir, 'dist', `${binName}${os === 'windows' ? '.exe' : ''}`);
  mkdirSync(path.dirname(output), { recursive: true });
  const { version } = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8'));
  const buildArgs = ['build', '-mod=readonly', '-buildvcs=false', '-trimpath'];
  if (action === 'fixture') buildArgs.push('-tags', 'dorhamtest');
  buildArgs.push(`-ldflags=-s -w -X dorham.local/backend/internal/backend.Version=${version}`, '-o', output, action === 'fixture' ? './cmd/fixture' : './cmd/dorham');
  run(compiler, buildArgs, { cwd: moduleDir, env: { ...env, GOOS: os, GOARCH: 'amd64' } });
  console.log(`Built Go ${action === 'fixture' ? 'test fixture' : 'backend'}: ${output}`);
} else if (action === 'dev') {
  run(compiler, ['run', '-mod=readonly', './cmd/dorham', ...args], { cwd: moduleDir, env });
} else if (action === 'start' || action === 'backup' || action === 'migrate') {
  const binary = path.join(moduleDir, 'dist', `dorham${process.platform === 'win32' ? '.exe' : ''}`);
  if (!existsSync(binary)) throw Error('Run npm run build:api:go first. Production systemd should execute the binary directly.');
  run(binary, action === 'start' ? args : [action, ...args]);
} else throw Error('Expected build, fixture, test, dev, start, migrate or backup');
