// Run from the repository root after cargo test --no-run. Never connects to a hosted database.
import {spawn,spawnSync} from "node:child_process";
import {once} from "node:events";
import {mkdirSync,mkdtempSync,existsSync,readFileSync,writeFileSync,rmSync} from "node:fs";
import {resolve,join,dirname,basename} from "node:path";
import {tmpdir,freemem,totalmem} from "node:os";
import {setTimeout as delay} from "node:timers/promises";
import assert from "node:assert/strict";
const exe=resolve(process.argv[2]||"");
for(const [flag,key] of Object.entries({"--chat":"DORHAM_FIXTURE_CHAT","--offline":"DORHAM_TEST_RESTART","--legacy":"DORHAM_TEST_LEGACY","--voice":"DORHAM_FIXTURE_CALL","--media":"DORHAM_MEDIA_TEST"}))if(process.argv.includes(flag))process.env[key]="1";
assert.ok(process.argv[2] && existsSync(exe),"Supply the compiled Rust test binary");
const backend=process.argv.includes("--baseline")
  ?"artifacts/v250/baseline-231/dorham-231.exe"
  :existsSync("artifacts/v250/dorham.exe")?"artifacts/v250/dorham.exe":"apps/api-go/dist/dorham.exe";
assert.ok(existsSync(backend),"Build the selected Dorham test backend before verifying");
console.log("Testing local server", backend);
const dir=mkdtempSync(join(tmpdir(),"dorham-gpui-"));
const host="http://127.0.0.1:38473";
const ram=()=>(totalmem()-freemem())/2**30;
const panels=process.argv.find(v=>v.startsWith("--panels="))?.slice(9);
if(panels){
  assert.match(panels,/^[a-z-]+(?:,[a-z-]+){0,23}$/);
  process.env.DORHAM_FIXTURE_PANELS=panels;
}
if(process.argv.includes("--light"))process.env.DORHAM_FIXTURE_LIGHT="1";
if(process.argv.includes("--persian"))process.env.DORHAM_FIXTURE_PERSIAN="1";
if(process.argv.includes("--inbox")){assert.ok(panels?.split(",").includes("inbox"));process.env.DORHAM_FIXTURE_INBOX="1"}
if(process.argv.includes("--settings-test"))process.env.DORHAM_SETTINGS_TEST="1";
if(process.argv.includes("--updater-fixture"))process.env.DORHAM_UPDATER_FIXTURE="1";
if(process.argv.includes("--overlay-fixture"))process.env.DORHAM_OVERLAY_FIXTURE=resolve("artifacts/v250");
let peak=ram(),test,windows,aborted=false;
assert.ok(peak<15.5,"RAM threshold reached");
const useMedia=process.env.DORHAM_MEDIA_TEST==="1";
const music=process.argv.includes('--music')?(await import('./music-fixture.mjs')).musicFixture(useMedia,dir):{};
if(process.argv.includes('--music'))process.env.DORHAM_MUSIC_TEST='1';
const secret=crypto.randomUUID().replaceAll("-","")+crypto.randomUUID().slice(0,8);
const turnSecret=crypto.randomUUID();
const turn=useMedia ? spawn(resolve("artifacts/v250/fixture-turn.exe"),[],{cwd:dir,windowsHide:true,stdio:["pipe","ignore","inherit"],env:{SystemRoot:process.env.SystemRoot,PATH:process.env.PATH,TEMP:dir,TMP:dir,DORHAM_FIXTURE_TURN:turnSecret}}):undefined;
const media=useMedia ? spawn(resolve("artifacts/v250/livekit/livekit-server.exe"),[],{cwd:dir,windowsHide:true,stdio:["ignore","ignore","inherit"],env:{SystemRoot:process.env.SystemRoot,PATH:process.env.PATH,TEMP:dir,TMP:dir,LIVEKIT_CONFIG:[
"port: 38474","bind_addresses: [127.0.0.1]","rtc:","  node_ip: 127.0.0.1","  use_external_ip: false","  enable_loopback_candidate: true",...(process.argv.includes("--music")?["  stun_servers: [127.0.0.1:38476]", "  turn_servers:", "    - host: 127.0.0.1", "      port: 38477", "      protocol: tcp", "      username: dorham-fixture", "      credential: " + turnSecret]:[]),"  tcp_port: 38475","  udp_port: 38476","  ips:","    includes: [127.0.0.1/32]","keys:","  dorhamlocal: "+secret,"logging:",process.env.DORHAM_RTC_LOG==="1"?"  level: info":"  level: error"
].join("\n")}}):undefined;
const startServer=()=>spawn(resolve(backend),[],{cwd:dir,windowsHide:true,stdio:"inherit",
 env:{SystemRoot:process.env.SystemRoot,PATH:process.env.PATH,TEMP:dir,TMP:dir,DATA_DIR:dir,HOST:"127.0.0.1",SERVER_PORT:"38473",PUBLIC_URL:host,TTS_KEEP_WARM:"false",...music,...(useMedia?{MEDIA_TRANSPORT:"livekit",LIVEKIT_URL:"ws://127.0.0.1:38474",LIVEKIT_API_URL:"http://127.0.0.1:38474",LIVEKIT_API_KEY:"dorhamlocal",LIVEKIT_API_SECRET:secret}:{})}});
let server=startServer();
const rosterPeers=[];
const guard=setInterval(()=>{
 peak=Math.max(peak,ram());
 if(peak>=15.5&&!aborted){
 aborted=true;
 for(const p of [test,server,media,turn,windows]) if(p?.pid && p.exitCode===null) p.kill();
 }
},100);
try{
 for(let i=0;i<60;i++){
 assert.equal(server.exitCode,null,"Local server stopped");
 if(await fetch(host+"/ready").then(r=>r.ok).catch(()=>false))break;
 await delay(100);
 }
 const cfg=await fetch(host+"/api/v1/config").then(r=>r.json());
 assert.equal(cfg.publicUrl,host);
 const own=spawnSync("netstat.exe",["-ano","-p","tcp"],{encoding:"utf8",windowsHide:true});
 assert.ok(own.stdout.split("\n").some(l=>l.includes("127.0.0.1:38473 ") && l.trim().split(/\s+/).at(-1)===String(server.pid) && l.includes("LISTENING")),"Local server did not own the port");
 if(media){
 for(let i=0;i<60;i++){
 assert.equal(media.exitCode,null,"Local SFU stopped");
 if(await fetch("http://127.0.0.1:38474/").then(r=>r.ok).catch(()=>false))break;
 await delay(100);
 }
 const ports=spawnSync("netstat.exe",["-ano","-p","tcp"],{encoding:"utf8",windowsHide:true});
 assert.ok(ports.stdout.split("\n").some(l=>l.includes("127.0.0.1:38474 ") && l.trim().split(/\s+/).at(-1)===String(media.pid) && l.includes("LISTENING")),"Local SFU did not own its port");
 assert.ok(ports.stdout.split("\n").some(l=>l.includes("127.0.0.1:38477 ") && l.trim().split(/\s+/).at(-1)===String(turn.pid) && l.includes("LISTENING")),"Local TURN did not own its port");
 }
 assert.ok(!aborted);
 if(process.argv[3]==="--window"&&process.argv.includes("--upgrade")){
   assert.equal(exe,resolve("apps/desktop-gpui/upgrade-test.ps1"));
   assert.ok(!useMedia&&!panels&&!process.argv.includes("--capture"));
   test=spawn("pwsh",["-NoProfile","-File",exe],{stdio:"inherit",windowsHide:true,env:{...process.env,DORHAM_FIXTURE_PROFILE:join(dir,"gpui"),DORHAM_FIXTURE_PASSWORD:crypto.randomUUID()}});
   assert.equal((await once(test,"exit"))[0],0,"Disposable Windows session migration failed");
 }else if(process.argv[3]==="--window"){
 if(process.argv.includes("--capture")){
   assert.ok(useMedia&&process.env.DORHAM_FIXTURE_CALL==="1");
   const id=crypto.randomUUID();
   windows=spawn("pwsh",["-NoProfile","-STA","-File",resolve("apps/desktop-gpui/window-source.ps1")],{windowsHide:true,stdio:"inherit",env:{...process.env,DORHAM_CAPTURE_NAME:id,DORHAM_TEST_OWNER:String(process.pid)}});
   process.env.DORHAM_CAPTURE_NAME=id;
   process.env.DORHAM_CAPTURE_PID=String(windows.pid);
   await delay(1200);
   assert.equal(windows.exitCode,null,"Capture fixture stopped");
 }
 const password=crypto.randomUUID();
 let access="";
 async function request(path,data){
 const res=await fetch(host+"/api/v1/"+path,{method:data?"POST":"GET",headers:{"X-Dorham-Native":"1","Content-Type":"application/json",...(access?{Authorization:"Bearer "+access}:{})},body:data?JSON.stringify({...data,requestId:crypto.randomUUID()}):undefined});
 assert.ok(res.ok,path);
 return res.json();
 }
 const initial=await request("auth/register",{username:"preview_test",displayName:"Native QA",password,language:process.env.DORHAM_FIXTURE_PERSIAN?"fa-IR":"en-US"});
 access=initial.accessToken;
 const studio=await request("servers",{name:"Studio"});
 const icon=readFileSync(resolve("apps/web/public/icon-192.png"));
 if(panels?.split(",").includes("picture-review")){
   const review=Buffer.alloc(2*1024*1024+64);
   icon.copy(review);
   mkdirSync(join(dir,"gpui"),{recursive:true});
   writeFileSync(join(dir,"gpui","review.png"),review);
 }
 const clip=panels?.split(",").includes("clip");
 const files=process.argv.includes("--files") || clip;
 const filename=clip?"tester.mp4":"tester.png";
 let fixtureFile=icon;
 if(clip){
   assert(process.env.DORHAM_FIXTURE_FFMPEG,"Set DORHAM_FIXTURE_FFMPEG for a local silent video");
   const out=join(dir,"tester.mp4");
   const child=spawnSync(process.env.DORHAM_FIXTURE_FFMPEG,["-hide_banner","-loglevel","error","-f","lavfi","-i","testsrc2=size=480x270:rate=12","-t","2","-c:v","libx264","-an",out],{windowsHide:true,timeout:10000});
   assert.equal(child.status,0,String(child.stderr));
   fixtureFile=readFileSync(out);
 }
 if(files){process.env.DORHAM_FIXTURE_FILE=join(dir,filename);if(!clip)writeFileSync(process.env.DORHAM_FIXTURE_FILE,icon)}
 for(const path of ["profile/avatar","servers/"+studio.id+"/icon"]){
 const form=new FormData();form.append("file",new Blob([icon],{type:"image/png"}),"studio.png");
 const res=await fetch(host+"/api/v1/"+path,{method:"POST",headers:{"X-Request-Id":crypto.randomUUID(),"X-Dorham-Native":"1",Authorization:"Bearer "+access},body:form});
 assert.ok(res.ok,path+" "+res.status);
 }

 const room=(await request("bootstrap")).channels.find(c=>c.kind==="text");
 if(process.argv.includes("--roster")){
   assert.ok(!process.env.DORHAM_TEST_RESTART, "Use a fresh server for presence tests");
   const {io}=await import("socket.io-client");
   const code=(await request("servers/"+studio.id+"/invites",{uses:5,hours:1})).code;
   const samples=[];
   for(const [name,displayName,lag] of [
     ["juniper","Juniper Fields",45],
     ["mila","میلا",180],
     ["rowan","Rowan with a long display name",355],
     ["waiting","Waiting for a sample",null],
     ["away","Offline teammate",-1]
   ]){
     access="";
     const peer=await request("auth/register",{username:"preview_"+name,displayName,password:crypto.randomUUID()});
     access=peer.accessToken;
     await request("invites/join",{code});
     samples.push({id:peer.user.id,lag});
     if(lag===-1)continue;
     const socket=io(host,{transports:["websocket"],auth:{token:access},reconnection:false,autoConnect:false,timeout:4000});
     rosterPeers.push(socket);
     socket.on("connection:probe",(body,reply)=>{
       if(lag!==null&&body.version===1)setTimeout(()=>{if(socket.connected)reply({version:1})},lag);
     });
     await new Promise((ok,fail)=>{socket.once("connect",ok);socket.once("connect_error",fail);socket.connect()});
   }
   access=initial.accessToken;
   let matched=false;
   for(let i=0;i<50&&!matched;i++){
     await delay(100);
     const presence=await request("presence");
     matched=samples.every(({id,lag})=>{
       const sample=presence.latencies.find(v=>v.userId===id);
       if(lag===-1)return !sample&&!presence.online.includes(id);
       if(!sample||!presence.online.includes(id))return false;
       return lag===null?sample.milliseconds===null:Number.isFinite(sample.milliseconds)&&sample.milliseconds>=lag-2;
     });
   }
   assert.ok(matched,"Local roster did not return three measured delays, one unavailable and one offline");
   console.log("Verified five roster peers with fast, medium, slow, unknown and offline states");
   process.env.DORHAM_FIXTURE_ROSTER="1";
 }
 if(process.env.DORHAM_FIXTURE_INBOX){
   const code=(await request("servers/"+studio.id+"/invites",{uses:1,hours:1})).code;
   access="";
   const peer=await request("auth/register",{username:"preview_peer",displayName:"Sara",password:crypto.randomUUID()});
   access=peer.accessToken;
   await request("invites/join",{code});
   await request("dms",{userId:initial.user.id});
   const dm=(await request("bootstrap")).dms.find(d=>d.user.id===initial.user.id);
   assert.ok(dm);
   await request("messages",{conversationId:dm.id,content:"سلام، آماده‌ای؟"});
   access=initial.accessToken;
 }
 test=spawn("pwsh",["-NoProfile","-File",exe],{stdio:"inherit",windowsHide:true,env:{...process.env,DORHAM_FIXTURE_TURN:turnSecret,DORHAM_FIXTURE_PROFILE:join(dir,"gpui"),DORHAM_FIXTURE_PASSWORD:password}});
 assert.equal((await once(test,"exit"))[0],0);
 if(process.env.DORHAM_FIXTURE_INBOX){assert.equal(readFileSync(join(dir,"gpui","inbox-ok"),"utf8"),"matched");console.log("GPUI unread direct-message inbox passed")}
 if(process.env.DORHAM_SETTINGS_TEST==="1"){assert.equal(readFileSync(join(dir,"gpui","settings-ok"),"utf8"),"passed");console.log("Settings profile, recovery, preferences and restore verified");}
 if(process.env.DORHAM_FIXTURE_CALL==="1"){assert.equal(readFileSync(join(dir,"gpui","voice-ok"),"utf8"),"connected");console.log("GPUI window joined the local voice room");}
 if(windows){assert.equal(readFileSync(join(dir,"gpui","capture-ok"),"utf8"),"switched");console.log("Windows source previews, screen capture, live window swap and frame validation passed");}
 const rows=(await request("conversations/"+room.conversationId+"/messages")).messages;
 const expected=files?["سلام از دورهم","Image fixture"]:["سلام از دورهم"];
 if(process.env.DORHAM_FIXTURE_CHAT==="1"){
 assert.deepEqual(rows.map(m=>m.content),["سلام از دورهم","Edited :emoji-happy: @preview_test"]);
 assert.equal(rows[1].replyTo,rows[0].id);assert.ok(rows[1].editedAt>0);
 assert.equal(rows[1].reactions[0].emoji,"👍");
 const pins=await request("conversations/"+room.conversationId+"/pins");
 assert.deepEqual(pins.messages.map(m=>m.id),[rows[1].id]);
 assert.equal(readFileSync(join(dir,"gpui","search-ok"),"utf8"),"found");
 console.log("GPUI reply, edit, reaction, pin and search passed");
 }else assert.deepEqual(rows.map(m=>m.content),expected);
 if(files){assert.equal(rows[1].attachments.length,1);const file=rows[1].attachments[0];assert.equal(file.name,filename);assert.equal(file.size,fixtureFile.length);console.log("GPUI file staging, upload and message attachment passed")}
 console.log("Window login, draft isolation, send and server receipt passed");
 if(process.env.DORHAM_TEST_RESTART==="1"){
 const gone=once(server,"exit");server.kill();await gone;
 test=spawn("pwsh",["-NoProfile","-File",exe],{stdio:"inherit",windowsHide:true,env:{...process.env,DORHAM_FIXTURE_PASSWORD:"",DORHAM_FIXTURE_OFFLINE:"1",DORHAM_FIXTURE_PROFILE:join(dir,"gpui")}});
 assert.equal((await once(test,"exit"))[0],0);
 assert.equal(readFileSync(join(dir,"gpui","offline-ok"),"utf8"),"restored");
 console.log("Full process restart without a password or server restored account, last room, history and draft");
 server=startServer();
 for(let i=0;i<60;i++){
 assert.equal(server.exitCode,null,"Local server stopped");
 if(await fetch(host+"/ready").then(r=>r.ok).catch(()=>false))break;
 await delay(100);
 }
 const pid=spawnSync("netstat.exe",["-ano","-p","tcp"],{encoding:"utf8",windowsHide:true});
 assert.ok(pid.stdout.split("\n").some(l=>l.includes("127.0.0.1:38473 ") && l.trim().split(/\s+/).at(-1)===String(server.pid) && l.includes("LISTENING")),"Local server did not own the port");
 test=spawn("pwsh",["-NoProfile","-File",exe],{stdio:"inherit",windowsHide:true,env:{...process.env,DORHAM_FIXTURE_PASSWORD:"",DORHAM_FIXTURE_REPLAY:"1",DORHAM_FIXTURE_PROFILE:join(dir,"gpui")}});
 assert.equal((await once(test,"exit"))[0],0);
 const replay=await request("conversations/"+room.conversationId+"/messages");
 assert.deepEqual(replay.messages.map(r=>r.content),[...expected,"Queued while offline","Second\nline"]);
 console.log("Reconnected on disk session alone. Both offline messages received exactly once in order");
 }
 }else{
 test=spawn(exe,["--include-ignored","--test-threads=1","--skip","wire::windows_public_readiness","--skip","windows_ui::update::tests::check_",...(process.env.DORHAM_TEST_FILTER?[process.env.DORHAM_TEST_FILTER]:[])],{stdio:"inherit",windowsHide:true,cwd:dir,env:{...process.env,DORHAM_FIXTURE_TURN:turnSecret}});
 const [status]=await once(test,"exit");
 assert.equal(status,0,"GPUI integration tests failed");
 }
}finally{
 clearInterval(guard);
 for(const peer of rosterPeers)peer.disconnect();
 await Promise.all([windows,server,media,turn].map(async p=>{
 if(!p||p.exitCode!==null||p.signalCode)return;
 const closed=once(p,"exit");if(p===turn)p.stdin.end();else p.kill();
 await Promise.race([closed,delay(2000,undefined,{ref:false})]);
 if(p.exitCode===null&&!p.signalCode)p.kill();
 }));
 if(dirname(resolve(dir))===resolve(tmpdir())&&/^dorham-gpui-[a-zA-Z0-9]{6}$/.test(basename(dir)))rmSync(dir,{recursive:true,maxRetries:4,retryDelay:100});
 console.log("Peak system RAM",peak.toFixed(2),"GiB");
 if(aborted)throw new Error("Stopped at RAM limit");
}
