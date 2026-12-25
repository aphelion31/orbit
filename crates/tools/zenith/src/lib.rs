//! Orbit reverse proxy for the standalone Zenith service (monitoring and dashboards, own container).
//!
//! Three lanes, mirrored by the Orbit auth middleware:
//! - session: Orbit inserts a [`ZenithActor`] after the grant check, and the proxy signs a short
//!   lived ticket in `x-orbit-sso`. Orbit cookies and the browser's `Authorization` stay in Orbit.
//! - API: `/tools/zenith/api/*` with `Authorization: Bearer` passes through for Zenith to verify.
//! - health: `/tools/zenith/health` is public.
//! - visitor: public dashboards, what their pages load, pictures in alert mail and Git webhooks.
//!   Zenith checks the link or the signature. The only cookie that passes is its link cookie.
//!
//! The mount prefix is stripped, bodies are streamed both ways and WebSocket upgrades are tunnelled.

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    body::{Body, HttpBody as _},
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{any, get},
};
use futures_util::TryStreamExt as _;
use hyper_util::rt::TokioIo;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const TICKET_HEADER: &str = "x-orbit-sso";

const MOUNT: &str = "/tools/zenith";
/// Holds the session of an invited visitor of a public dashboard.
const LINK_COOKIE: &str = "zenith_link=";

/// The Orbit user behind a session-lane request. Only the Orbit auth middleware creates it.
#[derive(Clone, Debug)]
pub struct ZenithActor {
    pub email: String,
    pub name: String,
    pub is_superadmin: bool,
}

pub struct ZenithConfig {
    pub base_url: Option<String>,
    pub sso_secret: Option<String>,
    http: reqwest::Client,
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        // WebSocket upgrades need HTTP/1.1. No total timeout: queries and streams can be long.
        .http1_only()
        .build()
        .expect("valid zenith client")
}

impl ZenithConfig {
    pub fn from_env() -> Self {
        let env = |name| {
            std::env::var(name)
                .ok()
                .map(|v: String| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        Self::new(env("ZENITH_BASE_URL"), env("ZENITH_SSO_SECRET"))
    }

    pub fn new(base_url: Option<String>, sso_secret: Option<String>) -> Self {
        Self {
            base_url: base_url.map(|v| v.trim_end_matches('/').to_string()),
            sso_secret,
            http: client(),
        }
    }

    pub fn is_configured(&self) -> bool {
        self.base_url.is_some() && self.sso_secret.is_some()
    }
}

/// Upstream path under the mount, or `None` outside it or when the path holds `.`/`..` segments
/// (URL normalisation would let those leave the lane that was authorised).
fn upstream_path(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(MOUNT)?;
    let dotted = rest.split(['/', '\\']).any(|segment| {
        let segment = segment.to_ascii_lowercase().replace("%2e", ".");
        segment == "." || segment == ".."
    });
    (rest.starts_with('/') && !dotted).then_some(rest)
}

fn has_bearer(headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split_once(' '))
        .is_some_and(|(scheme, token)| scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty())
}

/// Files of the pages, the same for everyone. Their cache headers come from Zenith.
pub fn is_asset(path: &str) -> bool {
    upstream_path(path).is_some_and(|p| p.starts_with("/static/") || matches!(p, "/dates.js" | "/grid.css"))
}

/// What people and services without an Orbit account may ask for.
fn is_visitor_lane(method: &Method, path: &str) -> bool {
    let reads = matches!(*method, Method::GET | Method::HEAD);
    is_asset(path) && reads
        || upstream_path(path).is_some_and(|p| {
            p.starts_with("/public-dashboards/")
                || p.starts_with("/api/public/dashboards/")
                || reads && p.starts_with("/public/img/attachments/")
                || *method == Method::POST
                    && p.strip_prefix("/api/git-sync/")
                        .and_then(|rest| rest.strip_suffix("/webhook"))
                        .is_some_and(|id| !id.is_empty() && !id.contains('/'))
        })
}

/// Lanes that need no Orbit session and get no ticket: health, visitors, and the API with a Bearer token.
pub fn is_public_lane(method: &Method, path: &str, headers: &HeaderMap) -> bool {
    is_visitor_lane(method, path)
        || upstream_path(path).is_some_and(|p| p == "/health" || (p.starts_with("/api/") && has_bearer(headers)))
}

pub fn router(cfg: Arc<ZenithConfig>) -> Router {
    Router::new()
        .route(MOUNT, get(|| async { Redirect::to("/tools/zenith/") }))
        .route("/tools/zenith/", any(forward))
        .route("/tools/zenith/{*rest}", any(forward))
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

/// The link cookies among the cookies of a request.
fn link_cookies(src: &HeaderMap) -> impl Iterator<Item = HeaderValue> {
    src.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .map(str::trim)
        .filter(|pair| pair.starts_with(LINK_COOKIE))
        .filter_map(|pair| HeaderValue::from_str(pair).ok())
}

/// Request headers for Zenith. Orbit cookies and inbound tickets never pass. `X-Forwarded-Host` is
/// always the host the browser used, because Zenith compares `Origin` with it.
fn upstream_headers(src: &HeaderMap, session: bool) -> HeaderMap {
    let mut out = HeaderMap::new();
    for (name, value) in src {
        let dropped = is_hop_header(src, name.as_str())
            || name == header::HOST
            || name == header::COOKIE
            || name == header::CONTENT_LENGTH
            || (session && name == header::AUTHORIZATION)
            || matches!(name.as_str(), TICKET_HEADER | "x-forwarded-host" | "forwarded");
        if !dropped {
            out.append(name.clone(), value.clone());
        }
    }
    if let Some(host) = src.get(header::HOST) {
        out.insert("x-forwarded-host", host.clone());
    }
    out
}

/// Browsers send cookies on cross-origin WebSocket handshakes, so a session upgrade must be same-origin.
fn is_cross_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return false;
    };
    let origin_host = origin.to_str().ok().and_then(|o| o.split_once("://")).map(|(_, h)| h);
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    !matches!((origin_host, host), (Some(o), Some(h)) if o.eq_ignore_ascii_case(h))
}

fn ticket(secret: &str, actor: &ZenithActor) -> Option<HeaderValue> {
    let role = if actor.is_superadmin { "superadmin" } else { "user" };
    let exp = chrono::Utc::now().timestamp() + 60;
    let raw = orbit_tool_veyra::mint_ticket_with_role(secret, &actor.email, &actor.name, role, exp)?;
    let mut value = HeaderValue::from_str(&raw).ok()?;
    value.set_sensitive(true);
    Some(value)
}

fn unavailable(message: &'static str) -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, message).into_response()
}

async fn forward(State(cfg): State<Arc<ZenithConfig>>, mut req: Request) -> Response {
    let Some(path) = upstream_path(req.uri().path()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    // The actor wins only outside the public lanes. Without one, those lanes are all that is open.
    let public = is_public_lane(req.method(), req.uri().path(), req.headers());
    let visitor = is_visitor_lane(req.method(), req.uri().path());
    let actor = if public {
        None
    } else {
        req.extensions().get::<ZenithActor>().cloned()
    };
    if !public && actor.is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(base) = &cfg.base_url else {
        return unavailable("Zenith is not configured");
    };
    let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let url = format!("{base}{path}{query}");
    let upgrade = req
        .headers()
        .get(header::UPGRADE)
        .filter(|v| v.as_bytes().eq_ignore_ascii_case(b"websocket"))
        .cloned();

    let mut headers = upstream_headers(req.headers(), actor.is_some());
    if let Some(actor) = &actor {
        if upgrade.is_some() && is_cross_origin(req.headers()) {
            return (StatusCode::FORBIDDEN, "Cross-origin WebSocket refused").into_response();
        }
        let Some(value) = cfg.sso_secret.as_deref().and_then(|s| ticket(s, actor)) else {
            return unavailable("Zenith SSO secret is not configured");
        };
        headers.insert(TICKET_HEADER, value);
    }
    if visitor {
        for cookie in link_cookies(req.headers()) {
            headers.append(header::COOKIE, cookie);
        }
    }
    let Ok(url) = reqwest::Url::parse(&url) else {
        return (StatusCode::BAD_GATEWAY, "Zenith service unavailable").into_response();
    };

    let client_upgrade = upgrade.is_some().then(|| hyper::upgrade::on(&mut req));
    let mut out = cfg.http.request(req.method().clone(), url);
    if let Some(value) = upgrade {
        headers.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
        headers.insert(header::UPGRADE, value);
        out = out.headers(headers);
    } else {
        out = out.headers(headers);
        // Stream the request body straight through. Bodyless requests stay bodyless, not chunked.
        if !req.body().is_end_stream() {
            out = out.body(reqwest::Body::wrap_stream(req.into_body().into_data_stream()));
        }
    }
    let Ok(upstream) = out.send().await else {
        return (StatusCode::BAD_GATEWAY, "Zenith service unavailable").into_response();
    };

    let status = upstream.status();
    let mut headers = HeaderMap::new();
    for (name, value) in upstream.headers() {
        // Zenith shares Orbit's origin, so it must not be able to set (or overwrite) Orbit's cookies.
        let settable = name != header::SET_COOKIE || visitor && value.as_bytes().starts_with(LINK_COOKIE.as_bytes());
        if !is_hop_header(upstream.headers(), name.as_str()) && settable {
            headers.append(name.clone(), value.clone());
        }
    }

    if status == StatusCode::SWITCHING_PROTOCOLS {
        let Some(client_upgrade) = client_upgrade else {
            return StatusCode::BAD_GATEWAY.into_response();
        };
        headers.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
        headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
        tokio::spawn(async move {
            let (Ok(client), Ok(mut server)) = (client_upgrade.await, upstream.upgrade().await) else {
                return;
            };
            // Either side closing ends the tunnel, so the result carries nothing to act on.
            let _ = tokio::io::copy_bidirectional(&mut TokioIo::new(client), &mut server).await;
        });
        return (status, headers).into_response();
    }

    let stream = upstream.bytes_stream().map_err(std::io::Error::other);
    (status, headers, Body::from_stream(stream)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderName;
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use hmac::{Hmac, Mac};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const SECRET: &str = "zenith-test-secret";

    fn config(base: Option<String>, secret: Option<&str>) -> ZenithConfig {
        ZenithConfig {
            base_url: base,
            sso_secret: secret.map(str::to_string),
            http: client(),
        }
    }

    fn actor(is_superadmin: bool) -> ZenithActor {
        ZenithActor {
            email: "a@circleit.dev".into(),
            name: "Ada".into(),
            is_superadmin,
        }
    }

    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        address
    }

    /// Stub Zenith: echoes what it received, or echoes raw bytes after a WebSocket upgrade.
    async fn stub(mut req: Request) -> Response {
        if req.headers().contains_key(header::UPGRADE) {
            let seen = format!("{} {}", req.uri(), req.headers().contains_key(TICKET_HEADER));
            let on = hyper::upgrade::on(&mut req);
            tokio::spawn(async move {
                let mut io = TokioIo::new(on.await.unwrap());
                let mut buf = [0u8; 64];
                loop {
                    let n = io.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    io.write_all(&buf[..n]).await.unwrap();
                }
            });
            let headers = [
                (header::CONNECTION, "upgrade".to_string()),
                (header::UPGRADE, "websocket".to_string()),
                (HeaderName::from_static("x-seen"), seen),
            ];
            return (StatusCode::SWITCHING_PROTOCOLS, headers).into_response();
        }
        let (head, body) = req.into_parts();
        let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        let h = |name: &str| {
            let all: Vec<_> = head
                .headers
                .get_all(name)
                .iter()
                .filter_map(|v| v.to_str().ok())
                .collect();
            if all.is_empty() { "-".to_string() } else { all.join(",") }
        };
        let line = format!(
            "{} {}\nauth={}\ncookie={}\nticket={}\nfwd={}",
            head.method,
            head.uri,
            h("authorization"),
            h("cookie"),
            h(TICKET_HEADER),
            h("x-forwarded-host"),
        );
        let line = format!("{line}\norigin={}\nsite={}", h("origin"), h("sec-fetch-site"));
        (
            axum::response::AppendHeaders([
                (header::SET_COOKIE, "orbit_session=evil; Path=/"),
                (
                    header::SET_COOKIE,
                    "zenith_link=new; Path=/tools/zenith/public-dashboards/t",
                ),
            ]),
            format!("{line}\nbody={}", body.len()),
        )
            .into_response()
    }

    /// The proxy in front of the stub. `who` plays the Orbit auth middleware.
    async fn proxy(who: Option<ZenithActor>) -> String {
        let upstream = serve(Router::new().fallback(stub)).await;
        let mut app = router(Arc::new(config(Some(format!("http://{upstream}")), Some(SECRET))));
        if let Some(a) = who {
            app = app.layer(axum::Extension(a));
        }
        serve(app).await
    }

    fn field<'a>(text: &'a str, key: &str) -> &'a str {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .unwrap_or_else(|| panic!("no {key} in {text}"))
    }

    fn claims(ticket: &str) -> serde_json::Value {
        let (payload, sig) = ticket.split_once('.').expect("payload.signature");
        let mut mac = Hmac::<sha2::Sha256>::new_from_slice(SECRET.as_bytes()).unwrap();
        mac.update(payload.as_bytes());
        assert_eq!(hex::encode(mac.finalize().into_bytes()), sig);
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn session_lane_signs_a_ticket_and_strips_browser_credentials() {
        for (is_superadmin, role) in [(true, "superadmin"), (false, "user")] {
            let addr = proxy(Some(actor(is_superadmin))).await;
            let res = reqwest::Client::new()
                .get(format!("http://{addr}/tools/zenith/d/1?x=2"))
                .header("cookie", "orbit_session=secret")
                .header("authorization", "Bearer browser")
                .header(TICKET_HEADER, "forged")
                .header("x-forwarded-host", "forged.example")
                .header("origin", "https://other.example")
                .header("sec-fetch-site", "cross-site")
                .send()
                .await
                .unwrap();
            assert!(
                res.headers().get(header::SET_COOKIE).is_none(),
                "Zenith cannot set cookies on Orbit"
            );
            let text = res.text().await.unwrap();
            assert!(text.starts_with("GET /d/1?x=2\n"), "{text}");
            assert_eq!(field(&text, "auth"), "-");
            assert_eq!(field(&text, "cookie"), "-");
            assert_eq!(field(&text, "fwd"), addr, "inbound X-Forwarded-Host is overwritten");
            assert_eq!(field(&text, "origin"), "https://other.example");
            assert_eq!(field(&text, "site"), "cross-site");
            let c = claims(field(&text, "ticket"));
            assert_eq!(c["email"], "a@circleit.dev");
            assert_eq!(c["name"], "Ada");
            assert_eq!(c["role"], role);
            let ttl = c["exp"].as_i64().unwrap() - chrono::Utc::now().timestamp();
            assert!((1..=60).contains(&ttl), "ttl={ttl}");
        }
    }

    #[tokio::test]
    async fn without_a_session_only_health_and_bearer_api_reach_zenith() {
        let addr = proxy(None).await;
        let http = reqwest::Client::new();
        for path in ["", "d/1", "api/v1/query", "apix", "api/%2e%2e/d", "health/x"] {
            let mut req = http.get(format!("http://{addr}/tools/zenith/{path}"));
            if path.starts_with("apix") || path.starts_with("health") {
                req = req.bearer_auth("tok");
            }
            let res = req.header(TICKET_HEADER, "forged").send().await.unwrap();
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{path}");
        }

        let text = http
            .post(format!("http://{addr}/tools/zenith/api/ingest"))
            .bearer_auth("zt_token")
            .header("cookie", "orbit_session=secret")
            .header(TICKET_HEADER, "forged")
            .body("12345")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(text.starts_with("POST /api/ingest\n"), "{text}");
        assert_eq!(field(&text, "auth"), "Bearer zt_token");
        assert_eq!(field(&text, "cookie"), "-");
        assert_eq!(field(&text, "ticket"), "-");
        assert_eq!(field(&text, "body"), "5");

        let health = http
            .get(format!("http://{addr}/tools/zenith/health"))
            .header(TICKET_HEADER, "forged")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(health.starts_with("GET /health\n"), "{health}");
        assert_eq!(field(&health, "ticket"), "-");
    }

    #[tokio::test]
    async fn a_visitor_of_a_public_dashboard_brings_only_the_link_cookie() {
        let addr = proxy(Some(actor(true))).await;
        let res = reqwest::Client::new()
            .post(format!("http://{addr}/tools/zenith/public-dashboards/t"))
            .header("cookie", "orbit_session=secret; zenith_link=k1; zenith_link_x=no")
            .header(TICKET_HEADER, "forged")
            .send()
            .await
            .unwrap();
        let set: Vec<_> = res.headers().get_all(header::SET_COOKIE).iter().cloned().collect();
        assert_eq!(set, ["zenith_link=new; Path=/tools/zenith/public-dashboards/t"]);
        let text = res.text().await.unwrap();
        assert!(text.starts_with("POST /public-dashboards/t\n"), "{text}");
        assert_eq!(field(&text, "cookie"), "zenith_link=k1");
        assert_eq!(field(&text, "ticket"), "-", "the link counts, not who is signed in");
    }

    #[test]
    fn visitors_reach_public_dashboards_and_what_they_load() {
        let open = |method: Method, path: &str| is_public_lane(&method, &format!("{MOUNT}{path}"), &HeaderMap::new());
        for path in [
            "/public-dashboards/t",
            "/api/public/dashboards/t/annotations",
            "/static/app.css",
            "/dates.js",
            "/grid.css",
            "/public/img/attachments/a.png",
        ] {
            assert!(open(Method::GET, path), "{path}");
        }
        for path in [
            "/public-dashboards/t",
            "/api/public/dashboards/t/panels/1/query",
            "/api/git-sync/7/webhook",
        ] {
            assert!(open(Method::POST, path), "{path}");
        }
        for path in [
            "/",
            "/public-dashboards",
            "/public-dashboards/../d/1",
            "/static/%2e%2e/admin",
            "/dates.jsx",
            "/public/build/x",
            "/api/dashboards/uid/x/public-dashboards",
            "/api/git-sync/7/webhook",
        ] {
            assert!(!open(Method::GET, path), "{path}");
        }
        for path in ["/static/app.css", "/api/git-sync/7/8/webhook", "/api/git-sync//webhook"] {
            assert!(!open(Method::POST, path), "{path}");
        }
    }

    #[test]
    fn public_lane_is_health_or_api_with_a_bearer_token() {
        let with = |v: &'static str| {
            let mut h = HeaderMap::new();
            h.insert(header::AUTHORIZATION, HeaderValue::from_static(v));
            h
        };
        let none = HeaderMap::new();
        let is_public_lane = |path: &str, headers: &HeaderMap| super::is_public_lane(&Method::GET, path, headers);
        assert!(is_public_lane("/tools/zenith/health", &none));
        assert!(is_public_lane("/tools/zenith/api/x", &with("Bearer t")));
        assert!(!is_public_lane("/tools/zenith/api/x", &none));
        assert!(!is_public_lane("/tools/zenith/api/x", &with("Bearer ")));
        assert!(!is_public_lane("/tools/zenith/api/x", &with("Basic abc")));
        assert!(!is_public_lane("/tools/zenith/d/x", &with("Bearer t")));
        assert!(!is_public_lane("/tools/zenith/api/../d", &with("Bearer t")));
        assert!(!is_public_lane("/tools/zenith/api/%2E./d", &with("Bearer t")));
    }

    #[tokio::test]
    async fn large_bodies_pass_through_intact() {
        let addr = proxy(Some(actor(false))).await;
        let text = reqwest::Client::new()
            .post(format!("http://{addr}/tools/zenith/import"))
            .body(vec![b'x'; 12 * 1024 * 1024])
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert_eq!(field(&text, "body"), "12582912");
    }

    /// Sends a raw WebSocket handshake and returns the response head plus the open socket.
    async fn handshake(addr: &str, path: &str, extra: &str) -> (String, tokio::net::TcpStream) {
        let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{extra}\r\n"
        );
        s.write_all(req.as_bytes()).await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(
                tokio::time::timeout(Duration::from_secs(5), s.read_u8())
                    .await
                    .unwrap()
                    .unwrap(),
            );
        }
        (String::from_utf8(head).unwrap().to_ascii_lowercase(), s)
    }

    #[tokio::test]
    async fn websocket_is_tunnelled_both_ways() {
        let addr = proxy(Some(actor(false))).await;
        let origin = format!("Origin: http://{addr}\r\n");
        let (head, mut s) = handshake(&addr, "/tools/zenith/ws?s=1", &origin).await;
        assert!(head.starts_with("http/1.1 101"), "{head}");
        assert!(head.contains("upgrade: websocket"), "{head}");
        assert!(head.contains("x-seen: /ws?s=1 true"), "{head}");
        for msg in [b"ping", b"pong"] {
            s.write_all(msg).await.unwrap();
            let mut got = [0u8; 4];
            tokio::time::timeout(Duration::from_secs(5), s.read_exact(&mut got))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(&got, msg);
        }
    }

    #[tokio::test]
    async fn websocket_from_another_origin_is_refused_on_the_session_lane() {
        let addr = proxy(Some(actor(false))).await;
        let (head, _) = handshake(&addr, "/tools/zenith/ws", "Origin: https://evil.circleit.dev\r\n").await;
        assert!(head.starts_with("http/1.1 403"), "{head}");
    }

    #[tokio::test]
    async fn unconfigured_or_unreachable_zenith_only_errors_on_its_own_routes() {
        let dead = "http://127.0.0.1:1".to_string();
        for (cfg, status) in [
            (config(None, Some(SECRET)), StatusCode::SERVICE_UNAVAILABLE),
            (config(Some(dead.clone()), None), StatusCode::SERVICE_UNAVAILABLE),
            (config(Some(dead), Some(SECRET)), StatusCode::BAD_GATEWAY),
            (config(Some("not a url".into()), Some(SECRET)), StatusCode::BAD_GATEWAY),
        ] {
            let other = Router::new().route("/other", get(|| async { "ok" }));
            let app = router(Arc::new(cfg)).merge(other).layer(axum::Extension(actor(true)));
            let addr = serve(app).await;
            let http = reqwest::Client::new();
            let res = http.get(format!("http://{addr}/tools/zenith/")).send().await.unwrap();
            assert_eq!(res.status(), status);
            let other = http.get(format!("http://{addr}/other")).send().await.unwrap();
            assert_eq!(other.status(), StatusCode::OK);
        }
    }
}
