//! Orbit reverse proxy for the standalone Strata service (an rclone web GUI in its own container).
//!
//! Strata runs `rclone rcd`, which serves both the single-page app and the RC API from the root of
//! one port. Every request under `/tools/strata/` is gated by the Orbit host, so there is no public
//! lane here. The forwarder strips the mount prefix, swaps the browser session for Strata's basic
//! auth credentials, and streams both bodies so large uploads and long RC calls are not buffered.
//!
//! Strata's SPA uses relative asset URLs and a hash router, so no response body is rewritten.

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{any, get},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use futures_util::TryStreamExt as _;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const MOUNT: &str = "/tools/strata";

pub struct StrataConfig {
    base_url: Option<String>,
    rc_user: Option<String>,
    rc_pass: Option<String>,
    http: reqwest::Client,
}

impl StrataConfig {
    pub fn from_env() -> Self {
        let env = |name| std::env::var(name).ok().filter(|v: &String| !v.trim().is_empty());
        Self {
            base_url: env("STRATA_BASE_URL").map(|v| v.trim().trim_end_matches('/').to_string()),
            rc_user: env("STRATA_RC_USER").map(|v| v.trim().to_string()),
            rc_pass: env("STRATA_RC_PASS"),
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(5))
                // No total timeout: RC calls such as `operations/copy` can run for minutes.
                .build()
                .expect("valid strata client"),
        }
    }

    /// Strata is usable only when its address and basic auth credentials are both present.
    pub fn is_configured(&self) -> bool {
        self.base_url.is_some() && self.basic_auth_value().is_some()
    }

    /// `Basic base64(user:pass)` for the RC API, or `None` when either credential is missing.
    fn basic_auth_value(&self) -> Option<String> {
        let user = self.rc_user.as_deref()?;
        let pass = self.rc_pass.as_deref()?;
        Some(format!("Basic {}", STANDARD.encode(format!("{user}:{pass}"))))
    }
}

pub fn router(cfg: Arc<StrataConfig>) -> Router {
    Router::new()
        .route(MOUNT, get(|| async { Redirect::to("/tools/strata/") }))
        .route("/tools/strata/", any(forward))
        .route("/tools/strata/{*rest}", any(forward))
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

/// Headers sent to Strata. Orbit cookies and the browser's own `Authorization` never leave Orbit.
/// Strata's basic auth header replaces them, marked sensitive so it stays out of debug logs.
fn upstream_headers(src: &HeaderMap, basic_auth: Option<&str>) -> Option<HeaderMap> {
    let mut out = HeaderMap::new();
    for (name, value) in src {
        let dropped = is_hop_header(src, name.as_str())
            || name == header::HOST
            || name == header::COOKIE
            || name == header::CONTENT_LENGTH
            || name == header::AUTHORIZATION;
        if !dropped {
            out.append(name.clone(), value.clone());
        }
    }
    let mut value = HeaderValue::from_str(basic_auth?).ok()?;
    value.set_sensitive(true);
    out.insert(header::AUTHORIZATION, value);
    Some(out)
}

/// Upstream path and query for a request under the mount, e.g. `/tools/strata/api?x=1` -> `/api?x=1`.
fn upstream_target(uri: &axum::http::Uri) -> String {
    let full = uri.path_and_query().map_or("/", |p| p.as_str());
    match full.strip_prefix(MOUNT) {
        Some(rest) if rest.starts_with('/') => rest.to_string(),
        _ => "/".to_string(),
    }
}

async fn forward(State(cfg): State<Arc<StrataConfig>>, req: Request) -> Response {
    let Some(base) = &cfg.base_url else {
        return (StatusCode::SERVICE_UNAVAILABLE, "Strata is not configured").into_response();
    };
    let Some(auth) = cfg.basic_auth_value() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Strata RC credentials are not configured",
        )
            .into_response();
    };
    let (parts, body) = req.into_parts();
    let Some(headers) = upstream_headers(&parts.headers, Some(&auth)) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Strata RC credentials are not configured",
        )
            .into_response();
    };

    let target = upstream_target(&parts.uri);
    let Ok(url) = reqwest::Url::parse(&format!("{base}{target}")) else {
        return StatusCode::BAD_GATEWAY.into_response();
    };

    // Stream the request body straight through: uploads can be many gigabytes.
    let stream = body.into_data_stream();
    let Ok(upstream) = cfg
        .http
        .request(parts.method, url)
        .headers(headers)
        .body(reqwest::Body::wrap_stream(stream))
        .send()
        .await
    else {
        return (StatusCode::BAD_GATEWAY, "Strata service unavailable").into_response();
    };

    let status = upstream.status();
    let mut headers = HeaderMap::new();
    for (name, value) in upstream.headers() {
        if !is_hop_header(upstream.headers(), name.as_str()) {
            headers.append(name.clone(), value.clone());
        }
    }
    let stream = upstream.bytes_stream().map_err(std::io::Error::other);
    (status, headers, Body::from_stream(stream)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(base: Option<&str>, user: Option<&str>, pass: Option<&str>) -> StrataConfig {
        StrataConfig {
            base_url: base.map(str::to_string),
            rc_user: user.map(str::to_string),
            rc_pass: pass.map(str::to_string),
            http: reqwest::Client::new(),
        }
    }

    #[test]
    fn configured_needs_address_and_both_credentials() {
        assert!(config(Some("http://strata:5572"), Some("rc"), Some("pw")).is_configured());
        assert!(!config(None, Some("rc"), Some("pw")).is_configured());
        assert!(!config(Some("http://strata:5572"), None, Some("pw")).is_configured());
        assert!(!config(Some("http://strata:5572"), Some("rc"), None).is_configured());
    }

    #[test]
    fn basic_auth_is_base64_of_user_and_pass() {
        let cfg = config(None, Some("rc"), Some("s3cret"));
        assert_eq!(cfg.basic_auth_value().unwrap(), "Basic cmM6czNjcmV0");
        assert!(config(None, Some("rc"), None).basic_auth_value().is_none());
    }

    #[test]
    fn target_strips_the_mount_and_keeps_the_query() {
        let uri = |s: &str| s.parse::<axum::http::Uri>().unwrap();
        assert_eq!(upstream_target(&uri("/tools/strata/")), "/");
        assert_eq!(
            upstream_target(&uri("/tools/strata/operations/list")),
            "/operations/list"
        );
        assert_eq!(
            upstream_target(&uri("/tools/strata/core/version?x=1")),
            "/core/version?x=1"
        );
    }

    #[test]
    fn headers_swap_the_browser_session_for_basic_auth() {
        let mut src = HeaderMap::new();
        src.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer browser"));
        src.insert(header::COOKIE, HeaderValue::from_static("session=secret"));
        src.insert(header::HOST, HeaderValue::from_static("orbit.example"));
        src.insert(header::CONTENT_LENGTH, HeaderValue::from_static("12"));
        src.insert(header::CONNECTION, HeaderValue::from_static("x-drop-me"));
        src.insert("x-drop-me", HeaderValue::from_static("gone"));
        src.insert("content-type", HeaderValue::from_static("application/json"));

        let out = upstream_headers(&src, Some("Basic abc")).unwrap();
        assert_eq!(out[header::AUTHORIZATION], "Basic abc");
        assert!(out[header::AUTHORIZATION].is_sensitive());
        assert_eq!(out["content-type"], "application/json");
        assert!(!out.contains_key(header::COOKIE));
        assert!(!out.contains_key(header::HOST));
        assert!(!out.contains_key(header::CONTENT_LENGTH));
        assert!(!out.contains_key("x-drop-me"));

        assert!(upstream_headers(&src, None).is_none(), "credentials are required");
    }

    /// Starts a stub Strata that echoes what it received, and the proxy in front of it.
    async fn proxy(cfg: StrataConfig) -> String {
        async fn serve(app: Router) -> String {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            address
        }
        async fn echo(req: Request) -> String {
            let line = {
                let header = |name: &str| {
                    req.headers()
                        .get(name)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("-")
                        .to_string()
                };
                format!(
                    "{} {} auth={} cookie={}",
                    req.method(),
                    req.uri(),
                    header("authorization"),
                    header("cookie")
                )
            };
            let body = axum::body::to_bytes(req.into_body(), usize::MAX).await.unwrap();
            format!("{line} body={}", String::from_utf8_lossy(&body))
        }
        let upstream = serve(Router::new().fallback(echo)).await;
        let cfg = StrataConfig {
            base_url: Some(upstream),
            ..cfg
        };
        serve(router(Arc::new(cfg))).await
    }

    fn configured() -> StrataConfig {
        config(Some("http://placeholder"), Some("rc"), Some("pw"))
    }

    #[tokio::test]
    async fn forwards_get_and_post_with_the_rc_credentials() {
        let proxy = proxy(configured()).await;
        let http = reqwest::Client::new();

        let get = http
            .get(format!("{proxy}/tools/strata/core/version?flag=1"))
            .header("cookie", "orbit=secret")
            .header("authorization", "Bearer browser")
            .send()
            .await
            .unwrap();
        assert_eq!(
            get.text().await.unwrap(),
            "GET /core/version?flag=1 auth=Basic cmM6cHc= cookie=- body="
        );

        let post = http
            .post(format!("{proxy}/tools/strata/operations/list"))
            .header("content-type", "application/json")
            .body(r#"{"fs":"remote:","remote":""}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(
            post.text().await.unwrap(),
            r#"POST /operations/list auth=Basic cmM6cHc= cookie=- body={"fs":"remote:","remote":""}"#
        );
    }

    #[tokio::test]
    async fn streams_a_large_upload_body_intact() {
        let proxy = proxy(configured()).await;
        let payload = vec![b'x'; 3 * 1024 * 1024];
        let res = reqwest::Client::new()
            .post(format!("{proxy}/tools/strata/operations/uploadfile"))
            .body(payload.clone())
            .send()
            .await
            .unwrap();
        let text = res.text().await.unwrap();
        let (head, body) = text.split_once(" body=").unwrap();
        assert_eq!(head, "POST /operations/uploadfile auth=Basic cmM6cHc= cookie=-");
        assert_eq!(body.len(), payload.len());
    }

    #[tokio::test]
    async fn reports_missing_configuration_before_contacting_strata() {
        let proxy = proxy(config(Some("http://placeholder"), None, None)).await;
        let res = reqwest::Client::new()
            .get(format!("{proxy}/tools/strata/"))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn bare_mount_redirects_to_the_trailing_slash() {
        let proxy = proxy(configured()).await;
        let res = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap()
            .get(format!("{proxy}/tools/strata"))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        assert_eq!(res.headers()[header::LOCATION], "/tools/strata/");
    }
}
