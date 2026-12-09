# Self-host Dorham

Dorham's Go backend serves the web app, API, and WebSockets on one port. Start with SQLite and the browser client. A public instance also needs HTTPS and persistent data storage.

## 1. Try it locally

Install Git, Node.js 24 LTS (24.22.1 or later in 24.x), npm, and Go 1.26.8 or later. Some npm dependencies require Python 3 and a C/C++ toolchain. On Linux, install your distribution's compiler and make packages. On Windows, use Visual Studio C++ Build Tools and the Windows SDK if native dependency installation requires them. Put Go on PATH or set `DORHAM_GO` to the compiler executable.

```sh
git clone https://github.com/hoseinm1381/Dorham.git
cd Dorham
npm ci
cp .env.example .env
npm run build:api:go
npm run build:web
npm start
```

On Windows PowerShell, use `Copy-Item .env.example .env` in place of `cp`. Visit [http://localhost:3001](http://localhost:3001) or check [http://localhost:3001/ready](http://localhost:3001/ready). Create an account and save its recovery codes. The database and uploads are stored under `data/` by default. Change `PUBLIC_URL` whenever you change the address people will use, so invitations point to the right server.

## 2. Host on a Linux server

The example uses a Linux x86-64 VPS with systemd, Caddy, SSH access, and a DNS name such as `chat.example.com`. It assumes the commands run from the checked-out repository and the server has a sudo user.

Build the Linux binary and the web app. On another build machine, use the same commands and transfer the two outputs to the server first. The runtime needs the compiled binary and web files. Node, npm, Go, and source are build-time dependencies.

```sh
npm ci
npm run build:server
```

Create the service account and install the new instance's files.

```sh
id -u dorham >/dev/null 2>&1 || sudo useradd --system --no-create-home --shell /usr/sbin/nologin dorham
sudo install -d -o dorham -g dorham -m 0750 /var/lib/dorham
sudo install -d -m 0755 /opt/dorham/apps/api-go/dist /opt/dorham/apps/web/dist
sudo install -m 0755 apps/api-go/dist/dorham /opt/dorham/apps/api-go/dist/dorham
sudo cp -R apps/web/dist/. /opt/dorham/apps/web/dist/
sudo install -d -m 0750 /etc/dorham
sudo touch /etc/dorham/dorham.env
sudo chmod 0600 /etc/dorham/dorham.env
sudoedit /etc/dorham/dorham.env
```

Replace the example domain. Generate a private bootstrap secret with `openssl rand -hex 32` and paste it into the environment file.

```dotenv
NODE_ENV=production
HOST=127.0.0.1
SERVER_PORT=3001
PUBLIC_URL=https://chat.example.com
ALLOWED_ORIGINS=https://chat.example.com,capacitor://localhost,https://localhost,dorham://app
TRUSTED_PROXIES=127.0.0.1
COOKIE_SECURE=true
DATA_DIR=/var/lib/dorham
MEDIA_TRANSPORT=mesh
BOOTSTRAP_ADMIN_SECRET=replace-with-your-generated-secret
```

Create `/etc/systemd/system/dorham.service` with the following content using `sudoedit`.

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

Point the hostname's DNS records at the server. Allow inbound TCP ports 80 and 443 and keep port 3001 on loopback. Install Caddy and add a site block to `/etc/caddy/Caddyfile`. [Caddy HTTPS requirements](https://caddyserver.com/docs/automatic-https#hostname-requirements)

```caddyfile
chat.example.com {
    encode zstd gzip
    reverse_proxy 127.0.0.1:3001
}
```

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now dorham
sudo caddy validate --config /etc/caddy/Caddyfile
sudo systemctl enable --now caddy
sudo systemctl reload caddy
curl --fail http://127.0.0.1:3001/ready
curl --fail https://chat.example.com/ready
```

If only the HTTPS check fails, check DNS, the host and provider firewalls, and Caddy's logs. If the local check fails, run `sudo journalctl -u dorham -n 50 --no-pager` and check paths, permissions, and configuration.

## 3. Claim administration and test the server

1. Open the public HTTPS address, register your account, and save its recovery codes. In **Account settings → Instance administration**, claim the instance with the bootstrap secret. Remove the secret from the environment file afterward and restart the service.
2. Create a community server. In **Server Settings → Invitations**, create an invite for a second account. Test joining and sending a message. Decide whether to leave registration open after onboarding. `REGISTRATION_OPEN=false` closes ordinary sign-ups.
3. Join the same voice channel from two devices on different networks. Check that both hear each other and can watch a screen share. The browser needs HTTPS outside loopback. If chat works but media fails, configure [TURN or LiveKit](DEPLOYMENT.md#turn-and-livekit) and repeat the test.
4. For Windows or Android, enter the HTTPS address in the client's custom server field. Native packages and their updater feeds have a separate distribution and signing process. [User guide](USER-GUIDE.md)

## 4. Protect your data

Keep private configuration, the database, and uploads outside the application directory. Back up the entire persistent data tree and any separate upload directory before upgrades. Schedule service restarts around active calls. Restore a backup to a separate instance periodically to confirm it works. [Operations and recovery](OPERATIONS.md)
