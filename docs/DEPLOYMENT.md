# Deployment reference

Use the [self-hosting guide](SELF-HOSTING.md) to install a fresh instance. Public installations need a stable HTTPS origin, a reverse proxy that supports WebSocket upgrades, and a persistent directory owned by the Dorham service user.

## Optional native backup route in 2.3.0

Self-hosted servers do not need a relay. Route selection runs at launch only for the official server in the Windows and Android apps. A browser keeps the website's existing route. No production API or schema changes are required.

The approved Botkeep Node.js 24 workload runs `node dorham-route.cjs` from [the standalone listener](../deployment/dorham-route.cjs) with the `ws` package installed and the host-provided `SERVER_PORT`. The provider must forward HTTPS WebSocket upgrades for `/dorham/v1` and allow outbound TLS to the official app, voice and TURN hosts. Ordinary HTTP requests return 404 by design. Keep the route hostname assigned to this workload. A GitHub redeploy of an older project can replace manually uploaded files. Retain the listener and startup setting when rebuilding.

The local app bridge carries TLS to the original API and voice hosts inside the backup WebSocket. TURN uses temporary LiveKit credentials, a WebSocket leg to the gateway and a separate TLS leg to the existing TURN service. The gateway can observe traffic timing and TURN metadata. It needs no production service keys. Requests share gateway source addresses on the backend, so check rate limits under load.

For acceptance, block the direct route in a test profile and verify login, Socket.IO and a private call with an independently connected peer. Confirm an active relay candidate and growing inbound audio energy on both sides. Test both routes failing, then retry after restoring connectivity. Verify Android foreground calls and background behavior on physical hardware before rollout.

## Build a portable Go bundle

From the repository root, install the prerequisites from the [self-hosting guide](SELF-HOSTING.md) and make Python 3 available for ZIP packaging.

```sh
npm ci --ignore-scripts
npm run build:server
npm run deploy:bundle
```

This produces `artifacts/Dorham-2.1.0-Go-Server.zip` and `artifacts/server-2.1.0-go/`. The directory contains the Linux x86-64 binary, browser assets, deployment examples, and a `GO_RELEASE.json` SHA-256 inventory. Keep `apps/api-go/dist/dorham` and `apps/web/dist` in their original relative locations because the runtime resolves the web files from its working directory. Ensure the binary is executable after extraction.

## Docker

Build from the generated Go bundle, then run with a persistent volume and the application port bound to loopback. This example assumes a reverse proxy on the same host and a private environment file containing the public HTTPS address, allowed origins, and bootstrap secret.

```sh
docker build -f deployment/Dockerfile.go -t dorham:2.1.0 artifacts/server-2.1.0-go
docker volume create dorham-data
docker run --name dorham --restart unless-stopped \
  --env-file /etc/dorham/dorham.env \
  -e HOST=0.0.0.0 -e DATA_DIR=/data \
  -p 127.0.0.1:3001:3001 -v dorham-data:/data dorham:2.1.0
```

Use the proxy configuration and readiness checks in the [self-hosting guide](SELF-HOSTING.md#2-host-on-a-linux-server). For forwarded client addresses, set `TRUSTED_PROXIES` to the actual proxy address Dorham sees. A proxy on the host may appear as the Docker bridge gateway. Keep the service port private. Use a storage path the container's service user (UID 10001) can write if you substitute a bind mount.

## TURN and LiveKit

Start with `MEDIA_TRANSPORT=mesh` for direct peer connections. Dorham has no default public STUN service. Set `STUN_URLS` to an appropriate STUN endpoint if you need it. For users on restrictive networks, provision a TURN relay whose public network endpoints are reachable by clients.

```dotenv
TURN_URLS=turn:relay.example.com:3478?transport=udp,turn:relay.example.com:3478?transport=tcp
TURN_USERNAME=replace-with-your-turn-username
TURN_PASSWORD=replace-with-your-turn-password
```

With a relay configured for TURN REST credentials, use its `TURN_SECRET` instead of static credentials. A managed Cloudflare TURN adapter instead uses `CLOUDFLARE_TURN_KEY_ID` and `CLOUDFLARE_TURN_API_TOKEN`. With managed Cloudflare TURN, leave `TURN_URLS` empty. Keep secrets in the server environment. [TURN setup details](EXPRESSTURN.md)

For a LiveKit SFU, deploy LiveKit separately and configure Dorham with the public WSS client URL and server API credentials. `LIVEKIT_API_URL` can point to an internal HTTP control address when the two services share a private network. Configure the SFU's UDP/TCP media ports as well as HTTPS/WSS. [LiveKit firewall reference](https://docs.livekit.io/transport/self-hosting/ports-firewall/)

```dotenv
MEDIA_TRANSPORT=livekit
LIVEKIT_URL=wss://media.example.com
LIVEKIT_API_KEY=replace-with-your-key
LIVEKIT_API_SECRET=replace-with-your-secret
```

Optional LiveKit screen relay processing needs FFmpeg with libvpx. Set `SCREEN_RELAY_SLOTS=0` if you do not provision it. Test voice and screen sharing between representative clients on different networks. An HTTPS readiness response only checks the application HTTP path.

## Optional services

- **PostgreSQL.** Start a fresh instance with a dedicated PostgreSQL database and set `DATABASE_URL` in the private environment. Existing SQLite records need an explicit migration. Keep a verified source backup.
- **Speech.** Install a compatible Python/Piper environment and models separately. [Text-to-speech setup](TTS.md)
- **Native distribution.** Build or obtain matching Windows and Android clients separately. Web hosting works independently of native signing and updater feeds.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Local readiness fails | Service logs, working directory, binary permissions, and persistent data permissions |
| Public readiness fails while loopback works | DNS, certificate, reverse-proxy target, host firewall, and cloud ingress |
| Sign-in loops or native login fails | Exact HTTPS `PUBLIC_URL`, `COOKIE_SECURE`, the allowed origin list, and a trusted certificate |
| Chat works but voice or screen sharing fails across networks | Microphone access, TURN credentials and reachability, and the LiveKit media ports if enabled |
| Old UI or mismatched capabilities after upgrade | Update the web assets and Go binary from the same version, then reload the browser and check the service worker |
| Files or messages disappear after deployment | Check `DATA_DIR`, its persistent mount, and any separate `ATTACHMENT_DIR` |

For rollback, backups, and continuity, see [operations](OPERATIONS.md). Earlier provider-specific instructions are indexed under [historical deployments](README.md#historical-releases-and-deployments).
