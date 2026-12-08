#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

PORT="${PORT:-38422}"
JMAP_PORT="${JMAP_PORT:-38432}"
BASE="http://127.0.0.1:${PORT}"
P_DB="db_orbit_pulsar_e2e_$$"
S_DB="db_orbit_saturn_e2e_$$"
M_DB="db_orbit_mercury_e2e_$$"
V_DB="db_orbit_venus_e2e_$$"
K_DB="db_orbit_klyro_e2e_$$"
PL_DB="db_orbit_polaris_e2e_$$"
PG_BASE="${PG_BASE:-postgres://localhost}"
ORBIT_BIN="${ORBIT_BIN:-}"
LOG="$(mktemp)"
JMAP_LOG="$(mktemp)"
SERVER_PID=""
JMAP_PID=""

cleanup() {
  if [[ -n "$SERVER_PID" ]]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  if [[ -n "$JMAP_PID" ]]; then
    kill "$JMAP_PID" 2>/dev/null || true
    wait "$JMAP_PID" 2>/dev/null || true
  fi
  rm -f "$LOG" "$JMAP_LOG"
  rm -rf "$ROOT/storage/pulsar_e2e" "$ROOT/storage/saturn_e2e"
  dropdb --if-exists "$P_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$S_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$M_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$V_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$K_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$PL_DB" >/dev/null 2>&1 || true
}
trap cleanup EXIT

createdb "$P_DB"
createdb "$S_DB"
createdb "$M_DB"
createdb "$V_DB"
createdb "$K_DB"
createdb "$PL_DB"

export PULSAR_DATABASE_URL="${PG_BASE}/${P_DB}"
export SATURN_DATABASE_URL="${PG_BASE}/${S_DB}"
export MERCURY_DATABASE_URL="${PG_BASE}/${M_DB}"
export VENUS_DATABASE_URL="${PG_BASE}/${V_DB}"
export KLYRO_DATABASE_URL="${PG_BASE}/${K_DB}"
export POLARIS_DATABASE_URL="${PG_BASE}/${PL_DB}"
export FRONTEND_URL="$BASE"
export WEB_URL="$BASE"
export BIND="127.0.0.1:${PORT}"
export SECRET_KEY="orbit-e2e-secret-key"
export SECRET_KEY_BASE="orbit-e2e-secret-key-base"
export PULSAR_WEB_DIR="$ROOT/web/apps/pulsar/build/client"
export SATURN_WEB_DIR="$ROOT/web/apps/saturn"
export VENUS_WEB_DIR="$ROOT/web/apps/venus/build/client"
export VENUS_COLLECT_API_ENDPOINT="/apps/venus/api/send"
export KLYRO_WEB_DIR="$ROOT/web/tools/klyro/build/client"
export KLYRO_DEFAULT_DOMAIN="go.circleit.dev"
export KLYRO_SHORT_DOMAINS="go.circleit.dev"
export PULSAR_STORAGE_DIR="$ROOT/storage/pulsar_e2e"
export SATURN_STORAGE_DIR="$ROOT/storage/saturn_e2e"
export WA_WEB_DISABLE_CONNECT=1
export PULSAR_LOG_MAIL=1
export MERCURY_JMAP_URL="http://127.0.0.1:${JMAP_PORT}"

JMAP_PORT="$JMAP_PORT" node "$ROOT/tools/mock-jmap.mjs" >"$JMAP_LOG" 2>&1 &
JMAP_PID=$!
for _ in $(seq 1 40); do
  if grep -q "READY " "$JMAP_LOG" 2>/dev/null; then
    break
  fi
  sleep 0.15
done

if [[ -z "$ORBIT_BIN" ]]; then
  cargo build -p orbit
  ORBIT_BIN="$ROOT/target/debug/orbit"
fi

"$ORBIT_BIN" seed admin@orbit.local OrbitPass123! OrbitCo

"$ORBIT_BIN" >"$LOG" 2>&1 &
SERVER_PID=$!

for _ in $(seq 1 60); do
  if curl -sf "$BASE/health" >/dev/null 2>&1; then
    break
  fi
  sleep 0.25
done

BASE="$BASE" VENUS_DATABASE_URL="$VENUS_DATABASE_URL" KLYRO_DATABASE_URL="$KLYRO_DATABASE_URL" OUT_DIR="$ROOT/docs/screenshots" node "$ROOT/tools/capture-screenshots.mjs" || {
  echo "--- orbit log ---" >&2
  cat "$LOG" >&2 || true
  echo "--- mock jmap log ---" >&2
  cat "$JMAP_LOG" >&2 || true
  exit 1
}
