use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderName, HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Redirect, Response},
    routing::{any, get},
};
use serde_json::json;
use sqlx::PgPool;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tower_http::services::{ServeDir, ServeFile};

const MAX_JMAP_BODY_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub db: Option<PgPool>,
    pub db_name: String,
    pub web_dir: PathBuf,
    pub jmap_upstream: Option<String>,
    pub http: reqwest::Client,
}

impl AppState {
    pub fn new(db: Option<PgPool>, db_name: String, web_dir: PathBuf, jmap_upstream: Option<String>) -> Self {
        let jmap_upstream = jmap_upstream
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty());
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("mercury reqwest client");
        Self {
            db,
            db_name,
            web_dir,
            jmap_upstream,
            http,
        }
    }
}

pub async fn probe_db(db: Option<&PgPool>) -> bool {
    let Some(pool) = db else {
        return false;
    };
    sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(pool).await.is_ok()
}

pub async fn probe_jmap(state: &AppState) -> bool {
    let Some(base) = state.jmap_upstream.as_deref() else {
        return false;
    };
    let url = format!("{base}/.well-known/jmap");
    match state.http.get(&url).timeout(Duration::from_secs(2)).send().await {
        Ok(res) => res.status().as_u16() < 500,
        Err(_) => false,
    }
}

/// Spawns Mercury's Tokio background health monitor (mirrors Pulsar and Saturn workers).
pub fn spawn_background(state: AppState) {
    tokio::spawn(async move {
        let mut last_db: Option<bool> = None;
        let mut last_jmap: Option<bool> = None;
        loop {
            let db_ok = probe_db(state.db.as_ref()).await;
            if last_db != Some(db_ok) {
                if db_ok {
                    tracing::info!(database = %state.db_name, "mercury postgres connection healthy");
                } else {
                    tracing::warn!(database = %state.db_name, "mercury postgres connection unavailable");
                }
                last_db = Some(db_ok);
            }

            if state.jmap_upstream.is_some() {
                let jmap_ok = probe_jmap(&state).await;
                if last_jmap != Some(jmap_ok) {
                    if jmap_ok {
                        tracing::info!("mercury JMAP upstream healthy");
                    } else {
                        tracing::warn!("mercury JMAP upstream unavailable");
                    }
                    last_jmap = Some(jmap_ok);
                }
            }

            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

async fn coop_same_origin(req: Request, next: middleware::Next) -> Response {
    let mut res = next.run(req).await;
    res.headers_mut()
        .entry("cross-origin-opener-policy")
        .or_insert(HeaderValue::from_static("same-origin"));
    res
}

fn has_traversal_segment(path: &str) -> bool {
    path.split('/').any(|seg| {
        let lower = seg.to_ascii_lowercase();
        seg == ".." || lower.contains("%2e%2e")
    })
}

async fn status_handler(State(st): State<AppState>) -> Json<serde_json::Value> {
    let (db_status, tables, latency_ms) = match &st.db {
        Some(pool) => {
            let started = Instant::now();
            match sqlx::query_scalar::<_, i64>("SELECT count(*)::bigint FROM pg_stat_user_tables")
                .fetch_one(pool)
                .await
            {
                Ok(cnt) => (
                    "ok",
                    Some(cnt),
                    Some(started.elapsed().as_millis().min(u64::MAX as u128) as u64),
                ),
                Err(_) => ("unavailable", None, None),
            }
        }
        None => ("unavailable", None, None),
    };

    let jmap_configured = st.jmap_upstream.is_some();
    let jmap_status = if !jmap_configured {
        "unconfigured"
    } else if probe_jmap(&st).await {
        "ok"
    } else {
        "unavailable"
    };

    Json(json!({
        "service": "mercury",
        "engine": "axum+tokio",
        "mail_server": "mercury",
        "database": st.db_name,
        "db_status": db_status,
        "jmap_upstream_configured": jmap_configured,
        "jmap_status": jmap_status,
        "tables": tables,
        "latency_ms": latency_ms,
    }))
}

async fn jmap_proxy(State(st): State<AppState>, req: Request) -> Response {
    let Some(base) = st.jmap_upstream.as_deref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "Mercury JMAP upstream is not configured" })),
        )
            .into_response();
    };

    let path = req.uri().path().to_owned();
    if has_traversal_segment(&path) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "Invalid JMAP path" }))).into_response();
    }

    let target = match req.uri().query() {
        Some(q) => format!("{base}{path}?{q}"),
        None => format!("{base}{path}"),
    };

    let Ok(method) = reqwest::Method::from_bytes(req.method().as_str().as_bytes()) else {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    };

    let (parts, body) = req.into_parts();
    let Ok(bytes) = to_bytes(body, MAX_JMAP_BODY_BYTES).await else {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({ "error": "JMAP request body exceeds 32 MiB limit" })),
        )
            .into_response();
    };

    let mut out_req = st.http.request(method, &target);
    const FORWARD_REQ_HEADERS: [HeaderName; 6] = [
        header::AUTHORIZATION,
        header::CONTENT_TYPE,
        header::ACCEPT,
        HeaderName::from_static("last-event-id"),
        header::CACHE_CONTROL,
        header::ORIGIN,
    ];
    for name in &FORWARD_REQ_HEADERS {
        if let Some(val) = parts.headers.get(name)
            && let Ok(s) = val.to_str()
        {
            out_req = out_req.header(name.as_str(), s);
        }
    }
    if !bytes.is_empty() {
        out_req = out_req.body(bytes.to_vec());
    }

    let upstream_res = match out_req.send().await {
        Ok(res) => res,
        Err(e) => {
            tracing::warn!(error = %e, "mercury JMAP proxy request failed");
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": "Mercury JMAP upstream unavailable" })),
            )
                .into_response();
        }
    };

    let status = StatusCode::from_u16(upstream_res.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let resp_headers = upstream_res.headers().clone();
    let resp_bytes = match upstream_res.bytes().await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(error = %e, "mercury JMAP upstream response read failed");
            return StatusCode::BAD_GATEWAY.into_response();
        }
    };

    let mut res = (status, Body::from(resp_bytes)).into_response();
    const FORWARD_RESP_HEADERS: [HeaderName; 4] = [
        header::CONTENT_TYPE,
        header::CACHE_CONTROL,
        header::WWW_AUTHENTICATE,
        header::LOCATION,
    ];
    for name in &FORWARD_RESP_HEADERS {
        if let Some(val) = resp_headers.get(name.as_str())
            && let Ok(hv) = HeaderValue::from_bytes(val.as_bytes())
        {
            res.headers_mut().insert(name, hv);
        }
    }
    res
}

pub fn router(state: AppState) -> Router {
    let mercury_spa = ServeDir::new(&state.web_dir).fallback(ServeFile::new(state.web_dir.join("index.html")));
    let spa_router = Router::new()
        .nest_service("/mercury/", mercury_spa)
        .layer(middleware::from_fn(coop_same_origin));

    Router::new()
        .route("/mercury", get(|| async { Redirect::to("/mercury/") }))
        .route("/api/v1/mercury/status", get(status_handler))
        .route("/.well-known/jmap", any(jmap_proxy))
        .route("/jmap/{*rest}", any(jmap_proxy))
        .with_state(state)
        .merge(spa_router)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn router_builds_cleanly() {
        let state = AppState::new(None, "db_orbit_mercury".to_string(), PathBuf::from("web/mercury"), None);
        let _r = router(state);
    }

    #[tokio::test]
    async fn status_reports_unconfigured_when_offline() {
        let state = AppState::new(
            None,
            "db_orbit_mercury".to_string(),
            PathBuf::from("web/mercury"),
            Some("  ".to_string()),
        );
        assert_eq!(state.jmap_upstream, None);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, router(state)).await;
        });

        let client = reqwest::Client::new();
        let res = client
            .get(format!("http://{addr}/api/v1/mercury/status"))
            .send()
            .await
            .expect("GET status");
        assert_eq!(res.status(), 200);
        let body: serde_json::Value = res.json().await.expect("json status");
        assert_eq!(body["service"], "mercury");
        assert_eq!(body["engine"], "axum+tokio");
        assert_eq!(body["mail_server"], "mercury");
        assert_eq!(body["db_status"], "unavailable");
        assert_eq!(body["jmap_upstream_configured"], false);
        assert_eq!(body["jmap_status"], "unconfigured");

        let jmap_res = client
            .get(format!("http://{addr}/.well-known/jmap"))
            .send()
            .await
            .expect("GET unconfigured jmap");
        assert_eq!(jmap_res.status(), 503);

        srv.abort();
    }

    #[tokio::test]
    async fn rejects_path_traversal_segments() {
        assert!(has_traversal_segment("/jmap/../etc/passwd"));
        assert!(has_traversal_segment("/jmap/%2e%2e/secret"));
        assert!(!has_traversal_segment("/jmap/session"));

        let state = AppState::new(
            None,
            "db_orbit_mercury".to_string(),
            PathBuf::from("web/mercury"),
            Some("http://127.0.0.1:1".to_string()),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, router(state)).await;
        });

        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect loopback");
        stream
            .write_all(b"GET /jmap/%2e%2e/secret HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .expect("write raw request");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.expect("read response");
        let head = String::from_utf8_lossy(&raw);
        assert!(head.starts_with("HTTP/1.1 400 "), "unexpected response: {head}");

        srv.abort();
    }
}
