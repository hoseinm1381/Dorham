// Run from the repository root after cargo test --no-run. Never connects to a hosted database.
import {spawn,spawnSync} from "node:child_process";
import {once} from "node:events";
import {mkdtempSync,existsSync} from "node:fs";
import {resolve,join} from "node:path";
import {tmpdir,freemem,totalmem} from "node:os";
import {setTimeout as delay} from "node:timers/promises";
import assert from "node:assert/strict";
const exe=resolve(process.argv[2]||"");
assert.ok(process.argv[2] && existsSync(exe),"Supply the compiled Rust test binary");
const dir=mkdtempSync(join(tmpdir(),"dorham-gpui-"));
const host="http://127.0.0.1:38473";
const ram=()=>(totalmem()-freemem())/2**30;
let peak=ram(),test,aborted=false;
assert.ok(peak<15.5,"RAM threshold reached");
const server=spawn(resolve("apps/api-go/dist/dorham.exe"),[],{cwd:dir,windowsHide:true,stdio:"inherit",
 env:{SystemRoot:process.env.SystemRoot,PATH:process.env.PATH,TEMP:dir,TMP:dir,DATA_DIR:dir,HOST:"127.0.0.1",SERVER_PORT:"38473",PUBLIC_URL:host,TTS_KEEP_WARM:"false"}});
const guard=setInterval(()=>{
 peak=Math.max(peak,ram());
 if(peak>=15.5&&!aborted){
 aborted=true;
 for(const p of [test,server]) if(p?.pid && p.exitCode===null) p.kill();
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
 assert.ok(!aborted);
 if(process.argv[3]==="--window"){
 const password=crypto.randomUUID();
 let access="";
 async function request(path,data){
 const res=await fetch(host+"/api/v1/"+path,{method:data?"POST":"GET",headers:{"X-Dorham-Native":"1","Content-Type":"application/json",...(access?{Authorization:"Bearer "+access}:{})},body:data?JSON.stringify({...data,requestId:crypto.randomUUID()}):undefined});
 assert.ok(res.ok,path);
 return res.json();
 }
 access=(await request("auth/register",{username:"preview_test",displayName:"Native QA",password})).accessToken;
 await request("servers",{name:"Studio"});
 const room=(await request("bootstrap")).channels.find(c=>c.kind==="text");
 test=spawn("pwsh",["-NoProfile","-File",exe],{stdio:"inherit",windowsHide:true,env:{...process.env,DORHAM_FIXTURE_PASSWORD:password}});
 assert.equal((await once(test,"exit"))[0],0);
 const rows=(await request("conversations/"+room.conversationId+"/messages")).messages;
 assert.deepEqual(rows.map(m=>m.content),["سلام از دورهم"]);
 console.log("Window login, draft isolation, send and server receipt passed");
 }else{
 test=spawn(exe,["--include-ignored","--test-threads=1"],{stdio:"inherit",windowsHide:true,cwd:dir});
 const [status]=await once(test,"exit");
 assert.equal(status,0,"GPUI integration tests failed");
 }
}finally{
 clearInterval(guard);
 if(server.exitCode===null)server.kill();
 console.log("Peak system RAM",peak.toFixed(2),"GiB");
 if(aborted)throw new Error("Stopped at RAM limit");
}
