// Apply the Windows-only local TURN change to a checked, private copy.
// Cargo's registry cache and the upstream crate remain untouched.
import { readFileSync, writeFileSync, mkdirSync, existsSync } from "node:fs";
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { homedir } from "node:os";
import assert from "node:assert/strict";
const root=resolve(dirname(fileURLToPath(import.meta.url)),"../..");
const lib="webrtc-sys-0.4.0";
const expected="18083241b90ba273fb00d16629897f0dffb5614b5cc7e0a2f9efe4e628d4799b";
const source=resolve(process.env.CARGO_HOME||resolve(homedir(),".cargo"),"registry/cache/index.crates.io-1949cf8c6b5b557f",lib+".crate");
const parent=resolve(root,"artifacts","gpui-native");
mkdirSync(parent,{recursive:true});
const cached=resolve(parent,lib+".crate");
let archive=existsSync(source)?source:cached;
if(!existsSync(archive)){
    assert.ok(!process.argv.includes("--offline"),"Offline mode needs the pinned webrtc-sys crate");
    const response=await fetch("https://static.crates.io/crates/webrtc-sys/"+lib+".crate");
    assert.ok(response.ok,"Cannot download webrtc-sys");
    const bytes=Buffer.from(await response.arrayBuffer());
    assert.equal(createHash("sha256").update(bytes).digest("hex"),expected);
    writeFileSync(cached,bytes);
}
assert.equal(createHash("sha256").update(readFileSync(archive)).digest("hex"),expected);
const cpp=resolve(parent,lib,"src/peer_connection_factory.cpp");
const marker="// Dorham Windows local TURN v1";
if(!existsSync(cpp)||!readFileSync(cpp,"utf8").includes(marker)){
    execFileSync("tar",["-xzf",archive,"-C",parent],{windowsHide:true});
    const old=readFileSync(cpp,"utf8");
    const anchor="  std::shared_ptr<PeerConnection> pc =";
    assert.equal(old.split(anchor).length,2);
    const code=[
        "  "+marker,
        "  // libwebrtc skips loopback by default. Allow only the loopback",
        "  // adapter when Dorham selected the local TCP TURN bridge. Keep",
        "  // the upstream defaults for every ordinary peer connection.",
        "  webrtc::PeerConnectionFactoryInterface::Options opts;",
        "  if (dorham_local_turn()) {",
        "    opts.network_ignore_mask = ~webrtc::ADAPTER_TYPE_LOOPBACK;",
        "  }",
        "  peer_factory_->SetOptions(opts);",
        "",
    ].join("\n");
    writeFileSync(cpp,old.replace("namespace livekit_ffi {",'extern "C" bool dorham_local_turn();\n\nnamespace livekit_ffi {').replace(anchor,code+anchor));
}
console.log("Prepared native local TURN support");

// GPUI's default caret search assumes glyphs advance left to right.
const base="gpui-base-0.13.0";
const pinned="32a77e3d0a9fd6527d9616a1ede22460a8e7f94b5ce3b4873aa2c7aa2c823856";
const local=resolve(dirname(source),base+".crate");
const saved=resolve(parent,base+".crate");
if(!existsSync(local)&&!existsSync(saved)){
    assert.ok(!process.argv.includes("--offline"),"Missing pinned gpui-base");
    const r=await fetch("https://static.crates.io/crates/gpui-base/"+base+".crate");
    assert.ok(r.ok);
    const data=Buffer.from(await r.arrayBuffer());
    assert.equal(createHash("sha256").update(data).digest("hex"),pinned);
    writeFileSync(saved,data);
}
const pkg=existsSync(local)?local:saved;
assert.equal(createHash("sha256").update(readFileSync(pkg)).digest("hex"),pinned);
const folder=resolve(parent,base,"src/input/editor/display_map");
const target=resolve(folder,"inline_line.rs");
const patch=readFileSync(resolve(root,"apps/desktop-gpui/rtl-caret.rs"),"utf8");
if(!existsSync(target)||!readFileSync(target,"utf8").endsWith(patch)){
    execFileSync("tar",["-xzf",pkg,"-C",parent],{windowsHide:true});
    const raw=readFileSync(target,"utf8");
    const x="Content::Text(line) => line.x_for_index(ix),";
    const hit="Content::Text(line) => line.closest_index_for_x(x),";
    assert.ok(raw.includes(x)&&raw.includes(hit));
    writeFileSync(target,raw.replace(x,"Content::Text(line) => bidi_stops(line).and_then(|v| v.into_iter().rev().find(|(i,_)| *i <= ix)).map_or_else(|| line.x_for_index(ix), |(_,x)| x),")
        .replace(hit,"Content::Text(line) => bidi_stops(line).and_then(|v| v.into_iter().min_by(|a,b| f32::from(a.1-x).abs().total_cmp(&f32::from(b.1-x).abs()))).map_or_else(|| line.closest_index_for_x(x), |(i,_)| i),")+"\n"+patch);
}

// Expose the local senders for in-place bandwidth adjustment.
const sdk = "livekit-0.13.0";
const sdkHash = "f165c34523d3ce90c548da82a3cea4f8380524c6758bf9d84b4b4fa3b7e02398";
let input = resolve(dirname(source),sdk+".crate");
if (!existsSync(input)) {
    input = resolve(parent,sdk+".crate");
    if (!existsSync(input)) {
        assert.ok(!process.argv.includes("--offline"),"Missing pinned livekit");
        const response = await fetch("https://static.crates.io/crates/livekit/"+sdk+".crate");
        assert.ok(response.ok);
        const data = Buffer.from(await response.arrayBuffer());
        assert.equal(createHash("sha256").update(data).digest("hex"),sdkHash);
        writeFileSync(input,data);
    }
}
assert.equal(createHash("sha256").update(readFileSync(input)).digest("hex"),sdkHash);
const files = ["audio","video"].map(kind=>resolve(parent,sdk,"src/room/track/local_"+kind+"_track.rs"));
if (files.some(file=>!existsSync(file)||!readFileSync(file,"utf8").includes("pub fn transceiver("))) {
    execFileSync("tar",["-xzf",input,"-C",parent],{windowsHide:true});
    for (const file of files) {
        const original=readFileSync(file,"utf8");
        assert.equal(original.split("pub(crate) fn transceiver(").length,2);
        writeFileSync(file,original.replace("pub(crate) fn transceiver(","// Modified for Dorham Windows adaptive screen sharing.\n    pub fn transceiver("));
    }
}
// A publication may lose its track concurrently with the viewer's retry timer.
// Hold one track handle across the check and the update in our pinned SDK copy.
const remote = resolve(parent,sdk,"src/room/publication/remote.rs");
const publication = readFileSync(remote,"utf8");
const unsafeToggle = `        if self.is_subscribed() && enabled != self.is_enabled() {
            let track = self.track().unwrap();
            if self.is_enabled() {`;
const safeToggle = `        // Dorham: the remote participant can unpublish during a reconnect.
        let Some(track) = self.track() else { return };
        if enabled != track.is_enabled() {
            if !enabled {`;
if (!publication.includes(safeToggle)) {
    assert.equal(publication.split(unsafeToggle).length,2,"Unexpected LiveKit toggle implementation");
    writeFileSync(remote,publication.replace(unsafeToggle,safeToggle));
}
