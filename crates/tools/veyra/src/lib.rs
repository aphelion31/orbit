use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    Extension, Router,
    body::Body,
    extract::{Path, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{any, get},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::sync::RwLock;
use uuid::Uuid;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const VERSION_CACHE_TTL: Duration = Duration::from_secs(60);
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct VeyraActor {
    pub email: String,
    pub name: String,
}

#[derive(Serialize)]
struct OrbitSsoTicket<'a> {
    email: &'a str,
    name: &'a str,
    role: &'a str,
    exp: i64,
    nonce: String,
}

pub struct VeyraConfig {
    pub base_url: Option<String>,
    pub sso_secret: Option<String>,
    pub fallback_version: String,
    http: reqwest::Client,
    version_cache: RwLock<Option<(Instant, String)>>,
}

impl VeyraConfig {
    pub fn from_env() -> Self {
        let base_url = opt_env("VEYRA_BASE_URL").map(|s| s.trim_end_matches('/').to_string());
        let sso_secret = opt_env("VEYRA_SSO_SECRET").or_else(|| opt_env("ORBIT_SSO_SECRET"));
        let fallback_version =
            opt_env("VEYRA_VERSION").unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .expect("valid veyra reqwest client");
        Self {
            base_url,
            sso_secret,
            fallback_version,
            http,
            version_cache: RwLock::new(None),
        }
    }

    pub fn is_configured(&self) -> bool {
        self.base_url.is_some()
    }

    pub async fn live_version(&self) -> String {
        let Some(base) = self.base_url.as_deref() else {
            return self.fallback_version.clone();
        };
        if let Some((fetched_at, ver)) = self.version_cache.read().await.as_ref()
            && fetched_at.elapsed() < VERSION_CACHE_TTL
        {
            return ver.clone();
        }
        let fetched = match tokio::time::timeout(
            Duration::from_millis(1200),
            self.http.get(format!("{base}/health")).send(),
        )
        .await
        {
            Ok(Ok(resp)) if resp.status().is_success() => resp
                .bytes()
                .await
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .and_then(|v| v.get("version").and_then(Value::as_str).map(str::to_string)),
            _ => None,
        };
        let resolved = fetched.unwrap_or_else(|| self.fallback_version.clone());
        *self.version_cache.write().await = Some((Instant::now(), resolved.clone()));
        resolved
    }

    pub fn mint_superadmin_ticket(&self, email: &str, name: &str) -> Option<String> {
        let secret = self.sso_secret.as_deref()?;
        mint_ticket_with_secret(secret, email, name, chrono::Utc::now().timestamp() + 60)
    }
}

pub fn mint_ticket_with_secret(
    secret: &str,
    email: &str,
    name: &str,
    exp: i64,
) -> Option<String> {
    if secret.trim().is_empty() || email.trim().is_empty() {
        return None;
    }
    let claims = OrbitSsoTicket {
        email: email.trim(),
        name: name.trim(),
        role: "superadmin",
        exp,
        nonce: Uuid::new_v4().simple().to_string(),
    };
    let payload_json = serde_json::to_vec(&claims).ok()?;
    let payload_b64 = URL_SAFE_NO_PAD.encode(payload_json);
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).ok()?;
    mac.update(payload_b64.as_bytes());
    let sig_hex = hex::encode(mac.finalize().into_bytes());
    Some(format!("{payload_b64}.{sig_hex}"))
}

pub fn router(cfg: Arc<VeyraConfig>) -> Router {
    let sub = Router::new()
        .route("/", any(proxy_root))
        .route("/{*rest}", any(proxy_path))
        .with_state(Arc::clone(&cfg));

    Router::new()
        .route(
            "/tools/veyra",
            get(|| async { Redirect::to("/tools/veyra/") }),
        )
        .nest("/tools/veyra/", sub)
}

async fn proxy_root(
    State(cfg): State<Arc<VeyraConfig>>,
    actor: Option<Extension<VeyraActor>>,
    req: Request,
) -> Response {
    forward(cfg, actor.map(|e| e.0), "/ui", req).await
}

async fn proxy_path(
    State(cfg): State<Arc<VeyraConfig>>,
    actor: Option<Extension<VeyraActor>>,
    Path(rest): Path<String>,
    req: Request,
) -> Response {
    let target_path = if rest.trim_matches('/').is_empty() {
        "/ui".to_string()
    } else {
        format!("/{rest}")
    };
    forward(cfg, actor.map(|e| e.0), &target_path, req).await
}

async fn forward(
    cfg: Arc<VeyraConfig>,
    actor: Option<VeyraActor>,
    target_path: &str,
    req: Request,
) -> Response {
    let Some(base) = cfg.base_url.as_deref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(json!({ "error": "VEYRA_BASE_URL not configured" })),
        )
            .into_response();
    };

    let (parts, body) = req.into_parts();
    let method = match reqwest::Method::from_bytes(parts.method.as_str().as_bytes()) {
        Ok(m) => m,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let query = parts
        .uri
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let url = format!("{base}{target_path}{query}");

    let body_bytes = match axum::body::to_bytes(body, MAX_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
    };

    let mut req_builder = cfg.http.request(method, &url);
    req_builder = copy_request_headers(&parts.headers, req_builder);
    req_builder = req_builder.header("accept-encoding", "identity");

    if let Some(a) = actor
        && let Some(ticket) = cfg.mint_superadmin_ticket(&a.email, &a.name)
    {
        req_builder = req_builder.header("x-orbit-superadmin", ticket);
    }

    if !body_bytes.is_empty() {
        req_builder = req_builder.body(body_bytes);
    }

    let upstream_resp = match req_builder.send().await {
        Ok(r) => r,
        Err(err) => {
            tracing::warn!(error = %err, %url, "veyra tool proxy error");
            return (
                StatusCode::BAD_GATEWAY,
                axum::Json(json!({ "error": "Veyra service unavailable" })),
            )
                .into_response();
        }
    };

    let status = StatusCode::from_u16(upstream_resp.status().as_u16())
        .unwrap_or(StatusCode::BAD_GATEWAY);
    let mut out_headers = HeaderMap::new();
    let mut is_html = false;

    for (name, value) in upstream_resp.headers() {
        let lower = name.as_str().to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "connection" | "transfer-encoding" | "content-length" | "content-encoding"
        ) {
            continue;
        }
        if lower == "content-type"
            && value
                .to_str()
                .is_ok_and(|ct| ct.to_ascii_lowercase().starts_with("text/html"))
        {
            is_html = true;
        }
        if lower == "location"
            && let Ok(loc) = value.to_str()
            && let Some(rewritten) = rewrite_location(loc)
            && let Ok(hv) = HeaderValue::from_str(&rewritten)
        {
            out_headers.insert(header::LOCATION, hv);
            continue;
        }
        if let Ok(hn) = axum::http::HeaderName::from_bytes(name.as_str().as_bytes()) {
            out_headers.append(hn, value.clone());
        }
    }

    let bytes = match upstream_resp.bytes().await {
        Ok(b) => b,
        Err(_) => return StatusCode::BAD_GATEWAY.into_response(),
    };

    if is_html {
        let text = String::from_utf8_lossy(&bytes);
        let rewritten = rewrite_html(&text);
        return (status, out_headers, Body::from(rewritten)).into_response();
    }

    (status, out_headers, Body::from(bytes)).into_response()
}

fn copy_request_headers(
    src: &HeaderMap,
    mut dst: reqwest::RequestBuilder,
) -> reqwest::RequestBuilder {
    for (k, v) in src {
        let name = k.as_str().to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "host"
                | "connection"
                | "content-length"
                | "accept-encoding"
                | "x-orbit-superadmin"
                | "x-veyra-proxy"
        ) {
            continue;
        }
        if let Ok(val) = v.to_str() {
            dst = dst.header(k.as_str(), val);
        }
    }
    dst
}

fn rewrite_location(loc: &str) -> Option<String> {
    if loc.starts_with('/') && !loc.starts_with("/tools/veyra/") && !loc.starts_with("//") {
        return Some(format!("/tools/veyra{loc}"));
    }
    None
}

pub fn rewrite_html(html: &str) -> String {
    let mut out = html
        .replace(r#"href="/favicon.svg""#, r#"href="/tools/veyra/favicon.svg""#)
        .replace(r#"href="/favicon.ico""#, r#"href="/tools/veyra/favicon.ico""#)
        .replace(r#"src="/brand/mark.svg""#, r#"src="/tools/veyra/brand/mark.svg""#);

    const PREFIX_SHIM: &str = r#"<script>(function(){var P="/tools/veyra";var origFetch=window.fetch;function rw(u){if(typeof u!=="string")return u;if(!u.startsWith("/")||u.startsWith("//")||u.startsWith(P+"/")||u===P||u.startsWith("/api/v1/orbit/")||u.startsWith("/apps/")||u.startsWith("/master/"))return u;return P+u;}window.fetch=function(input,init){if(typeof input==="string")return origFetch.call(this,rw(input),init);return origFetch.call(this,input,init);};})();</script>"#;

    if let Some(pos) = out.find("<head>") {
        out.insert_str(pos + 6, PREFIX_SHIM);
    } else {
        out.insert_str(0, PREFIX_SHIM);
    }

    const FOOTER_SCRIPTS: &str = r#"<script src="/api/v1/orbit/session-bar.js" defer></script>"#;
    if let Some(pos) = out.rfind("</body>") {
        out.insert_str(pos, FOOTER_SCRIPTS);
    } else {
        out.push_str(FOOTER_SCRIPTS);
    }
    out
}

fn opt_env(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mints_verifiable_superadmin_ticket_and_rewrites_html() {
        let secret = "orbit-veyra-test-secret";
        let ticket = mint_ticket_with_secret(secret, "admin@circleit.dev", "Admin", 1_900_000_000)
            .expect("ticket");
        let (b64, sig) = ticket.split_once('.').expect("dot separator");
        assert_eq!(sig.len(), 64);
        let decoded = URL_SAFE_NO_PAD.decode(b64).expect("b64 decode");
        let claims: Value = serde_json::from_slice(&decoded).expect("json claims");
        assert_eq!(claims["email"], "admin@circleit.dev");
        assert_eq!(claims["role"], "superadmin");

        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(b64.as_bytes());
        assert_eq!(hex::encode(mac.finalize().into_bytes()), sig);

        let html = r#"<html><head><link href="/favicon.svg"></head><body><img src="/brand/mark.svg"></body></html>"#;
        let rewritten = rewrite_html(html);
        assert!(rewritten.contains(r#"href="/tools/veyra/favicon.svg""#));
        assert!(rewritten.contains(r#"src="/tools/veyra/brand/mark.svg""#));
        assert!(rewritten.contains(r#"window.fetch=function"#));
        assert!(rewritten.contains("/api/v1/orbit/session-bar.js"));
    }
}
