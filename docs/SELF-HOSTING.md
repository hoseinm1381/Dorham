# Self-host Dorham

Dorham serves the web app, API, and WebSocket connections from one Go process. Start with SQLite and the built-in web client. Add TURN or LiveKit when your users need reliable media between networks.

## Requirements

- A Linux host for an always-on server, or Windows for a local trial.
- Git, Node.js 24 LTS (at least 24.22.1), npm, and Go 1.26.8 or later compatible with the module. npm may also need Python 3 and a C/C++ toolchain for native build dependencies. On Windows, use Visual Studio C++ Build Tools and a Windows SDK if npm needs to compile them.
- For internet access, a hostname that resolves to the host and a reverse proxy that terminates HTTPS. The example uses Caddy.

## Try it locally

```sh
git clone https://github.com/hoseinm1381/Dorham.git
cd Dorham
npm ci
cp .env.example .env
npm run build:api:go
npm run build:web
npm start
```

On Windows PowerShell, replace the copy command with `Copy-Item .env.example .env`. Open **http://localhost:3001**, create an account, and create a server. Invite links use `PUBLIC_URL` from `.env`. The app creates its local database under `data/`.

## Run it on a Linux server

Build from the repository root using the commands above through `npm run build:web`. Run the resulting `apps/api-go/dist/dorham` and keep `apps/web/dist` in the same relative location. You can build on a separate machine with `npm run build:server` for Linux x86-64, then transfer those two outputs. The service does not need Node.js or Go at runtime.

The examples below use `/opt/dorham` for the application, `/var/lib/dorham` for data, and `chat.example.com` as a placeholder hostname. Run the setup commands as a user with sudo access.

```sh
id -u dorham >/dev/null 2>&1 || sudo useradd --system --no-create-home --shell /usr/sbin/nologin dorham
sudo install -d -o dorham -g dorham -m 0750 /var/lib/dorham
sudo install -d -m 0750 /etc/dorham
sudo touch /etc/dorham/dorham.env
sudo chmod 0600 /etc/dorham/dorham.env
sudoedit /etc/dorham/dorham.env
```

Put the following in the environment file. Replace the hostname and bootstrap secret. Generate a unique secret with `openssl rand -hex 32`. If you already have this environment file or service account, reuse them.

```dotenv
NODE_ENV=production
HOST=127.0.0.1
SERVER_PORT=3001
PUBLIC_URL=https://chat.example.com
ALLOWED_ORIGINS=https://chat.example.com,capacitor://localhost,https://localhost,dorham://app
COOKIE_SECURE=true
DATA_DIR=/var/lib/dorham
MEDIA_TRANSPORT=mesh
BOOTSTRAP_ADMIN_SECRET=replace-with-your-random-secret
```

Install the binary and web files under `/opt/dorham`, with read access for the service user and execute permission on the binary. Create `/etc/systemd/system/dorham.service` with these settings.

```ini
[Unit]
Description=Dorham
After=network.target

[Service]
User=dorham
Group=dorham
WorkingDirectory=/opt/dorham
EnvironmentFile=/etc/dorham/dorham.env
ExecStart=/opt/dorham/apps/api-go/dist/dorham
Restart=on-failure
UMask=0077
NoNewPrivileges=true

[Install]
WantedBy=multi-user.target
```

Install Caddy and add the hostname to its configuration (usually `/etc/caddy/Caddyfile`). Point DNS at the server and allow inbound TCP 80 and 443 so Caddy can issue a certificate. Leave port 3001 on loopback.

```caddyfile
chat.example.com {
    encode zstd gzip
    reverse_proxy 127.0.0.1:3001
}
```

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now dorham
sudo systemctl reload caddy
curl --fail https://chat.example.com/ready
```

If readiness fails, check `sudo journalctl -u dorham -n 50` and verify DNS, TLS, the environment file, and the working directory. Caddy proxies WebSocket upgrades through the same hostname.

## First sign-in and clients

1. Visit your HTTPS URL, create your account, then open **Account settings → Instance administration** to claim instance administration with the bootstrap secret. Remove the secret from the environment file and restart Dorham after claiming it.
2. Create a server and send an invite to another account. **Server Settings → Invitations → Public discovery** can give an eligible channel a searchable ID. A Dorham invite pasted into chat becomes an in-app join card.
3. Have another account sign in from a separate browser. Test chat, invite acceptance, voice and screen sharing. For Windows or Android, enter the HTTPS URL in the app's custom server address field. Native app installers and their publisher-managed update feeds are distributed separately from the self-hosted web server.

Browsers require a secure origin for microphone and screen capture. Loopback works for local testing. For restrictive networks, configure `TURN_URLS` with TURN credentials, or provision LiveKit and set `MEDIA_TRANSPORT=livekit`, `LIVEKIT_URL`, `LIVEKIT_API_KEY`, and `LIVEKIT_API_SECRET`. Test with users on different networks. See [TURN and LiveKit configuration](DEPLOYMENT.md#turn-and-livekit) and [optional speech setup](TTS.md).

## Back up and upgrade

- Back up the SQLite database, uploads, and private configuration together. See [operations and recovery](OPERATIONS.md) for the SQLite backup command and restore procedure. If you choose PostgreSQL, back up that database separately along with uploads. Changing `DATABASE_URL` does not move existing data.
- Build the intended release into a separate directory and verify it before replacing the application. Retain the previous binary and web assets. Keep `/var/lib/dorham` and the private environment outside the build. Apply updates during a quiet period because backend restarts can interrupt calls.
- After upgrading, verify `/ready`, sign in, check existing chat history, and test a voice call. Restore a backup into a separate instance periodically to verify recovery.
