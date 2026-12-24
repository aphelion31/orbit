<div align="center">

<img src="docs/brand/orbit-mark.svg" alt="Orbit" width="128">

# Orbit

<p>
  <strong>Unified Customer Support Desk + Project &amp; Backlog + JMAP Webmail + Web Analytics + Link &amp; Tool Hub in one compiled Rust platform.</strong><br>
  Orbit Hub + Pulsar CS Desk + Saturn Backlog + Mercury Mail + Venus Analytics + Klyro Links (plus SSO reverse-proxies for Polaris &amp; Veyra) behind one origin on <code>:3000</code> with 1x SSO, Argon2id security, and per-app logo default themes.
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
    <img src="https://github.com/aphelion31/orbit/releases/download/readme-assets/orbit-demo.gif" alt="Orbit 6-chapter feature walkthrough (~1m03s): Orbit Hub 1x SSO and Postgres DBs + Tools, Pulsar CS-to-Backlog and CRM/Reports/Inboxes, Saturn Sprint Cycles/Modules/Templates, Mercury JMAP Search/Reader/Send, Venus Overview/Events/Sessions/Realtime, and Klyro Short Links/QR/Analytics" width="900">
  </a>

  <p><em>Complete 6-chapter feature walkthrough (~1m03s: Orbit Hub · Pulsar · Saturn · Mercury · Venus · Klyro) — click preview for 1280×800 MP4, or open individual per-crate demos below</em></p>

</div>

> **Attribution:** Orbit explicitly unifies open-source Rust projects inside one Cargo workspace (plus isolated tool sidecars) while preserving each product's visual identity, brand-matched color theme, and isolated PostgreSQL schema (`db_orbit_*`):
> - **Orbit Hub &amp; Bridge** (`crates/orbit/`) mounted at **`/master/`** (`/` redirects to `/master/`) — workspace launcher with an animated ephemeris, live **PostgreSQL Databases** health ledger (`db_orbit_pulsar`, `db_orbit_saturn`, `db_orbit_mercury`, `db_orbit_venus`, `db_orbit_klyro`, `db_orbit_polaris`, plus Veyra `db_veyra` + `6/6 MMDB`), bidirectional 1x SSO, CS-to-Backlog bridge, ClickUp-style Template Center, RBAC/impersonation, and login audit logs.
> - **Pulsar** (`crates/apps/pulsar/`, `v1.11.0`, MIT — Rust + React Router rewrite of [Chatwoot](https://github.com/chatwoot/chatwoot) 4.20.3 + Data Exports, Shopify expiring token refresh &amp; Billing Help, Chatwoot © Chatwoot Inc.) mounted at **`/apps/pulsar/`** (`/pulsar/` &amp; `/app/` aliases) — omnichannel CS desk with **Dual WhatsApp channels** (native pure-Rust WhatsApp Web QR/Pair Code with anti-spam guardrails + Meta Cloud API), Captain AI, and **SuperAdmin Role/Approval &amp; 6-Digit Email OTP**.
> - **Saturn** (`crates/apps/saturn/`, AGPL-3.0 — Rust + React Router rewrite of [Plane](https://github.com/makeplane/plane), Plane © Plane Software, Inc.) mounted at **`/apps/saturn/`** (plus `/god-mode/` admin &amp; `/spaces/` public boards; assets under `/apps/saturn/assets/`) — project management, Kanban/cycles/pages, and **ClickUp-Style Template Center**.
> - **Mercury** (`crates/apps/mercury/`, MIT OR Apache-2.0 — pure-Rust Axum + Tokio JMAP webmail client with embedded [MailCraft](https://github.com/ZIDAN44/mailcraft) Fluent-2 UI parity, multi-account AES-256-GCM encrypted vault, full-height sandboxed reader, inline composer, Favorites &amp; drag-drop folders; paired with `orbit-mercury` [`docker/mercury/Dockerfile`](docker/mercury/Dockerfile) powered by [Stalwart](https://github.com/stalwartlabs/stalwart) `v0.16` AGPL-3.0 on `db_orbit_mercury`) mounted at **`/apps/mercury/`**.
> - **Venus** (`crates/apps/venus/`, MIT — Rust + React Router rewrite of [Umami](https://github.com/umami-software/umami) v3.5.1 backed by `db_orbit_venus`) mounted at **`/apps/venus/`** — privacy-first web &amp; product analytics (KPI overview, funnels, retention, session replays, click/scroll heatmaps via `/api/record`, CWV performance, JS errors, UTMs, goals, realtime stream, MCP tools, and cookie-free `/apps/venus/script.js`).
> - **Tools (`crates/tools/`)**: **Klyro** ([Dub](https://github.com/dubinc/dub.link)-parity embedded short-link engine at `/tools/klyro/` &amp; `go.circleit.dev` backed by `db_orbit_klyro`), **Polaris** (SuperAdmin SSO reverse-proxy + streaming `/tools/polaris/v1/*` LLM pass-through to standalone [`polaris`](https://github.com/aphelion31/polaris) on `db_orbit_polaris`), **Relay** (SuperAdmin payment webhook dashboard at `/tools/relay/`, public DOKU and Midtrans webhooks, `db_orbit_relay`), **Strata** (SuperAdmin rclone web GUI and RC API at `/tools/strata/`, streamed uploads, standalone `strata` container), and **Veyra** (SuperAdmin SSO reverse-proxy &amp; internal GeoIP client for standalone [`veyra`](https://github.com/aphelion31/veyra) on `db_veyra` + `6/6 MMDB`).

---

<div align="center">

## Naming &amp; Philosophy

</div>

| Product | Color | Astronomical / Mythological Root | Meaning | Philosophy &amp; Role | Mount Path |
| --- | --- | --- | --- | --- | --- |
| <img src="docs/brand/orbit-mark.svg" alt="Orbit" width="24" align="absmiddle"> **Orbit** | `#2E9B78` | Lintasan benda langit mengelilingi benda langit lain | Keterhubungan, ekosistem, pergerakan, pusat koordinasi | Induk platform yang menyatukan seluruh aplikasi bekerja dalam satu ekosistem | `/master/` (`/`) |
| <img src="docs/brand/pulsar-mark.svg" alt="Pulsar" width="24" align="absmiddle"> **Pulsar** | `#3B7AF5` | Bintang neutron yang berputar sangat cepat dan memancarkan gelombang radiasi secara berkala | Sinyal, komunikasi, frekuensi, respons | Pusat komunikasi yang terus menerima dan mengirim sinyal (**Customer Support** — rewrite Chatwoot) | `/apps/pulsar/` (`/app/`) |
| <img src="docs/brand/saturn-mark.svg" alt="Saturn" width="24" align="absmiddle"> **Saturn** | `#C96E32` | Planet keenam dari Matahari yang terkenal dengan sistem cincinnya | Struktur, keteraturan, sistem, organisasi | Segala pekerjaan tersusun dan terorganisasi (**Project Management** — rewrite Plane) | `/apps/saturn/` |
| <img src="docs/brand/mercury-mark.svg" alt="Mercury" width="24" align="absmiddle"> **Mercury** | `#17859C` | Planet terdekat Matahari sekaligus dewa pembawa pesan dalam mitologi Romawi | Kecepatan, pengantaran pesan, koneksi langsung | Pengantar pesan yang gesit dan terhubung dalam ekosistem Orbit (**Email** — pure-Rust Fluent-2 + Stalwart JMAP) | `/apps/mercury/` |
| <img src="docs/brand/venus-mark.svg" alt="Venus" width="24" align="absmiddle"> **Venus** | `#C89228` | Planet paling terang di langit malam, simbol cahaya pengamatan dan kejelasan | Visibilitas, kejernihan data, observasi | Lensa analitik yang menerangi trafik dan perilaku produk (**Web Analytics** — rewrite Umami) | `/apps/venus/` |
| <img src="docs/brand/klyro-mark.svg" alt="Klyro" width="24" align="absmiddle"> **Klyro** | `#D93860` | Ringkas, jernih, dan lintas ruang (**One link. Anywhere.**) | Ketepatan arah, kecepatan distribusi, keterkelolaan | Penyingkat & pengelola tautan berkecepatan tinggi dengan QR, UTM, targeting & analitik klik (**URL Shortener**) | `/tools/klyro/` (`go.circleit.dev`) |
| <img src="web/tools/relay-mark.svg" alt="Relay" width="24" align="absmiddle"> **Relay** | `#65701F` | Satu sinyal diteruskan ke banyak tujuan | Keandalan penerusan, verifikasi tanda tangan, jejak pengiriman | Relay webhook pembayaran DOKU SNAP & Midtrans dengan fan-out, retry & riwayat (`axiom/relay` via Orbit SuperAdmin) | `/tools/relay/` |
| <img src="web/tools/strata-mark.svg" alt="Strata" width="24" align="absmiddle"> **Strata** | `#5B4636` | Berkas di awan, satu jendela | Penjelajahan berkas, unggah tanpa batas, kontrol rclone | Antarmuka web rclone (rebrand) via Orbit SuperAdmin, streaming unggah & unduh | `/tools/strata/` |
| <img src="web/tools/zenith-mark.svg" alt="Zenith" width="24" align="absmiddle"> **Zenith** | `#6B2D5C` | Titik tertinggi di langit, tepat di atas pengamat | Pengawasan, gambaran menyeluruh, respons dini | Monitoring dan dashboard (`aphelion31/zenith` via Orbit SSO) | `/tools/zenith/` |
| <img src="web/tools/polaris-mark.svg" alt="Polaris" width="24" align="absmiddle"> **Polaris** | `#DC4E62` | Bintang Utara sebagai penunjuk arah navigasi | Konsistensi arah, routing multi-model, observabilitas kuota | Router AI multi-provider terpadu + dashboard kuota (`axiom/polaris` via Orbit SuperAdmin SSO) | `/tools/polaris/` |
| <img src="web/tools/veyra-mark.svg" alt="Veyra" width="24" align="absmiddle"> **Veyra** | `#4A3B8F` | Verifikasi dan kejelasan identitas jaringan | Ketelitian identifikasi, kecerdasan IP & reputasi | Mesin geolokasi IP, ASN, RDAP, threat & MMDB berkecepatan sub-milidetik (`axiom/veyra` via Orbit SSO) | `/tools/veyra/` |

---

<div align="center">

## Workspace Crates &amp; Per-Crate Demos

Every workspace crate has its own fast, feature-focused walkthrough video recorded headlessly via [`tools/record-demo.sh`](tools/record-demo.sh). Click any expandable demo below to watch that crate in isolation, or click the GIF inside to open the full `1280×800` MP4.

| Crate | App / Role | Mount | Default Logo Theme | Rust Source | Unit Tests | Standalone Demo |
| --- | --- | --- | --- | --- | --- | --- |
| [`crates/orbit`](crates/orbit) | Orbit Hub, 1x SSO, Bridge, Templates, Themes | `/master/` (`/`) | `Orbit Jade` (`#2E9B78`) | `8` `.rs` · `7,958` LOC | `21` passed | [`orbit-hub-demo.mp4`](https://github.com/aphelion31/orbit/releases/download/readme-assets/orbit-hub-demo.mp4) (11s) |
| [`crates/apps/pulsar`](crates/apps/pulsar) | Pulsar CS Desk &amp; Dual WhatsApp | `/apps/pulsar/` (`/app/`) | `Pulsar Cobalt` (`#3B7AF5`) | `78` `.rs` · `65,190` LOC | `91` passed, `1` ignored | [`pulsar-demo.mp4`](https://github.com/aphelion31/orbit/releases/download/readme-assets/pulsar-demo.mp4) (12s) |
| [`crates/apps/saturn`](crates/apps/saturn) | Saturn Project &amp; Backlog + Templates | `/apps/saturn/` | `Saturn Terracotta` (`#C96E32`) | `39` `.rs` · `38,910` LOC | `64` passed | [`saturn-demo.mp4`](https://github.com/aphelion31/orbit/releases/download/readme-assets/saturn-demo.mp4) (12s) |
| [`crates/apps/mercury`](crates/apps/mercury) | Pure-Rust JMAP Webmail (MailCraft Fluent-2) | `/apps/mercury/` | `Mercury Teal` (`#17859C`) | `4` `.rs` · `4,519` LOC | `13` passed | [`mercury-demo.mp4`](https://github.com/aphelion31/orbit/releases/download/readme-assets/mercury-demo.mp4) (14s) |
| [`crates/apps/venus`](crates/apps/venus) | Venus Web &amp; Product Analytics | `/apps/venus/` | `Venus Gold` (`#C89228`) | `22` `.rs` · `15,965` LOC | `32` passed | [`venus-demo.mp4`](https://github.com/aphelion31/orbit/releases/download/readme-assets/venus-demo.mp4) (12s) |
| [`crates/tools/klyro`](crates/tools/klyro) | Klyro URL Shortener, QR &amp; Targeting | `/tools/klyro/` | `Klyro Crimson` (`#D93860`) | `11` `.rs` · `4,921` LOC | `7` passed | [`klyro-demo.mp4`](https://github.com/aphelion31/orbit/releases/download/readme-assets/klyro-demo.mp4) (6s) |
| [`crates/tools/polaris`](crates/tools/polaris) | Polaris LLM Router SSO Reverse Proxy | `/tools/polaris/` | `Polaris Rose` (`#DC4E62`) | `1` `.rs` · `744` LOC | `3` passed | — (Sidecar proxy) |
| [`crates/tools/veyra`](crates/tools/veyra) | Veyra IP Intelligence SSO Reverse Proxy | `/tools/veyra/` | `Veyra Indigo` (`#4A3B8F`) | `1` `.rs` · `818` LOC | `2` passed | — (Sidecar proxy) |
| **Full 8-Crate Workspace** | **Unified Core + Tool Bridges on `:3000`** | **Single Origin** | **Per-App Logo Themes** | **`164` `.rs` · `139,025` LOC** | **`233` passed, `1` ignored** | [`orbit-demo.mp4`](https://github.com/aphelion31/orbit/releases/download/readme-assets/orbit-demo.mp4) (63s) |

</div>

<details>
<summary><img src="docs/brand/orbit-mark.svg" width="18" align="absmiddle"> <strong>1. <code>crates/orbit</code> — Orbit Hub, 1x Unified SSO, Ephemeris, Postgres &amp; Tools Tab (11s)</strong></summary>
<div align="center">
  <br>
  <a href="https://github.com/aphelion31/orbit/releases/download/readme-assets/orbit-hub-demo.mp4">
    <img src="https://github.com/aphelion31/orbit/releases/download/readme-assets/orbit-hub-demo.gif" alt="crates/orbit walkthrough: 1x SSO login guard at /master/auth/login, animated 4-logo ephemeris, live Postgres health refresh, and Infrastructure & AI Tools tab" width="840">
  </a>
  <p><em>Shows unauthenticated guard redirect (<code>/master/</code> → <code>/master/auth/login</code>), 1x SSO login, animated 4-brand-logo ephemeris &amp; app launcher on <code>:3000</code>, live Postgres database health refresh, and the Infrastructure &amp; AI Tools tab (Veyra, Polaris, Klyro).</em></p>
</div>
</details>

<details>
<summary><img src="docs/brand/pulsar-mark.svg" width="18" align="absmiddle"> <strong>2. <code>crates/apps/pulsar</code> — Multi-Ticket CS Queue, CS→Backlog Bridge, CRM, Reports &amp; Inboxes (12s)</strong></summary>
<div align="center">
  <br>
  <a href="https://github.com/aphelion31/orbit/releases/download/readme-assets/pulsar-demo.mp4">
    <img src="https://github.com/aphelion31/orbit/releases/download/readme-assets/pulsar-demo.gif" alt="crates/apps/pulsar walkthrough: multi-ticket CS queue, right-click chat bubble to Masukin Backlog Orbit with screenshot carry-over, Contacts CRM, Reports, Inboxes, and Orbit Bridge" width="840">
  </a>
  <p><em>Shows multi-ticket CS inbox triage, right-clicking an HTTP 500 error screenshot → <code>Masukin Backlog (Orbit)</code> with automatic attachment carry-over into Saturn, plus Contacts CRM, Reports, Omnichannel Inboxes, and Orbit Bridge destination mapping.</em></p>
</div>
</details>

<details>
<summary><img src="docs/brand/saturn-mark.svg" width="18" align="absmiddle"> <strong>3. <code>crates/apps/saturn</code> — 1x SSO Issue, ClickUp-Style Template Center, Sprint Cycles &amp; Modules (12s)</strong></summary>
<div align="center">
  <br>
  <a href="https://github.com/aphelion31/orbit/releases/download/readme-assets/saturn-demo.mp4">
    <img src="https://github.com/aphelion31/orbit/releases/download/readme-assets/saturn-demo.gif" alt="crates/apps/saturn walkthrough: 1x SSO into linked CS issue GS-1, Issues board, ClickUp-style Template Center filter, Sprint Cycles, and Project Modules" width="840">
  </a>
  <p><em>Shows 0-click 1x SSO entry into escalated issue <code>GS-1</code> (with carried-over error screenshot &amp; Pulsar backlink), Issues Kanban board, browsing ClickUp-style templates by category, Sprint Cycles, and Project Modules.</em></p>
</div>
</details>

<details>
<summary><img src="docs/brand/mercury-mark.svg" width="18" align="absmiddle"> <strong>4. <code>crates/apps/mercury</code> — Multi-Account JMAP Search, Full-Height Reader &amp; Inline Reply Send (14s)</strong></summary>
<div align="center">
  <br>
  <a href="https://github.com/aphelion31/orbit/releases/download/readme-assets/mercury-demo.mp4">
    <img src="https://github.com/aphelion31/orbit/releases/download/readme-assets/mercury-demo.gif" alt="crates/apps/mercury walkthrough: multi-account JMAP inbox, live search, full-height auto-sizing HTML reader, star/pin ribbon actions, and live inline reply send" width="840">
  </a>
  <p><em>Shows multi-account JMAP Unified Inbox, live header/body search, full-height auto-sizing sandboxed HTML reader (zero clipping), Star &amp; Pin Fluent-2 ribbon actions, and composing + sending an inline reply via JMAP <code>EmailSubmission/set</code>.</em></p>
</div>
</details>

<details>
<summary><img src="docs/brand/venus-mark.svg" width="18" align="absmiddle"> <strong>5. <code>crates/apps/venus</code> — Portfolio Overview, Custom Events, Sessions, Realtime &amp; Tracking Script (12s)</strong></summary>
<div align="center">
  <br>
  <a href="https://github.com/aphelion31/orbit/releases/download/readme-assets/venus-demo.mp4">
    <img src="https://github.com/aphelion31/orbit/releases/download/readme-assets/venus-demo.gif" alt="crates/apps/venus walkthrough: 1x SSO portfolio dashboard, website KPIs and breakdowns, Custom Events, Visitor Sessions, Realtime stream, and tracking script settings" width="840">
  </a>
  <p><em>Shows 1x SSO into portfolio analytics: website KPIs &amp; Top Pages/Referrers/Environment/Country breakdowns, Custom Events timeline, Visitor Sessions footprints, Realtime active visitor stream, and deployable cookie-free <code>/apps/venus/script.js</code> snippet.</em></p>
</div>
</details>

<details>
<summary><img src="docs/brand/klyro-mark.svg" width="18" align="absmiddle"> <strong>6. <code>crates/tools/klyro</code> — Branded Short Links, QR Code Generator &amp; Click Analytics (6s)</strong></summary>
<div align="center">
  <br>
  <a href="https://github.com/aphelion31/orbit/releases/download/readme-assets/klyro-demo.mp4">
    <img src="https://github.com/aphelion31/orbit/releases/download/readme-assets/klyro-demo.gif" alt="crates/tools/klyro walkthrough: go.circleit.dev short links with UTM and geo targeting, branded QR SVG/PNG modal, and link click analytics" width="840">
  </a>
  <p><em>Shows custom domain short links on <code>go.circleit.dev</code> with UTM presets and geo targeting, branded QR SVG/PNG modal generation, and per-link click analytics.</em></p>
</div>
</details>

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
- **Pulsar CS Desk:** `http://localhost:3000/apps/pulsar/` (`/pulsar/` &amp; `/app/` aliases)
- **Saturn Project & Backlog:** `http://localhost:3000/apps/saturn/` (`http://localhost:3000/god-mode/` admin, `/spaces/` boards; `Templates` dock button for ClickUp-style boards)
- **Mercury Mail (JMAP):** `http://localhost:3000/apps/mercury/` (pure-Rust Axum JMAP webmail + embedded MailCraft Fluent-2 UI with multi-account AES-256-GCM vault, backed by `orbit-mercury` Stalwart `v0.16` on `db_orbit_mercury`)
- **Venus Analytics:** `http://localhost:3000/apps/venus/` (Umami-compatible web & product analytics backed by `db_orbit_venus`, with cookie-free tracker at `/apps/venus/script.js`)
- **Tools:** **Klyro** at `http://localhost:3000/tools/klyro/` (`go.circleit.dev/<slug>`, `db_orbit_klyro`), **Polaris** at `http://localhost:3000/tools/polaris/` (proxied to `polaris:20127` on `db_orbit_polaris`), and **Veyra** at `http://localhost:3000/tools/veyra/` (proxied to `veyra:8080` on `db_veyra` + 6 MMDBs)
- Compose runs **`nginx` (`:3000 -> :80`) -> `axum` (`:3000`, [`docker/axum/Dockerfile`](docker/axum/Dockerfile)) + `mercury` (`orbit-mercury`, [`docker/mercury/Dockerfile`](docker/mercury/Dockerfile), `:8080`) -> `postgres` (`pgvector/pgvector:pg17` with [`docker/postgres/init-dbs.sql`](docker/postgres/init-dbs.sql))**, hardened with `read_only: true`, `cap_drop: [ALL]`, and `tmpfs` mounts.

<details>
<summary><strong>Local Bare-Metal Development &amp; Environment Variables</strong></summary>

```bash
# 1. Optional: pre-create databases (orbit auto-creates all 6 db_orbit_* DBs by default)
./target/release/orbit init-db   # or leave ORBIT_AUTO_CREATE_DB=1 on first run

# 2. Build Pulsar, Venus & Klyro static SPAs once (Mercury UI is embedded directly in crates/apps/mercury)
./scripts/build-web.sh

# 3. Seed admin account + workspace + default Orbit Backlog integration
cargo run --release -- seed admin@orbit.local 'Change-me-2026' OrbitCo

# 4. Run Orbit on :3000
cargo run --release
```

For Postgres-only local development, use `docker compose -f docker-compose.dev.yaml up -d`.

| Env | Default | Purpose |
| --- | --- | --- |
| `ORBIT_DATABASE_URL` | unset | Optional base Postgres URL used to derive all 6 `db_orbit_*` databases (`pulsar`, `saturn`, `mercury`, `venus`, `klyro`, `polaris`) |
| `PULSAR_DATABASE_URL` | `postgres://localhost/db_orbit_pulsar` | Postgres connection for Pulsar (with `pgvector`) |
| `SATURN_DATABASE_URL` | `postgres://localhost/db_orbit_saturn` | Postgres connection for Saturn |
| `MERCURY_DATABASE_URL` | `postgres://localhost/db_orbit_mercury` | Postgres connection for Mercury / Stalwart mail store |
| `VENUS_DATABASE_URL` | `postgres://localhost/db_orbit_venus` | Postgres connection for Venus Analytics |
| `KLYRO_DATABASE_URL` | `postgres://localhost/db_orbit_klyro` | Postgres connection for Klyro URL shortener & analytics |
| `POLARIS_DATABASE_URL` | `postgres://localhost/db_orbit_polaris` | Postgres connection probed for Polaris DB size on Orbit Hub |
| `ORBIT_AUTO_CREATE_DB` | `1` | Auto-create missing `db_orbit_*` databases and required extensions (`vector`, `pgcrypto`) on startup |
| `BIND` | `0.0.0.0:3000` | Unified HTTP + WebSocket listen address |
| `FRONTEND_URL` / `WEB_URL` | `http://localhost:3000` | Public origin URL |
| `SECRET_KEY` / `SECRET_KEY_BASE` | dev key | Signs sessions, widget tokens, Mercury vault secrets, and file URLs |
| `PULSAR_WEB_DIR` | `web/apps/pulsar/build/client` | Built Pulsar React Router SPA (`/apps/pulsar/`) |
| `SATURN_WEB_DIR` | `web/apps/saturn` | Prebuilt Saturn React Router SPAs (`web`, `admin`, `space`) |
| `VENUS_WEB_DIR` | `web/apps/venus/build/client` | Built Venus React Router SPA (`/apps/venus/`) |
| `KLYRO_WEB_DIR` | `web/tools/klyro/build/client` | Built Klyro React Router SPA (`/tools/klyro/`) |
| `KLYRO_DEFAULT_DOMAIN` | `go.circleit.dev` | Default short-link domain seeded and rendered by Klyro |
| `KLYRO_SHORT_DOMAINS` | `go.circleit.dev` | Comma-separated short domains dispatched publicly by `Host` header |
| `VENUS_COLLECT_API_ENDPOINT` | `/apps/venus/api/send` | Ingestion endpoint rendered into `/apps/venus/script.js` |
| `POLARIS_BASE_URL` / `POLARIS_JWT_SECRET` | unset | Internal upstream (`http://polaris:20127`) & HS256 JWT secret for Polaris SSO |
| `VEYRA_BASE_URL` / `VEYRA_SSO_SECRET` | unset | Internal upstream (`http://veyra:8080`) & HMAC secret for Veyra SSO + lookup |
| `MERCURY_JMAP_URL` | unset | Optional Stalwart JMAP upstream base URL (e.g. `http://mercury:8080`) |
| `PULSAR_STORAGE_DIR` | `storage/pulsar` | Pulsar media & upload storage |
| `SATURN_STORAGE_DIR` | `storage/saturn` | Saturn work-item asset storage |

</details>

---

<div align="center">

## Benchmarks &amp; Footprint

</div>

Measured directly on the current 8-crate Rust source tree and compiled `--release` binary alongside the upstream Ruby/Python baseline metrics recorded in [`aphelion31/pulsar`](https://github.com/aphelion31/pulsar#readme) &amp; [`aphelion31/saturn`](https://github.com/aphelion31/saturn#readme):

### Codebase &amp; Binary Size

| Dimension | Unified 8-Crate Orbit Workspace | Notes |
| --- | --- | --- |
| **Backend Rust source** | **`139,025` LOC** across **`164` `.rs` files** | `pulsar` (`65,190`) + `saturn` (`38,910`) + `venus` (`15,965`) + `orbit` (`7,958`) + `klyro` (`4,921`) + `mercury` (`4,519`) + `veyra` (`818`) + `polaris` (`744`) |
| **Compiled release binary** | **`49.8 MiB`** (`52,257,664` bytes, macOS `arm64`) | Single compiled `orbit` server uniting all 8 crates on `:3000` |
| **Frontend &amp; embedded UI** | **Static React Router SPAs + Embedded Fluent-2 HTML** | Static assets served directly by Axum/Nginx (**zero Node.js SSR runtime**) |

### Runtime &amp; Integration Overhead

| Dimension | Upstream Polyglot Stack | Unified Orbit Platform |
| --- | --- | --- |
| **Runtime processes** | Rails, Sidekiq, Django, Celery, Node live/Umami SSR, Dub/Next, Caddy, MinIO, Redis, RabbitMQ, Postgres | **`orbit` + `postgres`** on `:3000` (optional `orbit-mercury` Stalwart JMAP, `polaris`, `veyra` sidecars) |
| **Database layout** | Separate disparate DB/cache topologies | **6 isolated PostgreSQL DBs** (`db_orbit_pulsar`, `saturn`, `mercury`, `venus`, `klyro`, `polaris`) inside `orbit-postgres` (+ standalone `db_veyra`) |
| **CS → Backlog &amp; Analytics SSO** | External HTTP webhooks &amp; separate logins per tool | **In-process Rust bridge**, instant private-note sync, 1x SSO across all embedded apps &amp; tools |
| **Password hashing &amp; Vault** | `bcrypt` + `pbkdf2_sha256` | **Argon2id** (`m=19456,t=2,p=1`) + seamless legacy upgrade + **AES-256-GCM** mailbox vault |

---

<div align="center">

## Screenshots

Captured headlessly against a live **Orbit** server connected to PostgreSQL and mock JMAP (**zero unexpected console/hydration errors, zero failed API requests**).

<table>
  <tr>
    <td align="center"><a href="docs/screenshots/master-hub.png"><img src="docs/screenshots/master-hub.png" alt="Orbit Workspace Hub with 4-brand-logo animated ephemeris, Pulsar/Saturn/Mercury/Venus core apps, and live db_orbit_* PostgreSQL DBs" width="440" /></a><br>Orbit Hub (<code>/master/</code> · Ephemeris &amp; 4 App DBs)</td>
    <td align="center"><a href="docs/screenshots/login.png"><img src="docs/screenshots/login.png" alt="Orbit 1x Unified Login at /master/auth/login with Orbit Jade styling and Orbit logo mark" width="440" /></a><br>1x Unified Login (<code>/master/auth/login</code> · Orbit Jade <code>#2E9B78</code>)</td>
  </tr>
  <tr>
    <td align="center"><a href="docs/screenshots/orbit-tools.png"><img src="docs/screenshots/orbit-tools.png" alt="Orbit Hub Infrastructure and AI Tools tab featuring Veyra, Polaris, Relay, and Klyro" width="440" /></a><br>Tools Tab (<code>/master/#tools</code> · Veyra, Polaris, Relay &amp; Klyro)</td>
    <td align="center"><a href="docs/screenshots/klyro-links.png"><img src="docs/screenshots/klyro-links.png" alt="Klyro URL Shortener dashboard in Klyro Crimson showing go.circleit.dev short links and click counts" width="440" /></a><br>Klyro Short Links (<code>/tools/klyro/</code> · Crimson <code>#D93860</code>)</td>
  </tr>
  <tr>
    <td align="center"><a href="docs/screenshots/cs-inbox-context-menu.png"><img src="docs/screenshots/cs-inbox-context-menu.png" alt="Pulsar CS Desk right-click customer message bubble showing Masukin Backlog Orbit" width="440" /></a><br>Right-Click Chat → <code>Masukin Backlog (Orbit)</code></td>
    <td align="center"><a href="docs/screenshots/cs-inbox-bug-modal.png"><img src="docs/screenshots/cs-inbox-bug-modal.png" alt="Push Bug to Orbit Backlog modal with automatic screenshot attachment carry-over" width="440" /></a><br>Push Bug Modal (Auto Attachment Carry-Over)</td>
  </tr>
  <tr>
    <td align="center"><a href="docs/screenshots/orbit-settings.png"><img src="docs/screenshots/orbit-settings.png" alt="Orbit Backlog destination settings and Pulsar Appearance and Custom Theme Studio" width="440" /></a><br>Destination Settings &amp; Pulsar Theme Studio</td>
    <td align="center"><a href="docs/screenshots/saturn-backlog-sso.png"><img src="docs/screenshots/saturn-backlog-sso.png" alt="Saturn Backlog issue view reached via 1x SSO in Saturn Terracotta with carried-over attachment and floating Theme dock" width="440" /></a><br>Saturn Backlog (1x SSO · Terracotta <code>#C96E32</code>)</td>
  </tr>
  <tr>
    <td align="center"><a href="docs/screenshots/mercury-mail.png"><img src="docs/screenshots/mercury-mail.png" alt="Mercury Mail Fluent-2 UI in Mercury Teal with Unified Inbox and full-height auto-sizing HTML email reader" width="440" /></a><br>Mercury Mail (Fluent-2 · Teal <code>#17859C</code>)</td>
    <td align="center"><a href="docs/screenshots/venus-analytics.png"><img src="docs/screenshots/venus-analytics.png" alt="Venus Web Analytics dashboard via 1x SSO in Copperplate Gold showing KPIs, 12-day bar chart, and breakdown tables" width="440" /></a><br>Venus Analytics (1x SSO · Gold <code>#C89228</code>)</td>
  </tr>
</table>

</div>

---

## CS-to-Backlog Bridge

Right-click any customer message bubble in **Pulsar CS Desk** (or click the hover bug icon / right sidebar action) and choose **`Masukin Backlog (Orbit)`**. The modal pre-fills title, customer contact context, message text, and conversation link, then pushes either to a configurable **Todo / Board State** or Saturn's **Intake (Triage)** queue.

Attachments on the CS message (screenshots, logs) copy from Pulsar storage into Saturn's `file_assets` table &amp; disk storage (`include_attachments: true`). When a linked Saturn issue changes state (e.g. `Backlog` → `Done`), Saturn's in-process `InternalEvent` bus automatically posts an internal **private note** back into the Pulsar conversation — no external webhooks required.

## 1x Unified SSO &amp; Argon2id Security

Signing into Pulsar automatically issues a Saturn `session-id` cookie (`/api/v1/orbit/auth/sync_saturn`); signing into Saturn exchanges into Pulsar devise headers (`/api/v1/orbit/auth/exchange_saturn`); opening **Mercury (`/mercury/`)** validates the Orbit session seamlessly and unlocks your AES-256-GCM mailbox vault; opening **Venus (`/venus/`)** exchanges the active Orbit session into a Venus JWT automatically via `/api/v1/orbit/auth/exchange_venus`; unified sign-out clears sessions together.

Credentials are hashed with **Argon2id** (`m=19456,t=2,p=1`): Pulsar hashes login passwords and devise tokens (`$argon2id$...`), Saturn uses Django-compatible `argon2$argon2id$v=19$...` with constant-time dummy verification (`verify_dummy_async`), and Venus supports Argon2id alongside legacy Umami bcrypt upgrades. Legacy Chatwoot (`bcrypt`) and Plane/Django (`pbkdf2_sha256`) hashes verify cleanly and upgrade automatically on login.

## Per-App Logo Default Theme Engine

Each app in Orbit now defaults to its signature **logo brand color** out of the box and can be customized live and independently without colliding with sibling apps:

- **Signature App Defaults**:
  - **Orbit Hub (`/master/`)**: `Orbit Jade` (`#2E9B78`)
  - **Pulsar (`/pulsar/`)**: `Pulsar Cobalt` (`#3B7AF5`)
  - **Saturn (`/saturn/`)**: `Saturn Terracotta` (`#C96E32`)
  - **Mercury (`/mercury/`)**: `Mercury Teal` (`#17859C`)
  - **Venus (`/venus/`)**: `Venus Gold` (`#C89228`)
- **8 Curated Presets + Customizer**: Every app shares the 8 curated brand presets (`Orbit Jade`, `Pulsar Cobalt`, `Saturn Terracotta`, `Mercury Teal`, `Venus Gold`, `Cosmic Violet`, `Crimson Rose`, `Graphite`), arbitrary `#RRGGBB` accent picker, surface tint, `Light` / `Dark` / `System` mode, and corner radius (`Sharp` / `Default` / `Round`) with WCAG contrast-aware ink tokens.
- **Independent Cross-App Persistence**: Stored per app via `GET/PUT /api/v1/orbit/theme?app=<orbit|pulsar|saturn|mercury|venus>` (`ORBIT_THEME*` in PostgreSQL `installation_configs`) + `localStorage` (`orbit.theme.v2.<app>`), served dynamically to Saturn via `GET /api/v1/orbit/theme.js`.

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

Verified across all 8 crates:

```bash
cargo test --locked --workspace  # orbit: 20 | pulsar: 87 (1 ignored) | saturn: 61 | mercury: 13 | venus: 32 | klyro: 7 | polaris: 2 | veyra: 2
./tools/smoke.sh                 # ORBIT SMOKE OK (API, 1x SSO incl. /apps/venus/ & /tools/klyro/, Argon2id, theme API, live sync, attachments)
./tools/e2e-screenshots.sh       # ALL SCREENSHOTS & E2E CHECKS PASSED WITH ZERO ERRORS (10 PNGs)
./tools/record-demo.sh           # renders 6 per-crate + combined 1280x800 MP4 & GIF walkthroughs
```

## License &amp; Credits

Orbit combines eight workspace crates:
- `crates/orbit` is licensed under **MIT** (see [`LICENSE`](LICENSE)).
- `crates/apps/pulsar` &amp; `web/apps/pulsar` are licensed under **MIT** (see [`LICENSE`](LICENSE) and [`LICENSE-CHATWOOT`](LICENSE-CHATWOOT)).
- `crates/apps/saturn` &amp; `web/apps/saturn` are licensed under **AGPL-3.0-only** (see [`LICENSE-SATURN`](LICENSE-SATURN)).
- `crates/apps/mercury` (MailCraft Fluent-2 UI parity inspired by [MailCraft](https://github.com/ZIDAN44/mailcraft)) is dual-licensed under **MIT OR Apache-2.0**; optional bundled `orbit-mercury` mail server uses [Stalwart](https://github.com/stalwartlabs/stalwart) `v0.16` (**AGPL-3.0**).
- `crates/apps/venus` &amp; `web/apps/venus` (Rust + React Router rewrite of [Umami](https://github.com/umami-software/umami) v3.5.1) are licensed under **MIT**.
- `crates/tools/klyro` &amp; `web/tools/klyro`, `crates/tools/polaris`, and `crates/tools/veyra` follow Orbit's repository licensing.
- When distributing the unified binary/container, AGPL-3.0 obligations apply to the combined work alongside upstream Chatwoot MIT, Plane AGPL-3.0, MailCraft MIT / Apache-2.0, and Umami MIT notices.
