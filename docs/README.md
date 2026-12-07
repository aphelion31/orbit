# Orbit Documentation

Central index for Orbit's v2.8.0 architecture, crate boundaries, request/auth flows, deployment workflow, and visual assets.

## Architecture & Operations

| Document | Covers |
| --- | --- |
| [ARCHITECTURE.md](ARCHITECTURE.md) | System boundaries, invariants, end-to-end Mermaid topology (4 core apps + 3 tools + DBs) |
| [01.OVERVIEW.md](architectures/01.OVERVIEW.md) | Embedded vs sidecar matrix, middleware/auth request pipeline, in-process bridge & limits |
| [02.STRUCTURE-PROJECT.md](architectures/02.STRUCTURE-PROJECT.md) | 8-crate directory layout, crate versions, 6 `db_orbit_*` + `db_veyra` DB topology, env vars & scripts |
| [03.BRIDGE-COMPAT.md](architectures/03.BRIDGE-COMPAT.md) | `/api/v1/orbit/*` bridge, 1x SSO, tool proxy/JWT bridges (Polaris/Veyra/Klyro), Venus telemetry & Argon2id |
| [04.DEPLOY.md](architectures/04.DEPLOY.md) | Docker Compose stack, macOS `cargo zigbuild` -> VPS deploy flow, Cloudflare CDN notes, CLI & backups |
| [05.APPS-AND-TOOLS.md](architectures/05.APPS-AND-TOOLS.md) | Per-app & per-tool module maps, routes, auth/SSO flows, DBs & pitfalls (Hub, Pulsar, Saturn, Mercury, Venus, Klyro, Polaris, Veyra) |

## Git & Release Workflow

| Document | Covers |
| --- | --- |
| [01.GIT-COMMIT.md](github/01.GIT-COMMIT.md) | Conventional Commit rules and `.githooks/commit-msg` |
| [02.GIT-BRANCH.md](github/02.GIT-BRANCH.md) | `develop`, `master`, `OBT-NNN/<type>-*` branches, release and hotfix |
| [03.GIT-PR-FLOW.md](github/03.GIT-PR-FLOW.md) | PR flow (`OBT-NNN` -> `develop` -> `release/X.Y.Z` -> `master`), CI & versioning |

## Media, Brand & Charts

- **Brand marks**: [`orbit-mark.svg`](brand/orbit-mark.svg), [`orbit-mark-dark.svg`](brand/orbit-mark-dark.svg), [`pulsar-mark.svg`](brand/pulsar-mark.svg), [`saturn-mark.svg`](brand/saturn-mark.svg), [`mercury-mark.svg`](brand/mercury-mark.svg), [`venus-mark.svg`](brand/venus-mark.svg), [`venus-mark-dark.svg`](brand/venus-mark-dark.svg), [`klyro-mark.svg`](brand/klyro-mark.svg), plus [`polaris-mark.svg`](../web/tools/polaris-mark.svg) (Veyra SVG mark is served inline via [`crates/orbit/src/access.rs`](../crates/orbit/src/access.rs))
- **Screenshots**: [`docs/screenshots/`](screenshots/) (8 retina PNGs) regenerated headlessly via [`tools/e2e-screenshots.sh`](../tools/e2e-screenshots.sh)
- **Demo videos & previews**: [`tools/record-demo.sh`](../tools/record-demo.sh) + [`tools/record-demo.mjs`](../tools/record-demo.mjs) (5 per-crate + combined walkthroughs)
- **Weekly GitHub stars chart**: [`docs/images/star-history.svg`](images/star-history.svg) updated automatically by `github-actions[bot]` via [`.github/workflows/update-star-history.yml`](../.github/workflows/update-star-history.yml)
