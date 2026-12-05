use std::net::IpAddr;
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
use serde::{Deserialize, Serialize};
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VeyraIpIntel {
    pub ip: String,
    pub country: Option<String>,
    pub country_code: Option<String>,
    pub city: Option<String>,
    pub subdivision: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub time_zone: Option<String>,
    pub asn: Option<String>,
    pub asn_org: Option<String>,
    pub asn_type: Option<String>,
    pub is_vpn: bool,
    pub is_proxy: bool,
    pub is_tor: bool,
    pub is_hosting: bool,
    pub is_abuser: bool,
    pub is_icloud_relay: bool,
    pub is_satellite: bool,
    pub is_bogon: bool,
    pub source: Option<String>,
}

pub struct VeyraConfig {
    pub base_url: Option<String>,
    pub sso_secret: Option<String>,
    pub api_key: Option<String>,
    pub fallback_version: String,
    http: reqwest::Client,
    version_cache: RwLock<Option<(Instant, String)>>,
}

impl VeyraConfig {
    pub fn from_env() -> Self {
        let base_url = opt_env("VEYRA_BASE_URL").map(|s| s.trim_end_matches('/').to_string());
        let sso_secret = opt_env("VEYRA_SSO_SECRET").or_else(|| opt_env("ORBIT_SSO_SECRET"));
        let api_key = opt_env("VEYRA_API_KEY");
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
            api_key,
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

    pub async fn lookup_ip(&self, ip_raw: &str) -> Option<VeyraIpIntel> {
        let addr: IpAddr = ip_raw.trim().parse().ok()?;
        let canonical = addr.to_string();
        if is_local_or_private_ip(addr) {
            return Some(VeyraIpIntel {
                ip: canonical,
                is_bogon: true,
                source: Some("local".to_string()),
                ..Default::default()
            });
        }
        let base = self.base_url.as_deref()?;
        let url = format!("{base}/api/lookup/{canonical}");
        let mut req = self
            .http
            .get(&url)
            .header("x-veyra-proxy", proxy_header_value(true));
        if let Some(ticket) = self.mint_superadmin_ticket("orbit-audit@internal", "Orbit Audit") {
            req = req.header("x-orbit-superadmin", ticket);
        }
        if let Some(key) = self.api_key.as_deref() {
            req = req.header("x-api-key", key);
        }

        match tokio::time::timeout(Duration::from_millis(1800), req.send()).await {
            Ok(Ok(resp)) if resp.status().is_success() => {
                let source = resp
                    .headers()
                    .get("x-veyra-source")
                    .and_then(|v| v.to_str().ok())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let bytes = resp.bytes().await.ok()?;
                let val = serde_json::from_slice::<Value>(&bytes).ok()?;
                Some(parse_lookup_response(&val, &canonical, source))
            }
            Ok(Ok(resp)) => {
                tracing::debug!(status = %resp.status(), ip = %canonical, "veyra lookup non-2xx");
                None
            }
            Ok(Err(err)) => {
                tracing::debug!(error = %err, ip = %canonical, "veyra lookup error");
                None
            }
            Err(_) => {
                tracing::debug!(ip = %canonical, "veyra lookup timed out");
                None
            }
        }
    }

    pub async fn probe_db_status(&self) -> Value {
        let db_name = opt_env("VEYRA_DB_NAME").unwrap_or_else(|| "db_veyra".to_string());
        let Some(base) = self.base_url.as_deref() else {
            return json!({
                "key": "veyra",
                "name": db_name,
                "app": "Veyra · GeoIP",
                "engine": "PostgreSQL + MMDB",
                "status": "unavailable",
                "size_bytes": Value::Null,
                "size_pretty": Value::Null,
                "tables": 3,
                "extensions": ["mmdb", "sqlite-cache"],
                "detail": "VEYRA_BASE_URL not configured",
                "latency_ms": Value::Null,
            });
        };

        let started = Instant::now();
        let mut stats_req = self
            .http
            .get(format!("{base}/stats"))
            .header("x-veyra-proxy", proxy_header_value(true));
        if let Some(ticket) = self.mint_superadmin_ticket("orbit-hub@internal", "Orbit Hub") {
            stats_req = stats_req.header("x-orbit-superadmin", ticket);
        }

        if let Ok(Ok(resp)) =
            tokio::time::timeout(Duration::from_millis(1500), stats_req.send()).await
            && resp.status().is_success()
            && let Ok(bytes) = resp.bytes().await
            && let Ok(val) = serde_json::from_slice::<Value>(&bytes)
        {
            let elapsed = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
            let dbs = &val["dbs"];
            let mmdb_keys = [
                "city_loaded",
                "ip2location_bin_loaded",
                "fallback_city_loaded",
                "country_loaded",
                "asn_loaded",
                "openasn_loaded",
            ];
            let loaded_mmdb = mmdb_keys
                .iter()
                .filter(|k| dbs.get(**k).and_then(Value::as_bool).unwrap_or(false))
                .count();
            let cache_entries = val
                .get("cache_entries")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            return json!({
                "key": "veyra",
                "name": db_name,
                "app": "Veyra · GeoIP",
                "engine": "PostgreSQL + MMDB",
                "status": "ok",
                "size_bytes": Value::Null,
                "size_pretty": format!("{loaded_mmdb}/6 MMDB"),
                "tables": 3,
                "extensions": ["mmdb", "sqlite-cache"],
                "detail": format!("auth/tokens PG · {loaded_mmdb}/6 MMDB · {cache_entries} cache"),
                "latency_ms": elapsed,
            });
        }

        let health_started = Instant::now();
        let health_ok = matches!(
            tokio::time::timeout(
                Duration::from_millis(1200),
                self.http.get(format!("{base}/health")).send(),
            )
            .await,
            Ok(Ok(resp)) if resp.status().is_success()
        );
        let elapsed = health_started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        if health_ok {
            json!({
                "key": "veyra",
                "name": db_name,
                "app": "Veyra · GeoIP",
                "engine": "PostgreSQL + MMDB",
                "status": "ok",
                "size_bytes": Value::Null,
                "size_pretty": "PostgreSQL",
                "tables": 3,
                "extensions": ["mmdb", "sqlite-cache"],
                "detail": "auth/tokens PG · /health OK",
                "latency_ms": elapsed,
            })
        } else {
            json!({
                "key": "veyra",
                "name": db_name,
                "app": "Veyra · GeoIP",
                "engine": "PostgreSQL + MMDB",
                "status": "unavailable",
                "size_bytes": Value::Null,
                "size_pretty": Value::Null,
                "tables": 3,
                "extensions": ["mmdb", "sqlite-cache"],
                "detail": "veyra upstream unreachable",
                "latency_ms": Value::Null,
            })
        }
    }
}

pub fn is_local_or_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || (octets[0] == 100 && (octets[1] & 0b1100_0000) == 64)
        }
        IpAddr::V6(v6) => {
            let seg0 = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || (seg0 & 0xfe00) == 0xfc00
                || (seg0 & 0xffc0) == 0xfe80
                || v6.to_ipv4_mapped()
                    .is_some_and(|v4| is_local_or_private_ip(IpAddr::V4(v4)))
        }
    }
}

fn non_empty_str(val: &Value) -> Option<String> {
    val.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn parse_lookup_response(val: &Value, fallback_ip: &str, source: Option<String>) -> VeyraIpIntel {
    let ip = non_empty_str(&val["ip"]).unwrap_or_else(|| fallback_ip.to_string());
    let privacy = &val["privacy"];
    let asn_obj = &val["asn"];
    let company_obj = &val["company"];

    VeyraIpIntel {
        ip,
        country: non_empty_str(&val["country"]),
        country_code: non_empty_str(&val["country_code"]),
        city: non_empty_str(&val["city"]),
        subdivision: non_empty_str(&val["subdivision"]),
        latitude: val["latitude"].as_f64(),
        longitude: val["longitude"].as_f64(),
        time_zone: non_empty_str(&val["time_zone"]),
        asn: non_empty_str(&asn_obj["asn"]),
        asn_org: non_empty_str(&asn_obj["name"]).or_else(|| non_empty_str(&company_obj["name"])),
        asn_type: non_empty_str(&asn_obj["type"]).or_else(|| non_empty_str(&company_obj["type"])),
        is_vpn: privacy["is_vpn"].as_bool().unwrap_or(false),
        is_proxy: privacy["is_proxy"].as_bool().unwrap_or(false),
        is_tor: privacy["is_tor"].as_bool().unwrap_or(false),
        is_hosting: privacy["is_hosting"].as_bool().unwrap_or(false),
        is_abuser: privacy["is_abuser"].as_bool().unwrap_or(false),
        is_icloud_relay: privacy["is_icloud_relay"].as_bool().unwrap_or(false),
        is_satellite: val["is_satellite"].as_bool().unwrap_or(false),
        is_bogon: privacy["is_bogon"].as_bool().unwrap_or(false),
        source,
    }
}

pub fn proxy_header_value(is_orbit_superadmin: bool) -> &'static str {
    if is_orbit_superadmin {
        "orbit"
    } else {
        "external"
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

pub fn has_veyra_session_cookie(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|raw| {
            raw.split(';').any(|part| {
                let p = part.trim();
                p.strip_prefix("veyra_session=")
                    .is_some_and(|val| !val.trim().is_empty())
            })
        })
}

pub fn is_external_api_or_auth_request(
    method: &axum::http::Method,
    path: &str,
    query: Option<&str>,
    headers: &HeaderMap,
) -> bool {
    let sub = path.strip_prefix("/tools/veyra").unwrap_or(path);
    if matches!(
        sub,
        "/login"
            | "/api/auth/login"
            | "/api/auth/logout"
            | "/api/auth/me"
            | "/health"
            | "/actuator/health"
            | "/ready"
            | "/metrics"
            | "/actuator/prometheus"
            | "/stats"
            | "/favicon.svg"
            | "/favicon.ico"
            | "/brand/mark.svg"
            | "/api/lookup"
            | "/api/tokens"
            | "/api/users"
    ) || sub.starts_with("/api/lookup/")
        || sub.starts_with("/api/tokens/")
        || sub.starts_with("/api/users/")
    {
        return true;
    }
    if sub.is_empty() || sub == "/" {
        return is_root_api_call(method, query, headers);
    }
    sub != "/ui"
}

fn is_root_api_call(method: &axum::http::Method, query: Option<&str>, headers: &HeaderMap) -> bool {
    *method == axum::http::Method::POST
        || headers.contains_key(header::AUTHORIZATION)
        || headers.contains_key("x-api-key")
        || headers.contains_key("x-geoip-address")
        || query.is_some_and(|q| q.split('&').any(|p| p.starts_with("apikey=")))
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
    let target = if is_root_api_call(req.method(), req.uri().query(), req.headers()) {
        "/"
    } else {
        "/ui"
    };
    forward(cfg, actor.map(|e| e.0), target, req).await
}

async fn proxy_path(
    State(cfg): State<Arc<VeyraConfig>>,
    actor: Option<Extension<VeyraActor>>,
    Path(rest): Path<String>,
    req: Request,
) -> Response {
    let trimmed = rest.trim_matches('/');
    if actor.is_some() && trimmed == "login" {
        return Redirect::to("/tools/veyra/").into_response();
    }
    let target_path = if trimmed.is_empty() {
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

    let is_orbit_superadmin = actor.is_some();
    let mut req_builder = cfg.http.request(method, &url);
    req_builder = copy_request_headers(&parts.headers, req_builder);
    req_builder = req_builder
        .header("accept-encoding", "identity")
        .header("x-veyra-proxy", proxy_header_value(is_orbit_superadmin));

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
        if lower == "set-cookie"
            && let Ok(raw_cookie) = value.to_str()
            && let Some(rewritten_cookie) = rewrite_set_cookie_path(raw_cookie)
            && let Ok(hv) = HeaderValue::from_str(&rewritten_cookie)
        {
            out_headers.append(header::SET_COOKIE, hv);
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
        let rewritten = rewrite_html(&text, is_orbit_superadmin);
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

pub fn rewrite_set_cookie_path(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    if let Some(idx) = lower.find("; path=/") {
        let after = idx + "; path=/".len();
        if after == raw.len() || raw.as_bytes()[after] == b';' {
            let mut out = String::with_capacity(raw.len() + 12);
            out.push_str(&raw[..idx]);
            out.push_str("; Path=/tools/veyra");
            out.push_str(&raw[after..]);
            return Some(out);
        }
    }
    None
}

pub fn rewrite_html(html: &str, include_orbit_bar: bool) -> String {
    let mut out = html
        .replace(r#"href="/favicon.svg""#, r#"href="/tools/veyra/favicon.svg""#)
        .replace(r#"href="/favicon.ico""#, r#"href="/tools/veyra/favicon.ico""#)
        .replace(r#"src="/brand/mark.svg""#, r#"src="/tools/veyra/brand/mark.svg""#)
        .replace(
            "window.location.assign('/ui')",
            "window.location.assign('/tools/veyra/ui')",
        )
        .replace(
            "window.location.assign('/login')",
            "window.location.assign('/tools/veyra/login')",
        );

    const PREFIX_SHIM: &str = r#"<script>(function(){var P="/tools/veyra";var origFetch=window.fetch;function rw(u){if(typeof u!=="string")return u;if(!u.startsWith("/")||u.startsWith("//")||u.startsWith(P+"/")||u===P||u.startsWith("/api/v1/orbit/")||u.startsWith("/apps/")||u.startsWith("/master/"))return u;return P+u;}window.fetch=function(input,init){if(typeof input==="string")return origFetch.call(this,rw(input),init);return origFetch.call(this,input,init);};})();</script>"#;

    if let Some(pos) = out.find("<head>") {
        out.insert_str(pos + 6, PREFIX_SHIM);
    } else {
        out.insert_str(0, PREFIX_SHIM);
    }

    if include_orbit_bar {
        const FOOTER_SCRIPTS: &str = r#"<script src="/api/v1/orbit/session-bar.js" defer></script>"#;
        if let Some(pos) = out.rfind("</body>") {
            out.insert_str(pos, FOOTER_SCRIPTS);
        } else {
            out.push_str(FOOTER_SCRIPTS);
        }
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

        let html = r#"<html><head><link href="/favicon.svg"></head><body><img src="/brand/mark.svg"><script>window.location.assign('/ui');window.location.assign('/login');</script></body></html>"#;
        let with_bar = rewrite_html(html, true);
        assert!(with_bar.contains(r#"href="/tools/veyra/favicon.svg""#));
        assert!(with_bar.contains(r#"src="/tools/veyra/brand/mark.svg""#));
        assert!(with_bar.contains("window.location.assign('/tools/veyra/ui')"));
        assert!(with_bar.contains("window.location.assign('/tools/veyra/login')"));
        assert!(with_bar.contains(r#"window.fetch=function"#));
        assert!(with_bar.contains("/api/v1/orbit/session-bar.js"));

        let without_bar = rewrite_html(html, false);
        assert!(!without_bar.contains("/api/v1/orbit/session-bar.js"));
        assert!(without_bar.contains("window.location.assign('/tools/veyra/ui')"));

        assert_eq!(
            rewrite_set_cookie_path("veyra_session=abc; Path=/; HttpOnly; SameSite=Lax")
                .as_deref(),
            Some("veyra_session=abc; Path=/tools/veyra; HttpOnly; SameSite=Lax")
        );

        let mut hdrs = HeaderMap::new();
        hdrs.insert(header::COOKIE, HeaderValue::from_static("veyra_session=tok123"));
        assert!(has_veyra_session_cookie(&hdrs));
        assert!(is_external_api_or_auth_request(
            &axum::http::Method::GET,
            "/tools/veyra/login",
            None,
            &HeaderMap::new()
        ));
        assert!(is_external_api_or_auth_request(
            &axum::http::Method::GET,
            "/tools/veyra/8.8.8.8",
            None,
            &HeaderMap::new()
        ));
        assert_eq!(proxy_header_value(true), "orbit");
        assert_eq!(proxy_header_value(false), "external");
        assert!(!is_external_api_or_auth_request(
            &axum::http::Method::GET,
            "/tools/veyra/",
            None,
            &HeaderMap::new()
        ));
    }

    #[test]
    fn parses_veyra_lookup_and_classifies_local_ips() {
        assert!(is_local_or_private_ip("127.0.0.1".parse().unwrap()));
        assert!(is_local_or_private_ip("10.0.1.5".parse().unwrap()));
        assert!(is_local_or_private_ip("172.18.0.4".parse().unwrap()));
        assert!(is_local_or_private_ip("192.168.1.1".parse().unwrap()));
        assert!(is_local_or_private_ip("100.64.12.1".parse().unwrap()));
        assert!(is_local_or_private_ip("::1".parse().unwrap()));
        assert!(is_local_or_private_ip("fd00::1".parse().unwrap()));
        assert!(is_local_or_private_ip("fe80::1".parse().unwrap()));
        assert!(is_local_or_private_ip("::ffff:10.10.0.1".parse().unwrap()));
        assert!(!is_local_or_private_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_local_or_private_ip("2606:4700:4700::1111".parse().unwrap()));

        let full = json!({
            "ip": "8.8.8.8",
            "country": "United States",
            "country_code": "US",
            "city": "Mountain View",
            "subdivision": "California",
            "latitude": 37.386,
            "longitude": -122.0838,
            "time_zone": "America/Los_Angeles",
            "is_satellite": false,
            "asn": {
                "asn": "AS15169",
                "name": "Google LLC",
                "type": "hosting"
            },
            "privacy": {
                "is_vpn": false,
                "is_proxy": false,
                "is_tor": false,
                "is_hosting": true,
                "is_abuser": false,
                "is_icloud_relay": false,
                "is_bogon": false
            }
        });
        let intel = parse_lookup_response(&full, "8.8.8.8", Some("cache".to_string()));
        assert_eq!(intel.country_code.as_deref(), Some("US"));
        assert_eq!(intel.city.as_deref(), Some("Mountain View"));
        assert_eq!(intel.asn.as_deref(), Some("AS15169"));
        assert_eq!(intel.asn_org.as_deref(), Some("Google LLC"));
        assert_eq!(intel.asn_type.as_deref(), Some("hosting"));
        assert!(intel.is_hosting);
        assert!(!intel.is_vpn);
        assert_eq!(intel.source.as_deref(), Some("cache"));

        let fallback = json!({
            "country": "Indonesia",
            "country_code": "ID",
            "company": {
                "name": "PT Telkom Indonesia",
                "type": "isp"
            }
        });
        let intel_fb = parse_lookup_response(&fallback, "36.80.1.2", Some("mmdb".to_string()));
        assert_eq!(intel_fb.ip, "36.80.1.2");
        assert_eq!(intel_fb.asn_org.as_deref(), Some("PT Telkom Indonesia"));
        assert_eq!(intel_fb.asn_type.as_deref(), Some("isp"));
        assert_eq!(intel_fb.source.as_deref(), Some("mmdb"));
    }
}
