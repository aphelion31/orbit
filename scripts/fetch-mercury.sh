#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MAILCRAFT_VERSION="${MAILCRAFT_VERSION:-0.44.0}"
MAILCRAFT_SHA256="55707dccbffd420a1ebbf7ded7da957ae2c5d0a29da0ca95ed1598b6024a1733"
OUT_DIR="${1:-$ROOT/web/mercury}"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

ZIP_PATH="$TMP_DIR/mailcraft-web-${MAILCRAFT_VERSION}.zip"
if [[ -n "${MAILCRAFT_ZIP:-}" && -f "$MAILCRAFT_ZIP" ]]; then
  cp "$MAILCRAFT_ZIP" "$ZIP_PATH"
else
  URL="https://github.com/ZIDAN44/mailcraft/releases/download/v${MAILCRAFT_VERSION}/mailcraft-web-${MAILCRAFT_VERSION}.zip"
  echo "Downloading $URL ..."
  curl -fsSL "$URL" -o "$ZIP_PATH"
fi

if command -v sha256sum >/dev/null 2>&1; then
  ACTUAL_SHA256="$(sha256sum "$ZIP_PATH" | awk '{print $1}')"
else
  ACTUAL_SHA256="$(shasum -a 256 "$ZIP_PATH" | awk '{print $1}')"
fi

if [[ "$MAILCRAFT_VERSION" == "0.44.0" && "$ACTUAL_SHA256" != "$MAILCRAFT_SHA256" ]]; then
  echo "SHA256 mismatch for mailcraft-web-${MAILCRAFT_VERSION}.zip: got $ACTUAL_SHA256, expected $MAILCRAFT_SHA256" >&2
  exit 1
fi

unzip -q "$ZIP_PATH" -d "$TMP_DIR/unzipped"
SRC_DIR="$TMP_DIR/unzipped/mailcraft-web-${MAILCRAFT_VERSION}"
if [[ ! -d "$SRC_DIR" ]]; then
  echo "Unexpected archive layout in mailcraft-web-${MAILCRAFT_VERSION}.zip" >&2
  exit 1
fi

rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR"
cp -a "$SRC_DIR"/. "$OUT_DIR"/

export MERCURY_INDEX="$OUT_DIR/index.html"
if command -v python3 >/dev/null 2>&1; then
  python3 - <<'PY'
import os
from pathlib import Path

p = Path(os.environ["MERCURY_INDEX"])
html = p.read_text(encoding="utf-8")
html = html.replace("<title>MailCraft</title>", "<title>Orbit · Mercury Mail</title>")
html = html.replace("Loading MailCraft&hellip;", "Loading Orbit Mercury&hellip;")

hub_snippet = """<a id="orbit-master-link" href="/master/" title="Orbit Hub · Switch App (Pulsar · Saturn · Mercury)" aria-label="Orbit Hub" style="position:fixed;right:12px;bottom:12px;z-index:99999;width:38px;height:38px;border-radius:9999px;display:inline-flex;align-items:center;justify-content:center;background:rgba(15,23,42,0.90);border:1px solid rgba(255,255,255,0.20);box-shadow:0 8px 22px rgba(46,155,120,0.32);backdrop-filter:blur(6px);transition:transform .14s ease,box-shadow .14s ease;text-decoration:none;"><img src="/pulsar/brand-assets/logo_thumbnail.svg" alt="Orbit Hub" style="display:block;width:24px;height:24px;border-radius:6px;"/></a><script>(function(){var el=document.getElementById("orbit-master-link");if(!el)return;el.addEventListener("mouseenter",function(){el.style.transform="translateY(-1px) scale(1.05)";});el.addEventListener("mouseleave",function(){el.style.transform="";});function tint(hx){if(typeof hx!=="string"||!/^#[0-9a-fA-F]{6}$/.test(hx))return;var r=parseInt(hx.slice(1,3),16),g=parseInt(hx.slice(3,5),16),b=parseInt(hx.slice(5,7),16);el.style.boxShadow="0 8px 22px rgba("+r+","+g+","+b+",0.34)";}try{var raw=localStorage.getItem("orbit.theme.v1")||localStorage.getItem("orbit_theme_v1");if(raw){var cfg=JSON.parse(raw);tint(cfg&&cfg.primary);}}catch(e){}fetch("/api/v1/orbit/theme",{cache:"no-store"}).then(function(r){return r.ok?r.json():null;}).then(function(cfg){if(cfg&&cfg.primary)tint(cfg.primary);}).catch(function(){});})();</script>"""

if "orbit-master-link" not in html:
    if "</body>" not in html:
        raise SystemExit("Missing </body> in Mercury index.html")
    html = html.replace("</body>", f"  {hub_snippet}\n</body>", 1)

p.write_text(html, encoding="utf-8")
PY
else
  # Busybox/Alpine POSIX fallback when python3 is absent (Dockerfile builder stage)
  awk '
  BEGIN {
    hub = "<a id=\"orbit-master-link\" href=\"/master/\" title=\"Orbit Hub · Switch App (Pulsar · Saturn · Mercury)\" aria-label=\"Orbit Hub\" style=\"position:fixed;right:12px;bottom:12px;z-index:99999;width:38px;height:38px;border-radius:9999px;display:inline-flex;align-items:center;justify-content:center;background:rgba(15,23,42,0.90);border:1px solid rgba(255,255,255,0.20);box-shadow:0 8px 22px rgba(46,155,120,0.32);backdrop-filter:blur(6px);transition:transform .14s ease,box-shadow .14s ease;text-decoration:none;\"><img src=\"/pulsar/brand-assets/logo_thumbnail.svg\" alt=\"Orbit Hub\" style=\"display:block;width:24px;height:24px;border-radius:6px;\"/></a><script>(function(){var el=document.getElementById(\"orbit-master-link\");if(!el)return;el.addEventListener(\"mouseenter\",function(){el.style.transform=\"translateY(-1px) scale(1.05)\";});el.addEventListener(\"mouseleave\",function(){el.style.transform=\"\";});function tint(hx){if(typeof hx!==\"string\"||!/^#[0-9a-fA-F]{6}$/.test(hx))return;var r=parseInt(hx.slice(1,3),16),g=parseInt(hx.slice(3,5),16),b=parseInt(hx.slice(5,7),16);el.style.boxShadow=\"0 8px 22px rgba(\"+r+\",\"+g+\",\"+b+\",0.34)\";}try{var raw=localStorage.getItem(\"orbit.theme.v1\")||localStorage.getItem(\"orbit_theme_v1\");if(raw){var cfg=JSON.parse(raw);tint(cfg&&cfg.primary);}}catch(e){}fetch(\"/api/v1/orbit/theme\",{cache:\"no-store\"}).then(function(r){return r.ok?r.json():null;}).then(function(cfg){if(cfg&&cfg.primary)tint(cfg.primary);}).catch(function(){});})();</script>"
  }
  {
    gsub("<title>MailCraft</title>", "<title>Orbit · Mercury Mail</title>")
    gsub("Loading MailCraft&hellip;", "Loading Orbit Mercury&hellip;")
    if (index($0, "</body>") && !done) {
      sub("</body>", "  " hub "\n</body>")
      done = 1
    }
    print
  }' "$MERCURY_INDEX" > "$MERCURY_INDEX.tmp"
  mv "$MERCURY_INDEX.tmp" "$MERCURY_INDEX"
fi

echo "✔ Mercury v${MAILCRAFT_VERSION} ready at $OUT_DIR"
