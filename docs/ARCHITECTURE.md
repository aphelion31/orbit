# Architecture

Short index and invariants for Orbit `v2.12.0`. Detailed docs live under [`architectures/`](architectures/) and workflow rules under [`github/`](github/):

| Doc | Covers |
| --- | --- |
| [01.OVERVIEW.md](architectures/01.OVERVIEW.md) | Embedded vs proxied platform matrix, middleware/auth pipeline, `InternalEvent` bridge & limits |
| [02.STRUCTURE-PROJECT.md](architectures/02.STRUCTURE-PROJECT.md) | 8-crate layout, crate versions, 6 `db_orbit_*` + `db_veyra` DB topology, env vars & scripts |
| [03.BRIDGE-COMPAT.md](architectures/03.BRIDGE-COMPAT.md) | `/api/v1/orbit/*` bridge, 1x SSO, Polaris/Veyra/Klyro flows, Venus default telemetry & Argon2id |
| [04.DEPLOY.md](architectures/04.DEPLOY.md) | Docker Compose stack, VPS-side release build and deploy flow, Cloudflare CDN notes, CLI & backups |
| [05.APPS-AND-TOOLS.md](architectures/05.APPS-AND-TOOLS.md) | Per-app & per-tool module maps, routes, auth/SSO flows, DBs & pitfalls (Hub, Pulsar, Saturn, Mercury, Venus, Klyro, Polaris, Veyra, Relay) |

Git & PR process docs live in [`github/`](github/):

| Doc | Covers |
| --- | --- |
| [01.GIT-COMMIT.md](github/01.GIT-COMMIT.md) | Conventional Commit rules and `commit-msg` hook |
| [02.GIT-BRANCH.md](github/02.GIT-BRANCH.md) | `develop`, `master`, `OBT-NNN/<type>-*` branches, release and hotfix |
| [03.GIT-PR-FLOW.md](github/03.GIT-PR-FLOW.md) | PR flow (`OBT-NNN` -> `develop` -> `release/X.Y.Z` -> `master`), CI & versioning |

## Rules that must not break

- **Account isolation in Pulsar:** every account route enforces `require_account` and filters by `account_id`.
- **Workspace/project isolation in Saturn:** every route enforces `require_workspace` / `require_project` and `deleted_at IS NULL`.
- **Per-tool grant & non-impersonation on internal Tools:** `/tools/veyra/` SSO, `/tools/polaris/` UI/management, `/tools/relay/` dashboard and `/tools/klyro/` UI require `acc.tools.<tool> && !impersonating` (SuperAdmin gets every tool; other users only the tools granted in `/master/#access`, stored as `can_{veyra,polaris,relay,klyro}` in `orbit_user_app_access`); public Polaris LLM routes (`/v1/*`, `/api/v1/*`) stream directly without injecting an admin JWT.
- **Public telemetry exemptions for Venus:** `/apps/venus/api/{send,batch,record,config,heartbeat}` (and `/venus/api/*` aliases) bypass browser session checks so tracked sites can report analytics, CWV, errors, and heatmaps.
- **Saturn CDN cache-bust namespace:** Saturn web bundle assets stay under `/apps/saturn/assets/` with bumped hashed manifests (`manifest-*.js`) because `/assets/*` carries 1-year immutable Cloudflare/Nginx caching.
- **Bound SQL parameters everywhere:** always `.bind(...)`, never format request input into SQL.
- **Argon2id with seamless migration:** hash new credentials with Argon2id (`m=19456,t=2,p=1`); verify legacy `bcrypt` / Django `pbkdf2_sha256` and upgrade on login.
- **Preserve app brand identities:** keep Orbit Hub (`#2E9B78`), Pulsar (`#3B7AF5`), Saturn (`#C96E32`), Mercury (`#17859C`), Venus (`#C89228`), Klyro (`#D93860`), Polaris (`#DC4E62`), and Veyra (`#4A3B8F`) visual identities and schemas cleanly isolated.

## System Topology & Request Flow

```mermaid
flowchart TB
    Browser["Browser · orbit.circleit.dev"] -->|"HTTPS / WSS"| Nginx["orbit-nginx (:80)"]
    ShortHost["Short Links · go.circleit.dev"] -->|"Host header"| Nginx
    LLMClient["CLI / SDK · /tools/polaris/v1/*"] -->|"Bearer NINEROUTER_KEY"| Nginx
    PayProvider["DOKU / Midtrans · /tools/relay/webhooks/*"] -->|"Signed notification"| Nginx

    Nginx -->|"Static assets + /cable + /live/ WS"| Axum["orbit-axum (:3000)"]

    subgraph Middleware["Orbit Middleware Stack (crates/orbit/src/main.rs)"]
        direction LR
        KlyroHost["klyro_short_domain_dispatch"] --> AuthGate["require_orbit_auth"]
    end

    Axum --> Middleware

    AuthGate -->|"/master/* , /api/v1/orbit/*"| Hub["Orbit Hub + Bridge + 1x SSO"]
    AuthGate -->|"/apps/pulsar/* , /api/v1/*"| Pulsar["Pulsar CS Engine"]
    AuthGate -->|"/apps/saturn/* , /god-mode/* , /spaces/*"| Saturn["Saturn Backlog Engine"]
    AuthGate -->|"/apps/mercury/* , /api/v1/mercury/* , /jmap/*"| Mercury["Mercury JMAP Webmail"]
    AuthGate -->|"/apps/venus/* , /apps/venus/script.js"| Venus["Venus Analytics Engine"]
    AuthGate -->|"/tools/klyro/* , /tools/klyro/api/*"| Klyro["Klyro Short-Link Engine"]
    AuthGate -->|"/tools/polaris/* + HS256 auth_token"| PolarisProxy["orbit-tool-polaris Proxy"]
    AuthGate -->|"/tools/veyra/* + SSO ticket"| VeyraProxy["orbit-tool-veyra Proxy"]
    AuthGate -->|"/tools/relay/* (webhooks + health public)"| RelayProxy["orbit-tool-relay Proxy"]

    Hub -->|"InternalEvent broadcast -> private note"| Pulsar
    Mercury -->|"JMAP HTTP :8080"| Stalwart["orbit-mercury (Stalwart v0.16)"]
    Klyro -->|"Geo lookup :8080"| VeyraSidecar["veyra-axum (:8080 · axiom/veyra)"]
    VeyraProxy -->|"HTTP + x-orbit-superadmin"| VeyraSidecar
    PolarisProxy -->|"HTTP / SSE + auth_token or API Key"| PolarisSidecar["polaris (:20127 · axiom/polaris)"]
    RelayProxy -->|"HTTP + admin bearer"| RelaySidecar["relay (:20128 · axiom/relay)"]

    subgraph OrbitPG["orbit-postgres (pgvector/pgvector:pg17)"]
        direction TB
        PDB[("db_orbit_pulsar + vector")]
        SDB[("db_orbit_saturn")]
        MDB[("db_orbit_mercury")]
        VDB[("db_orbit_venus")]
        KDB[("db_orbit_klyro")]
        PLDB[("db_orbit_polaris")]
        RLDB[("db_orbit_relay")]
    end

    subgraph VeyraStore["Standalone Veyra Storage"]
        direction TB
        VeyraPG[("veyra-postgres · db_veyra")]
        MMDB[("6/6 MMDB GeoIP/ASN/Proxy RAM")]
    end

    Pulsar -->|sqlx| PDB
    Saturn -->|sqlx| SDB
    Stalwart -->|PG store| MDB
    Venus -->|sqlx| VDB
    Klyro -->|sqlx| KDB
    Hub -->|"pools + DB health probe"| OrbitPG
    PolarisSidecar -->|sqlx| PLDB
    RelaySidecar -->|sqlx| RLDB
    VeyraSidecar -->|sqlx| VeyraPG
    VeyraSidecar -->|mmap| MMDB
```
