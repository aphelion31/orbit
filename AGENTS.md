# AGENTS.md

Guidance for AI agents working in this repository (`orbit` v2.21.0).

## What this is

Orbit unifies **Pulsar** (CS Helpdesk — Rust rewrite of Chatwoot), **Saturn** (Project & Backlog — Rust rewrite of Plane), **Mercury** (Email — pure-Rust Fluent-2 JMAP client paired with `orbit-mercury` Stalwart), **Venus** (Web & Product Analytics — Rust rewrite of Umami), and **Klyro** (URL Shortener — Dub-parity Rust engine) into **one compiled Rust platform** on `:3000`, plus **reverse-proxy & SSO bridges** for standalone sidecars **Polaris** (LLM Router) and **Veyra** (IP/GeoIP Intelligence).

Each product keeps its visual identity, default brand color, and isolated PostgreSQL database (`db_orbit_*`, plus standalone `db_veyra` on Veyra's own Postgres instance).

### Workspace Map (9 Crates)

| Path | Version | Mode & Mount | Role |
| --- | --- | --- | --- |
| [`crates/orbit/`](crates/orbit) | `2.21.0` | Hub (`/master/`, `/master/auth/*`) | Binary entrypoint (`main.rs`), CS→Backlog bridge (`bridge.rs`), 1x SSO (`auth_bridge.rs`), RBAC & impersonation (`access.rs`), login audit (`login_logs.rs`), DB auto-creator/ledger (`databases.rs`), templates (`templates.rs`), theme API (`theme.rs`) |
| [`crates/apps/pulsar/`](crates/apps/pulsar) | `1.17.0` | Embedded (`/apps/pulsar/`, `/pulsar/`, `/app/`) | CS helpdesk APIs, ActionCable `/cable`, `/widget`, `/sdk.js`, MFA/SAML, WhatsApp Web + Cloud |
| [`crates/apps/saturn/`](crates/apps/saturn) | `1.12.0` | Embedded (`/apps/saturn/`, `/saturn/`, `/god-mode/`, `/spaces/`) | Workspaces, work items, intake, cycles, modules, pages, Yjs `/live/*`, assets, public boards |
| [`crates/apps/mercury/`](crates/apps/mercury) | `0.4.0` | Embedded (`/apps/mercury/`, `/mercury/`) | Fluent-2 JMAP webmail UI + AES-256-GCM vault + `orbit-mercury` Stalwart upstream |
| [`crates/apps/venus/`](crates/apps/venus) | `1.2.0` | Embedded (`/apps/venus/`, `/venus/`) | Privacy-first analytics, `/apps/venus/script.js` (default CWV `performance`, JS `errors`, click/scroll `heatmaps` -> `/api/record`) |
| [`crates/tools/klyro/`](crates/tools/klyro) | `0.1.0` | Embedded (`/tools/klyro/`, Host `go.circleit.dev`) | Short links, QR, UTM presets, Argon2id locks, Veyra geo targeting, webhooks, `klyro_` API keys |
| [`crates/tools/polaris/`](crates/tools/polaris) | `0.4.0` | Reverse proxy (`/tools/polaris/`) | SuperAdmin SSO (`auth_token` HS256 JWT) & streaming LLM pass-through to standalone `polaris:20127` (`axiom/polaris`, `db_orbit_polaris` on `orbit-postgres`) |
| [`crates/tools/relay/`](crates/tools/relay) | `0.1.0` | Reverse proxy (`/tools/relay/`) | SuperAdmin-gated dashboard (admin bearer injected, Orbit cookies never forwarded) & public `/tools/relay/webhooks/*` + `/tools/relay/health` pass-through to standalone `relay:20128` (`axiom/relay`, `db_orbit_relay` on `orbit-postgres`) |
| [`crates/tools/veyra/`](crates/tools/veyra) | `1.5.0` | Reverse proxy (`/tools/veyra/`) | SuperAdmin SSO (`x-orbit-superadmin`) & IP lookup client for standalone `veyra:8080` (`axiom/veyra`, standalone `veyra-postgres` `db_veyra` + 6 MMDBs) |
| [`crates/tools/strata/`](crates/tools/strata) | `0.1.0` | Reverse proxy (`/tools/strata/`) | SuperAdmin-gated rclone web GUI & RC API for the standalone `strata` container (`STRATA_BASE_URL`, basic auth injected, request and response bodies streamed, no DB) |
| [`crates/tools/zenith/`](crates/tools/zenith) | `0.1.0` | Reverse proxy (`/tools/zenith/`) | Grant-gated SSO proxy (`x-orbit-sso` ticket) for the standalone `zenith` container (`ZENITH_BASE_URL`, WebSocket tunnel, streamed bodies, Bearer API lane, public `/health`) |
| `web/apps/`, `web/tools/` | — | Static assets | Built SPAs (`pulsar`, `saturn/{web,admin,space}`, `venus`, `klyro`) + `web/tools/{polaris,relay,strata,zenith}-mark.svg` |
| `docker/`, `docker-compose*.yaml` | — | Runtime packaging | `postgres` (`pgvector/pgvector:pg17`), `axum` (`orbit-axum`), `mercury` (`orbit-mercury`), `nginx` (`orbit-nginx`) |
| `scripts/`, `tools/`, `docs/` | — | Tooling & docs | `sync-upstream.sh`, `build-web.sh`, `smoke.sh`, `e2e-screenshots.sh`, `record-demo.sh`, `docs/architectures/` |

## Request & Middleware Flow

Incoming HTTP/WebSocket traffic enters `nginx` (`:80`) → `axum` (`:3000`) through the outer-to-inner tower stack in [`crates/orbit/src/main.rs`](crates/orbit/src/main.rs):

1. `TraceLayer` → `CompressionLayer` → `saturn::web::peer_header` → `saturn::web::security_headers` → `static_cache_headers` (immutable 1y cache for hashed `assets/` & Mercury WASM/JS, COOP header on Mercury, `no-cache` on HTML)
2. `klyro_short_domain_dispatch` — intercepts requests whose `Host` matches `KLYRO_SHORT_DOMAINS` (`go.circleit.dev`) and resolves short slugs directly
3. `require_orbit_auth` — centralized gate: redirects `/apps/pulsar/login*` to `/master/auth/login*`, audits login `POST`s via `login_logs`, enforces SuperAdmin + non-impersonation on `/tools/polaris/` & `/tools/klyro/` UI (allowing public LLM API / short links / `klyro_` API keys), bridges `/tools/veyra/` SSO or API/session pass-through, enforces per-app RBAC (`access::resolve_access`) on `/apps/*` SPAs & APIs, and exempts public ingest endpoints (e.g. `/apps/venus/api/{send,batch,record,config,heartbeat}`)
4. Sub-routers (`orbit_api`, `orbit_tool_{veyra,polaris,relay,strata,zenith,klyro}`, `mercury`, `pulsar`, `saturn::api_router`, `saturn::spa_router`, `venus_router`)

Read [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), [`docs/architectures/`](docs/architectures/), and [`docs/architectures/05.APPS-AND-TOOLS.md`](docs/architectures/05.APPS-AND-TOOLS.md) before structural changes. Keep Orbit changes separate from sibling standalone repos (`axiom/polaris`, `axiom/veyra`, etc.).

## Non-negotiables

1. **Keep tenant isolation on both sides.**
   - Every Pulsar account route enforces `require_account` + `account_id` filtering (role 0 agents see only assigned inboxes).
   - Every Saturn workspace/project route enforces `require_workspace` / `require_project` + `workspace_id` / `project_id` filtering (`deleted_at IS NULL`).
2. **Bind every SQL parameter.** Always use `sqlx::query(...).bind(...)`. Never interpolate request input into SQL.
3. **Argon2id password hashing + legacy compatibility.**
   - Hash new credentials with **Argon2id** (`m=19456,t=2,p=1`); verify legacy `bcrypt` (Pulsar/Umami) and Django `pbkdf2_sha256` (Saturn) and upgrade transparently on login (with constant-time `verify_dummy_async()` in Saturn).
4. **Preserve SuperAdmin & public-ingest boundaries.**
   - `/tools/polaris/` UI/management and `/tools/klyro/` UI require `acc.tools.<tool> && !impersonating` (SuperAdmin gets every tool; other users only the tools granted in `/master/#access`, stored as `can_{veyra,polaris,relay,strata,zenith,klyro}` in `orbit_user_app_access`). Public Polaris LLM endpoints (`/v1/*`, `/api/v1/*`, `/api/health`) skip JWT injection and rely on Polaris API keys.
   - `/tools/strata/` requires `acc.tools.strata && !impersonating` with no public lane: every path, including the RC API, needs a SuperAdmin-granted Orbit session.
   - `/tools/zenith/` requires `acc.tools.zenith && !impersonating` except `/tools/zenith/health` (public) and `/tools/zenith/api/*` with `Authorization: Bearer` (Zenith verifies the token, Orbit adds no ticket). Orbit cookies and inbound `x-orbit-sso` headers are never forwarded.
   - `/tools/relay/` requires `acc.tools.relay && !impersonating` except `/tools/relay/health` and `/tools/relay/webhooks/*`, which stay public because Relay verifies provider signatures itself.
   - Keep Venus ingest endpoints (`/apps/venus/api/{send,batch,record,config,heartbeat}` and `/venus/api/*`) unauthenticated so external tracked sites can beacon telemetry.
5. **Preserve Saturn `/apps/saturn/assets/` CDN prefix.** Saturn's static assets use immutable 1-year `Cache-Control` behind Cloudflare; bump manifest filenames (`manifest-*.js`) and keep HTML pointing to `/apps/saturn/assets/` when updating Saturn web bundles.
6. **Preserve UI attribution & no cross-crate secrets in frontends.** Keep app brand identities (`#2E9B78` Orbit, `#3B7AF5` Pulsar, `#C96E32` Saturn, `#17859C` Mercury, `#C89228` Venus, `#D93860` Klyro, `#DC4E62` Polaris, `#4A3B8F` Veyra); frontends communicate over same-origin HTTP/WS only.
7. **Build & deploy rules.** Do not run release builds on the workstation. Deploy with `tools/deploy-vps.sh <git-tag> <previous-version>`: it takes the `orbit-binary` artifact CI built for that commit on `master` (kept 7 days, wait for the `release-binary` job) and compiles nothing. Without the artifact it builds the tag on the VPS in Docker (capped `CARGO_BUILD_JOBS`, refuses when the VPS is short on memory or busy, rolls back when `orbit-axum` is not healthy). Fallback when the VPS is saturated: cross-compile on macOS with `cargo zigbuild --release --locked --target x86_64-unknown-linux-musl -p orbit` (run locally in `workspace/orbit` with Kiri container runtime if using Docker locally).

## Commands

```bash
PG_BASE=${PG_BASE:-postgres://localhost:5432} cargo test --locked --workspace  # Unit & router overlap tests
scripts/build-web.sh                                                            # Typecheck & build Pulsar/Venus/Klyro SPAs
cargo run --release -- init-db                                                  # Ensure db_orbit_{pulsar,saturn,mercury,venus,klyro,polaris}
cargo run --release -- migrate                                                  # Run migrations only and exit
cargo run --release -- seed admin@example.com 'Change-me-2026' Acme             # Seed admin, workspace, templates & hook
cargo run --release -- seed-templates [workspace_slug]                          # Seed ClickUp-style Saturn templates
cargo run --release -- mercury-add <email> --password-stdin [--owner <email>] [--default]
cargo run --release -- set-avatar <email> <image-file>
cargo run --release                                                             # http://localhost:3000 (/master/)
./tools/smoke.sh                                                                # End-to-end HTTP, 1x SSO, Argon2id, tools & attachment smoke test
./tools/e2e-screenshots.sh                                                      # Headless Chromium E2E check + screenshots
```

## Conventions

Branches are `OBT-<number>/<type>-<description>` cut from `origin/develop` (`scripts/new-branch.sh`).
Commits follow Conventional Commits in English without AI co-author trailers (`<= 72` char subject). Both are enforced by `.githooks/` and `.github/workflows/lint_pr.yml`. See [`docs/github/`](docs/github/).

Rust: `cargo fmt` (`max_width = 120`). Frontend: TypeScript strict check via `bun run typecheck` inside SPA directories.
