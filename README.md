<div align="center">

<img src="docs/brand/orbit-mark.svg" alt="Orbit" width="128">

# Orbit

<p>
  <strong>Unified Customer Support Desk + Project &amp; Backlog + JMAP Webmail in one compiled Rust platform.</strong><br>
  Pulsar CS Desk + Saturn Backlog + Mercury Mail on one port (<code>:3000</code>) with 1x SSO, Argon2id security, and live custom themes.
</p>

[![Last Commit](https://img.shields.io/github/last-commit/aphelion31/orbit/develop?style=flat-square&logo=github)](https://github.com/aphelion31/orbit/commits/develop)
[![GitHub Stars](https://img.shields.io/github/stars/aphelion31/orbit?style=flat-square&logo=github)](https://github.com/aphelion31/orbit/stargazers)
[![Release](https://img.shields.io/github/v/release/aphelion31/orbit?style=flat-square&logo=github)](https://github.com/aphelion31/orbit/releases)
[![Rust](https://img.shields.io/badge/backend-Rust%20(Axum%20%2B%20SQLx)-orange?style=flat-square&logo=rust)](https://github.com/aphelion31/orbit)
[![Auth](https://img.shields.io/badge/auth-Argon2id-2E9B78?style=flat-square)](docs/architectures/03.BRIDGE-COMPAT.md)
[![License](https://img.shields.io/badge/license-MIT%20%2B%20AGPL--3.0-lightgrey?style=flat-square)](LICENSE)

</div>

<div align="center">

  <a href="https://github.com/aphelion31/orbit/releases/download/readme-assets/orbit-demo.mp4">
    <img src="https://github.com/aphelion31/orbit/releases/download/readme-assets/orbit-demo.gif" alt="Orbit 5-chapter walkthrough: Orbit Hub with Pulsar/Saturn/Mercury &amp; db_orbit_* Postgres, 1x SSO, CS-to-Backlog with attachment, Saturn live theme sync, and Mercury JMAP webmail" width="900">
  </a>

  <p><em>5-chapter end-to-end walkthrough (1x speed: Hub + DBs · 1x SSO · CS->Backlog · Theme Sync · Mercury Mail) — click preview to open full MP4</em></p>

</div>

> **Attribution:** Orbit is not a hidden rebrand — it explicitly unifies open-source Rust projects under one workspace while preserving each product's visual identity and schemas:
> - **Orbit Hub** (`crates/orbit/src/master.html`) mounted at **`/master/`** (`/` redirects to `/master/`) — unified launcher with branded cards for Pulsar, Saturn, Mercury, SuperAdmin, God Mode, and Spaces plus a live **PostgreSQL Databases** status panel (`db_orbit_pulsar`, `db_orbit_saturn`, `db_orbit_mercury`)
> - **Pulsar** (`crates/pulsar`, MIT — Rust + React Router rewrite of [Chatwoot](https://github.com/chatwoot/chatwoot) 4.20.3, Chatwoot © Chatwoot Inc.) mounted at **`/pulsar/`** (`/app/` redirects to `/pulsar/`) — includes **Dual WhatsApp channels** (native pure-Rust WhatsApp Web QR/Pair Code with built-in anti-spam/anti-broadcast guardrails + Meta WhatsApp Cloud API with lossless in-place upgrade) and **SuperAdmin Role/Approval & 6-Digit Email OTP** (`App Configs -> Email OTP Sender`)
> - **Saturn** (`crates/saturn`, AGPL-3.0 — Rust + React Router rewrite of [Plane](https://github.com/makeplane/plane), Plane © Plane Software, Inc.) mounted at **`/saturn/`** (plus `/god-mode/` admin & `/spaces/` public boards) with **ClickUp-Style Template Center** (`orbit seed-templates` + `/api/v1/orbit/templates`)
> - **Mercury** (`crates/mercury` Axum + Tokio JMAP/status/SPA layer + `web/mercury` [MailCraft Web](https://github.com/ZIDAN44/mailcraft) Rust/WASM client + bundled `orbit-mercury` image [`docker/mercury/Dockerfile`](docker/mercury/Dockerfile) powered by [Stalwart](https://github.com/stalwartlabs/stalwart) `v0.16` AGPL-3.0 backed by `db_orbit_mercury`) mounted at **`/mercury/`** — local-first JMAP webmail with JMAP/IMAP/SMTP mail backend
> - **Orbit Bridge** (`crates/orbit/`) connecting Pulsar, Saturn, and Mercury on **one port (`:3000`)**

---

<div align="center">

## Naming &amp; Philosophy

</div>

| Product | Color | Astronomical / Mythological Root | Meaning | Philosophy &amp; Role | Mount Path |
| --- | --- | --- | --- | --- | --- |
| <img src="docs/brand/orbit-mark.svg" alt="Orbit" width="24" align="absmiddle"> **Orbit** | `#2E9B78` | Lintasan benda langit mengelilingi benda langit lain | Keterhubungan, ekosistem, pergerakan, pusat koordinasi | Induk platform yang menyatukan seluruh aplikasi bekerja dalam satu ekosistem | `/master/` (`/`) |
| <img src="docs/brand/pulsar-mark.svg" alt="Pulsar" width="24" align="absmiddle"> **Pulsar** | `#3B7AF5` | Bintang neutron yang berputar sangat cepat dan memancarkan gelombang radiasi secara berkala | Sinyal, komunikasi, frekuensi, respons | Pusat komunikasi yang terus menerima dan mengirim sinyal (**Customer Support** — rewrite Chatwoot) | `/pulsar/` (`/app/`) |
| <img src="docs/brand/saturn-mark.svg" alt="Saturn" width="24" align="absmiddle"> **Saturn** | `#C96E32` | Planet keenam dari Matahari yang terkenal dengan sistem cincinnya | Struktur, keteraturan, sistem, organisasi | Segala pekerjaan tersusun dan terorganisasi (**Project Management** — rewrite Plane) | `/saturn/` |
| <img src="docs/brand/mercury-mark.svg" alt="Mercury" width="24" align="absmiddle"> **Mercury** | `#17859C` | Planet terdekat Matahari sekaligus dewa pembawa pesan dalam mitologi Romawi | Kecepatan, pengantaran pesan, koneksi langsung | Pengantar pesan yang gesit dan terhubung dalam ekosistem Orbit (**Email** — MailCraft WASM + Stalwart JMAP) | `/mercury/` |

---

<div align="center">

## Quick Start

</div>

```bash
cp .env.example .env
# Set a strong SECRET_KEY in .env (>= 64 hex chars)
docker compose up --build -d
```

- **Orbit Hub:** `http://localhost:3000/master/` (`/` redirects here)
- **Pulsar CS Desk:** `http://localhost:3000/pulsar/` (`/app/` redirects here)
- **Saturn Project & Backlog:** `http://localhost:3000/saturn/` (`http://localhost:3000/god-mode/` admin, `/spaces/` boards; `Templates` dock button for ClickUp-style boards)
- **Mercury Mail (JMAP):** `http://localhost:3000/mercury/` (local-first MailCraft Web WASM client with Orbit Hub switcher, backed by `orbit-mercury` pure-Rust mail server powered by Stalwart `v0.16` on `db_orbit_mercury`)
- Compose runs **`nginx` (`:3000 -> :80`) -> `axum` (`:3000`, [`docker/axum/Dockerfile`](docker/axum/Dockerfile)) + `mercury` (`orbit-mercury`, [`docker/mercury/Dockerfile`](docker/mercury/Dockerfile), `:8080`) -> `postgres` (`pgvector/pgvector:pg17` with [`docker/postgres/init-dbs.sql`](docker/postgres/init-dbs.sql))**, hardened with `read_only: true`, `cap_drop: [ALL]`, and `tmpfs` mounts.

<details>
<summary><strong>Local Bare-Metal Development &amp; Environment Variables</strong></summary>

```bash
# 1. Optional: pre-create databases (orbit auto-creates db_orbit_pulsar, db_orbit_saturn, db_orbit_mercury by default)
./target/release/orbit init-db   # or leave ORBIT_AUTO_CREATE_DB=1 on first run

# 2. Build Pulsar SPA & fetch Mercury Web bundle once
./scripts/build-web.sh
./scripts/fetch-mercury.sh

# 3. Seed admin account + workspace + default Orbit Backlog integration
cargo run --release -- seed admin@orbit.local 'Change-me-2026' OrbitCo

# 4. Run Orbit on :3000
cargo run --release
```

For Postgres-only local development, use `docker compose -f docker-compose.dev.yaml up -d`.

| Env | Default | Purpose |
| --- | --- | --- |
| `ORBIT_DATABASE_URL` | unset | Optional base Postgres URL used to derive `db_orbit_pulsar`, `db_orbit_saturn`, `db_orbit_mercury` |
| `PULSAR_DATABASE_URL` | `postgres://localhost/db_orbit_pulsar` | Postgres connection for Pulsar (with `pgvector`) |
| `SATURN_DATABASE_URL` | `postgres://localhost/db_orbit_saturn` | Postgres connection for Saturn |
| `MERCURY_DATABASE_URL` | `postgres://localhost/db_orbit_mercury` | Postgres connection for Mercury / Stalwart mail store |
| `ORBIT_AUTO_CREATE_DB` | `1` | Auto-create missing `db_orbit_*` databases and `vector` extension on startup |
| `BIND` | `0.0.0.0:3000` | Unified HTTP + WebSocket listen address |
| `FRONTEND_URL` / `WEB_URL` | `http://localhost:3000` | Public origin URL |
| `SECRET_KEY` / `SECRET_KEY_BASE` | dev key | Signs sessions, widget tokens, and file URLs |
| `PULSAR_WEB_DIR` | `web/pulsar/build/client` | Built Pulsar React Router SPA |
| `SATURN_WEB_DIR` | `web/saturn` | Prebuilt Saturn React Router SPAs (`web`, `admin`, `space`) |
| `MERCURY_WEB_DIR` | `web/mercury` | MailCraft Web WASM static bundle (`/mercury/`) |
| `PULSAR_STORAGE_DIR` | `storage/pulsar` | Pulsar media & upload storage |
| `SATURN_STORAGE_DIR` | `storage/saturn` | Saturn work-item asset storage |

</details>

---

<div align="center">

## Benchmarks &amp; Footprint

</div>

Measured directly on the compiled macOS `arm64` `--release` binaries, Rust source trees, and upstream metrics recorded in [`aphelion31/pulsar`](https://github.com/aphelion31/pulsar#readme) &amp; [`aphelion31/saturn`](https://github.com/aphelion31/saturn#readme):

### Codebase &amp; Binary Size

| Dimension | Original Chatwoot + Plane | Separate Pulsar + Saturn | Unified Orbit (Single Binary) |
| --- | --- | --- | --- |
| **Backend source LOC** | `432,412` (`301,161` Ruby + `131,251` Python/TS) | `90,487` (`52,605` Pulsar + `37,882` Saturn) | **`93,620`** across `113` `.rs` files (**4.6× smaller than upstream**) |
| **Compiled release binary** | `709 MB` Chatwoot Docker + `246 MiB` Plane `.venv` | `47.2 MiB` (`28.1 MiB` + `19.1 MiB`) | **`32.3 MiB`** single `orbit` binary (**−32% vs separate**) |
| **Frontend SPAs** | Vite/Vue + Next/RR + Node SSR/Live | Static React Router (`30 MiB` + `61 MiB`) | Same static SPAs on `:3000` (**zero Node runtime**) |

### Runtime &amp; Integration Overhead

| Dimension | Original Chatwoot + Plane | Separate Pulsar + Saturn | Unified Orbit |
| --- | --- | --- | --- |
| **Runtime processes** | Rails, Sidekiq, Django, Celery, Node live, Caddy, MinIO, Redis, RabbitMQ, Postgres | `pulsar` + `saturn` + Postgres (2 app ports) | **2 processes (`orbit` + PostgreSQL)** on `:3000` |
| **CS -> Backlog link** | External HTTP webhooks + separate credentials | External webhooks + separate logins | **In-process Rust bridge**, instant private-note sync, 1x SSO |
| **Password hashing** | `bcrypt` + `pbkdf2_sha256` | Upgraded in Orbit | **Argon2id** (`m=19456,t=2,p=1`) + seamless legacy upgrade |

---

<div align="center">

## Screenshots

Captured headlessly against a live **Orbit** server connected to PostgreSQL (**zero console/hydration errors, zero failed HTTP requests**).

<table>
  <tr>
    <td align="center"><a href="docs/screenshots/master-hub.png"><img src="docs/screenshots/master-hub.png" alt="Orbit Workspace Hub with astronomical ephemeris, Pulsar/Saturn/Mercury core apps, live db_orbit_* PostgreSQL ledger, and admin/public ownership" width="440" /></a><br>Orbit Hub (<code>/master/</code>) &amp; Live PostgreSQL DBs</td>
    <td align="center"><a href="docs/screenshots/mercury-mail.png"><img src="docs/screenshots/mercury-mail.png" alt="Mercury Mail pure-Rust Axum JMAP webmail with Quicksilver Teal theme and multi-account encrypted vault" width="440" /></a><br>Mercury Mail (<code>/mercury/</code> · Pure-Rust JMAP)</td>
  </tr>
  <tr>
    <td align="center"><a href="docs/screenshots/login.png"><img src="docs/screenshots/login.png" alt="Orbit Unified Login with Orbit Jade default" width="440" /></a><br>1x Unified Login (Orbit Jade <code>#2E9B78</code>)</td>
    <td align="center"><a href="docs/screenshots/cs-inbox-context-menu.png"><img src="docs/screenshots/cs-inbox-context-menu.png" alt="Right-click CS message bubble Masukin Backlog Orbit" width="440" /></a><br>Right-Click Chat -> <code>Masukin Backlog (Orbit)</code></td>
  </tr>
  <tr>
    <td align="center"><a href="docs/screenshots/cs-inbox-bug-modal.png"><img src="docs/screenshots/cs-inbox-bug-modal.png" alt="Push Bug to Orbit Backlog modal with automatic attachment carry-over" width="440" /></a><br>Push Bug Modal (Auto Attachment Carry-Over)</td>
    <td align="center"><a href="docs/screenshots/orbit-settings.png"><img src="docs/screenshots/orbit-settings.png" alt="Orbit Backlog destination settings and Custom Theme Studio" width="440" /></a><br>Destination Settings &amp; Custom Theme Studio</td>
  </tr>
</table>

<a href="docs/screenshots/saturn-backlog-sso.png">
  <img src="docs/screenshots/saturn-backlog-sso.png" alt="Saturn Backlog issue view reached via 1x SSO with carried-over attachment and floating Theme dock" width="892" />
</a>
<br>
<em>Saturn Backlog via 1x SSO (Linked CS Issue + Attachment + Floating Theme Dock)</em>

</div>

---

## CS-to-Backlog Bridge

Right-click any customer message bubble in **Pulsar CS Desk** (or click the hover bug icon / right sidebar action) and choose **`Masukin Backlog (Orbit)`**. The modal pre-fills title, customer contact context, message text, and conversation link, then pushes either to a configurable **Todo / Board State** or Saturn's **Intake (Triage)** queue.

Attachments on the CS message (screenshots, logs) copy from Pulsar storage into Saturn's `file_assets` table &amp; disk storage (`include_attachments: true`). When a linked Saturn issue changes state (e.g. `Backlog` -> `Done`), Saturn's in-process `InternalEvent` bus automatically posts an internal **private note** back into the Pulsar conversation — no external webhooks required.

## 1x Unified SSO &amp; Argon2id Security

Signing into Pulsar automatically issues a Saturn `session-id` cookie (`/api/v1/orbit/auth/sync_saturn`); signing into Saturn exchanges into Pulsar devise headers (`/api/v1/orbit/auth/exchange_saturn`); unified sign-out clears both. Jump between **Saturn Backlog ↗** (`/`) and **Pulsar CS Desk ↗** (`/app/`) on the same origin without logging in twice.

Both engines hash credentials with **Argon2id** (`m=19456,t=2,p=1`): Pulsar hashes login passwords and devise tokens (`$argon2id$...`), while Saturn uses Django-compatible `argon2$argon2id$v=19$...` with constant-time dummy verification (`verify_dummy_async`). Legacy Chatwoot (`bcrypt`) and Plane/Django (`pbkdf2_sha256`) hashes verify cleanly and upgrade automatically on login.

## Custom Theme Engine

Orbit defaults to **Orbit Jade (`#2E9B78`)** matching the Orbit brand mark across both **Pulsar CS Desk (`/app/*`)** and **Saturn Backlog (`/`, `/god-mode/`, `/spaces/`)**, and lets teams customize the entire suite live:

- **8 curated presets** (`Orbit Jade`, `Orbit Blue`, `Royal Indigo`, `Cosmic Violet`, `Ocean Teal`, `Crimson Rose`, `Sunset Amber`, `Graphite`), custom `#RRGGBB` accent picker, optional surface tint, Light/Dark/System mode, and corner radius (`Sharp` / `Default` / `Rounded`).
- **Dynamic component cascade**: Tailwind v4 CSS variables (`--blue-1..12`, `--color-n-brand`, `--color-accent`, `--orbit-brand-ink`) and Saturn's `--brand-*` tokens update buttons, chat bubbles, badges, focus rings, logos, charts, links, and Saturn's floating dock in real time with WCAG contrast-aware text.
- **Cross-app persistence**: stored via `GET/PUT /api/v1/orbit/theme` (accepting Pulsar headers or Saturn cookie), served to Saturn via `GET /api/v1/orbit/theme.js`, and editable from **Orbit Settings**, **Sidebar Profile Menu**, **`⌘K` Appearance**, or Saturn's floating **Theme** dock.

## Automated Upstream Sync

Pull new features and fixes from **Pulsar** and **Saturn** anytime locally or via [`.github/workflows/sync-upstream.yml`](.github/workflows/sync-upstream.yml) (runs every 6 hours or on `repository_dispatch`) using `git merge-file` 3-way merging + Orbit feature safety guards, keeping `Masukin Backlog (Orbit)`, 1x SSO, and Orbit Theme overlays intact:

```bash
./scripts/sync-upstream.sh --check   # preview upstream changes
./scripts/sync-upstream.sh           # 3-way merge + build + tests + smoke.sh
./scripts/sync-upstream.sh --remote  # fetch directly from GitHub upstream repos
./scripts/sync-upstream.sh --only pulsar --pulsar-ref <sha>  # selective sync without touching Orbit branding
```

---

<div align="center">

## Star History

<a href="https://github.com/aphelion31/orbit/stargazers">
  <img src="docs/images/star-history.svg" alt="Orbit cumulative GitHub stars over time" width="800">
</a>

<p><em>Updated automatically by <code>github-actions[bot]</code> via <a href=".github/workflows/update-star-history.yml"><code>update-star-history.yml</code></a> (zero external cost).</em></p>

</div>

---

## Documentation &amp; Verification

- Full documentation index: [`docs/README.md`](docs/README.md) · Architecture: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) · Git &amp; PR rules: [`docs/github/`](docs/github/)
- Setup repo hooks after cloning:

```bash
git config core.hooksPath .githooks
scripts/new-branch.sh feat-my-change   # cuts OBT-NNN/feat-my-change from origin/develop
```

Verified across the workspace:

```bash
cargo test --workspace       # orbit: 8 passed | mercury: 3 passed | pulsar: 73 passed, 1 ignored | saturn: 53 passed
./tools/smoke.sh             # ORBIT SMOKE OK (API, SSO, Argon2id, theme API, live sync, attachments)
./tools/e2e-screenshots.sh   # ALL SCREENSHOTS & E2E CHECKS PASSED WITH ZERO ERRORS (7 PNGs)
./tools/record-demo.sh       # renders orbit-demo.mp4 & orbit-demo.gif via Playwright + ffmpeg
```

## License &amp; Credits

Orbit combines three components:
- `crates/pulsar` &amp; `web/pulsar` are licensed under **MIT** (see [`LICENSE`](LICENSE) and [`LICENSE-CHATWOOT`](LICENSE-CHATWOOT)).
- `crates/saturn` &amp; `web/saturn` are licensed under **AGPL-3.0-only** (see [`LICENSE-SATURN`](LICENSE-SATURN)).
- `crates/mercury` &amp; `web/mercury` ([MailCraft](https://github.com/ZIDAN44/mailcraft)) are dual-licensed under **MIT OR Apache-2.0** (bundled `LICENSE-MIT`, `LICENSE-APACHE`, and `ATTRIBUTION.md` are preserved inside the served `/mercury/` bundle).
- When distributing the unified binary/container, AGPL-3.0 obligations apply to the combined work alongside upstream Chatwoot MIT, Plane AGPL-3.0, and MailCraft MIT / Apache-2.0 notices.
