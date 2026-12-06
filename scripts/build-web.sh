#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT/web/apps/pulsar"
bun install --frozen-lockfile
bun run typecheck
bun run build

cd "$ROOT/web/apps/venus"
bun install --frozen-lockfile
bun run typecheck
bun run build

cd "$ROOT/web/tools/klyro"
bun install --frozen-lockfile
bun run typecheck
bun run build
