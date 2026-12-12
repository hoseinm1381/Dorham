// Opt in from verify.mjs with --media --music. Only the fixture API gets
// these settings. Its music_library.go generates original WAVs in DATA_DIR.
// Provide DORHAM_FIXTURE_FFMPEG as the absolute path of a local FFmpeg build.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { existsSync, statSync } from "node:fs";
import { freemem, tmpdir, totalmem } from "node:os";
import { basename, dirname, isAbsolute, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const worker = resolve("artifacts/v250/fixture-music-worker.exe");
const ram = () => (totalmem() - freemem()) / 2 ** 30;

function ffmpegPath() {
  const ffmpeg = process.env.DORHAM_FIXTURE_FFMPEG || "";
  assert.ok(isAbsolute(ffmpeg) && !/^[/\\]{2}/.test(ffmpeg) && statSync(ffmpeg).isFile(),
    "Set DORHAM_FIXTURE_FFMPEG to the local path of ffmpeg.exe");
  return ffmpeg;
}

export function musicFixture(useMedia, dir) {
  assert.ok(useMedia, "Music playback needs --media");
  assert.equal(dirname(resolve(dir)), resolve(tmpdir()));
  assert.match(basename(dir), /^dorham-gpui-[a-zA-Z0-9]{6}$/);
  assert.ok(existsSync(worker), "Prepare the local worker with node apps/desktop-gpui/music-fixture.mjs --prepare");
  return {
    MUSIC_ENABLED: "true",
    MUSIC_WORKER: worker,
    MUSIC_FFMPEG: ffmpegPath(),
    MUSIC_MAX_ROOMS: "1",
    MUSIC_LIBRARY: "",
    MUSIC_ORIGINAL_PLAYLIST: "",
  };
}

// No hosted dependency resolution. Build only the pinned Go worker from
// the same local toolchain and module cache used for backend verification.
async function prepare() {
  const ffmpeg = ffmpegPath();
  const available = flag => {
    const r = spawnSync(ffmpeg, ["-nostdin", "-hide_banner", flag], {
      windowsHide: true, encoding: "utf8", timeout: 10000,
    });
    assert.equal(r.status, 0, "Cannot inspect local FFmpeg");
    return r.stdout;
  };
  assert.match(available("-encoders"), /\blibopus\b/);
  const filters = available("-filters");
  for (const key of ["loudnorm", "volume", "alimiter"]) assert.ok(filters.includes(key));
  const go = resolve(".tools/go-toolchain/go/bin/go.exe");
  assert.ok(existsSync(go) && existsSync(dirname(worker)));
  let peak = ram(), aborted = false;
  assert.ok(peak < 15.5, "RAM threshold reached");
  const build = spawn(go, [
    "build", "-mod=readonly", "-buildvcs=false", "-p=2", "-o", worker, ".",
  ], {
    cwd: resolve("tools/music-worker"), stdio: "inherit", windowsHide: true,
    env: {
      SystemRoot: process.env.SystemRoot, PATH: process.env.PATH,
      TEMP: tmpdir(), TMP: tmpdir(), GOENV: "off", GOWORK: "off",
      GOPROXY: "off", GOTOOLCHAIN: "local", CGO_ENABLED: "0", GOMAXPROCS: "2",
      GOCACHE: resolve(".tools/go-build-cache"), GOMODCACHE: resolve(".tools/go-modules"),
      GOPATH: resolve(".tools/go-path"),
    },
  });
  const guard = setInterval(() => {
    peak = Math.max(peak, ram());
    if (peak >= 15.5 && !aborted) {
      aborted = true;
      build.kill();
    }
  }, 100);
  try {
    const [exit] = await once(build, "exit");
    assert.ok(!aborted, "Stopped at RAM limit");
    assert.equal(exit, 0, "Offline music worker build failed");
    assert.ok(statSync(worker).isFile());
    console.log("Prepared local Dorham music worker");
  } finally {
    clearInterval(guard);
    console.log("Peak system RAM", peak.toFixed(2), "GiB");
  }
}

if (resolve(process.argv[1] || "") === fileURLToPath(import.meta.url)) {
  assert.equal(process.argv[2], "--prepare");
  await prepare();
}
