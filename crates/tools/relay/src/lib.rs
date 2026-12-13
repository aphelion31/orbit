//! Orbit reverse proxy for the standalone Relay payment webhook service.
//!
//! Two lanes share one forwarder. Provider callbacks (`/tools/relay/webhooks/**`) and the health
//! probe are public and pass through untouched, because the provider signature is their proof.
//! Everything else is the dashboard and admin API: the Orbit host admits SuperAdmins only, and this
//! crate swaps the browser credentials for Relay's admin bearer token.
//!
//! Relay knows its own public prefix (`RELAY_PUBLIC_URL`), so no response body is rewritten.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{any, get},
};
use serde_json::{Value, json};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DB_NAME: &str = "db_orbit_relay";

const MOUNT: &str = "/tools/relay";
/// Largest request body forwarded to Relay. Provider callbacks and dashboard forms are far smaller.
const BODY_LIMIT: usize = 1024 * 1024;

pub struct RelayConfig {
    base_url: Option<String>,
    admin_token: Option<String>,
    http: reqwest::Client,
}

impl RelayConfig {
    pub fn from_env() -> Self {
        let env = |name| std::env::var(name).ok().filter(|v: &String| !v.trim().is_empty());
        Self {
            base_url: env("RELAY_BASE_URL").map(|v| v.trim().trim_end_matches('/').to_string()),
            admin_token: env("RELAY_ADMIN_TOKEN").map(|v| v.trim().to_string()),
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(30))
                .build()
                .expect("valid relay client"),
        }
    }

    pub fn is_configured(&self) -> bool {
        self.base_url.is_some()
    }

    /// Database card for the Orbit hub. Relay owns its database, so liveness comes from its health probe.
    pub async fn probe_db_status(&self, pg_size: Option<(i64, String)>) -> Value {
        let started = Instant::now();
        let healthy = match &self.base_url {
            Some(base) => self
                .http
                .get(format!("{base}/health"))
                .timeout(Duration::from_millis(1500))
                .send()
                .await
                .is_ok_and(|res| res.status().is_success()),
            None => false,
        };
        let (size_bytes, size_pretty) = pg_size.unzip();
        json!({
            "key": "relay",
            "name": DB_NAME,
            "app": "Relay · Payment Webhooks",
            "engine": "PostgreSQL",
            "status": if healthy { "ok" } else { "unavailable" },
            "size_bytes": size_bytes,
            "size_pretty": size_pretty,
            "tables": Value::Null,
            "extensions": [],
            "detail": if healthy { "Relay health check passed" } else { "Relay health check failed" },
            "latency_ms": healthy.then(|| started.elapsed().as_millis() as u64),
        })
    }
}

/// Paths that reach Relay without an Orbit session. The host auth gate and the forwarder both use it.
pub fn is_public_path(path: &str) -> bool {
    path == "/tools/relay/health" || path.starts_with("/tools/relay/webhooks/")
}

pub fn router(cfg: Arc<RelayConfig>) -> Router {
    Router::new()
        .route(MOUNT, get(|| async { Redirect::to("/tools/relay/") }))
        .route("/tools/relay/", any(forward))
        .route("/tools/relay/{*rest}", any(forward))
        .with_state(cfg)
}

/// Hop-by-hop headers, plus any header the `Connection` header names.
fn is_hop_header(headers: &HeaderMap, name: &str) -> bool {
    matches!(
        name,
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    ) || headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|v| v.trim().eq_ignore_ascii_case(name))
}

/// Headers sent to Relay. Orbit cookies never leave Orbit. The public lane keeps the provider's
/// own `Authorization`, the gated lane replaces it with the admin token.
fn upstream_headers(src: &HeaderMap, public: bool, token: Option<&str>) -> Option<HeaderMap> {
    let mut out = HeaderMap::new();
    for (name, value) in src {
        let dropped = is_hop_header(src, name.as_str())
            || name == header::HOST
            || name == header::COOKIE
            || name == header::CONTENT_LENGTH
            || (!public && name == header::AUTHORIZATION);
        if !dropped {
            out.append(name.clone(), value.clone());
        }
    }
    if !public {
        let mut value = HeaderValue::from_str(&format!("Bearer {}", token?)).ok()?;
        value.set_sensitive(true);
        out.insert(header::AUTHORIZATION, value);
    }
    Some(out)
}

async fn forward(State(cfg): State<Arc<RelayConfig>>, req: Request) -> Response {
    let Some(base) = &cfg.base_url else {
        return (StatusCode::SERVICE_UNAVAILABLE, "Relay is not configured").into_response();
    };
    let (parts, body) = req.into_parts();
    let public = is_public_path(parts.uri.path());
    let Some(headers) = upstream_headers(&parts.headers, public, cfg.admin_token.as_deref()) else {
        return (StatusCode::SERVICE_UNAVAILABLE, "Relay admin token is not configured").into_response();
    };

    let target = parts.uri.path_and_query().map_or("/", |p| p.as_str());
    let target = target.strip_prefix(MOUNT).unwrap_or("/");
    let Ok(url) = reqwest::Url::parse(&format!("{base}{target}")) else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    // The gate matched the raw path. Dot segments, backslashes and encoded separators are resolved
    // here or by Relay, so a public URL must still be public after normalisation.
    let raw = target.to_ascii_lowercase();
    let stays_public = url.path() == "/health" || url.path().starts_with("/webhooks/");
    if public && (!stays_public || ["%2f", "%5c", "%2e"].iter().any(|enc| raw.contains(enc))) {
        return StatusCode::BAD_REQUEST.into_response();
    }

    let Ok(bytes) = axum::body::to_bytes(body, BODY_LIMIT).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let Ok(upstream) = cfg
        .http
        .request(parts.method, url)
        .headers(headers)
        .body(bytes)
        .send()
        .await
    else {
        return (StatusCode::BAD_GATEWAY, "Relay service unavailable").into_response();
    };

    let status = upstream.status();
    let mut headers = HeaderMap::new();
    for (name, value) in upstream.headers() {
        if !is_hop_header(upstream.headers(), name.as_str()) {
            headers.append(name.clone(), value.clone());
        }
    }
    (status, headers, Body::from_stream(upstream.bytes_stream())).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_webhooks_and_health_are_public() {
        for path in [
            "/tools/relay/webhooks/midtrans",
            "/tools/relay/webhooks/doku/sandbox/v1.0/debit/notify",
            "/tools/relay/health",
        ] {
            assert!(is_public_path(path), "{path}");
        }
        for path in [
            "/tools/relay",
            "/tools/relay/",
            "/tools/relay/webhooks",
            "/tools/relay/api/channels",
            "/tools/relay/c/doku/sandbox/activity",
            "/tools/relay/static/app.css",
            "/tools/relay/healthz",
        ] {
            assert!(!is_public_path(path), "{path}");
        }
    }

    #[test]
    fn headers_follow_the_lane() {
        let mut src = HeaderMap::new();
        src.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer provider"));
        src.insert(header::COOKIE, HeaderValue::from_static("session=secret"));
        src.insert(header::HOST, HeaderValue::from_static("orbit.example"));
        src.insert("x-signature", HeaderValue::from_static("signature"));

        let public = upstream_headers(&src, true, None).unwrap();
        assert_eq!(public[header::AUTHORIZATION], "Bearer provider");
        assert_eq!(public["x-signature"], "signature");
        assert!(!public.contains_key(header::COOKIE));
        assert!(!public.contains_key(header::HOST));

        let gated = upstream_headers(&src, false, Some("admin")).unwrap();
        assert_eq!(gated[header::AUTHORIZATION], "Bearer admin");
        assert!(!gated.contains_key(header::COOKIE));

        assert!(
            upstream_headers(&src, false, None).is_none(),
            "gated lane needs the admin token"
        );
    }

    /// Starts a stub Relay that echoes what it received, and the proxy in front of it.
    async fn proxy() -> String {
        async fn serve(app: Router) -> String {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            address
        }
        let echo = |req: Request| async move {
            let header = |name| req.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("-");
            format!(
                "{} {} auth={} cookie={}",
                req.method(),
                req.uri(),
                header("authorization"),
                header("cookie")
            )
        };
        let upstream = serve(Router::new().fallback(echo)).await;
        let cfg = RelayConfig {
            base_url: Some(upstream),
            admin_token: Some("admin-token".into()),
            http: reqwest::Client::new(),
        };
        serve(router(Arc::new(cfg))).await
    }

    #[tokio::test]
    async fn forwards_each_lane_and_rejects_escapes_from_the_public_lane() {
        let proxy = proxy().await;
        let http = reqwest::Client::new();
        let send = |method: reqwest::Method, path: &str| {
            http.request(method, format!("{proxy}{path}"))
                .header("authorization", "Bearer provider")
                .header("cookie", "orbit=secret")
                .send()
        };

        let public = send(reqwest::Method::POST, "/tools/relay/webhooks/midtrans?x=1")
            .await
            .unwrap();
        assert_eq!(
            public.text().await.unwrap(),
            "POST /webhooks/midtrans?x=1 auth=Bearer provider cookie=-"
        );

        let gated = send(reqwest::Method::GET, "/tools/relay/c/doku/sandbox/activity")
            .await
            .unwrap();
        assert_eq!(
            gated.text().await.unwrap(),
            "GET /c/doku/sandbox/activity auth=Bearer admin-token cookie=-"
        );

        // reqwest would normalise these itself, so they are sent as raw request lines.
        for path in [
            "/tools/relay/webhooks/../api/channels",
            "/tools/relay/webhooks/%2e%2e/api/channels",
            "/tools/relay/webhooks/..%2fapi/channels",
            "/tools/relay/webhooks/..%5Capi/channels",
        ] {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut socket = tokio::net::TcpStream::connect(proxy.trim_start_matches("http://"))
                .await
                .unwrap();
            let request = format!("GET {path} HTTP/1.1\r\nHost: orbit\r\nConnection: close\r\n\r\n");
            socket.write_all(request.as_bytes()).await.unwrap();
            let mut response = String::new();
            socket.read_to_string(&mut response).await.unwrap();
            assert!(response.starts_with("HTTP/1.1 400 "), "{path}: {response}");
        }
    }
}
