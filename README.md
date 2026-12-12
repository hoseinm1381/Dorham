# Dorham

Dorham is a self-hosted chat, voice, and screen-sharing app for communities and small teams. It includes private messages, invite links, public channel IDs, English and Persian, and two interface layouts. The browser app runs on the same origin as the Go backend. Windows and Android clients can connect to your HTTPS server.

**Source version:** 2.3.1.

| What you want to do | Start here |
| --- | --- |
| Run a local copy or host your own server | [Self-host Dorham](docs/SELF-HOSTING.md) |
| Sign in, invite friends, join voice, or watch a share | [Use Dorham](docs/USER-GUIDE.md) |
| Configure HTTPS, Docker, TURN, or LiveKit | [Deployment reference](docs/DEPLOYMENT.md) |
| Back up, restore, or upgrade a server | [Operations guide](docs/OPERATIONS.md) |
| Find feature docs and historical releases | [Documentation index](docs/README.md) |

## Run locally

Install Git, Node.js 24 LTS (24.22.1 or later in the 24.x line), npm, and Go 1.26.8 or later.

```sh
git clone https://github.com/hoseinm1381/Dorham.git
cd Dorham
npm ci --ignore-scripts
cp .env.example .env
npm run build:api:go
npm run build:web
npm start
```

On Windows PowerShell, use `Copy-Item .env.example .env` in place of `cp`. The Go hosting build skips npm dependency install hooks for the legacy Node backend. Open [http://localhost:3001](http://localhost:3001), create an account, and save the recovery codes. Local state goes in `data/`. For a public instance, follow the [HTTPS and persistence setup](docs/SELF-HOSTING.md#2-host-on-a-linux-server).

## Development

- `apps/api-go` serves the production HTTP API, WebSocket signaling, and built web app.
- `apps/web` contains both interface layouts and the shared browser frontend.
- `apps/desktop-tauri` and `apps/android` contain the Windows and Android clients. The Node backend and Electron client are maintained separately in `apps/api` and `apps/desktop` for compatibility.
- `packages/contracts` and `packages/media` contain shared validation and media transports.

For developer tests, install with plain `npm ci` so the legacy Node test dependencies can set up. Run `npm run typecheck`, `npm test`, and `npm run test:api:go` before submitting changes. Keep environment files, private data, generated builds, and signing keys outside commits. [Testing guide and build tools](docs/TESTING.md)

## License

Dorham's original software and documentation are available under the [MIT License](LICENSE). Bundled third-party components remain under their respective licenses. [Third-party notices](docs/README.md#third-party-notices)

If you self-host Dorham or build on it, we’d appreciate an optional credit in your About page or footer. [Powered by Dorham](https://github.com/hoseinm1381/Dorham)
