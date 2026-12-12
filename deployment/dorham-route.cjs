// Dorham-only Botkeep listener. Never accepts arbitrary destinations, HTTP requests or CONNECT targets.
// Browser TLS terminates at the original Dorham host. TURN over TCP goes to the existing TLS relay.
const net = require('node:net');
const tls = require('node:tls');
const hosts = ['dorhamapp.ir', 'voice.dorhamapp.ir'];
const turn = 'turn.dorhamapp.ir';
const counts = new Map();
const { WebSocketServer, createWebSocketStream } = require('ws');
const ws = new WebSocketServer({noServer:true, maxPayload: 262144, perMessageDeflate:false});
const http = require('node:http').createServer((_q,r)=>{r.writeHead(404);r.end()});
http.on('upgrade',(req,socket,head)=>{
  if (req.url!=='/dorham/v1') return socket.destroy();
  socket.on('error',()=>socket.destroy());
  ws.handleUpgrade(req,socket,head,connection=>{
    const stream = createWebSocketStream(connection);
    stream.remoteAddress = socket.remoteAddress;
    stream.setTimeout = (ms,fn)=>socket.setTimeout(ms,fn);
    serve(stream);
  });
});

function serverName(buf) {
  // Read only the first complete TLS ClientHello, including SNI, before opening an upstream.
  if (buf.length < 5) return;
  if (buf[0] !== 22 || buf[1] !== 3) throw Error();
  const end = 5 + buf.readUInt16BE(3);
  if (buf.length < end) return;
  if (buf[5] !== 1 || buf.readUIntBE(6,3) + 9 !== end) throw Error();
  let i = 43;
  i += 1 + buf[i];
  i += 2 + buf.readUInt16BE(i);
  i += 1 + buf[i];
  if (i + 2 + buf.readUInt16BE(i) !== end) throw Error();
  i += 2;
  while (i + 4 <= end) {
    const kind = buf.readUInt16BE(i), size = buf.readUInt16BE(i+2);
    i += 4;
    if (i + size > end) throw Error();
    if (kind === 0) {
      if (size < 6 || buf.readUInt16BE(i) !== size-2 || buf[i+2] !== 0 || buf.readUInt16BE(i+3) !== size-5) throw Error();
      return buf.toString('latin1', i+5, i+size);
    }
    i += size;
  }
  throw Error();
}

function serve(socket) {
  const key = socket.remoteAddress;
  const n = counts.get(key) || 0;
  if (n >= 48 || counts.size >= 512) return socket.destroy();
  counts.set(key,n+1);
  let pending = Buffer.alloc(0), upstream;
  socket.on('error',()=>socket.destroy());
  socket.on('close',()=>{
    upstream?.destroy();
    const left = counts.get(key)-1;
    if (left) counts.set(key,left); else counts.delete(key);
  });
  socket.setTimeout(8000,()=>socket.destroy());
  socket.on('data', inspect);
  function inspect(chunk) {
    try {
      pending = Buffer.concat([pending,chunk]);
      if (pending.length > 98304) throw Error();
      let target;
      const media = pending[0] === 0;
      if (media) {
        if (pending.length < 20) return;
        if (![1,3].includes(pending.readUInt16BE(0)) || pending.readUInt32BE(4)!==0x2112a442) throw Error();
      } else {
        const name = serverName(pending);
        if (!name) return;
        if (!hosts.includes(name)) throw Error();
        target = name;
      }
      socket.pause();
      socket.removeListener('data',inspect);
      upstream = media ? tls.connect({host:turn,port:443,servername:turn}) : net.connect(443,target);
      upstream.on('error',()=>socket.destroy());
      upstream.on('close',()=>socket.destroy());
      upstream.once(media?'secureConnect':'connect',()=>{
        socket.setTimeout(150000);
        upstream.write(pending);
        pending = Buffer.alloc(0);
        upstream.pipe(socket);
        socket.pipe(upstream);
      });
    } catch { socket.destroy(); }
  }
}

if (require.main === module) {
  // Accept WebSocket upgrades only. Never expose a raw TURN or TLS forwarding port.
  http.maxConnections = 320;
  http.headersTimeout = 8000;
  http.requestTimeout = 10000;
  http.listen(Number(process.env.SERVER_PORT),'0.0.0.0',()=>console.log('Dorham route 2.3.0 WSS ready'));
}
module.exports = { serve, serverName };
