use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    Router,
    body::Body,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{any, get},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::TryStreamExt;
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::sync::RwLock;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const VERSION_CACHE_TTL: Duration = Duration::from_secs(60);
const MAX_UI_BODY_BYTES: usize = 8 * 1024 * 1024;
const MAX_V1_BODY_BYTES: usize = 64 * 1024 * 1024;

pub struct PolarisConfig {
    pub base_url: Option<String>,
    pub jwt_secret: Option<Vec<u8>>,
    pub fallback_version: String,
    http: reqwest::Client,
    version_cache: RwLock<Option<(Instant, String)>>,
}

impl PolarisConfig {
    pub fn from_env() -> Self {
        let base_url = opt_env("POLARIS_BASE_URL").map(|s| s.trim_end_matches('/').to_string());
        let jwt_secret = opt_env("POLARIS_JWT_SECRET").map(|s| s.into_bytes());
        let fallback_version =
            opt_env("POLARIS_VERSION").unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .build()
            .expect("valid polaris reqwest client");
        Self {
            base_url,
            jwt_secret,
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
            self.http.get(format!("{base}/api/health")).send(),
        )
        .await
        {
            Ok(Ok(resp)) if is_readable_health_status(resp.status()) => resp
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

    pub fn mint_auth_jwt(&self) -> Option<String> {
        let secret = self.jwt_secret.as_deref()?;
        let now = chrono::Utc::now().timestamp().max(0) as u64;
        mint_jwt_with_secret(secret, now)
    }

    pub async fn probe_db_status(&self, db_name: &str, pg_size: Option<(i64, String)>) -> Value {
        let (size_bytes, size_pretty) = match pg_size.as_ref() {
            Some((b, p)) => (Some(*b), Some(p.clone())),
            None => (None, None),
        };
        let Some(base) = self.base_url.as_deref() else {
            return json!({
                "key": "polaris",
                "name": db_name,
                "app": "Polaris · LLM Router",
                "engine": "PostgreSQL",
                "status": "unavailable",
                "size_bytes": size_bytes,
                "size_pretty": size_pretty,
                "tables": 17,
                "extensions": [],
                "detail": "POLARIS_BASE_URL not configured",
                "latency_ms": Value::Null,
            });
        };

        let started = Instant::now();
        let health_val = match tokio::time::timeout(
            Duration::from_millis(1500),
            self.http.get(format!("{base}/api/health")).send(),
        )
        .await
        {
            Ok(Ok(resp)) if is_readable_health_status(resp.status()) => resp
                .bytes()
                .await
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok()),
            _ => None,
        };
        let elapsed = started.elapsed().as_millis().min(u64::MAX as u128) as u64;

        let Some(val) = health_val else {
            return json!({
                "key": "polaris",
                "name": db_name,
                "app": "Polaris · LLM Router",
                "engine": "PostgreSQL",
                "status": "unavailable",
                "size_bytes": size_bytes,
                "size_pretty": size_pretty,
                "tables": 17,
                "extensions": [],
                "detail": "polaris upstream unreachable",
                "latency_ms": Value::Null,
            });
        };

        parse_health_db_status(db_name, pg_size, &val, elapsed)
    }
}

pub(crate) fn is_readable_health_status(status: reqwest::StatusCode) -> bool {
    status.is_success() || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
}

pub(crate) fn parse_health_db_status(
    db_name: &str,
    pg_size: Option<(i64, String)>,
    val: &Value,
    elapsed_ms: u64,
) -> Value {
    let (size_bytes, size_pretty) = match pg_size {
        Some((b, p)) => (Some(b), Some(p)),
        None => (None, None),
    };
    let db_ok = match val["checks"]["db"].as_str() {
        Some(state) => state == "ok",
        None => val["ok"].as_bool() == Some(true),
    };
    let mut detail = if let (Some(active), Some(total)) = (
        val["checks"]["connections"]["active"].as_u64(),
        val["checks"]["connections"]["total"].as_u64(),
    ) {
        format!("PostgreSQL · {active}/{total} provider conn")
    } else {
        "PostgreSQL".to_string()
    };
    if let Some(open) = val["checks"]["breakers"]["open"].as_u64()
        && open > 0
    {
        detail.push_str(&format!(" · {open} breaker open"));
    }

    json!({
        "key": "polaris",
        "name": db_name,
        "app": "Polaris · LLM Router",
        "engine": "PostgreSQL",
        "status": if db_ok { "ok" } else { "unavailable" },
        "size_bytes": size_bytes,
        "size_pretty": size_pretty,
        "tables": 17,
        "extensions": [],
        "detail": detail,
        "latency_ms": elapsed_ms,
    })
}

pub fn mint_jwt_with_secret(secret: &[u8], now_secs: u64) -> Option<String> {
    if secret.is_empty() {
        return None;
    }
    let header_b64 = URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
    let payload = json!({
        "sub": "orbit-superadmin",
        "exp": now_secs.saturating_add(3600),
    });
    let payload_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).ok()?);
    let signing_input = format!("{header_b64}.{payload_b64}");
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).ok()?;
    mac.update(signing_input.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Some(format!("{signing_input}.{sig_b64}"))
}

pub fn is_public_llm_api_path(path: &str) -> bool {
    let sub = path
        .strip_prefix("/tools/polaris")
        .unwrap_or(path);
    sub == "/api/health"
        || sub == "/v1"
        || sub.starts_with("/v1/")
        || sub == "/api/v1"
        || sub.starts_with("/api/v1/")
        || sub.starts_with("/api/v1beta")
        || sub.starts_with("/v1beta")
        || sub.starts_with("/codex")
        || sub == "/responses"
        || sub == "/systemone"
}

pub fn router(cfg: Arc<PolarisConfig>) -> Router {
    let sub = Router::new()
        .route("/", any(proxy_root))
        .route("/{*rest}", any(proxy_path))
        .layer(DefaultBodyLimit::max(MAX_V1_BODY_BYTES))
        .with_state(Arc::clone(&cfg));

    Router::new()
        .route(
            "/tools/polaris",
            get(|| async { Redirect::to("/tools/polaris/") }),
        )
        .nest("/tools/polaris/", sub)
}

async fn proxy_root(State(cfg): State<Arc<PolarisConfig>>, req: Request) -> Response {
    if matches!(
        *req.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    ) {
        return Redirect::to("/tools/polaris/dashboard/").into_response();
    }
    forward(cfg, "/dashboard/", req).await
}

async fn proxy_path(
    State(cfg): State<Arc<PolarisConfig>>,
    Path(rest): Path<String>,
    req: Request,
) -> Response {
    let target_path = if rest.trim_matches('/').is_empty() {
        "/dashboard/".to_string()
    } else {
        format!("/{rest}")
    };
    forward(cfg, &target_path, req).await
}

async fn forward(cfg: Arc<PolarisConfig>, target_path: &str, req: Request) -> Response {
    let Some(base) = cfg.base_url.as_deref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(json!({ "error": "POLARIS_BASE_URL not configured" })),
        )
            .into_response();
    };

    let streaming = is_public_llm_api_path(target_path);
    let (parts, body) = req.into_parts();
    let method = match reqwest::Method::from_bytes(parts.method.as_str().as_bytes()) {
        Ok(m) => m,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let is_head = method == reqwest::Method::HEAD;
    let query = parts
        .uri
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let url = format!("{base}{target_path}{query}");

    let mut req_builder = cfg.http.request(method.clone(), &url);
    req_builder = copy_request_headers(&parts.headers, req_builder, streaming);

    if !streaming && let Some(jwt) = cfg.mint_auth_jwt() {
        let merged_cookie = merge_auth_cookie(&parts.headers, &jwt);
        req_builder = req_builder.header(header::COOKIE, merged_cookie);
    }

    if streaming {
        if !matches!(
            method,
            reqwest::Method::GET | reqwest::Method::HEAD | reqwest::Method::OPTIONS
        ) {
            let stream = body.into_data_stream().map_err(std::io::Error::other);
            req_builder = req_builder.body(reqwest::Body::wrap_stream(stream));
        }
    } else {
        req_builder = req_builder.header("accept-encoding", "identity");
        let body_bytes = match axum::body::to_bytes(body, MAX_UI_BODY_BYTES).await {
            Ok(b) => b,
            Err(_) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        };
        if !body_bytes.is_empty() {
            req_builder = req_builder.body(body_bytes);
        }
    }

    let upstream_resp = match req_builder.send().await {
        Ok(r) => r,
        Err(err) => {
            tracing::warn!(error = %err, %url, "polaris tool proxy error");
            return (
                StatusCode::BAD_GATEWAY,
                axum::Json(json!({ "error": "Polaris service unavailable" })),
            )
                .into_response();
        }
    };

    let status = StatusCode::from_u16(upstream_resp.status().as_u16())
        .unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = upstream_resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let is_rewritable = !streaming
        && !is_head
        && (content_type.starts_with("text/html")
            || content_type.contains("javascript")
            || content_type.starts_with("text/css")
            || (content_type.starts_with("text/plain") && target_path.ends_with(".txt")));
    let mut out_headers = HeaderMap::new();

    for (name, value) in upstream_resp.headers() {
        let lower = name.as_str().to_ascii_lowercase();
        if is_rewritable
            && matches!(
                lower.as_str(),
                "connection" | "transfer-encoding" | "content-length" | "content-encoding"
            )
        {
            continue;
        }
        if !is_rewritable && matches!(lower.as_str(), "connection" | "transfer-encoding") {
            continue;
        }
        if !streaming
            && lower == "location"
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

    if is_head {
        return (status, out_headers, Body::empty()).into_response();
    }

    if !is_rewritable {
        let stream = upstream_resp.bytes_stream().map_err(std::io::Error::other);
        return (status, out_headers, Body::from_stream(stream)).into_response();
    }

    let bytes = match upstream_resp.bytes().await {
        Ok(b) => b,
        Err(_) => return StatusCode::BAD_GATEWAY.into_response(),
    };

    if content_type.starts_with("text/html") {
        let text = String::from_utf8_lossy(&bytes);
        return (status, out_headers, Body::from(rewrite_html(&text))).into_response();
    }
    if content_type.contains("javascript") {
        let text = String::from_utf8_lossy(&bytes);
        return (status, out_headers, Body::from(rewrite_js(&text))).into_response();
    }
    if content_type.starts_with("text/css") {
        let text = String::from_utf8_lossy(&bytes);
        let is_theme_css = target_path.ends_with("polaris-theme.css");
        return (status, out_headers, Body::from(rewrite_css(&text, is_theme_css))).into_response();
    }
    let text = String::from_utf8_lossy(&bytes);
    (status, out_headers, Body::from(rewrite_rsc_txt(&text))).into_response()
}

fn copy_request_headers(
    src: &HeaderMap,
    mut dst: reqwest::RequestBuilder,
    keep_cookie: bool,
) -> reqwest::RequestBuilder {
    for (k, v) in src {
        let name = k.as_str().to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "host" | "connection" | "content-length" | "transfer-encoding"
        ) {
            continue;
        }
        if !keep_cookie && (name == "cookie" || name == "accept-encoding") {
            continue;
        }
        if let Ok(val) = v.to_str() {
            dst = dst.header(k.as_str(), val);
        }
    }
    dst
}

fn merge_auth_cookie(src: &HeaderMap, jwt: &str) -> String {
    let mut pairs: Vec<String> = Vec::new();
    for val in src.get_all(header::COOKIE) {
        let Ok(raw) = val.to_str() else { continue };
        for part in raw.split(';') {
            let trimmed = part.trim();
            if trimmed.is_empty() || trimmed.starts_with("auth_token=") {
                continue;
            }
            pairs.push(trimmed.to_string());
        }
    }
    pairs.push(format!("auth_token={jwt}"));
    pairs.join("; ")
}

pub fn rewrite_location(loc: &str) -> Option<String> {
    if loc.starts_with('/') && !loc.starts_with("/tools/polaris") && !loc.starts_with("//") {
        return Some(format!("/tools/polaris{loc}"));
    }
    None
}

const FONT_LOADED_SAFE_BODY: &str = "var m='24px '+String.fromCharCode(34)+'Material Symbols Outlined'+String.fromCharCode(34);var k=function(){if(d.fonts.check(m)){f();return;}d.fonts.load(m).then(function(ls){if(ls&&ls.length){f();}else{setTimeout(k,150);}}).catch(function(){});};d.fonts.ready.then(k);window.addEventListener('load',k,{once:true});";

fn rewrite_font_loaded_guard(input: &str) -> String {
    input
        .replace(
            r#"d.fonts.load('24px "Material Symbols Outlined"').then(f).catch(f);setTimeout(f,3000)"#,
            FONT_LOADED_SAFE_BODY,
        )
        .replace(
            r#"d.fonts.load('24px \"Material Symbols Outlined\"').then(f).catch(f);setTimeout(f,3000)"#,
            FONT_LOADED_SAFE_BODY,
        )
        .replace(
            r#"d.fonts.load('24px \\\"Material Symbols Outlined\\\"').then(f).catch(f);setTimeout(f,3000)"#,
            FONT_LOADED_SAFE_BODY,
        )
}

pub fn rewrite_html(html: &str) -> String {
    let mut out = rewrite_font_loaded_guard(
        &html
            .replace(r#"href="/_next/"#, r#"href="/tools/polaris/_next/"#)
            .replace(r#"src="/_next/"#, r#"src="/tools/polaris/_next/"#)
            .replace(r#"src="/dashboard/"#, r#"src="/tools/polaris/dashboard/"#)
            .replace(r#"href="/dashboard"#, r#"href="/tools/polaris/dashboard"#)
            .replace(r#"href="/login"#, r#"href="/tools/polaris/login"#)
            .replace(r#"href="/favicon"#, r#"href="/tools/polaris/favicon"#)
            .replace(r#"src="/favicon"#, r#"src="/tools/polaris/favicon"#)
            .replace(r#"src="/providers/"#, r#"src="/tools/polaris/providers/"#)
            .replace(r#"\"/_next/"#, r#"\"/tools/polaris/_next/"#)
            .replace(r#"\"/providers/"#, r#"\"/tools/polaris/providers/"#)
            .replace(r#"\"/favicon"#, r#"\"/tools/polaris/favicon"#)
            .replace("localStorage.getItem('theme')", "localStorage.getItem('polaris.theme')"),
    );

    const CLIENT_SHIM: &str = concat!(
        r#"<link rel="preload" href="/tools/polaris/_next/static/media/material-symbols-outlined.ec1fa111.woff2" as="font" type="font/woff2" crossorigin=""/>"#,
        "<script>(function(){",
        "var P='/tools/polaris';",
        "function rwPath(p){",
        "if(!p.startsWith('/')||p.startsWith('//')||p.startsWith(P+'/')||p===P||p.startsWith(P+'?')||p.startsWith(P+'#')||p.startsWith('/api/v1/orbit/')||p.startsWith('/apps/')||p.startsWith('/master/'))return p;",
        "return P+p;",
        "}",
        "function rw(u){",
        "if(typeof u!=='string')return u;",
        "if(u.startsWith('/'))return rwPath(u);",
        "var o=location.origin;",
        "if(u.startsWith(o+'/'))return o+rwPath(u.slice(o.length));",
        "return u;",
        "}",
        "var oFetch=window.fetch;",
        "if(oFetch){window.fetch=function(i,o){if(typeof i==='string')return oFetch.call(this,rw(i),o);if(i instanceof URL&&i.origin===location.origin){var np=rwPath(i.pathname);if(np!==i.pathname){var u2=new URL(i.href);u2.pathname=np;return oFetch.call(this,u2,o);}}if(typeof Request!=='undefined'&&i instanceof Request){var nu=rw(i.url);if(nu!==i.url)return oFetch.call(this,new Request(nu,i),o);}return oFetch.call(this,i,o);};}",
        "var oOpen=XMLHttpRequest.prototype.open;",
        "XMLHttpRequest.prototype.open=function(m,u){var args=Array.prototype.slice.call(arguments);args[1]=rw(u);return oOpen.apply(this,args);};",
        "var OrigES=window.EventSource;",
        "if(OrigES){window.EventSource=function(u,c){return new OrigES(rw(u),c);};window.EventSource.prototype=OrigES.prototype;}",
        "var oPush=history.pushState,oRep=history.replaceState;",
        "history.pushState=function(s,t,u){if(typeof u==='string')u=rw(u);return oPush.call(this,s,t,u);};",
        "history.replaceState=function(s,t,u){if(typeof u==='string')u=rw(u);return oRep.call(this,s,t,u);};",
        "})();</script>"
    );

    if let Some(pos) = out.find("<head>") {
        out.insert_str(pos + 6, CLIENT_SHIM);
    } else {
        out.insert_str(0, CLIENT_SHIM);
    }

    const FOOTER_SCRIPTS: &str = r#"<script src="/api/v1/orbit/session-bar.js" defer></script>"#;
    if let Some(pos) = out.rfind("</body>") {
        out.insert_str(pos, FOOTER_SCRIPTS);
    } else {
        out.push_str(FOOTER_SCRIPTS);
    }
    out
}

pub fn rewrite_rsc_txt(txt: &str) -> String {
    rewrite_font_loaded_guard(
        &txt.replace(r#""/_next/"#, r#""/tools/polaris/_next/"#)
            .replace(r#""/providers/"#, r#""/tools/polaris/providers/"#)
            .replace(r#""/favicon"#, r#""/tools/polaris/favicon"#)
            .replace("localStorage.getItem('theme')", "localStorage.getItem('polaris.theme')"),
    )
}

pub fn rewrite_js(js: &str) -> String {
    js.replace(r#"d.p="/_next/""#, r#"d.p="/tools/polaris/_next/""#)
        .replace(r#"addPathPrefix)(e,"")"#, r#"addPathPrefix)(e,"/tools/polaris")"#)
        .replace(r#"pathHasPrefix)(e,"")"#, r#"pathHasPrefix)(e,"/tools/polaris")"#)
        .replace(
            r#"function n(e){return e}Object.defineProperty(t,"__esModule",{value:!0}),Object.defineProperty(t,"removeBasePath""#,
            r#"function n(e){return typeof e==="string"&&e.startsWith("/tools/polaris")?(e.slice(14)||"/"):e}Object.defineProperty(t,"__esModule",{value:!0}),Object.defineProperty(t,"removeBasePath""#,
        )
        .replace(
            r#"/^\/dashboard(?:\/|$)/"#,
            r#"/^(?:\/tools\/polaris)?\/dashboard(?:\/|$)/"#,
        )
        .replace(
            r#"window.location.replace('/login')"#,
            r#"window.location.replace('/tools/polaris/login')"#,
        )
        .replace(
            r#"window.location.assign("/login")"#,
            r#"window.location.assign("/tools/polaris/login")"#,
        )
        .replace(
            r#"window.location.assign("/dashboard")"#,
            r#"window.location.assign("/tools/polaris/dashboard")"#,
        )
        .replace(
            r#"window.location.pathname.indexOf("/login") === 0"#,
            r#"(window.location.pathname.endsWith("/login")||window.location.pathname.indexOf("/tools/polaris/login")===0)"#,
        )
        .replace(r#"storageKey:"theme""#, r#"storageKey:"polaris.theme""#)
        .replace(
            r#"'/api/auth/session'"#,
            r#"'/tools/polaris/api/auth/session'"#,
        )
        .replace(r#"src="/favicon.svg""#, r#"src="/tools/polaris/favicon.svg""#)
        .replace(r#""/favicon.svg""#, r#""/tools/polaris/favicon.svg""#)
        .replace(r#""/providers/"#, r#""/tools/polaris/providers/"#)
        .replace(r#"'/providers/"#, r#"'/tools/polaris/providers/"#)
        .replace("`/providers/", "`/tools/polaris/providers/")
        .replace(
            r#"pathname.indexOf("/login")"#,
            r#"pathname.indexOf("/tools/polaris/login")"#,
        )
        .replace(
            r#"href="/dashboard/""#,
            r#"href="/tools/polaris/dashboard/""#,
        )
        .replace(
            r#"href="/dashboard""#,
            r#"href="/tools/polaris/dashboard""#,
        )
}

pub fn rewrite_css(css: &str, append_light_fix: bool) -> String {
    let mut out = css
        .replace("url(/_next/", "url(/tools/polaris/_next/")
        .replace(",.neu-inset{", ",.dark .neu-inset{");
    if out.contains(".material-symbols-outlined") {
        out.push_str("\nhtml:not(.fonts-loaded) .material-symbols-outlined{opacity:0!important;display:inline-block;width:1em;height:1em;overflow:hidden;vertical-align:middle;}\n");
    }
    if append_light_fix {
        out.push_str("\nhtml:not(.dark) .neu-inset{background-color:var(--color-surface-2);box-shadow:var(--shadow-soft);border-color:var(--color-border);}\n");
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
    fn mints_hs256_jwt_compatible_with_polaris() {
        let secret = b"polaris-test-jwt-secret";
        let jwt = mint_jwt_with_secret(secret, 1_900_000_000).expect("jwt");
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        let hdr: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
        let pay: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(hdr["alg"], "HS256");
        assert_eq!(pay["sub"], "orbit-superadmin");
        assert_eq!(pay["exp"], 1_900_003_600);

        let sig = URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
        let mut mac = Hmac::<Sha256>::new_from_slice(secret).unwrap();
        mac.update(format!("{}.{}", parts[0], parts[1]).as_bytes());
        assert!(mac.verify_slice(&sig).is_ok());
    }

    #[test]
    fn identifies_public_llm_api_routes_and_rewrites_assets() {
        assert!(is_public_llm_api_path("/tools/polaris/v1/chat/completions"));
        assert!(is_public_llm_api_path("/tools/polaris/v1/models"));
        assert!(is_public_llm_api_path("/tools/polaris/api/v1/messages"));
        assert!(is_public_llm_api_path("/tools/polaris/api/health"));
        assert!(!is_public_llm_api_path("/tools/polaris/dashboard"));
        assert!(!is_public_llm_api_path("/tools/polaris/api/providers"));

        assert_eq!(
            rewrite_location("/dashboard/providers").as_deref(),
            Some("/tools/polaris/dashboard/providers")
        );
        let js = rewrite_js(
            r#"d.p="/_next/";addPathPrefix)(e,"");storageKey:"theme";src="/providers/codex.png";window.location.assign("/dashboard");"#,
        );
        assert!(js.contains(r#"d.p="/tools/polaris/_next/""#));
        assert!(js.contains(r#"addPathPrefix)(e,"/tools/polaris")"#));
        assert!(js.contains(r#"storageKey:"polaris.theme""#));
        assert!(js.contains(r#""/tools/polaris/providers/codex.png""#));
        assert!(js.contains(r#"window.location.assign("/tools/polaris/dashboard")"#));

        let html = rewrite_html(
            r#"<html><head></head><body><script>localStorage.getItem('theme')</script><script src="/dashboard/session.js"></script><script>self.__next_f.push([1,"{\"href\":\"/_next/static/css/app.css\",\"src\":\"/providers/x.svg\"}"])</script></body></html>"#,
        );
        assert!(html.contains(r#"src="/tools/polaris/dashboard/session.js""#));
        assert!(html.contains(r#"\"/tools/polaris/_next/static/css/app.css"#));
        assert!(html.contains(r#"\"/tools/polaris/providers/x.svg"#));
        assert!(html.contains("localStorage.getItem('polaris.theme')"));
        assert!(html.contains("i instanceof URL&&i.origin===location.origin"));
        assert!(html.contains("u.startsWith(o+'/')"));
        assert!(html.contains("i instanceof Request"));

        let rsc = rewrite_rsc_txt(
            r#"1:["$","link",{"href":"/_next/static/css/a.css"}]\n2:{"src":"/providers/a.png","fn":"localStorage.getItem('theme')"}"#,
        );
        assert!(rsc.contains(r#""/tools/polaris/_next/static/css/a.css""#));
        assert!(rsc.contains(r#""/tools/polaris/providers/a.png""#));
        assert!(rsc.contains("localStorage.getItem('polaris.theme')"));

        let css = rewrite_css(r#"@font-face{src:url(/_next/static/a.woff2)}.material-symbols-outlined{opacity:0}.dark pre,.neu-inset{background:#0e0e12}"#, true);
        assert!(css.contains("url(/tools/polaris/_next/static/a.woff2)"));
        assert!(css.contains(",.dark .neu-inset{"));
        assert!(css.contains("html:not(.dark) .neu-inset{"));
        assert!(css.contains("html:not(.fonts-loaded) .material-symbols-outlined{opacity:0!important;display:inline-block;width:1em;height:1em;overflow:hidden;vertical-align:middle;}"));

        let html_fonts = rewrite_html(
            r#"<html><head><script>var d=document,r=d.documentElement,f=function(){r.classList.add('fonts-loaded')};if(d.fonts&&d.fonts.load){d.fonts.load('24px "Material Symbols Outlined"').then(f).catch(f);setTimeout(f,3000)}else{f()}</script></head><body><script>d.fonts.load('24px \"Material Symbols Outlined\"').then(f).catch(f);setTimeout(f,3000)</script><script>self.__next_f.push([1,"{\"__html\":\"d.fonts.load('24px \\\"Material Symbols Outlined\\\"').then(f).catch(f);setTimeout(f,3000)\"}"])</script></body></html>"#,
        );
        assert!(html_fonts.contains(r#"href="/tools/polaris/_next/static/media/material-symbols-outlined.ec1fa111.woff2" as="font""#));
        assert!(!html_fonts.contains("setTimeout(f,3000)"));
        assert!(html_fonts.contains("if(ls&&ls.length){f();}"));

        let rsc_fonts = rewrite_rsc_txt(
            r#"0:{"__html":"if(d.fonts&&d.fonts.load){d.fonts.load('24px \"Material Symbols Outlined\"').then(f).catch(f);setTimeout(f,3000)}else{f()}"}"#,
        );
        assert!(!rsc_fonts.contains("setTimeout(f,3000)"));
        assert!(rsc_fonts.contains("if(ls&&ls.length){f();}"));
    }

    #[test]
    fn parses_polaris_health_on_ok_degraded_and_db_error() {
        assert!(is_readable_health_status(reqwest::StatusCode::OK));
        assert!(is_readable_health_status(reqwest::StatusCode::SERVICE_UNAVAILABLE));
        assert!(!is_readable_health_status(reqwest::StatusCode::BAD_GATEWAY));
        assert!(!is_readable_health_status(reqwest::StatusCode::NOT_FOUND));

        let healthy = json!({
            "ok": true,
            "degraded": false,
            "checks": {
                "db": "ok",
                "connections": { "active": 14, "total": 21 },
                "breakers": { "open": 0, "halfOpen": 0, "preTrip": 0, "total": 1 }
            }
        });
        let ok_res = parse_health_db_status("db_orbit_polaris", None, &healthy, 8);
        assert_eq!(ok_res["status"], "ok");
        assert_eq!(ok_res["detail"], "PostgreSQL · 14/21 provider conn");

        let degraded = json!({
            "ok": false,
            "degraded": true,
            "checks": {
                "db": "ok",
                "connections": { "active": 14, "total": 21 },
                "breakers": { "open": 1, "halfOpen": 0, "preTrip": 0, "total": 1 }
            }
        });
        let deg_res = parse_health_db_status(
            "db_orbit_polaris",
            Some((177_209_344, "169 MB".to_string())),
            &degraded,
            12,
        );
        assert_eq!(deg_res["status"], "ok");
        assert_eq!(
            deg_res["detail"],
            "PostgreSQL · 14/21 provider conn · 1 breaker open"
        );
        assert_eq!(deg_res["size_pretty"], "169 MB");
        assert_eq!(deg_res["latency_ms"], 12);

        let db_err = json!({
            "ok": false,
            "checks": { "db": "error" }
        });
        let err_res = parse_health_db_status("db_orbit_polaris", None, &db_err, 5);
        assert_eq!(err_res["status"], "unavailable");

        let legacy = json!({ "ok": true });
        let legacy_res = parse_health_db_status("db_orbit_polaris", None, &legacy, 4);
        assert_eq!(legacy_res["status"], "ok");
    }
}
