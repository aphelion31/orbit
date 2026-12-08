#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

PORT="${PORT:-38423}"
JMAP_PORT="${JMAP_PORT:-38433}"
BASE="http://127.0.0.1:${PORT}"
P_DB="db_orbit_pulsar_demo_$$"
S_DB="db_orbit_saturn_demo_$$"
M_DB="db_orbit_mercury_demo_$$"
V_DB="db_orbit_venus_demo_$$"
K_DB="db_orbit_klyro_demo_$$"
PL_DB="db_orbit_polaris_demo_$$"
PG_BASE="${PG_BASE:-postgres://localhost}"
ORBIT_BIN="${ORBIT_BIN:-}"
OUT_DIR="${OUT_DIR:-/tmp/orbit-readme-assets}"
RAW_DIR="$(mktemp -d)"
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
  rm -rf "$RAW_DIR" "$LOG" "$JMAP_LOG" "$ROOT/storage/pulsar_demo" "$ROOT/storage/saturn_demo"
  dropdb --if-exists "$P_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$S_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$M_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$V_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$K_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$PL_DB" >/dev/null 2>&1 || true
}
trap cleanup EXIT

mkdir -p "$OUT_DIR"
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
export SECRET_KEY="orbit-demo-secret-key"
export SECRET_KEY_BASE="orbit-demo-secret-key-base"
export PULSAR_WEB_DIR="$ROOT/web/apps/pulsar/build/client"
export SATURN_WEB_DIR="$ROOT/web/apps/saturn"
export VENUS_WEB_DIR="$ROOT/web/apps/venus/build/client"
export VENUS_COLLECT_API_ENDPOINT="/apps/venus/api/send"
export KLYRO_WEB_DIR="$ROOT/web/tools/klyro/build/client"
export KLYRO_DEFAULT_DOMAIN="go.circleit.dev"
export KLYRO_SHORT_DOMAINS="go.circleit.dev"
export PULSAR_STORAGE_DIR="$ROOT/storage/pulsar_demo"
export SATURN_STORAGE_DIR="$ROOT/storage/saturn_demo"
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

BASE="$BASE" VENUS_DATABASE_URL="$VENUS_DATABASE_URL" KLYRO_DATABASE_URL="$KLYRO_DATABASE_URL" RAW_DIR="$RAW_DIR" node "$ROOT/tools/record-demo.mjs" || {
  echo "--- orbit log ---" >&2
  cat "$LOG" >&2 || true
  echo "--- mock jmap log ---" >&2
  cat "$JMAP_LOG" >&2 || true
  exit 1
}

render_pair() {
  local frames_txt="$1"
  local name="$2"
  local mp4_out="$OUT_DIR/${name}.mp4"
  local gif_out="$OUT_DIR/${name}.gif"
  local palette="$RAW_DIR/palette-${name}.png"
  local max_gif_bytes=4600000

  [[ -f "$frames_txt" ]] || { echo "Missing recorded $frames_txt" >&2; exit 1; }

  ffmpeg -y -f concat -safe 0 -i "$frames_txt" \
    -vf "fps=30,scale=1280:800:flags=lanczos" \
    -c:v libx264 -preset medium -crf 23 -pix_fmt yuv420p -movflags +faststart \
    "$mp4_out" >/dev/null 2>&1

  encode_gif() {
    local fps="$1"
    local width="$2"
    ffmpeg -y -f concat -safe 0 -i "$frames_txt" \
      -vf "fps=${fps},scale=${width}:-1:flags=lanczos,palettegen=max_colors=256:stats_mode=diff" \
      "$palette" >/dev/null 2>&1
    ffmpeg -y -f concat -safe 0 -i "$frames_txt" -i "$palette" \
      -lavfi "fps=${fps},scale=${width}:-1:flags=lanczos [x]; [x][1:v] paletteuse=dither=sierra2_4a" \
      "$gif_out" >/dev/null 2>&1
  }

  encode_gif 12 880
  local sz
  sz=$(stat -f%z "$gif_out" 2>/dev/null || stat -c%s "$gif_out")
  if (( sz > max_gif_bytes )); then
    encode_gif 10 800
    sz=$(stat -f%z "$gif_out" 2>/dev/null || stat -c%s "$gif_out")
  fi
  if (( sz > max_gif_bytes )); then
    encode_gif 8 720
    sz=$(stat -f%z "$gif_out" 2>/dev/null || stat -c%s "$gif_out")
  fi
  if (( sz > 4950000 )); then
    encode_gif 6 640
    sz=$(stat -f%z "$gif_out" 2>/dev/null || stat -c%s "$gif_out")
  fi

  echo "✔ rendered ${name}.mp4 + ${name}.gif (${sz} bytes GIF)"
}

render_pair "$RAW_DIR/frames-orbit.txt" "orbit-hub-demo"
render_pair "$RAW_DIR/frames-pulsar.txt" "pulsar-demo"
render_pair "$RAW_DIR/frames-saturn.txt" "saturn-demo"
render_pair "$RAW_DIR/frames-mercury.txt" "mercury-demo"
render_pair "$RAW_DIR/frames-venus.txt" "venus-demo"
render_pair "$RAW_DIR/frames-klyro.txt" "klyro-demo"
render_pair "$RAW_DIR/frames-all.txt" "orbit-demo"

echo "✔ All rendered demo assets:"
ls -lh "$OUT_DIR"/*.mp4 "$OUT_DIR"/*.gif
