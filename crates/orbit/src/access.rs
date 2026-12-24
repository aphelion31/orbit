use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequest, Multipart, Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    response::{Html, IntoResponse, Response},
    routing::{get, patch, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{auth_bridge, bridge::OrbitState};

pub const ORBIT_IMPERSONATOR_COOKIE: &str = "orbit_impersonator";
const IMPERSONATION_TTL_SECS: i64 = 4 * 3600;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppGrants {
    pub pulsar: bool,
    pub saturn: bool,
    pub mercury: bool,
    pub venus: bool,
}

/// Per-tool grants for `/tools/*`. SuperAdmins always get every tool.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ToolGrants {
    pub veyra: bool,
    pub polaris: bool,
    pub relay: bool,
    pub klyro: bool,
    pub strata: bool,
    pub zenith: bool,
}

impl ToolGrants {
    pub const ALL: Self = Self {
        veyra: true,
        polaris: true,
        relay: true,
        klyro: true,
        strata: true,
        zenith: true,
    };

    pub fn any(&self) -> bool {
        self.veyra || self.polaris || self.relay || self.klyro || self.strata || self.zenith
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct AppAccess {
    pub pulsar: bool,
    pub saturn: bool,
    pub mercury: bool,
    pub venus: bool,
    pub venus_role: String,
    pub is_superadmin: bool,
    pub tools: ToolGrants,
}

impl AppAccess {
    pub fn grants(&self) -> AppGrants {
        AppGrants {
            pulsar: self.pulsar,
            saturn: self.saturn,
            mercury: self.mercury,
            venus: self.venus,
        }
    }

    pub fn default_path(&self) -> &'static str {
        if self.pulsar {
            "/apps/pulsar/"
        } else if self.saturn {
            "/apps/saturn/"
        } else if self.mercury {
            "/apps/mercury/"
        } else if self.venus {
            "/apps/venus/"
        } else {
            "/master/"
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImpersonationClaims {
    pub admin_email: String,
    pub target_email: String,
    pub exp: i64,
}

pub fn routes() -> Router<OrbitState> {
    Router::new()
        .route("/session-bar.js", get(session_bar_js))
        .route("/inkfolk.min.js", get(inkfolk_js))
        .route("/tools/veyra-mark.svg", get(tool_veyra_mark))
        .route("/tools/polaris-mark.svg", get(tool_polaris_mark))
        .route("/tools/relay-mark.svg", get(tool_relay_mark))
        .route("/tools/klyro-mark.svg", get(tool_klyro_mark))
        .route("/tools/strata-mark.svg", get(tool_strata_mark))
        .route("/tools/zenith-mark.svg", get(tool_zenith_mark))
        .route("/admin/meta", get(admin_meta))
        .route("/admin/users", get(list_users).post(create_user))
        .route("/admin/users/{id}", patch(update_user).delete(delete_user))
        .route(
            "/admin/users/{id}/avatar",
            post(upload_user_avatar)
                .delete(delete_user_avatar)
                .layer(DefaultBodyLimit::max(6 * 1024 * 1024)),
        )
        .route("/admin/users/{id}/impersonate", post(impersonate_user))
}

pub async fn ensure_schema(pulsar_db: &PgPool) -> anyhow::Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS orbit_user_app_access (
            user_id BIGINT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
            can_pulsar BOOLEAN NOT NULL DEFAULT FALSE,
            can_saturn BOOLEAN NOT NULL DEFAULT FALSE,
            can_mercury BOOLEAN NOT NULL DEFAULT FALSE,
            can_venus BOOLEAN NOT NULL DEFAULT FALSE,
            venus_role TEXT NOT NULL DEFAULT 'user',
            updated_by TEXT NOT NULL DEFAULT '',
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .execute(pulsar_db)
    .await?;

    // Additive: tool grants arrived after the table, so older databases gain the columns here.
    sqlx::query(
        "ALTER TABLE orbit_user_app_access
            ADD COLUMN IF NOT EXISTS can_veyra BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN IF NOT EXISTS can_polaris BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN IF NOT EXISTS can_relay BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN IF NOT EXISTS can_klyro BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN IF NOT EXISTS can_strata BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN IF NOT EXISTS can_zenith BOOLEAN NOT NULL DEFAULT FALSE",
    )
    .execute(pulsar_db)
    .await?;

    sqlx::query(
        "INSERT INTO orbit_user_app_access (user_id, can_pulsar, can_saturn, can_mercury, can_venus, venus_role, updated_by)
         SELECT id, TRUE, TRUE, TRUE, TRUE, 'admin', 'system'
         FROM users
         WHERE \"type\" = 'SuperAdmin'
         ON CONFLICT (user_id) DO NOTHING",
    )
    .execute(pulsar_db)
    .await?;

    Ok(())
}

pub fn clamp_venus_role(raw: &str, is_superadmin: bool) -> &'static str {
    if is_superadmin {
        return venus::auth::ROLE_ADMIN;
    }
    match raw.trim() {
        venus::auth::ROLE_VIEW_ONLY => venus::auth::ROLE_VIEW_ONLY,
        _ => venus::auth::ROLE_USER,
    }
}

fn no_access() -> AppAccess {
    AppAccess {
        pulsar: false,
        saturn: false,
        mercury: false,
        venus: false,
        venus_role: venus::auth::ROLE_USER.to_string(),
        is_superadmin: false,
        tools: ToolGrants::default(),
    }
}

pub async fn resolve_access(st: &OrbitState, email: &str) -> AppAccess {
    let norm = email.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return no_access();
    }

    type Row = (
        Option<String>,
        Option<bool>,
        Option<bool>,
        Option<bool>,
        Option<bool>,
        Option<String>,
        bool,
        Option<bool>,
        Option<bool>,
        Option<bool>,
        Option<bool>,
        Option<bool>,
        Option<bool>,
    );

    let row: Option<Row> = sqlx::query_as(
        "SELECT u.\"type\",
                a.can_pulsar,
                a.can_saturn,
                a.can_mercury,
                a.can_venus,
                a.venus_role,
                EXISTS(SELECT 1 FROM account_users au WHERE au.user_id = u.id) AS has_au,
                a.can_veyra,
                a.can_polaris,
                a.can_relay,
                a.can_klyro,
                a.can_strata,
                a.can_zenith
         FROM users u
         LEFT JOIN orbit_user_app_access a ON a.user_id = u.id
         WHERE lower(u.email) = $1 AND u.provider = 'email'
         ORDER BY u.id ASC
         LIMIT 1",
    )
    .bind(&norm)
    .fetch_optional(&st.pulsar.db)
    .await
    .ok()
    .flatten();

    let Some((user_type, p, s, m, v, vr, has_au, tv, tp, tr, tk, tst, tz)) = row else {
        return no_access();
    };

    if user_type.as_deref() == Some("SuperAdmin") {
        return AppAccess {
            pulsar: true,
            saturn: true,
            mercury: true,
            venus: true,
            venus_role: venus::auth::ROLE_ADMIN.to_string(),
            is_superadmin: true,
            tools: ToolGrants::ALL,
        };
    }

    let tools = ToolGrants {
        veyra: tv.unwrap_or(false),
        polaris: tp.unwrap_or(false),
        relay: tr.unwrap_or(false),
        klyro: tk.unwrap_or(false),
        strata: tst.unwrap_or(false),
        zenith: tz.unwrap_or(false),
    };

    if let (Some(cp), Some(cs), Some(cm), Some(cv)) = (p, s, m, v) {
        return AppAccess {
            pulsar: cp,
            saturn: cs,
            mercury: cm,
            venus: cv,
            venus_role: clamp_venus_role(vr.as_deref().unwrap_or(venus::auth::ROLE_USER), false).to_string(),
            is_superadmin: false,
            tools,
        };
    }

    // Legacy user without explicit Orbit ACL row: allow only Pulsar if already linked to a Pulsar account.
    AppAccess {
        pulsar: has_au,
        ..no_access()
    }
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let digest = Sha256::digest(key);
        key_block[..32].copy_from_slice(&digest);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_decode(raw: &str) -> Option<Vec<u8>> {
    let bytes = raw.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let hex_val = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_val(pair[0])?;
        let lo = hex_val(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn sign_impersonation_token(secret: &str, claims: &ImpersonationClaims) -> anyhow::Result<String> {
    let json_bytes = serde_json::to_vec(claims)?;
    let payload_hex = hex_encode(&json_bytes);
    let mac = hmac_sha256(secret.as_bytes(), payload_hex.as_bytes());
    Ok(format!("{payload_hex}.{}", hex_encode(&mac)))
}

pub fn verify_impersonation_token(secret: &str, token: &str) -> Option<ImpersonationClaims> {
    let (payload_hex, sig_hex) = token.trim().split_once('.')?;
    let sig_bytes = hex_decode(sig_hex)?;
    let expected = hmac_sha256(secret.as_bytes(), payload_hex.as_bytes());
    if !ct_eq(&sig_bytes, &expected) {
        return None;
    }
    let payload_bytes = hex_decode(payload_hex)?;
    let claims: ImpersonationClaims = serde_json::from_slice(&payload_bytes).ok()?;
    if claims.exp < chrono::Utc::now().timestamp() {
        return None;
    }
    if claims.admin_email.trim().is_empty() || claims.target_email.trim().is_empty() {
        return None;
    }
    Some(claims)
}

pub fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let mut kv = part.trim().splitn(2, '=');
        if kv.next()?.trim() == name {
            return kv.next().map(|v| v.trim().to_string());
        }
    }
    None
}

pub fn verify_impersonator_cookie(headers: &HeaderMap, secret: &str) -> Option<ImpersonationClaims> {
    let tok = extract_cookie(headers, ORBIT_IMPERSONATOR_COOKIE)?;
    verify_impersonation_token(secret, &tok)
}

pub fn set_impersonator_cookie(st: &OrbitState, claims: &ImpersonationClaims) -> Option<HeaderValue> {
    let tok = sign_impersonation_token(&st.saturn.cfg.secret_key, claims).ok()?;
    let secure = if st.saturn.cfg.cookie_secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{ORBIT_IMPERSONATOR_COOKIE}={tok}; HttpOnly; SameSite=Lax; Path=/; Max-Age={IMPERSONATION_TTL_SECS}{secure}"
    ))
    .ok()
}

pub fn clear_impersonator_cookie(st: &OrbitState) -> Option<HeaderValue> {
    let secure = if st.saturn.cfg.cookie_secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{ORBIT_IMPERSONATOR_COOKIE}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0{secure}"
    ))
    .ok()
}

pub fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn forbidden_page(app_name: &str, email: &str) -> Response {
    let safe_app = html_escape(app_name);
    let safe_email = html_escape(email);
    let body = format!(
        r#"<!doctype html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>403 Forbidden · {safe_app} · Orbit</title>
  <link rel="icon" type="image/svg+xml" href="/apps/pulsar/brand-assets/logo_thumbnail.svg" />
  <style>
    :root {{ color-scheme: light dark; --bg: #F6F5F0; --surface: #FFFFFF; --ink: #131312; --muted: #5F5E58; --line: #E2DFD5; --accent: #2E9B78; --err: #C93A3A; }}
    @media (prefers-color-scheme: dark) {{ :root {{ --bg: #101211; --surface: #181B19; --ink: #F2F0E8; --muted: #A2A096; --line: #2B2F2C; --accent: #45B993; --err: #E46868; }} }}
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; min-height: 100vh; display: grid; place-items: center; padding: 24px; background: var(--bg); color: var(--ink); font-family: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }}
    .card {{ width: min(480px, 100%); background: var(--surface); border: 1px solid var(--line); border-radius: 14px; padding: 28px; box-shadow: 0 18px 40px rgba(0,0,0,0.08); }}
    .badge {{ display: inline-flex; align-items: center; gap: 6px; padding: 4px 10px; border-radius: 999px; border: 1px solid color-mix(in srgb, var(--err) 40%, transparent); color: var(--err); font-size: 12px; font-weight: 600; }}
    h1 {{ margin: 14px 0 8px; font-size: 22px; line-height: 1.25; }}
    p {{ margin: 0 0 16px; color: var(--muted); font-size: 14px; line-height: 1.55; }}
    .acct {{ padding: 10px 12px; border-radius: 8px; border: 1px solid var(--line); font-size: 13px; margin-bottom: 20px; word-break: break-all; }}
    .actions {{ display: flex; flex-wrap: wrap; gap: 10px; }}
    a.btn, button.btn {{ display: inline-flex; align-items: center; justify-content: center; gap: 8px; height: 38px; padding: 0 16px; border-radius: 8px; font-size: 13px; font-weight: 600; text-decoration: none; cursor: pointer; border: 1px solid var(--line); background: transparent; color: var(--ink); }}
    a.btn.primary {{ background: var(--accent); border-color: var(--accent); color: #fff; }}
  </style>
</head>
<body>
  <main class="card">
    <span class="badge">403 Forbidden · Bukan Akses Anda</span>
    <h1>Akses ke {safe_app} belum dibuka</h1>
    <p>Akun Anda belum diberi izin oleh SuperAdmin untuk membuka aplikasi <strong>{safe_app}</strong>. Anda tetap dapat berpindah ke aplikasi lain yang diizinkan lewat Orbit Hub.</p>
    <div class="acct">Akun aktif: <strong>{safe_email}</strong></div>
    <div class="actions">
      <a class="btn primary" href="/master/">Kembali ke Orbit Hub</a>
      <button class="btn" type="button" id="orb-403-out">Keluar</button>
    </div>
  </main>
  <script src="/api/v1/orbit/session-bar.js" defer></script>
  <script>
    document.getElementById("orb-403-out").addEventListener("click", function () {{
      try {{ localStorage.removeItem("pulsar.session"); localStorage.removeItem("venus.token"); }} catch (e) {{}}
      fetch("/api/v1/orbit/auth/sign_out", {{ method: "POST", credentials: "include" }})
        .catch(function () {{}})
        .finally(function () {{ window.location.assign("/master/auth/login"); }});
    }});
  </script>
</body>
</html>"#
    );

    let mut res = (StatusCode::FORBIDDEN, Html(body)).into_response();
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, private"));
    h.insert(header::VARY, HeaderValue::from_static("Cookie"));
    res
}

async fn tool_veyra_mark() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=2592000"),
        ],
        include_str!("../../../web/tools/veyra-mark.svg"),
    )
}

async fn tool_polaris_mark() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=2592000"),
        ],
        include_str!("../../../web/tools/polaris-mark.svg"),
    )
}

async fn tool_relay_mark() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=2592000"),
        ],
        include_str!("../../../web/tools/relay-mark.svg"),
    )
}

async fn tool_strata_mark() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=2592000"),
        ],
        include_str!("../../../web/tools/strata-mark.svg"),
    )
}

async fn tool_zenith_mark() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=2592000"),
        ],
        include_str!("../../../web/tools/zenith-mark.svg"),
    )
}

async fn tool_klyro_mark() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=2592000"),
        ],
        include_str!("../../../web/tools/klyro-mark.svg"),
    )
}

async fn inkfolk_js() -> Response {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("inkfolk.min.js"),
    )
        .into_response()
}

async fn session_bar_js() -> Response {
    const JS: &str = r#"(function () {
  if (window.__orbitSessionBarLoaded) return;
  window.__orbitSessionBarLoaded = true;

  function appendBackPill() {
    if (!window.location.pathname.startsWith("/tools/")) return;
    if (document.getElementById("orbit-master-link")) return;
    var link = document.createElement("a");
    link.id = "orbit-master-link";
    link.href = "/master/#tools";
    link.title = "Orbit Hub";
    link.setAttribute("aria-label", "Orbit Hub");
    link.style.cssText =
      "position:fixed;right:14px;bottom:14px;z-index:2147482900;" +
      "display:inline-flex;align-items:center;justify-content:center;width:38px;height:38px;padding:0;border-radius:9999px;" +
      "background:rgba(15,23,42,0.9);border:1px solid rgba(255,255,255,0.2);backdrop-filter:blur(8px);text-decoration:none;" +
      "box-shadow:0 8px 22px rgba(15,23,42,0.28);transition:transform .14s ease,box-shadow .14s ease;";
    link.addEventListener("mouseenter", function () {
      link.style.transform = "translateY(-1px) scale(1.05)";
    });
    link.addEventListener("mouseleave", function () {
      link.style.transform = "";
    });
    var img = document.createElement("img");
    img.src = "/apps/pulsar/brand-assets/logo_thumbnail.svg";
    img.alt = "Orbit Hub";
    img.style.cssText = "width:24px;height:24px;border-radius:6px;display:block;";
    link.appendChild(img);
    if (document.body) document.body.appendChild(link);
    else document.addEventListener("DOMContentLoaded", function () { document.body.appendChild(link); });
  }

  function renderBanner(me) {
    appendBackPill();
    if (!me || !me.impersonation || !me.impersonation.active) return;
    if (document.getElementById("orbit-impersonation-bar")) return;

    var bar = document.createElement("div");
    bar.id = "orbit-impersonation-bar";
    bar.setAttribute("role", "status");
    bar.style.cssText =
      "position:fixed;top:10px;left:50%;transform:translateX(-50%);z-index:2147483000;" +
      "display:inline-flex;align-items:center;gap:10px;padding:7px 12px;border-radius:999px;" +
      "background:#92400e;color:#fffbeb;border:1px solid rgba(254,243,199,0.45);" +
      "box-shadow:0 12px 28px rgba(0,0,0,0.28);font:600 12px/1.2 system-ui,-apple-system,sans-serif;" +
      "max-width:calc(100vw - 24px);";

    var label = document.createElement("span");
    label.style.cssText = "white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:56vw;";
    label.textContent = "Impersonate: " + (me.email || "User") + " (dari " + me.impersonation.admin_email + ")";

    var btn = document.createElement("button");
    btn.type = "button";
    btn.textContent = "Kembali ke SuperAdmin";
    btn.style.cssText =
      "border:0;border-radius:999px;padding:5px 10px;background:#fffbeb;color:#78350f;" +
      "font:700 11px/1 system-ui,-apple-system,sans-serif;cursor:pointer;white-space:nowrap;";

    btn.addEventListener("click", function () {
      btn.disabled = true;
      btn.textContent = "Memulihkan...";
      fetch("/api/v1/orbit/auth/stop_impersonate", {
        method: "POST",
        credentials: "include"
      })
        .then(function (r) {
          if (!r.ok) throw new Error("stop_impersonate failed");
          return r.json();
        })
        .then(function (d) {
          try {
            if (d && d.pulsar_session) {
              localStorage.setItem("pulsar.session", JSON.stringify(d.pulsar_session));
            }
            localStorage.removeItem("venus.token");
          } catch (e) {}
          window.location.assign((d && d.redirect) || "/master/#access");
        })
        .catch(function () {
          btn.disabled = false;
          btn.textContent = "Kembali ke SuperAdmin";
        });
    });

    bar.appendChild(label);
    bar.appendChild(btn);
    if (document.body) {
      document.body.appendChild(bar);
    } else {
      document.addEventListener("DOMContentLoaded", function () {
        document.body.appendChild(bar);
      });
    }
  }

  fetch("/api/v1/orbit/auth/me", { credentials: "include", cache: "no-store" })
    .then(function (r) { return r.ok ? r.json() : null; })
    .then(renderBanner)
    .catch(function () {});
})();"#;

    let mut res = ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], JS).into_response();
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    res
}

pub(crate) async fn require_superadmin(
    st: &OrbitState,
    parts: &mut Parts,
) -> Result<auth_bridge::OrbitSessionUser, pulsar::common::ApiError> {
    let user = auth_bridge::authenticate_request(st, parts)
        .await
        .ok_or_else(pulsar::common::ApiError::unauthorized)?;
    // Cannot use SuperAdmin control plane APIs while impersonating a user.
    if verify_impersonator_cookie(&parts.headers, &st.saturn.cfg.secret_key).is_some() {
        return Err(pulsar::common::ApiError::forbidden());
    }
    let access = resolve_access(st, &user.email).await;
    if !access.is_superadmin {
        return Err(pulsar::common::ApiError::forbidden());
    }
    Ok(user)
}

async fn admin_meta(
    State(st): State<OrbitState>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<Json<Value>, pulsar::common::ApiError> {
    let (mut parts, _) = req.into_parts();
    require_superadmin(&st, &mut parts).await?;

    let pulsar_accounts: Vec<(i64, String)> =
        sqlx::query_as("SELECT id::bigint, name FROM accounts ORDER BY id ASC LIMIT 200")
            .fetch_all(&st.pulsar.db)
            .await?;
    let saturn_workspaces: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, name, slug FROM workspaces WHERE deleted_at IS NULL ORDER BY created_at ASC LIMIT 200",
    )
    .fetch_all(&st.saturn.db)
    .await?;

    Ok(Json(json!({
        "pulsar_accounts": pulsar_accounts.into_iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
        "saturn_workspaces": saturn_workspaces.into_iter().map(|(id, name, slug)| json!({ "id": id, "name": name, "slug": slug })).collect::<Vec<_>>(),
    })))
}

async fn user_detail_json(st: &OrbitState, id: i64) -> Result<Value, pulsar::common::ApiError> {
    let row: Option<(i64, String, Option<String>, Option<String>, bool, String)> =
        sqlx::query_as(
            "SELECT id::bigint, COALESCE(email, uid), name, \"type\", (confirmed_at IS NOT NULL) AS confirmed, COALESCE(approval_status, 'approved')
             FROM users
             WHERE id = $1::bigint",
        )
        .bind(id)
        .fetch_optional(&st.pulsar.db)
        .await?;
    let Some((uid, email, name, user_type, confirmed, approval_status)) = row else {
        return Err(pulsar::common::ApiError::not_found());
    };
    let access = resolve_access(st, &email).await;

    let pulsar_accts: Vec<(i64, String, i32)> = sqlx::query_as(
        "SELECT a.id::bigint, a.name, au.role
         FROM account_users au
         JOIN accounts a ON a.id = au.account_id
         WHERE au.user_id = $1::bigint
         ORDER BY a.id ASC",
    )
    .bind(uid)
    .fetch_all(&st.pulsar.db)
    .await?;

    let saturn_ws: Vec<(Uuid, String, String, i16)> = sqlx::query_as(
        "SELECT w.id, w.name, w.slug, wm.role
         FROM workspace_members wm
         JOIN workspaces w ON w.id = wm.workspace_id
         JOIN users u ON u.id = wm.member_id
         WHERE lower(u.email) = $1 AND u.is_active AND wm.is_active AND wm.deleted_at IS NULL AND w.deleted_at IS NULL
         ORDER BY w.created_at ASC",
    )
    .bind(email.trim().to_ascii_lowercase())
    .fetch_all(&st.saturn.db)
    .await?;

    let mercury_count = mercury::vault::count_accounts(&st.pulsar.db, &email).await.unwrap_or(0);
    let avatar_url = pulsar::storage::avatar_url(&st.pulsar.db, "User", uid).await;

    Ok(json!({
        "id": uid,
        "email": email,
        "name": name,
        "avatar_url": avatar_url,
        "is_superadmin": user_type.as_deref() == Some("SuperAdmin"),
        "confirmed": confirmed,
        "approval_status": approval_status,
        "apps": access.grants(),
        "tools": access.tools,
        "venus_role": access.venus_role,
        "pulsar_accounts": pulsar_accts.into_iter().map(|(aid, aname, role)| json!({
            "id": aid,
            "name": aname,
            "role": if role == 1 { "administrator" } else { "agent" },
        })).collect::<Vec<_>>(),
        "saturn_workspaces": saturn_ws.into_iter().map(|(wid, wname, slug, role)| json!({
            "id": wid,
            "name": wname,
            "slug": slug,
            "role": role,
        })).collect::<Vec<_>>(),
        "mercury_accounts_count": mercury_count,
    }))
}

async fn list_users(
    State(st): State<OrbitState>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<Json<Value>, pulsar::common::ApiError> {
    let (mut parts, _) = req.into_parts();
    require_superadmin(&st, &mut parts).await?;

    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id::bigint FROM users WHERE provider = 'email' ORDER BY CASE WHEN \"type\" = 'SuperAdmin' THEN 0 ELSE 1 END, id ASC",
    )
    .fetch_all(&st.pulsar.db)
    .await?;

    let mut users = Vec::with_capacity(ids.len());
    for id in ids {
        if let Ok(item) = user_detail_json(&st, id).await {
            users.push(item);
        }
    }
    Ok(Json(json!({ "users": users })))
}

#[derive(Deserialize)]
struct AppsInput {
    #[serde(default)]
    pulsar: bool,
    #[serde(default)]
    saturn: bool,
    #[serde(default)]
    mercury: bool,
    #[serde(default)]
    venus: bool,
}

#[derive(Deserialize)]
struct CreateUserRequest {
    name: String,
    email: String,
    password: String,
    #[serde(default)]
    is_superadmin: bool,
    apps: AppsInput,
    #[serde(default)]
    tools: ToolGrants,
    #[serde(default)]
    venus_role: Option<String>,
    #[serde(default)]
    pulsar_mode: Option<String>,
    #[serde(default)]
    pulsar_account_name: Option<String>,
    #[serde(default)]
    pulsar_account_id: Option<i64>,
    #[serde(default)]
    pulsar_role: Option<String>,
    #[serde(default)]
    saturn_workspace_id: Option<Uuid>,
    #[serde(default)]
    saturn_role: Option<i16>,
}

async fn link_pulsar_account(
    db: &PgPool,
    user_id: i64,
    user_name: &str,
    mode: Option<&str>,
    account_name: Option<&str>,
    account_id: Option<i64>,
    role: Option<&str>,
) -> Result<(), pulsar::common::ApiError> {
    let m = mode.unwrap_or("none").trim();
    if m == "new_account" {
        let acct_name = account_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{user_name} Workspace"));
        let (ff, ff1) = pulsar::auth::default_feature_flags();
        let aid: i64 = sqlx::query_scalar(
            "INSERT INTO accounts (name, feature_flags, feature_flags_ext_1, created_at, updated_at)
             VALUES ($1, $2, $3, now(), now())
             RETURNING id::bigint",
        )
        .bind(&acct_name)
        .bind(ff)
        .bind(ff1)
        .fetch_one(db)
        .await?;
        sqlx::query(
            "INSERT INTO account_users (account_id, user_id, role, created_at, updated_at, active_at)
             VALUES ($1, $2, 1, now(), now(), now())
             ON CONFLICT (account_id, user_id) DO UPDATE SET role = EXCLUDED.role, updated_at = now()",
        )
        .bind(aid)
        .bind(user_id)
        .execute(db)
        .await?;
    } else if m == "existing"
        && let Some(aid) = account_id.filter(|&x| x > 0)
    {
        let role_int = if role == Some("administrator") { 1i32 } else { 0i32 };
        sqlx::query(
            "INSERT INTO account_users (account_id, user_id, role, created_at, updated_at, active_at)
             VALUES ($1, $2, $3, now(), now(), now())
             ON CONFLICT (account_id, user_id) DO UPDATE SET role = EXCLUDED.role, updated_at = now()",
        )
        .bind(aid)
        .bind(user_id)
        .bind(role_int)
        .execute(db)
        .await?;
    }
    Ok(())
}

async fn link_saturn_workspace(
    st: &OrbitState,
    email: &str,
    name: &str,
    is_superadmin: bool,
    workspace_id: Option<Uuid>,
    saturn_role: Option<i16>,
) -> Result<(), pulsar::common::ApiError> {
    let Some(wid) = workspace_id else {
        return Ok(());
    };
    let suid = auth_bridge::ensure_saturn_user(st, email, name, is_superadmin).await?;
    let role = match saturn_role.unwrap_or(saturn::common::MEMBER) {
        r if r == saturn::common::ADMIN || r == saturn::common::MEMBER || r == saturn::common::GUEST => r,
        _ => saturn::common::MEMBER,
    };
    sqlx::query(
        "INSERT INTO workspace_members (workspace_id, member_id, role, created_by_id, updated_by_id, is_active)
         VALUES ($1, $2, $3, $2, $2, true)
         ON CONFLICT (workspace_id, member_id) DO UPDATE SET role = EXCLUDED.role, is_active = true, deleted_at = NULL, updated_at = now()",
    )
    .bind(wid)
    .bind(suid)
    .bind(role)
    .execute(&st.saturn.db)
    .await?;
    Ok(())
}

async fn create_user(
    State(st): State<OrbitState>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<impl IntoResponse, pulsar::common::ApiError> {
    let (mut parts, body_bytes) = req.into_parts();
    let actor = require_superadmin(&st, &mut parts).await?;
    let bytes = axum::body::to_bytes(body_bytes, 64 * 1024)
        .await
        .map_err(|_| pulsar::common::ApiError::bad("Invalid body"))?;
    let body: CreateUserRequest =
        serde_json::from_slice(&bytes).map_err(|e| pulsar::common::ApiError::bad(format!("Invalid payload: {e}")))?;

    let name = body.name.trim().to_string();
    let email = body.email.trim().to_ascii_lowercase();
    if name.is_empty() {
        return Err(pulsar::common::ApiError::bad("Nama user wajib diisi"));
    }
    if !email.contains('@') || email.len() > 254 {
        return Err(pulsar::common::ApiError::bad("Email valid wajib diisi"));
    }
    if body.password.len() < 6 {
        return Err(pulsar::common::ApiError::bad("Password minimal 6 karakter"));
    }

    let exists: Option<i64> =
        sqlx::query_scalar("SELECT id::bigint FROM users WHERE lower(email) = $1 AND provider = 'email' LIMIT 1")
            .bind(&email)
            .fetch_optional(&st.pulsar.db)
            .await?;
    if exists.is_some() {
        return Err(pulsar::common::ApiError::bad("Email sudah terdaftar di Orbit"));
    }

    let hash = pulsar::auth::hash_password_async(body.password).await?;
    let user_type = body.is_superadmin.then_some("SuperAdmin");
    let can_p = body.is_superadmin || body.apps.pulsar;
    let can_s = body.is_superadmin || body.apps.saturn;
    let can_m = body.is_superadmin || body.apps.mercury;
    let can_v = body.is_superadmin || body.apps.venus;
    let tools = if body.is_superadmin {
        ToolGrants::ALL
    } else {
        body.tools
    };
    let venus_role = clamp_venus_role(
        body.venus_role.as_deref().unwrap_or(venus::auth::ROLE_USER),
        body.is_superadmin,
    );

    let mut tx = st.pulsar.db.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO users (provider, uid, encrypted_password, name, display_name, email, confirmed_at, approval_status, pubsub_token, \"type\", created_at, updated_at, tokens)
         VALUES ('email', $1, $2, $3, $3, $1, now(), 'approved', $4, $5, now(), now(), '{}')
         RETURNING id::bigint",
    )
    .bind(&email)
    .bind(&hash)
    .bind(&name)
    .bind(Uuid::new_v4().simple().to_string())
    .bind(user_type)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO access_tokens (owner_type, owner_id, token, created_at, updated_at)
         VALUES ('User', $1, $2, now(), now())",
    )
    .bind(id)
    .bind(Uuid::new_v4().simple().to_string())
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO orbit_user_app_access (user_id, can_pulsar, can_saturn, can_mercury, can_venus, venus_role, updated_by,
                                            can_veyra, can_polaris, can_relay, can_klyro, can_strata, can_zenith, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, now(), now())",
    )
    .bind(id)
    .bind(can_p)
    .bind(can_s)
    .bind(can_m)
    .bind(can_v)
    .bind(venus_role)
    .bind(&actor.email)
    .bind(tools.veyra)
    .bind(tools.polaris)
    .bind(tools.relay)
    .bind(tools.klyro)
    .bind(tools.strata)
    .bind(tools.zenith)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    if can_p {
        link_pulsar_account(
            &st.pulsar.db,
            id,
            &name,
            body.pulsar_mode.as_deref(),
            body.pulsar_account_name.as_deref(),
            body.pulsar_account_id,
            body.pulsar_role.as_deref(),
        )
        .await?;
    }
    if can_s {
        link_saturn_workspace(
            &st,
            &email,
            &name,
            body.is_superadmin,
            body.saturn_workspace_id,
            body.saturn_role,
        )
        .await?;
    }
    if can_v {
        let _ = venus::auth::provision_and_issue_sso_token(&st.venus, &email, &name, venus_role).await;
    }

    Ok((StatusCode::CREATED, Json(user_detail_json(&st, id).await?)))
}

#[derive(Deserialize)]
struct UpdateUserRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    is_superadmin: Option<bool>,
    #[serde(default)]
    apps: Option<AppsInput>,
    #[serde(default)]
    tools: Option<ToolGrants>,
    #[serde(default)]
    venus_role: Option<String>,
    #[serde(default)]
    pulsar_mode: Option<String>,
    #[serde(default)]
    pulsar_account_name: Option<String>,
    #[serde(default)]
    pulsar_account_id: Option<i64>,
    #[serde(default)]
    pulsar_role: Option<String>,
    #[serde(default)]
    saturn_workspace_id: Option<Uuid>,
    #[serde(default)]
    saturn_role: Option<i16>,
}

async fn update_user(
    State(st): State<OrbitState>,
    Path(id): Path<i64>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<Json<Value>, pulsar::common::ApiError> {
    let (mut parts, body_bytes) = req.into_parts();
    let actor = require_superadmin(&st, &mut parts).await?;
    let bytes = axum::body::to_bytes(body_bytes, 64 * 1024)
        .await
        .map_err(|_| pulsar::common::ApiError::bad("Invalid body"))?;
    let body: UpdateUserRequest =
        serde_json::from_slice(&bytes).map_err(|e| pulsar::common::ApiError::bad(format!("Invalid payload: {e}")))?;

    let existing: Option<(String, String, Option<String>)> =
        sqlx::query_as("SELECT COALESCE(email, uid), name, \"type\" FROM users WHERE id = $1::bigint")
            .bind(id)
            .fetch_optional(&st.pulsar.db)
            .await?;
    let Some((email, cur_name, cur_type)) = existing else {
        return Err(pulsar::common::ApiError::not_found());
    };

    let cur_is_sa = cur_type.as_deref() == Some("SuperAdmin");
    let new_is_sa = body.is_superadmin.unwrap_or(cur_is_sa);
    if email.eq_ignore_ascii_case(&actor.email) && !new_is_sa {
        return Err(pulsar::common::ApiError::bad(
            "Tidak dapat menurunkan role SuperAdmin diri sendiri",
        ));
    }

    let new_name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cur_name)
        .to_string();
    let new_type = new_is_sa.then_some("SuperAdmin");

    sqlx::query(
        "UPDATE users SET name = $1, display_name = $1, \"type\" = $2, updated_at = now() WHERE id = $3::bigint",
    )
    .bind(&new_name)
    .bind(new_type)
    .bind(id)
    .execute(&st.pulsar.db)
    .await?;

    if let Some(pw) = body.password.as_deref().filter(|s| !s.is_empty()) {
        if pw.len() < 6 {
            return Err(pulsar::common::ApiError::bad("Password minimal 6 karakter"));
        }
        let hash = pulsar::auth::hash_password_async(pw.to_string()).await?;
        sqlx::query(
            "UPDATE users SET encrypted_password = $1, tokens = '{}', updated_at = now() WHERE id = $2::bigint",
        )
        .bind(&hash)
        .bind(id)
        .execute(&st.pulsar.db)
        .await?;
    }

    let cur_access = resolve_access(&st, &email).await;
    let can_p = new_is_sa || body.apps.as_ref().map_or(cur_access.pulsar, |a| a.pulsar);
    let can_s = new_is_sa || body.apps.as_ref().map_or(cur_access.saturn, |a| a.saturn);
    let can_m = new_is_sa || body.apps.as_ref().map_or(cur_access.mercury, |a| a.mercury);
    let can_v = new_is_sa || body.apps.as_ref().map_or(cur_access.venus, |a| a.venus);
    // resolve_access reports every tool for a SuperAdmin, so a demotion without `tools` must not keep them.
    let tools = if new_is_sa {
        ToolGrants::ALL
    } else if let Some(t) = body.tools {
        t
    } else if cur_is_sa {
        ToolGrants::default()
    } else {
        cur_access.tools
    };
    let vr = clamp_venus_role(body.venus_role.as_deref().unwrap_or(&cur_access.venus_role), new_is_sa);

    sqlx::query(
        "INSERT INTO orbit_user_app_access (user_id, can_pulsar, can_saturn, can_mercury, can_venus, venus_role, updated_by,
                                            can_veyra, can_polaris, can_relay, can_klyro, can_strata, can_zenith, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, now(), now())
         ON CONFLICT (user_id) DO UPDATE SET
           can_pulsar = EXCLUDED.can_pulsar,
           can_saturn = EXCLUDED.can_saturn,
           can_mercury = EXCLUDED.can_mercury,
           can_venus = EXCLUDED.can_venus,
           venus_role = EXCLUDED.venus_role,
           can_veyra = EXCLUDED.can_veyra,
           can_polaris = EXCLUDED.can_polaris,
           can_relay = EXCLUDED.can_relay,
           can_klyro = EXCLUDED.can_klyro,
           can_strata = EXCLUDED.can_strata,
           can_zenith = EXCLUDED.can_zenith,
           updated_by = EXCLUDED.updated_by,
           updated_at = now()",
    )
    .bind(id)
    .bind(can_p)
    .bind(can_s)
    .bind(can_m)
    .bind(can_v)
    .bind(vr)
    .bind(&actor.email)
    .bind(tools.veyra)
    .bind(tools.polaris)
    .bind(tools.relay)
    .bind(tools.klyro)
    .bind(tools.strata)
    .bind(tools.zenith)
    .execute(&st.pulsar.db)
    .await?;

    if can_p {
        link_pulsar_account(
            &st.pulsar.db,
            id,
            &new_name,
            body.pulsar_mode.as_deref(),
            body.pulsar_account_name.as_deref(),
            body.pulsar_account_id,
            body.pulsar_role.as_deref(),
        )
        .await?;
    }
    if can_s {
        link_saturn_workspace(
            &st,
            &email,
            &new_name,
            new_is_sa,
            body.saturn_workspace_id,
            body.saturn_role,
        )
        .await?;
    }
    if can_v {
        sqlx::query(
            r#"UPDATE "user" SET "role" = $1, "updated_at" = now() WHERE lower(username) = $2 AND deleted_at IS NULL"#,
        )
        .bind(vr)
        .bind(email.trim().to_ascii_lowercase())
        .execute(&st.venus.db)
        .await?;
    }

    Ok(Json(user_detail_json(&st, id).await?))
}

async fn delete_user(
    State(st): State<OrbitState>,
    Path(id): Path<i64>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<StatusCode, pulsar::common::ApiError> {
    let (mut parts, _) = req.into_parts();
    let actor = require_superadmin(&st, &mut parts).await?;

    let target_email: Option<String> =
        sqlx::query_scalar("SELECT COALESCE(email, uid) FROM users WHERE id = $1::bigint")
            .bind(id)
            .fetch_optional(&st.pulsar.db)
            .await?;
    let Some(email) = target_email else {
        return Err(pulsar::common::ApiError::not_found());
    };
    if email.eq_ignore_ascii_case(&actor.email) {
        return Err(pulsar::common::ApiError::bad("Tidak dapat menghapus akun Anda sendiri"));
    }

    let norm = email.trim().to_ascii_lowercase();
    let _ = pulsar::storage::remove_avatar(&st.pulsar.db, "User", id).await;
    let mut tx = st.pulsar.db.begin().await?;
    sqlx::query("DELETE FROM orbit_mercury_accounts WHERE lower(owner_email) = $1")
        .bind(&norm)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM orbit_mercury_prefs WHERE key = $1")
        .bind(mercury::vault::prefs_key_for_owner(&norm))
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM user_sessions WHERE user_id = $1::bigint")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM access_tokens WHERE owner_type = 'User' AND owner_id = $1::bigint")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM account_users WHERE user_id = $1::bigint")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM users WHERE id = $1::bigint")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    let _ = sqlx::query("UPDATE users SET is_active = false, updated_at = now() WHERE lower(email) = $1")
        .bind(&norm)
        .execute(&st.saturn.db)
        .await;
    let _ = sqlx::query(
        r#"UPDATE "user" SET deleted_at = now(), updated_at = now() WHERE lower(username) = $1 AND deleted_at IS NULL"#,
    )
    .bind(&norm)
    .execute(&st.venus.db)
    .await;

    Ok(StatusCode::NO_CONTENT)
}

async fn sync_saturn_user_avatar(st: &OrbitState, email: &str, url: &str) {
    let _ =
        sqlx::query("UPDATE users SET avatar = $1, avatar_asset_id = NULL, updated_at = now() WHERE lower(email) = $2")
            .bind(url)
            .bind(email.trim().to_ascii_lowercase())
            .execute(&st.saturn.db)
            .await;
}

pub(crate) async fn upload_user_avatar(
    State(st): State<OrbitState>,
    Path(id): Path<i64>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<Json<Value>, pulsar::common::ApiError> {
    let (mut parts, body) = req.into_parts();
    require_superadmin(&st, &mut parts).await?;

    let email: Option<String> = sqlx::query_scalar("SELECT COALESCE(email, uid) FROM users WHERE id = $1::bigint")
        .bind(id)
        .fetch_optional(&st.pulsar.db)
        .await?;
    let Some(email) = email else {
        return Err(pulsar::common::ApiError::not_found());
    };

    let rebuilt = axum::http::Request::from_parts(parts, body);
    let mut multipart = Multipart::from_request(rebuilt, &st)
        .await
        .map_err(|_| pulsar::common::ApiError::bad("Payload upload multipart tidak valid"))?;

    let mut chosen: Option<(String, Vec<u8>)> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| pulsar::common::ApiError::bad(format!("Gagal membaca file avatar: {e}")))?
    {
        let fname = field.file_name().map(str::to_string);
        let is_avatar_field = field.name() == Some("avatar");
        if !is_avatar_field && fname.is_none() {
            continue;
        }
        let bytes = field
            .bytes()
            .await
            .map_err(|e| pulsar::common::ApiError::bad(format!("Gagal membaca file avatar: {e}")))?;
        chosen = Some((fname.unwrap_or_else(|| "avatar.png".to_string()), bytes.to_vec()));
        if is_avatar_field {
            break;
        }
    }

    let Some((filename, bytes)) = chosen else {
        return Err(pulsar::common::ApiError::bad(
            "File gambar avatar wajib dikirim (field 'avatar')",
        ));
    };

    let url = pulsar::storage::set_avatar_bytes(&st.pulsar.db, "User", id, &filename, &bytes).await?;
    sync_saturn_user_avatar(&st, &email, &url).await;
    Ok(Json(user_detail_json(&st, id).await?))
}

pub(crate) async fn delete_user_avatar(
    State(st): State<OrbitState>,
    Path(id): Path<i64>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<Json<Value>, pulsar::common::ApiError> {
    let (mut parts, _) = req.into_parts();
    require_superadmin(&st, &mut parts).await?;

    let email: Option<String> = sqlx::query_scalar("SELECT COALESCE(email, uid) FROM users WHERE id = $1::bigint")
        .bind(id)
        .fetch_optional(&st.pulsar.db)
        .await?;
    let Some(email) = email else {
        return Err(pulsar::common::ApiError::not_found());
    };

    pulsar::storage::remove_avatar(&st.pulsar.db, "User", id).await?;
    sync_saturn_user_avatar(&st, &email, "").await;
    Ok(Json(user_detail_json(&st, id).await?))
}

async fn impersonate_user(
    State(st): State<OrbitState>,
    Path(id): Path<i64>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<Response, pulsar::common::ApiError> {
    let (mut parts, _) = req.into_parts();
    let actor = require_superadmin(&st, &mut parts).await?;

    let row: Option<(String, String, Option<String>, Option<Value>)> =
        sqlx::query_as("SELECT COALESCE(email, uid), name, \"type\", tokens::jsonb FROM users WHERE id = $1::bigint")
            .bind(id)
            .fetch_optional(&st.pulsar.db)
            .await?;
    let Some((target_email, target_name, target_type, tokens)) = row else {
        return Err(pulsar::common::ApiError::not_found());
    };
    if target_email.eq_ignore_ascii_case(&actor.email) || target_type.as_deref() == Some("SuperAdmin") {
        return Err(pulsar::common::ApiError::bad("Tidak dapat meng-impersonate SuperAdmin"));
    }

    let access = resolve_access(&st, &target_email).await;
    let saturn_uid = auth_bridge::ensure_saturn_user(&st, &target_email, &target_name, false).await?;
    let saturn_key = saturn::session::create(&st.saturn, saturn_uid, false, json!({ "source": "orbit_impersonate" }))
        .await
        .map_err(|_| pulsar::common::ApiError::bad("Could not create impersonated session"))?;
    let (client, token, expiry) = pulsar::auth::issue_token(&st.pulsar.db, id, tokens).await?;
    let target_uid: String = sqlx::query_scalar("SELECT uid FROM users WHERE id = $1::bigint")
        .bind(id)
        .fetch_one(&st.pulsar.db)
        .await?;

    let claims = ImpersonationClaims {
        admin_email: actor.email.to_ascii_lowercase(),
        target_email: target_email.to_ascii_lowercase(),
        exp: chrono::Utc::now().timestamp() + IMPERSONATION_TTL_SECS,
    };

    let saturn_cookie = saturn::session::set_cookie(
        &st.saturn,
        saturn::session::COOKIE,
        Some(&saturn_key),
        saturn::session::AGE_SECS,
    );
    let mut headers = HeaderMap::new();
    if let Ok(val) = HeaderValue::from_str(&saturn_cookie) {
        headers.append(header::SET_COOKIE, val);
    }
    if let Some(imp_val) = set_impersonator_cookie(&st, &claims) {
        headers.append(header::SET_COOKIE, imp_val);
    }

    crate::login_logs::spawn_record(
        st.clone(),
        crate::login_logs::LoginLogInput {
            email: actor.email.clone(),
            user_name: Some(actor.name.clone()),
            event: "impersonate",
            method: "impersonate",
            status_code: 200,
            reason: None,
            ip_address: crate::login_logs::extract_client_ip(&parts.headers),
            user_agent: crate::login_logs::extract_user_agent(&parts.headers),
            meta: json!({
                "target_email": target_email.to_ascii_lowercase(),
                "target_id": id,
            }),
        },
    );

    Ok((
        headers,
        Json(json!({
            "impersonating": true,
            "target": {
                "id": id,
                "email": target_email,
                "name": target_name,
                "apps": access.grants(),
            },
            "pulsar_session": {
                "access-token": token,
                "client": client,
                "uid": target_uid,
                "expiry": expiry.to_string(),
            },
            "redirect": access.default_path(),
        })),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impersonation_token_roundtrip_tamper_and_expiry() {
        let secret = "orbit-test-secret";
        let claims = ImpersonationClaims {
            admin_email: "admin@circleit.dev".to_string(),
            target_email: "usera@circleit.dev".to_string(),
            exp: chrono::Utc::now().timestamp() + 3600,
        };
        let tok = sign_impersonation_token(secret, &claims).expect("sign");
        let parsed = verify_impersonation_token(secret, &tok).expect("verify");
        assert_eq!(parsed.admin_email, "admin@circleit.dev");
        assert_eq!(parsed.target_email, "usera@circleit.dev");

        assert!(verify_impersonation_token("wrong-secret", &tok).is_none());

        let tampered = tok.replacen('a', "b", 1);
        assert_ne!(tampered, tok);
        assert!(verify_impersonation_token(secret, &tampered).is_none());

        let expired = ImpersonationClaims {
            exp: chrono::Utc::now().timestamp() - 10,
            ..claims
        };
        let expired_tok = sign_impersonation_token(secret, &expired).expect("sign expired");
        assert!(verify_impersonation_token(secret, &expired_tok).is_none());
    }

    #[test]
    fn tool_grants_default_missing_keys_to_false() {
        let partial: ToolGrants = serde_json::from_str(r#"{"polaris":true}"#).expect("parse");
        assert_eq!(
            partial,
            ToolGrants {
                polaris: true,
                ..ToolGrants::default()
            }
        );
        assert!(partial.any());
        assert!(!ToolGrants::default().any());
        assert!(ToolGrants::ALL.veyra && ToolGrants::ALL.relay && ToolGrants::ALL.klyro && ToolGrants::ALL.strata);
        assert!(ToolGrants::ALL.zenith);
        let only_zenith: ToolGrants = serde_json::from_str(r#"{"zenith":true}"#).expect("parse");
        assert!(only_zenith.zenith && only_zenith.any());
    }

    #[test]
    fn html_escape_escapes_markup() {
        assert_eq!(
            html_escape("<script>\"a\" & 'b'</script>"),
            "&lt;script&gt;&quot;a&quot; &amp; &#39;b&#39;&lt;/script&gt;"
        );
    }

    #[tokio::test]
    async fn inkfolk_script_is_served_as_javascript() {
        let res = inkfolk_js().await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "text/javascript; charset=utf-8");
        let bytes = axum::body::to_bytes(res.into_body(), 64 * 1024).await.expect("body");
        assert!(String::from_utf8_lossy(&bytes).contains("createAvatarDataUri"));
    }

    #[tokio::test]
    async fn session_bar_uses_floating_orbit_logo_on_tools() {
        let res = session_bar_js().await;
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 64 * 1024).await.expect("body");
        let js = String::from_utf8_lossy(&bytes);
        assert!(js.contains("orbit-master-link"));
        assert!(js.contains("/apps/pulsar/brand-assets/logo_thumbnail.svg"));
        assert!(!js.contains("orbit-tool-back-pill"));
        assert!(!js.contains("← Orbit Tools"));
    }
}
