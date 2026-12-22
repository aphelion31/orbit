#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

PORT="${PORT:-38421}"
BASE="http://127.0.0.1:${PORT}"
P_DB="${P_DB:-orbit_pulsar_smoke_$$}"
S_DB="${S_DB:-orbit_saturn_smoke_$$}"
V_DB="${V_DB:-orbit_venus_smoke_$$}"
K_DB="${K_DB:-orbit_klyro_smoke_$$}"
PG_BASE="${PG_BASE:-postgres://localhost}"
P_URL="${PG_BASE}/${P_DB}"
S_URL="${PG_BASE}/${S_DB}"
V_URL="${PG_BASE}/${V_DB}"
K_URL="${PG_BASE}/${K_DB}"
EMAIL="admin@orbit.local"
PASS="OrbitPass123!"
ORG="OrbitCo"
ORBIT_BIN="${ORBIT_BIN:-}"

JAR="$(mktemp)"
SA_JAR="$(mktemp)"
P_HDR="$(mktemp)"
LOG="$(mktemp)"
SERVER_PID=""

cleanup() {
  if [[ -n "$SERVER_PID" ]]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  rm -f "$JAR" "$SA_JAR" "$P_HDR" "$LOG" "${PNG_TMP:-}" "${SSO_JAR:-}" "${EX_HDR:-}" "${UA_JAR:-}" "${UA_HDR:-}" "${UB_HDR:-}" "${UB_JAR:-}" "${IMP_JAR:-}"
  dropdb --if-exists "$P_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$S_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$V_DB" >/dev/null 2>&1 || true
  dropdb --if-exists "$K_DB" >/dev/null 2>&1 || true
}
trap cleanup EXIT

fail() {
  echo "FAIL: $*" >&2
  echo "--- orbit log ---" >&2
  cat "$LOG" >&2 || true
  exit 1
}

echo "==> Creating temporary databases $P_DB, $S_DB, $V_DB & $K_DB"
createdb "$P_DB"
createdb "$S_DB"
createdb "$V_DB"
createdb "$K_DB"

export PULSAR_DATABASE_URL="$P_URL"
export SATURN_DATABASE_URL="$S_URL"
export VENUS_DATABASE_URL="$V_URL"
export KLYRO_DATABASE_URL="$K_URL"
export FRONTEND_URL="$BASE"
export WEB_URL="$BASE"
export BIND="127.0.0.1:${PORT}"
export SECRET_KEY="orbit-smoke-secret-key"
export SECRET_KEY_BASE="orbit-smoke-secret-key-base"
export PULSAR_WEB_DIR="$ROOT/web/apps/pulsar/build/client"
export SATURN_WEB_DIR="$ROOT/web/apps/saturn"
export VENUS_WEB_DIR="$ROOT/web/apps/venus/build/client"
export VENUS_COLLECT_API_ENDPOINT="/apps/venus/api/send"
export KLYRO_WEB_DIR="$ROOT/web/tools/klyro/build/client"
export KLYRO_DEFAULT_DOMAIN="go.circleit.dev"
export KLYRO_SHORT_DOMAINS="go.circleit.dev"
export PULSAR_STORAGE_DIR="$ROOT/storage/pulsar_smoke"
export SATURN_STORAGE_DIR="$ROOT/storage/saturn_smoke"
export WA_WEB_DISABLE_CONNECT=1
export PULSAR_LOG_MAIL=1

if [[ -z "$ORBIT_BIN" ]]; then
  echo "==> Building orbit binary"
  cargo build -p orbit
  ORBIT_BIN="$ROOT/target/debug/orbit"
fi

echo "==> Seeding Orbit ($EMAIL / $ORG)"
"$ORBIT_BIN" seed "$EMAIL" "$PASS" "$ORG"

P_HASH="$(psql "$P_URL" -Atc "SELECT encrypted_password FROM users WHERE lower(email) = '$EMAIL' LIMIT 1")"
S_HASH="$(psql "$S_URL" -Atc "SELECT password FROM users WHERE lower(email) = '$EMAIL' LIMIT 1")"
[[ "$P_HASH" == \$argon2id\$* ]] || fail "Pulsar seeded password not Argon2id: $P_HASH"
[[ "$S_HASH" == argon2\$argon2id\$* || "$S_HASH" == \$argon2id\$* ]] || fail "Saturn seeded password not Argon2id: $S_HASH"
echo "✔ Both Pulsar & Saturn seeded passwords use Argon2id"

echo "==> Starting orbit on $BASE"
"$ORBIT_BIN" >"$LOG" 2>&1 &
SERVER_PID=$!

for _ in $(seq 1 60); do
  if curl -sf "$BASE/health" >/dev/null 2>&1; then
    break
  fi
  sleep 0.25
done

HEALTH="$(curl -sf "$BASE/health")" || fail "/health unreachable"
python3 - <<'PY' "$HEALTH"
import sys, json
h = json.loads(sys.argv[1])
assert h.get("status") == "OK", h
assert h.get("pulsar") == "ok" and h.get("saturn") == "ok" and h.get("venus") == "ok" and h.get("klyro") == "ok", h
print("✔ /health OK:", h)
PY

curl -sf "$BASE/apps/pulsar/" | grep -qi "<!doctype html" || fail "GET /apps/pulsar/ missing HTML"
VENUS_SCRIPT=$(curl -sf "$BASE/apps/venus/script.js") || fail "GET /apps/venus/script.js failed"
[[ "$VENUS_SCRIPT" == *"/apps/venus/api/send"* ]] || fail "GET /apps/venus/script.js missing /apps/venus/api/send"
[[ "$VENUS_SCRIPT" != *"__COLLECT_API_"* ]] || fail "GET /apps/venus/script.js still contains placeholder"
VENUS_LEGACY_SCRIPT=$(curl -sf "$BASE/venus/script.js") || fail "GET /venus/script.js legacy path failed"
[[ "$VENUS_LEGACY_SCRIPT" == *"/apps/venus/api/send"* ]] || fail "GET /venus/script.js missing /apps/venus/api/send"
ROOT_LOC=$(curl -s -o /dev/null -w '%{http_code} %{redirect_url}' "$BASE/")
[[ "$ROOT_LOC" =~ ^30[237]\ (${BASE}/master/|/master/)$ ]] || fail "Expected 30x -> /master/ on GET /, got: $ROOT_LOC"
for p_enc in "master/:%2Fmaster%2F" "apps/mercury/:%2Fapps%2Fmercury%2F" "apps/saturn/:%2Fapps%2Fsaturn%2F" "apps/venus/:%2Fapps%2Fvenus%2F" "tools/veyra/:%2Ftools%2Fveyra%2F" "tools/polaris/:%2Ftools%2Fpolaris%2F" "tools/klyro/:%2Ftools%2Fklyro%2F"; do
  p="${p_enc%%:*}"
  enc="${p_enc#*:}"
  ANON_LOC=$(curl -s -o /dev/null -w '%{http_code} %{redirect_url}' "$BASE/$p")
  [[ "$ANON_LOC" =~ ^30[237]\ (${BASE}/master/auth/login\?next=${enc}|/master/auth/login\?next=${enc})$ ]] || fail "Expected 30x -> /master/auth/login?next=$enc on anon GET /$p, got: $ANON_LOC"
  curl -sI "$BASE/$p" | grep -qi "^cache-control:.*no-store" || fail "GET /$p missing Cache-Control: no-store"
done
curl -sf "$BASE/master/auth/login" | grep -q "Unified Workspace SSO" || fail "GET /master/auth/login missing Orbit SSO HTML"
LEGACY_LOGIN_LOC=$(curl -s -o /dev/null -w '%{http_code} %{redirect_url}' "$BASE/apps/pulsar/login?next=%2Fmaster%2F")
[[ "$LEGACY_LOGIN_LOC" =~ ^30[237]\ (${BASE}/master/auth/login\?next=%2Fmaster%2F|/master/auth/login\?next=%2Fmaster%2F)$ ]] || fail "Expected /apps/pulsar/login redirect to /master/auth/login, got: $LEGACY_LOGIN_LOC"
for api_p in "/api/v1/orbit/databases" "/api/v1/orbit/admin/login-logs" "/api/v1/mercury/accounts" "/api/v1/mercury/status"; do
  ANON_CODE=$(curl -s -o /dev/null -w '%{http_code}' "$BASE$api_p")
  [[ "$ANON_CODE" == "401" ]] || fail "Expected 401 on anon GET $api_p, got: $ANON_CODE"
done
APP_LOC=$(curl -s -o /dev/null -w '%{http_code} %{redirect_url}' "$BASE/app/")
[[ "$APP_LOC" =~ ^30[237]\ (${BASE}/apps/pulsar/|/apps/pulsar/)$ ]] || fail "Expected 30x -> /apps/pulsar/ on GET /app/, got: $APP_LOC"
ENTRY_JS=$(basename "$(ls "$ROOT"/web/apps/saturn/web/build/client/assets/entry.client-*.js | head -n 1)")
ENTRY_JS_BODY=$(curl -sf "$BASE/assets/$ENTRY_JS") || fail "GET $ENTRY_JS failed"
[[ "$ENTRY_JS_BODY" == *"orbit-theme-bridge-js"* ]] || fail "GET $ENTRY_JS missing orbit-theme-bridge-js"
PULSAR_JS=$(basename "$(ls "$ROOT"/web/apps/pulsar/build/client/assets/entry.client-*.js | head -n 1)")
curl -sI "$BASE/apps/pulsar/" | grep -qi "^cache-control:.*no-cache" || fail "GET /apps/pulsar/ missing Cache-Control: no-cache"
curl -sI "$BASE/apps/pulsar/assets/$PULSAR_JS" | grep -qi "^cache-control:.*immutable" || fail "GET /apps/pulsar/assets/$PULSAR_JS missing immutable Cache-Control"
curl -sI "$BASE/assets/$ENTRY_JS" | grep -qi "^cache-control:.*immutable" || fail "GET /assets/$ENTRY_JS missing immutable Cache-Control"
[[ "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/apps/pulsar/assets/nonexistent-chunk.js")" = "404" ]] || fail "Missing /apps/pulsar/assets chunk did not return 404"
[[ "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/assets/nonexistent-chunk.js")" = "404" ]] || fail "Missing /assets chunk did not return 404"
THEME_JS=$(curl -sf "$BASE/api/v1/orbit/theme.js")
echo "$THEME_JS" | grep -q "orbit-master-link" || fail "GET /api/v1/orbit/theme.js missing orbit-master-link"
echo "$THEME_JS" | grep -q "logo_thumbnail.svg" || fail "GET /api/v1/orbit/theme.js missing logo_thumbnail.svg"
if echo "$THEME_JS" | grep -q "orbit-cs-switcher"; then fail "GET /api/v1/orbit/theme.js should not render orbit-cs-switcher"; fi
curl -sf "$BASE/sdk.js" >/dev/null || fail "GET /sdk.js failed"
echo "✔ SPAs (/pulsar/, /saturn/), auth-guarded /master/, redirects (/, /app/), cache headers, and /sdk.js OK"

# Sign into Pulsar
curl -sf -D "$P_HDR" -o /dev/null -H 'content-type: application/json' \
  -d "{\"email\":\"$EMAIL\",\"password\":\"$PASS\"}" "$BASE/auth/sign_in" || fail "Pulsar sign_in"
hdr() { grep -i "^$1:" "$P_HDR" | cut -d' ' -f2 | tr -d '\r'; }
AUTH=(-H "access-token: $(hdr access-token)" -H "client: $(hdr client)" -H "uid: $(hdr uid)" -H 'content-type: application/json')
PA="$BASE/api/v1/accounts/1"
OA="$BASE/api/v1/orbit/accounts/1"

# Sign into Saturn
SATURN_LOC=$(curl -s -o /dev/null -w '%{redirect_url}' -c "$JAR" -d "email=$EMAIL&password=$PASS" "$BASE/auth/sign-in/")
[[ "$SATURN_LOC" != *error_code* ]] || fail "Saturn sign-in failed: $SATURN_LOC"
MASTER_HTML=$(curl -sf -b "$JAR" "$BASE/master/")
[[ "$MASTER_HTML" == *"/apps/pulsar/"* ]] || fail "Authenticated GET /master/ missing /apps/pulsar/ link"
[[ "$MASTER_HTML" == *"/apps/saturn/"* ]] || fail "Authenticated GET /master/ missing /apps/saturn/ link"
[[ "$MASTER_HTML" == *"/apps/mercury/"* ]] || fail "Authenticated GET /master/ missing /apps/mercury/ link"
[[ "$MASTER_HTML" == *"/apps/venus/"* ]] || fail "Authenticated GET /master/ missing /apps/venus/ link"
[[ "$MASTER_HTML" == *"/tools/veyra/"* ]] || fail "Authenticated GET /master/ missing /tools/veyra/ link"
[[ "$MASTER_HTML" == *"/tools/polaris/"* ]] || fail "Authenticated GET /master/ missing /tools/polaris/ link"
[[ "$MASTER_HTML" == *"tab-apps-btn"* ]] || fail "Authenticated GET /master/ missing tab-apps-btn"
[[ "$MASTER_HTML" == *"tab-tools-btn"* ]] || fail "Authenticated GET /master/ missing tab-tools-btn"
[[ "$MASTER_HTML" != *"tab-db-btn"* ]] || fail "Authenticated GET /master/ should not contain tab-db-btn"
[[ "$MASTER_HTML" == *"tab-access-btn"* ]] || fail "Authenticated GET /master/ missing tab-access-btn"
[[ "$MASTER_HTML" == *"tab-logs-btn"* ]] || fail "Authenticated GET /master/ missing tab-logs-btn"
[[ "$MASTER_HTML" == *'data-db-key="pulsar"'* ]] || fail "Authenticated GET /master/ missing inline pulsar db strip"
[[ "$MASTER_HTML" == *'data-tool-db="veyra"'* ]] || fail "Authenticated GET /master/ missing inline veyra db strip"
[[ "$MASTER_HTML" == *'data-tool-db="polaris"'* ]] || fail "Authenticated GET /master/ missing inline polaris db strip"
VEYRA_SVG=$(curl -sf -b "$JAR" "$BASE/api/v1/orbit/tools/veyra-mark.svg") || fail "GET /api/v1/orbit/tools/veyra-mark.svg failed"
[[ "$VEYRA_SVG" == *"<svg"* ]] || fail "GET /api/v1/orbit/tools/veyra-mark.svg missing <svg"
POLARIS_SVG=$(curl -sf -b "$JAR" "$BASE/api/v1/orbit/tools/polaris-mark.svg") || fail "GET /api/v1/orbit/tools/polaris-mark.svg failed"
[[ "$POLARIS_SVG" == *"<svg"* ]] || fail "GET /api/v1/orbit/tools/polaris-mark.svg missing <svg"
curl -sf -b "$JAR" "$BASE/api/v1/orbit/auth/me" | python3 -c '
import sys, json
d = json.load(sys.stdin)
v = d.get("versions") or {}
for k in ("orbit", "pulsar", "saturn", "mercury", "venus", "veyra", "polaris"):
    assert k in v and v[k], f"missing version {k}: {v}"
print("✔ /api/v1/orbit/auth/me versions:", v)'
curl -sf -b "$JAR" "$BASE/api/v1/orbit/databases" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert len(d["databases"]) == 4 and d.get("user", {}).get("email"), d
assert isinstance(d.get("tool_databases"), list), d'
VENUS_SSO=$(curl -sf -b "$JAR" -X POST "$BASE/api/v1/orbit/auth/exchange_venus") || fail "POST /api/v1/orbit/auth/exchange_venus failed"
VENUS_TOKEN=$(python3 -c 'import sys,json;print(json.loads(sys.argv[1])["token"])' "$VENUS_SSO")
curl -sf -X POST -H "Authorization: Bearer $VENUS_TOKEN" "$BASE/apps/venus/api/auth/verify" | grep -q '"username"' || fail "POST /apps/venus/api/auth/verify with Orbit SSO token failed"
curl -sf "${AUTH[@]}" "$BASE/api/v1/orbit/databases" >/dev/null || fail "Token-authed GET /api/v1/orbit/databases failed"
SATURN_HTML=$(curl -sf -b "$JAR" "$BASE/apps/saturn/") || fail "Authenticated GET /apps/saturn/ failed"
[[ "$SATURN_HTML" == *"Saturn"* ]] || fail "Authenticated GET /apps/saturn/ missing Saturn HTML"
MERCURY_HTML=$(curl -sf -b "$JAR" "$BASE/apps/mercury/") || fail "Authenticated GET /apps/mercury/ failed"
[[ "$MERCURY_HTML" == *"mercury-app"* ]] || fail "Authenticated GET /apps/mercury/ missing #mercury-app"
VENUS_HTML=$(curl -sf -b "$JAR" "$BASE/apps/venus/") || fail "Authenticated GET /apps/venus/ failed"
[[ "$VENUS_HTML" == *"Venus"* ]] || fail "Authenticated GET /apps/venus/ missing Venus HTML"
[[ "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/apps/venus/assets/nonexistent-chunk.js")" = "404" ]] || fail "Missing /apps/venus/assets chunk did not return 404"
curl -sf -b "$JAR" "$BASE/api/v1/mercury/accounts" | grep -q '"accounts"' || fail "Authenticated GET /api/v1/mercury/accounts failed"
curl -sf -b "$JAR" "$BASE/api/v1/mercury/status" | grep -q '"engine":"axum+tokio"' || fail "Authenticated GET /api/v1/mercury/status failed"
echo "✔ Signed into Pulsar & Saturn and verified authenticated /master/, /saturn/, /mercury/, /venus/ + APIs"

# Check Orbit integration entry in Pulsar apps list
curl -sf "${AUTH[@]}" "$PA/integrations/apps" | python3 -c '
import sys, json
apps = json.load(sys.stdin)["payload"]
assert any(a["id"] == "orbit" for a in apps), [a["id"] for a in apps]
print("✔ Orbit appears in Pulsar integrations list")'

# Inspect Orbit meta + config
META=$(curl -sf "${AUTH[@]}" "$OA/meta")
CFG=$(curl -sf "${AUTH[@]}" "$OA/config")
eval "$(python3 -c '
import sys, json
meta = json.loads(sys.argv[1])
cfg = json.loads(sys.argv[2])
assert cfg["configured"] is True, cfg
c = cfg["config"]
ws_slug = c["workspace_slug"]
ws_id = c["workspace_id"]
proj_id = c["project_id"]
proj_ident = c["project_identifier"]
states = [s for s in meta["states"] if s["project_id"] == proj_id]
todo = next(s["id"] for s in states if s["name"] == "Todo")
done = next(s["id"] for s in states if s["name"] == "Done")
print(f"WS_SLUG={ws_slug}")
print(f"WS_ID={ws_id}")
print(f"PROJ_ID={proj_id}")
print(f"PROJ_IDENT={proj_ident}")
print(f"TODO_STATE={todo}")
print(f"DONE_STATE={done}")
' "$META" "$CFG")"
echo "✔ Meta & seeded default config OK (ws=$WS_SLUG proj=$PROJ_IDENT)"

ANCHOR_ANON_CODE=$(curl -s -o /dev/null -w '%{http_code}' "$BASE/api/public/workspaces/$WS_SLUG/projects/$PROJ_ID/anchor/")
[[ "$ANCHOR_ANON_CODE" == "404" ]] || fail "Expected 404 for unpublished public project anchor (#10731), got $ANCHOR_ANON_CODE"
echo "✔ Unpublished public project anchor returns 404 (#10731)"

# Update default destination state explicitly to Todo
curl -sf "${AUTH[@]}" -X PUT "$OA/config" -d "{
  \"workspace_id\": \"$WS_ID\",
  \"project_id\": \"$PROJ_ID\",
  \"target_mode\": \"work_item\",
  \"state_id\": \"$TODO_STATE\",
  \"priority\": \"high\",
  \"label_ids\": [],
  \"sync_status_notes\": true
}" | python3 -c "
import sys, json
d = json.load(sys.stdin)
assert d['configured'] is True
assert d['config']['state_id'] == '$TODO_STATE', d
print('✔ Updated default Orbit destination to Todo')"

# Create contact, conversation, and client bug message in Pulsar
INBOX=$(curl -sf "${AUTH[@]}" "$PA/inboxes" | python3 -c 'import sys,json;print(json.load(sys.stdin)["payload"][0]["id"])')
CONTACT=$(curl -sf "${AUTH[@]}" -X POST "$PA/contacts" -d '{"name":"Budi Client","email":"budi@client.test"}' | python3 -c 'import sys,json;print(json.load(sys.stdin)["payload"]["contact"]["id"])')
CONV=$(curl -sf "${AUTH[@]}" -X POST "$PA/conversations" -d "{\"inbox_id\":$INBOX,\"contact_id\":$CONTACT}" | python3 -c 'import sys,json;print(json.load(sys.stdin)["id"])')
MSG_RESP=$(curl -sf "${AUTH[@]}" -X POST "$PA/conversations/$CONV/messages" -d '{"content":"Tombol checkout error 500 waktu klik bayar","message_type":"incoming"}')
MSG_ID=$(python3 -c 'import sys,json;print(json.loads(sys.argv[1])["id"])' "$MSG_RESP")
echo "✔ Created CS conversation #$CONV with client bug message #$MSG_ID"

# Push bug #1 using default configured state (Todo)
ISSUE1_JSON=$(curl -sf "${AUTH[@]}" -X POST "$OA/issues" -d "{
  \"conversation_id\": $CONV,
  \"message_id\": $MSG_ID,
  \"title\": \"Tombol checkout error 500\",
  \"priority\": \"urgent\"
}")
eval "$(python3 -c '
import sys, json
d = json.loads(sys.argv[1])
todo = sys.argv[2]
assert d["state"]["id"] == todo, d
assert d["target_mode"] == "work_item", d
print("ISSUE1_ID=" + d["id"])
print("ISSUE1_IDENT=" + d["identifier"])
' "$ISSUE1_JSON" "$TODO_STATE")"
echo "✔ Created Saturn issue $ISSUE1_IDENT in Todo state"

# Push bug #2 via Intake mode
ISSUE2_JSON=$(curl -sf "${AUTH[@]}" -X POST "$OA/issues" -d "{
  \"conversation_id\": $CONV,
  \"message_id\": $MSG_ID,
  \"title\": \"Triage: checkout error screenshot follow-up\",
  \"target_mode\": \"intake\",
  \"priority\": \"medium\"
}")
LINK2_ID=$(python3 -c '
import sys, json
d = json.loads(sys.argv[1])
assert d["target_mode"] == "intake", d
print(d["link_id"])
' "$ISSUE2_JSON")
echo "✔ Created Saturn Intake issue (link_id=$LINK2_ID)"

# Verify linked_issues endpoint returns both
curl -sf "${AUTH[@]}" "$OA/linked_issues?conversation_id=$CONV" | python3 -c '
import sys, json
items = json.load(sys.stdin)
assert len(items) == 2, items
assert any(not x["is_intake"] and x["state"]["name"] == "Todo" for x in items), items
assert any(x["is_intake"] for x in items), items
print("✔ linked_issues returns both Todo and Intake items")'

# Move issue #1 to Done inside Saturn & verify private status note appears in Pulsar chat
PATCH_CODE=$(curl -s -b "$JAR" -o /dev/null -w '%{http_code}' -X PATCH \
  -H 'content-type: application/json' \
  -d "{\"state_id\":\"$DONE_STATE\"}" \
  "$BASE/api/workspaces/$WS_SLUG/projects/$PROJ_ID/issues/$ISSUE1_ID/")
[[ "$PATCH_CODE" == 2* ]] || fail "Saturn PATCH issue state returned $PATCH_CODE"

SYNCED=0
for _ in $(seq 1 25); do
  if curl -sf "${AUTH[@]}" "$PA/conversations/$CONV/messages" | python3 -c "
import sys, json
msgs = json.load(sys.stdin)['payload']
ok = any(m.get('private') is True and '$ISSUE1_IDENT' in (m.get('content') or '') and 'Done' in (m.get('content') or '') for m in msgs)
sys.exit(0 if ok else 1)" 2>/dev/null; then
    SYNCED=1
    break
  fi
  sleep 0.2
done
[[ "$SYNCED" == 1 ]] || fail "Private status sync note from Saturn -> Pulsar did not arrive"
echo "✔ Live status sync posted private note in Pulsar chat ($ISSUE1_IDENT -> Done)"

# Unlink issue #2 and verify count drops to 1
curl -sf "${AUTH[@]}" -X POST "$OA/unlink_issue" -d "{\"conversation_id\":$CONV,\"link_id\":\"$LINK2_ID\"}" >/dev/null
curl -sf "${AUTH[@]}" "$OA/linked_issues?conversation_id=$CONV" | python3 -c '
import sys, json
items = json.load(sys.stdin)
assert len(items) == 1, items
print("✔ Unlink issue OK")'

# Unified 1x Login SSO: Pulsar -> Saturn (new cookie jar)
SSO_JAR="$(mktemp)"
SSO_AUTH_RES=$(curl -sf -c "$SSO_JAR" "${AUTH[@]}" -X POST "$BASE/api/v1/orbit/auth/sync_saturn")
python3 -c '
import sys, json
d = json.loads(sys.argv[1])
assert d.get("synced") is True and d.get("saturn_user_id"), d
' "$SSO_AUTH_RES"
curl -sf -b "$SSO_JAR" "$BASE/api/users/me/" >/dev/null || fail "Saturn /api/users/me/ with synced SSO cookie failed"
echo "✔ 1x SSO Pulsar -> Saturn OK"

# Unified 1x Login SSO: Saturn cookie -> Pulsar headers
EX_HDR="$(mktemp)"
curl -sf -D "$EX_HDR" -b "$SSO_JAR" -X POST "$BASE/api/v1/orbit/auth/exchange_saturn" -o /dev/null || fail "exchange_saturn failed"
EX_TOK=$(grep -i "^access-token:" "$EX_HDR" | cut -d' ' -f2 | tr -d '\r')
EX_CLI=$(grep -i "^client:" "$EX_HDR" | cut -d' ' -f2 | tr -d '\r')
EX_UID=$(grep -i "^uid:" "$EX_HDR" | cut -d' ' -f2 | tr -d '\r')
curl -sf -H "access-token: $EX_TOK" -H "client: $EX_CLI" -H "uid: $EX_UID" "$BASE/api/v1/profile" >/dev/null || fail "Pulsar profile with exchanged SSO token failed"
echo "✔ 1x SSO Saturn -> Pulsar OK"

# Attachment carry-over: upload PNG to Pulsar chat, push bug, download from Saturn
PNG_TMP="$(mktemp /tmp/orbit_bug_XXXXXX)"
python3 -c '
import sys, zlib, struct
def chunk(tag, data):
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xffffffff)
ihdr = struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0)
idat = zlib.compress(b"\x00\xff\x00\x00\xff\x00\x00\x00\xff\x00\x00\xff\x00\x00")
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
' "$PNG_TMP"

ATT_MSG_JSON=$(curl -sf \
  -H "access-token: $(hdr access-token)" -H "client: $(hdr client)" -H "uid: $(hdr uid)" \
  -F "content=Screenshot error checkout terlampir" \
  -F "attachments[]=@${PNG_TMP};type=image/png;filename=bug.png" \
  "$PA/conversations/$CONV/messages")
ATT_MSG_ID=$(python3 -c 'import sys,json;print(json.loads(sys.argv[1])["id"])' "$ATT_MSG_JSON")

ISSUE3_JSON=$(curl -sf "${AUTH[@]}" -X POST "$OA/issues" -d "{
  \"conversation_id\": $CONV,
  \"message_id\": $ATT_MSG_ID,
  \"title\": \"Bug with screenshot attachment\",
  \"include_attachments\": true
}")
eval "$(python3 -c '
import sys, json
d = json.loads(sys.argv[1])
atts = d.get("attachments_copied") or []
assert len(atts) == 1, d
print("ISSUE3_ID=" + d["id"])
print("ASSET3_ID=" + atts[0]["id"])
' "$ISSUE3_JSON")"

curl -sf -b "$SSO_JAR" "$BASE/api/assets/v2/workspaces/$WS_SLUG/projects/$PROJ_ID/issues/$ISSUE3_ID/attachments/" | python3 -c "
import sys, json
rows = json.load(sys.stdin)
assert any(r.get('id') == '$ASSET3_ID' for r in rows), rows
print('✔ Saturn attachment list contains carried-over asset')"

DL_BYTES=$(curl -sf -b "$SSO_JAR" "$BASE/api/assets/v2/workspaces/$WS_SLUG/$ASSET3_ID/" | python3 -c 'import sys; b=sys.stdin.buffer.read(); assert b.startswith(b"\x89PNG"), b[:16]; print(len(b))')
echo "✔ Carried-over PNG downloaded from Saturn ($DL_BYTES bytes)"

# Unified Orbit Theme API (default Orbit Jade #2E9B78, Pulsar update, Saturn cookie update, auth guard)
DEF_THEME=$(curl -sf "$BASE/api/v1/orbit/theme")
python3 -c '
import sys, json
t = json.loads(sys.argv[1])
assert t["primary"] == "#2E9B78" and t["preset"] == "orbit-jade", t
print("✔ Default Orbit theme is Orbit Jade (#2E9B78):", t)' "$DEF_THEME"

THEME_JS=$(curl -sf "$BASE/api/v1/orbit/theme.js")
grep -q "orbit-theme-override" <<<"$THEME_JS" || fail "GET /api/v1/orbit/theme.js missing override engine"
grep -q "orbit-master-link" <<<"$THEME_JS" || fail "GET /api/v1/orbit/theme.js missing orbit-master-link"
grep -q '"/master/"' <<<"$THEME_JS" || fail "GET /api/v1/orbit/theme.js missing /master/ hub link"
grep -q "/apps/pulsar/brand-assets/logo_thumbnail.svg" <<<"$THEME_JS" || fail "GET /api/v1/orbit/theme.js missing Orbit logo"
grep -q "orbit-templates-btn" <<<"$THEME_JS" || fail "GET /api/v1/orbit/theme.js missing orbit-templates-btn"
[[ "$THEME_JS" == *"saturn-terracotta"* ]] || fail "GET /api/v1/orbit/theme.js missing saturn-terracotta"
[[ "$THEME_JS" == *"#C96E32"* ]] || fail "GET /api/v1/orbit/theme.js missing #C96E32"
[[ "$THEME_JS" == *"orbit.theme.v2.saturn"* ]] || fail "GET /api/v1/orbit/theme.js missing orbit.theme.v2.saturn"
[[ "$THEME_JS" == *"?app=saturn"* ]] || fail "GET /api/v1/orbit/theme.js missing ?app=saturn"
echo "✔ GET /api/v1/orbit/theme.js OK"

UNAUTH_THEME_CODE=$(curl -s -o /dev/null -w '%{http_code}' -X PUT -H 'content-type: application/json' \
  -d '{"preset":"cosmic-violet","mode":"light","primary":"#7C3AED","surface":"","radius":"md"}' \
  "$BASE/api/v1/orbit/theme")
[[ "$UNAUTH_THEME_CODE" == "401" ]] || fail "Expected 401 for unauthenticated PUT /api/v1/orbit/theme, got $UNAUTH_THEME_CODE"
echo "✔ Unauthenticated PUT /api/v1/orbit/theme rejected with 401"

SAVED_THEME=$(curl -sf "${AUTH[@]}" -X PUT -d '{"preset":"cosmic-violet","mode":"light","primary":"#7C3AED","surface":"#EEF2FF","radius":"lg"}' "$BASE/api/v1/orbit/theme")
GET_THEME_AFTER=$(curl -sf "$BASE/api/v1/orbit/theme")
python3 -c '
import sys, json
s, g = json.loads(sys.argv[1]), json.loads(sys.argv[2])
for d in (s, g):
    assert d == {"preset": "cosmic-violet", "mode": "light", "primary": "#7C3AED", "surface": "#EEF2FF", "radius": "lg"}, d
print("✔ Pulsar PUT /api/v1/orbit/theme persisted and synced")' "$SAVED_THEME" "$GET_THEME_AFTER"

RESET_THEME=$(curl -sf -b "$JAR" -X PUT -H 'content-type: application/json' \
  -d '{"preset":"orbit-jade","mode":"auto","primary":"#2E9B78","surface":"","radius":"md"}' \
  "$BASE/api/v1/orbit/theme")
python3 -c '
import sys, json
r = json.loads(sys.argv[1])
assert r == {"preset": "orbit-jade", "mode": "auto", "primary": "#2E9B78", "surface": "", "radius": "md"}, r
print("✔ Saturn cookie PUT /api/v1/orbit/theme reset to Orbit Jade (#2E9B78)")' "$RESET_THEME"

# Per-app logo theme defaults & independent customization
python3 -c '
import sys, json, urllib.request
base = sys.argv[1]
expected = {
    "pulsar": ("pulsar-cobalt", "#3B7AF5"),
    "saturn": ("saturn-terracotta", "#C96E32"),
    "mercury": ("mercury-teal", "#17859C"),
    "venus": ("venus-gold", "#C89228"),
}
for app, (preset, primary) in expected.items():
    with urllib.request.urlopen(f"{base}/api/v1/orbit/theme?app={app}") as r:
        t = json.load(r)
    assert t["preset"] == preset and t["primary"] == primary, (app, t)
print("✔ Per-app logo theme defaults verified (pulsar/saturn/mercury/venus)")' "$BASE"

INVALID_APP_CODE=$(curl -s -o /dev/null -w '%{http_code}' "$BASE/api/v1/orbit/theme?app=invalid")
[[ "$INVALID_APP_CODE" == "422" ]] || fail "Expected 422 for invalid ?app=invalid theme query, got $INVALID_APP_CODE"
echo "✔ Unknown ?app=invalid theme rejected with 422"

MERC_SAVED=$(curl -sf "${AUTH[@]}" -X PUT -d '{"preset":"crimson-rose","mode":"dark","primary":"#E11D48","surface":"","radius":"lg"}' "$BASE/api/v1/orbit/theme?app=mercury")
MERC_AFTER=$(curl -sf "$BASE/api/v1/orbit/theme?app=mercury")
PULSAR_STILL=$(curl -sf "$BASE/api/v1/orbit/theme?app=pulsar")
ORBIT_STILL=$(curl -sf "$BASE/api/v1/orbit/theme")
python3 -c '
import sys, json
ms, ma, ps, os_t = [json.loads(x) for x in sys.argv[1:5]]
assert ms == {"preset": "crimson-rose", "mode": "dark", "primary": "#E11D48", "surface": "", "radius": "lg"}, ms
assert ma == ms, ma
assert ps["preset"] == "pulsar-cobalt" and ps["primary"] == "#3B7AF5", ps
assert os_t["preset"] == "orbit-jade" and os_t["primary"] == "#2E9B78", os_t
print("✔ Per-app Mercury theme PUT isolated from Pulsar & Orbit")' "$MERC_SAVED" "$MERC_AFTER" "$PULSAR_STILL" "$ORBIT_STILL"

MERC_RESET=$(curl -sf "${AUTH[@]}" -X PUT -d '{"preset":"mercury-teal","mode":"auto","primary":"#17859C","surface":"","radius":"md"}' "$BASE/api/v1/orbit/theme?app=mercury")
python3 -c '
import sys, json
r = json.loads(sys.argv[1])
assert r == {"preset": "mercury-teal", "mode": "auto", "primary": "#17859C", "surface": "", "radius": "md"}, r
print("✔ Mercury theme reset to Mercury Teal (#17859C)")' "$MERC_RESET"

MASTER_HTML=$(curl -sfL -b "$SSO_JAR" "$BASE/master/")
[[ "$MASTER_HTML" == *"orbit-theme-btn"* ]] || fail "/master/ HTML missing orbit-theme-btn"
[[ "$MASTER_HTML" == *"eph-clip-orbit"* ]] || fail "/master/ HTML missing eph-clip-orbit"
[[ "$MASTER_HTML" == *"eph-clip-planet"* ]] || fail "/master/ HTML missing eph-clip-planet"
MERCURY_HTML=$(curl -sfL -b "$SSO_JAR" "$BASE/apps/mercury/")
[[ "$MERCURY_HTML" == *"mercury-mark.svg"* ]] || fail "/apps/mercury/ HTML missing mercury-mark.svg"
[[ "$MERCURY_HTML" == *"mercury-theme-btn"* ]] || fail "/apps/mercury/ HTML missing mercury-theme-btn"
echo "✔ /master/ and /mercury/ theme switcher & brand marks present in HTML"

# Unified sign out destroys Saturn cookie session
curl -sf -b "$SSO_JAR" -c "$SSO_JAR" -X POST "$BASE/api/v1/orbit/auth/sign_out" >/dev/null
OUT_CODE=$(curl -s -b "$SSO_JAR" -o /dev/null -w '%{http_code}' "$BASE/api/users/me/")
[[ "$OUT_CODE" == "401" || "$OUT_CODE" == "403" ]] || fail "Expected 401/403 after unified sign_out, got $OUT_CODE"
echo "✔ Unified sign_out invalidated Saturn session ($OUT_CODE)"

# Dual WhatsApp (WhatsApp Web QR + Anti-Spam Guardrails + Multi-account + Cloud Upgrade validation)
WA1_JSON=$(curl -sf "${AUTH[@]}" -X POST "$PA/whatsapp/web/inboxes" -d '{"name":"WA Biasa 1"}')
WA1=$(python3 -c '
import sys, json
d = json.loads(sys.argv[1])
assert d["provider"] == "whatsapp_web", d
assert d["session"]["state"] == "qr_ready", d
assert d["session"]["anti_spam"]["broadcast_blocked"] is True, d
assert d.get("phone_number") is None, d
print(d["id"])
' "$WA1_JSON")
WA2=$(curl -sf "${AUTH[@]}" -X POST "$PA/whatsapp/web/inboxes" -d '{"name":"WA Biasa 2"}' | python3 -c 'import sys,json; d=json.load(sys.stdin); assert d["provider"]=="whatsapp_web"; print(d["id"])')
curl -sf "${AUTH[@]}" "$PA/whatsapp/web/$WA1/status" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["provider"] == "whatsapp_web", d
assert d["anti_spam"]["max_outbound_per_minute"] == 15, d
print("✔ Multi-account WA QR inboxes & status OK")'
CAMP_CODE=$(curl -s "${AUTH[@]}" -o /dev/null -w '%{http_code}' -X POST "$PA/campaigns" -d "{\"title\":\"Spam Test\",\"message\":\"Hi\",\"inbox_id\":$WA1,\"audience\":[{\"id\":1,\"type\":\"Label\"}]}")
[[ "$CAMP_CODE" == "422" ]] || fail "Expected 422 blocking broadcast campaign on whatsapp_web, got $CAMP_CODE"
echo "✔ Anti-spam broadcast guardrail blocked campaign on whatsapp_web (422)"
SWITCH_CODE=$(curl -s "${AUTH[@]}" -o /dev/null -w '%{http_code}' -X POST "$PA/whatsapp/web/$WA1/switch_to_cloud" -d '{}')
[[ "$SWITCH_CODE" == "422" ]] || fail "Expected 422 on empty switch_to_cloud payload, got $SWITCH_CODE"
curl -sf "${AUTH[@]}" -X POST "$PA/whatsapp/web/$WA1/logout" >/dev/null || fail "WA QR logout failed"
curl -sf "${AUTH[@]}" -X DELETE "$PA/inboxes/$WA1" >/dev/null || fail "Delete WA1 failed"
curl -sf "${AUTH[@]}" -X DELETE "$PA/inboxes/$WA2" >/dev/null || fail "Delete WA2 failed"
echo "✔ WA QR logout, switch_to_cloud guard, and inbox cleanup OK"

# SuperAdmin Email OTP Sender + Direct Verified User + Self-Signup OTP & Approval
psql "$P_URL" -c "UPDATE users SET type = 'SuperAdmin', approval_status = 'approved' WHERE lower(email) = '$EMAIL'" >/dev/null
SA_CODE=$(curl -s -c "$SA_JAR" -b "$SA_JAR" -o /dev/null -w '%{http_code}' -X POST \
  -H 'content-type: application/json' \
  -d "{\"email\":\"$EMAIL\",\"password\":\"$PASS\"}" "$BASE/super_admin/sign_in")
[[ "$SA_CODE" == "200" || "$SA_CODE" == "302" ]] || fail "SuperAdmin sign_in failed: $SA_CODE"

curl -sf -b "$SA_JAR" -X POST -H 'content-type: application/json' \
  -d '{"SMTP_ADDRESS":"127.0.0.1","SMTP_PORT":"1025","MAILER_SENDER_EMAIL":"noreply@orbit.local","REQUIRE_SUPERADMIN_APPROVAL":"true"}' \
  "$BASE/super_admin/api/app_config?config=email_otp" >/dev/null || fail "Save email_otp config failed"

curl -sf -b "$SA_JAR" "$BASE/super_admin/api/users" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d.get("meta", {}).get("smtp_configured") is True, d
print("✔ SuperAdmin Email OTP SMTP config saved")'

# Clear SMTP_ADDRESS for local smoke so PULSAR_LOG_MAIL=1 logs the 6-digit OTP to $LOG
curl -sf -b "$SA_JAR" -X POST -H 'content-type: application/json' \
  -d '{"SMTP_ADDRESS":"","REQUIRE_SUPERADMIN_APPROVAL":"true"}' \
  "$BASE/super_admin/api/app_config?config=email_otp" >/dev/null || fail "Clear SMTP_ADDRESS failed"

DIRECT_EMAIL="direct-agent@orbit.local"
DIRECT_JSON=$(curl -sf -b "$SA_JAR" -X POST -H 'content-type: application/json' \
  -d "{\"name\":\"Direct Agent\",\"email\":\"$DIRECT_EMAIL\",\"password\":\"DirectPass123!\",\"type\":\"User\",\"account_id\":1,\"role\":\"agent\",\"verified\":true}" \
  "$BASE/super_admin/api/users")
DIRECT_CODE=$(curl -s -o /dev/null -w '%{http_code}' -H 'content-type: application/json' \
  -d "{\"email\":\"$DIRECT_EMAIL\",\"password\":\"DirectPass123!\"}" "$BASE/auth/sign_in")
[[ "$DIRECT_CODE" == "200" ]] || fail "Expected 200 for directly verified user login, got $DIRECT_CODE (resp: $DIRECT_JSON)"
echo "✔ SuperAdmin direct verified user create & login OK"

SELF_EMAIL="pending-user@orbit.local"
SELF_PASS="PendingPass123!"
SIGNUP_HDR="$(mktemp)"
SIGNUP_RES=$(curl -s -D "$SIGNUP_HDR" -w '\n%{http_code}' -X POST -H 'content-type: application/json' \
  -d "{\"account_name\":\"PendingCo\",\"user_full_name\":\"Pending User\",\"email\":\"$SELF_EMAIL\",\"password\":\"$SELF_PASS\"}" \
  "$BASE/api/v1/accounts")
SIGNUP_CODE=$(echo "$SIGNUP_RES" | tail -n1)
SIGNUP_BODY=$(echo "$SIGNUP_RES" | sed '$d')
[[ "$SIGNUP_CODE" == "200" || "$SIGNUP_CODE" == "201" ]] || fail "Expected 200/201 on self-signup, got $SIGNUP_CODE ($SIGNUP_BODY)"
! grep -qi "^access-token:" "$SIGNUP_HDR" || fail "Self-signup must not issue access-token before OTP/approval"
rm -f "$SIGNUP_HDR"
python3 -c '
import sys, json
d = json.loads(sys.argv[1])
assert d.get("requires_otp") is True, d
assert d.get("approval_status") == "pending", d
' "$SIGNUP_BODY"
NEW_UID="$(psql "$P_URL" -Atc "SELECT id FROM users WHERE lower(email) = '$SELF_EMAIL' LIMIT 1")"
[[ -n "$NEW_UID" ]] || fail "Self-signup user not found in DB"

PRE_OTP_CODE=$(curl -s -o /dev/null -w '%{http_code}' -H 'content-type: application/json' \
  -d "{\"email\":\"$SELF_EMAIL\",\"password\":\"$SELF_PASS\"}" "$BASE/auth/sign_in")
[[ "$PRE_OTP_CODE" == "401" ]] || fail "Expected 401 before OTP verify, got $PRE_OTP_CODE"

OTP_CODE=$(python3 -c '
import sys, re
txt = open(sys.argv[1], errors="ignore").read()
m = re.findall(r"pending-user@orbit\.local.*?(\b\d{6}\b)", txt, flags=re.S)
assert m, "6-digit OTP not found in log"
print(m[-1])
' "$LOG")
curl -sf -X POST -H 'content-type: application/json' \
  -d "{\"email\":\"$SELF_EMAIL\",\"otp_code\":\"$OTP_CODE\"}" "$BASE/auth/verify_otp" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d.get("verified") is True, d
assert d.get("approval_status") == "pending", d'

PENDING_CODE=$(curl -s -o /dev/null -w '%{http_code}' -H 'content-type: application/json' \
  -d "{\"email\":\"$SELF_EMAIL\",\"password\":\"$SELF_PASS\"}" "$BASE/auth/sign_in")
[[ "$PENDING_CODE" == "403" ]] || fail "Expected 403 while pending SuperAdmin approval, got $PENDING_CODE"

curl -sf -b "$SA_JAR" -X POST "$BASE/super_admin/api/users/$NEW_UID/approve" >/dev/null || fail "SuperAdmin approve failed"
APPROVED_CODE=$(curl -s -o /dev/null -w '%{http_code}' -H 'content-type: application/json' \
  -d "{\"email\":\"$SELF_EMAIL\",\"password\":\"$SELF_PASS\"}" "$BASE/auth/sign_in")
[[ "$APPROVED_CODE" == "200" ]] || fail "Expected 200 after SuperAdmin approval, got $APPROVED_CODE"
echo "✔ Self-signup OTP verification & SuperAdmin approval flow OK"

# ClickUp-Style Saturn Templates
curl -sf "$BASE/api/v1/orbit/templates" | python3 -c '
import sys, json
t = json.load(sys.stdin)["templates"]
ids = {x["id"] for x in t}
assert len(t) >= 6, len(t)
assert {"software-sprint", "cs-escalation", "sales-crm"}.issubset(ids), ids
print("✔ Template catalog OK:", sorted(ids))'

curl -sf -b "$JAR" "$BASE/api/workspaces/$WS_SLUG/projects/" | python3 -c '
import sys, json
projs = json.load(sys.stdin)
idents = {p.get("identifier") for p in projs}
assert "SPR" in idents and "CSE" in idents, idents
print("✔ Seeded ClickUp template projects SPR & CSE present")'

APPLY_RES=$(curl -s -w '\n%{http_code}' -b "$JAR" -X POST -H 'content-type: application/json' \
  -d "{\"template_id\":\"sales-crm\",\"workspace_slug\":\"$WS_SLUG\"}" "$BASE/api/v1/orbit/templates/apply")
APPLY_CODE=$(echo "$APPLY_RES" | tail -n1)
APPLY_BODY=$(echo "$APPLY_RES" | sed '$d')
[[ "$APPLY_CODE" == "200" || "$APPLY_CODE" == "201" ]] || fail "Expected 200/201 applying template, got $APPLY_CODE ($APPLY_BODY)"
python3 -c '
import sys, json
d = json.loads(sys.argv[1])
assert d["url"].startswith(f"/apps/saturn/{sys.argv[2]}/projects/"), d
print("✔ Applied ClickUp template sales-crm ->", d["url"])' "$APPLY_BODY" "$WS_SLUG"

# Orbit Multi-User Access Control, Mercury Isolation, Saturn/Venus Role Hardening & Cross-App Impersonation
SESSION_BAR_JS=$(curl -sf "$BASE/api/v1/orbit/session-bar.js")
grep -q "orbit-impersonation-bar" <<<"$SESSION_BAR_JS" || fail "GET /api/v1/orbit/session-bar.js missing banner script"
grep -q "orbit-master-link" <<<"$SESSION_BAR_JS" || fail "GET /api/v1/orbit/session-bar.js missing orbit-master-link"
grep -q "logo_thumbnail.svg" <<<"$SESSION_BAR_JS" || fail "GET /api/v1/orbit/session-bar.js missing logo_thumbnail.svg"
if grep -q "Orbit Tools" <<<"$SESSION_BAR_JS"; then fail "GET /api/v1/orbit/session-bar.js should use logo, not text Orbit Tools"; fi
curl -sf -b "$JAR" "$BASE/api/v1/orbit/auth/me" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["is_superadmin"] is True and d["apps"] == {"pulsar": True, "saturn": True, "mercury": True, "venus": True}, d
print("✔ SuperAdmin /auth/me OK")'

# SuperAdmin creates User A (Mercury ONLY)
UA_EMAIL="usera@orbit.local"
UA_PASS="UserAPass123!"
UA_RESP=$(curl -sf -b "$JAR" -X POST -H 'content-type: application/json' \
  -d "{\"name\":\"User A Mail\",\"email\":\"$UA_EMAIL\",\"password\":\"$UA_PASS\",\"is_superadmin\":false,\"apps\":{\"pulsar\":false,\"saturn\":false,\"mercury\":true,\"venus\":false}}" \
  "$BASE/api/v1/orbit/admin/users") || fail "Create User A failed"
UA_ID=$(python3 -c 'import sys,json;print(json.loads(sys.argv[1])["id"])' "$UA_RESP")

# Seed a dummy SuperAdmin mailbox row to test Mercury per-user isolation & cross-user IDOR block
ADMIN_MID=$(psql "$P_URL" -qAtc "INSERT INTO orbit_mercury_accounts (owner_email, email, display_name, jmap_username, encrypted_password, is_default) VALUES ('$EMAIL', 'secret-admin@orbit.local', 'Admin Mail', 'secret-admin@orbit.local', 'v1:dummy', true) RETURNING id;" | head -n 1 | tr -d '[:space:]')
[[ "$ADMIN_MID" =~ ^[0-9]+$ ]] || fail "Failed to capture ADMIN_MID, got: '$ADMIN_MID'"

# User A logs in via Pulsar and exchanges for browser cookie
UA_HDR="$(mktemp)"
UA_JAR="$(mktemp)"
curl -sf -D "$UA_HDR" -o /dev/null -H 'content-type: application/json' \
  -d "{\"email\":\"$UA_EMAIL\",\"password\":\"$UA_PASS\"}" "$BASE/auth/sign_in" || fail "User A Pulsar sign_in failed"
ua_hdr() { grep -i "^$1:" "$UA_HDR" | cut -d' ' -f2 | tr -d '\r'; }
UA_AUTH=(-H "access-token: $(ua_hdr access-token)" -H "client: $(ua_hdr client)" -H "uid: $(ua_hdr uid)" -H 'content-type: application/json')
curl -sf "${UA_AUTH[@]}" -c "$UA_JAR" -X POST "$BASE/api/v1/orbit/auth/sync_saturn" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["synced"] is True and d["is_superadmin"] is False and d["default_path"] == "/apps/mercury/", d
print("✔ User A sync_saturn default_path=/apps/mercury/")'

# User A can access /master/ and /apps/mercury/ (isolated empty vault), blocked from /apps/saturn/, /tools/veyra/, /tools/polaris/
UA_MASTER=$(curl -sf -b "$UA_JAR" "$BASE/master/")
[[ "$UA_MASTER" == *"apps-plate"* ]] || fail "User A GET /master/ failed"
[[ "$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' "$BASE/apps/mercury/")" == "200" ]] || fail "User A expected 200 on /apps/mercury/"
curl -sf -b "$UA_JAR" "$BASE/api/v1/mercury/accounts" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["accounts"] == [], f"Mercury isolation leaked admin accounts to User A: {d}"
print("✔ User A Mercury vault isolated (admin mailboxes hidden)")'
DEL_CODE=$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' -X DELETE "$BASE/api/v1/mercury/accounts/$ADMIN_MID")
[[ "$DEL_CODE" == "404" ]] || fail "Expected 404 on User A deleting admin Mercury account (id=$ADMIN_MID), got $DEL_CODE"

# User A receives 403 Forbidden on Saturn, Venus, Pulsar, SuperAdmin, God Mode, and Orbit Admin/DB APIs
for fp in "saturn/" "venus/" "pulsar/" "god-mode/" "pulsar/super_admin"; do
  FCODE=$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' "$BASE/$fp")
  [[ "$FCODE" == "403" ]] || fail "Expected 403 for User A on /$fp, got $FCODE"
done
UA_403_HTML=$(curl -s -b "$UA_JAR" "$BASE/apps/saturn/")
[[ "$UA_403_HTML" == *"403 Forbidden"* ]] || fail "Expected 403 Forbidden HTML page on /apps/saturn/ for User A"
[[ "$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' "$BASE/tools/veyra/")" == "403" ]] || fail "User A expected 403 on /tools/veyra/"
[[ "$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' "$BASE/tools/polaris/")" == "403" ]] || fail "User A expected 403 on /tools/polaris/"
[[ "$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' -X POST "$BASE/api/v1/orbit/auth/exchange_venus")" == "403" ]] || fail "Expected 403 on User A exchange_venus"
[[ "$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' -X POST "$BASE/api/v1/orbit/auth/exchange_saturn")" == "403" ]] || fail "Expected 403 on User A exchange_saturn"
[[ "$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' "$BASE/api/v1/orbit/admin/users")" == "403" ]] || fail "Expected 403 on User A /admin/users"
[[ "$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' "$BASE/api/v1/orbit/admin/login-logs")" == "403" ]] || fail "Expected 403 on User A /admin/login-logs"
[[ "$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' "$BASE/api/v1/orbit/databases")" == "403" ]] || fail "Expected 403 on User A /databases"
echo "✔ User A app-level 403 Forbidden gates enforced on SPAs and APIs"

# SuperAdmin creates User B (Pulsar new isolated account + Venus view-only)
UB_EMAIL="userb@orbit.local"
UB_PASS="UserBPass123!"
curl -sf -b "$JAR" -X POST -H 'content-type: application/json' \
  -d "{\"name\":\"User B Support\",\"email\":\"$UB_EMAIL\",\"password\":\"$UB_PASS\",\"is_superadmin\":false,\"apps\":{\"pulsar\":true,\"saturn\":false,\"mercury\":false,\"venus\":true},\"venus_role\":\"view-only\",\"pulsar_mode\":\"new_account\",\"pulsar_account_name\":\"User B Desk\"}" \
  "$BASE/api/v1/orbit/admin/users" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert len(d["pulsar_accounts"]) == 1 and d["pulsar_accounts"][0]["name"] == "User B Desk" and d["pulsar_accounts"][0]["id"] != 1, d
assert d["venus_role"] == "view-only" and d["saturn_workspaces"] == [], d
print("✔ User B isolated Pulsar tenant & view-only Venus created")'

UB_HDR="$(mktemp)"
UB_JAR="$(mktemp)"
curl -sf -D "$UB_HDR" -o /dev/null -H 'content-type: application/json' \
  -d "{\"email\":\"$UB_EMAIL\",\"password\":\"$UB_PASS\"}" "$BASE/auth/sign_in" || fail "User B sign_in failed"
ub_hdr() { grep -i "^$1:" "$UB_HDR" | cut -d' ' -f2 | tr -d '\r'; }
UB_AUTH=(-H "access-token: $(ub_hdr access-token)" -H "client: $(ub_hdr client)" -H "uid: $(ub_hdr uid)" -H 'content-type: application/json')
curl -sf "${UB_AUTH[@]}" -c "$UB_JAR" -X POST "$BASE/api/v1/orbit/auth/sync_saturn" >/dev/null
curl -sf -b "$UB_JAR" -X POST "$BASE/api/v1/orbit/auth/exchange_venus" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["user"]["role"] == "view-only" and d["user"]["isAdmin"] is False, d
print("✔ User B Venus SSO role=view-only (no auto-admin escalation)")'
[[ "$(curl -s -b "$UB_JAR" -o /dev/null -w '%{http_code}' "$BASE/apps/pulsar/")" == "200" ]] || fail "User B expected 200 on /apps/pulsar/"
[[ "$(curl -s -b "$UB_JAR" -o /dev/null -w '%{http_code}' "$BASE/apps/mercury/")" == "403" ]] || fail "User B expected 403 on /apps/mercury/"
[[ "$(curl -s -b "$UB_JAR" -o /dev/null -w '%{http_code}' "$BASE/apps/saturn/")" == "403" ]] || fail "User B expected 403 on /apps/saturn/"

# SuperAdmin impersonates User A and restores SuperAdmin session cleanly
IMP_JAR="$(mktemp)"
curl -sf -b "$JAR" -c "$IMP_JAR" -X POST "$BASE/api/v1/orbit/admin/users/$UA_ID/impersonate" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["impersonating"] is True and d["target"]["email"] == "usera@orbit.local" and d["redirect"] == "/apps/mercury/", d
print("✔ SuperAdmin impersonated User A")'
curl -sf -b "$IMP_JAR" "$BASE/api/v1/orbit/auth/me" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["email"] == "usera@orbit.local" and d["is_superadmin"] is False and d["impersonation"]["active"] is True, d'
[[ "$(curl -s -b "$IMP_JAR" -o /dev/null -w '%{http_code}' "$BASE/api/v1/orbit/admin/users")" == "403" ]] || fail "Impersonated session must be blocked from admin APIs (403)"
[[ "$(curl -s -b "$IMP_JAR" -o /dev/null -w '%{http_code}' "$BASE/api/v1/orbit/admin/login-logs")" == "403" ]] || fail "Impersonated session must be blocked from /admin/login-logs (403)"
[[ "$(curl -s -b "$IMP_JAR" -o /dev/null -w '%{http_code}' "$BASE/apps/mercury/")" == "200" ]] || fail "Impersonated User A expected 200 on /apps/mercury/"
[[ "$(curl -s -b "$IMP_JAR" -o /dev/null -w '%{http_code}' "$BASE/apps/saturn/")" == "403" ]] || fail "Impersonated User A expected 403 on /apps/saturn/"
[[ "$(curl -s -b "$IMP_JAR" -o /dev/null -w '%{http_code}' "$BASE/tools/veyra/")" == "403" ]] || fail "Impersonated User A expected 403 on /tools/veyra/"
[[ "$(curl -s -b "$IMP_JAR" -o /dev/null -w '%{http_code}' "$BASE/tools/polaris/")" == "403" ]] || fail "Impersonated User A expected 403 on /tools/polaris/"

curl -sf -b "$IMP_JAR" -c "$IMP_JAR" -X POST "$BASE/api/v1/orbit/auth/stop_impersonate" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["stopped"] is True and d["redirect"] == "/master/#access", d'
[[ "$(curl -s -b "$IMP_JAR" -o /dev/null -w '%{http_code}' "$BASE/api/v1/orbit/admin/users")" == "200" ]] || fail "Restored SuperAdmin session expected 200 on /admin/users"
echo "✔ Cross-app impersonation & SuperAdmin restoration verified"

BAD_LOGIN_CODE=$(curl -s -o /dev/null -w '%{http_code}' -H 'content-type: application/json' \
  -d "{\"email\":\"$EMAIL\",\"password\":\"WrongPassword!\"}" "$BASE/auth/sign_in")
[[ "$BAD_LOGIN_CODE" == "401" ]] || fail "Expected 401 for bad password smoke check, got $BAD_LOGIN_CODE"

LOGS_OK=0
for _ in $(seq 1 20); do
  LOGS_JSON=$(curl -sf -b "$JAR" "$BASE/api/v1/orbit/admin/login-logs?limit=100") || LOGS_JSON=""
  if [[ -n "$LOGS_JSON" ]] && python3 -c '
import sys, json
d = json.loads(sys.argv[1])
logs = d.get("logs") or []
events = {row.get("event") for row in logs}
s = d.get("summary") or {}
ok = (
    {"login_success", "login_failed", "impersonate", "sign_out"}.issubset(events)
    and any(row.get("event") == "login_success" and row.get("email") == sys.argv[2] for row in logs)
    and isinstance(s.get("total_24h"), int) and s["total_24h"] >= 1
    and isinstance(s.get("failed_24h"), int) and s["failed_24h"] >= 1
    and isinstance(s.get("veyra_configured"), bool)
)
sys.exit(0 if ok else 1)
' "$LOGS_JSON" "$EMAIL" 2>/dev/null; then
    LOGS_OK=1
    break
  fi
  sleep 0.2
done
[[ "$LOGS_OK" == 1 ]] || fail "Orbit login logs missing expected events (success/failed/impersonate/sign_out)"
[[ "$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' -X DELETE "$BASE/api/v1/orbit/admin/login-logs")" == "403" ]] || fail "Expected 403 on User A DELETE /admin/login-logs"
curl -sf -b "$JAR" -X DELETE "$BASE/api/v1/orbit/admin/login-logs" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d.get("cleared") is True and d.get("deleted", 0) >= 1, d'
curl -sf -b "$JAR" "$BASE/api/v1/orbit/admin/login-logs" | python3 -c '
import sys, json
d = json.load(sys.stdin)
s = d.get("summary") or {}
assert d.get("logs") == [], d
assert s.get("retention_days") == 7 and s.get("max_size_bytes") == 10485760, s'
echo "✔ Orbit Login Logs API recorded events, cleared cleanly & verified 10MB/7d policy"

# Verify centralized user avatar upload/sync across /master/#access -> Pulsar & Saturn
[[ "$(curl -s -o /dev/null -w '%{http_code}' -X POST "$BASE/api/v1/orbit/admin/users/1/avatar")" == "401" ]] || fail "Expected 401 on unauthenticated POST /admin/users/1/avatar"
[[ "$(curl -s -b "$UA_JAR" -o /dev/null -w '%{http_code}' -F "avatar=@${PNG_TMP};type=image/png;filename=avatar.png" "$BASE/api/v1/orbit/admin/users/1/avatar")" == "403" ]] || fail "Expected 403 on User A POST /admin/users/1/avatar"
AV_URL=$(curl -sf -b "$JAR" -F "avatar=@${PNG_TMP};type=image/png;filename=avatar.png" "$BASE/api/v1/orbit/admin/users/1/avatar" | python3 -c '
import sys, json
d = json.load(sys.stdin)
u = d.get("avatar_url") or ""
assert u.startswith("/rails/active_storage/blobs/redirect/"), d
print(u)')
AV_CT=$(curl -sf -L -b "$JAR" -o /dev/null -w '%{http_code}:%{content_type}' "$BASE$AV_URL")
[[ "$AV_CT" == "200:image/png"* ]] || fail "Expected 200 image/png on $AV_URL, got $AV_CT"
curl -sf -b "$JAR" "$BASE/api/v1/orbit/auth/me" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d.get("avatar_url") == sys.argv[1], d' "$AV_URL"
curl -sf "${AUTH[@]}" "$BASE/api/v1/profile" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d.get("avatar_url") == sys.argv[1], d' "$AV_URL"
curl -sf "${AUTH[@]}" "$PA/agents" | python3 -c '
import sys, json
agents = json.load(sys.stdin)
assert any(a["id"] == 1 and a.get("thumbnail") == sys.argv[1] and a.get("avatar_url") == sys.argv[1] for a in agents), agents' "$AV_URL"
curl -sf -b "$JAR" "$BASE/api/users/me/" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d.get("avatar_url") == sys.argv[1], d' "$AV_URL"
curl -sf -b "$JAR" -X DELETE "$BASE/api/v1/orbit/admin/users/1/avatar" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d.get("avatar_url") == "", d'
echo "✔ Centralized user avatar upload/delete & Pulsar/Saturn sync verified"

psql "$P_URL" -c "DELETE FROM orbit_mercury_accounts WHERE id = $ADMIN_MID;" >/dev/null
curl -sf -b "$JAR" -X DELETE "$BASE/api/v1/orbit/admin/users/$UA_ID" >/dev/null || fail "Cleanup delete User A failed"

# Verify Klyro health, CRUD, short-domain host redirect, inspect card & QR SVG
curl -sf "$BASE/tools/klyro/health" | grep -q '"service":"klyro"' || fail "GET /tools/klyro/health failed"
KLYRO_LINK_ID=$(curl -sf -b "$JAR" -X POST "$BASE/tools/klyro/api/v1/links" \
  -H "Content-Type: application/json" \
  -d '{"url":"https://circleit.dev/smoke","key":"smoke","utm_source":"smoke"}' | python3 -c 'import sys,json; d=json.load(sys.stdin); assert d["short_link"]=="https://go.circleit.dev/smoke", d; print(d["id"])')
KLYRO_REDIR=$(curl -s -o /dev/null -w '%{http_code} %{redirect_url}' -H "Host: go.circleit.dev" "$BASE/smoke")
[[ "$KLYRO_REDIR" == "302 https://circleit.dev/smoke?utm_source=smoke" ]] || fail "Expected 302 with UTM from go.circleit.dev/smoke, got: $KLYRO_REDIR"
curl -sf -H "Host: go.circleit.dev" "$BASE/smoke+" | grep -q "https://circleit.dev/smoke" || fail "Klyro + inspect page failed"
curl -sf -b "$JAR" "$BASE/tools/klyro/api/v1/qr?url=https%3A%2F%2Fgo.circleit.dev%2Fsmoke" | grep -q "<svg" || fail "Klyro QR SVG failed"
curl -sf -b "$JAR" -X DELETE "$BASE/tools/klyro/api/v1/links/$KLYRO_LINK_ID" >/dev/null || fail "Cleanup Klyro link failed"
echo "✔ Klyro URL shortener, go.circleit.dev host redirect, inspect+, QR SVG & delete verified"

# Verify /api/v1/orbit/auth/sign_out revokes /master/, /saturn/, /mercury/ and APIs
curl -sf -b "$JAR" -c "$JAR" -X POST "$BASE/api/v1/orbit/auth/sign_out" >/dev/null || fail "Orbit sign_out failed"
for p in "master/" "saturn/" "mercury/"; do
  AFTER_CODE=$(curl -s -b "$JAR" -o /dev/null -w '%{http_code}' "$BASE/$p")
  [[ "$AFTER_CODE" == "303" || "$AFTER_CODE" == "302" ]] || fail "Expected redirect on GET /$p after sign_out, got: $AFTER_CODE"
done
for api_p in "/api/v1/orbit/databases" "/api/v1/orbit/admin/login-logs" "/api/v1/mercury/accounts" "/api/v1/mercury/status"; do
  AFTER_API=$(curl -s -b "$JAR" -o /dev/null -w '%{http_code}' "$BASE$api_p")
  [[ "$AFTER_API" == "401" ]] || fail "Expected 401 on GET $api_p after sign_out, got: $AFTER_API"
done
echo "✔ Orbit sign_out revoked /master/, /saturn/, /mercury/ & APIs cleanly"

rm -f "$SSO_JAR" "$EX_HDR" "$PNG_TMP" "$UA_HDR" "$UA_JAR" "$UB_HDR" "$UB_JAR" "$IMP_JAR"
rm -rf "$ROOT/storage/pulsar_smoke" "$ROOT/storage/saturn_smoke"
echo "ORBIT SMOKE OK"
