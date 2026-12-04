# Architecture

Short index. Details live under [`architectures/`](architectures/) and workflow rules under [`github/`](github/):

| Doc | Covers |
| --- | --- |
| [01.OVERVIEW.md](architectures/01.OVERVIEW.md) | Unified Pulsar + Saturn stack, request routing, in-process bus, limits |
| [02.STRUCTURE-PROJECT.md](architectures/02.STRUCTURE-PROJECT.md) | Workspace crates, SPA bundles, env vars, scripts, test tools |
| [03.BRIDGE-COMPAT.md](architectures/03.BRIDGE-COMPAT.md) | Orbit bridge endpoints, 1x SSO, attachments, Argon2id + legacy auth, DB compatibility |
| [04.DEPLOY.md](architectures/04.DEPLOY.md) | Docker Compose packaging, bare-metal `--release` run, seeding, backups |

Git & PR process docs live in [`github/`](github/):

| Doc | Covers |
| --- | --- |
| [01.GIT-COMMIT.md](github/01.GIT-COMMIT.md) | Conventional Commit rules and `commit-msg` hook |
| [02.GIT-BRANCH.md](github/02.GIT-BRANCH.md) | `develop`, `master`, `OBT-NNN/<type>-*` branches, release and hotfix |
| [03.GIT-PR-FLOW.md](github/03.GIT-PR-FLOW.md) | PR flow (`OBT-NNN` -> `develop` -> `release/X.Y.Z` -> `master`), CI & versioning |

## Rules that must not break

- **Account isolation in Pulsar:** every account route enforces `require_account` and filters by `account_id`.
- **Workspace/project isolation in Saturn:** every route enforces `require_workspace` / `require_project` and `deleted_at IS NULL`.
- **Bound SQL parameters everywhere:** always `.bind(...)`, never format request input into SQL.
- **Argon2id with seamless migration:** hash new credentials with Argon2id (`m=19456,t=2,p=1`); verify legacy `bcrypt` / Django `pbkdf2_sha256` and upgrade on login.
- **Preserve app brand identities:** keep Pulsar (`#3B7AF5`), Saturn (`#C96E32`), Mercury (`#17859C`), Venus (`#C89228`), and Orbit Hub (`#2E9B78`) visual identities and schemas cleanly isolated inside Orbit.

## Request flow

```mermaid
flowchart LR
    B[Browser :3000] -->|"/pulsar/* , /api/v1/* , /cable , /sdk.js"| P["Pulsar Engine (CS Desk)"]
    B -->|"/saturn/* , /god-mode/* , /spaces/* , /api/workspaces/*"| S["Saturn Engine (Backlog)"]
    B -->|"/mercury/* , /api/v1/mercury/*"| M["Mercury Webmail (Pure-Rust Fluent-2 + Stalwart JMAP)"]
    B -->|"/venus/* , /venus/api/* , /venus/script.js"| V["Venus Analytics (Umami Rust Engine)"]
    B -->|"/api/v1/orbit/* (1x SSO + CS->Backlog + DBs)"| O["Orbit In-Process Bridge"]
    O -->|"InternalEvent bus (state change -> private note)"| P
    P -->|sqlx| PDB[(db_orbit_pulsar + pgvector)]
    S -->|sqlx| SDB[(db_orbit_saturn)]
    M -->|"PostgreSQL + AES-256-GCM vault"| MDB[(db_orbit_mercury)]
    V -->|sqlx| VDB[(db_orbit_venus + pgcrypto)]
    O -->|pools| PDB
    O -->|pools| SDB
    O -->|stats pool| MDB
    O -->|pools + SSO| VDB
```
