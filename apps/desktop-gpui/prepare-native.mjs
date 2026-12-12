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
