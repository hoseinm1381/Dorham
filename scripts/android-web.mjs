import { readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
const result = spawnSync(process.execPath, [process.env.npm_execpath, 'run', 'build:web'], {
  stdio: 'inherit', env: { ...process.env, DORHAM_ANDROID_VERSION: JSON.parse(readFileSync('apps/android/package.json', 'utf8')).version },
});
process.exitCode = result.status ?? 1;
