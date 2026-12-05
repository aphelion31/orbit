//! Static apps, health, security headers, origin check and the 501 fallback for unported routes.

pub async fn api_not_found() -> (axum::http::StatusCode, axum::Json<serde_json::Value>) {
    (
        axum::http::StatusCode::NOT_FOUND,
        axum::Json(serde_json::json!({"error": "Page not found."})),
    )
}
use axum::{
    Json, Router,
    body::Body,
    extract::{ConnectInfo, Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::net::SocketAddr;
use tower_http::services::{ServeDir, ServeFile};

use crate::common::AppState;

/// Internal header carrying the TCP peer IP. Always overwritten from the socket, so clients cannot set it.
pub const PEER_HEADER: &str = "x-saturn-peer";

pub async fn peer_header(mut req: Request<Body>, next: Next) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .and_then(|c| HeaderValue::from_str(&c.0.ip().to_string()).ok());
    let h = req.headers_mut();
    h.remove(PEER_HEADER);
    if let Some(v) = peer {
        h.insert(PEER_HEADER, v);
    }
    next.run(req).await
}

/// The three Plane React Router apps, built as static SPAs (see scripts/build-web.sh):
/// `web` at `/saturn/` (with `/` redirected by `orbit` to `/master/` and root `/assets/*` preserved), `admin` at `/god-mode`, `space` at `/spaces`.
pub fn spa_routes(st: &AppState) -> Router<AppState> {
    let dir = |app: &str| st.cfg.web_dir.join(app).join("build/client");
    let spa = |app: &str| ServeDir::new(dir(app)).fallback(ServeFile::new(dir(app).join("index.html")));
    let web_dir = dir("web");
    let root_static = ServeDir::new(&web_dir)
        .append_index_html_on_directories(false)
        .fallback(axum::routing::get(|uri: axum::http::Uri| async move {
            let path = uri.path();
            let mut target = if path == "/" || path.is_empty() {
                "/master/".to_string()
            } else {
                format!("/apps/saturn{path}")
            };
            if let Some(q) = uri.query() {
                target.push('?');
                target.push_str(q);
            }
            axum::response::Redirect::temporary(&target)
        }));
    Router::new()
        .route(
            "/apps/saturn",
            axum::routing::get(|| async { axum::response::Redirect::to("/apps/saturn/") }),
        )
        .route(
            "/saturn",
            axum::routing::get(|| async { axum::response::Redirect::to("/apps/saturn/") }),
        )
        .route(
            "/saturn/",
            axum::routing::get(|| async { axum::response::Redirect::to("/apps/saturn/") }),
        )
        .route(
            "/saturn/{*rest}",
            axum::routing::get(|uri: axum::http::Uri| async move {
                let tail = uri.path().strip_prefix("/saturn").unwrap_or("");
                let mut target = format!("/apps/saturn{tail}");
                if let Some(q) = uri.query() {
                    target.push('?');
                    target.push_str(q);
                }
                axum::response::Redirect::to(&target)
            }),
        )
        .nest_service("/assets", ServeDir::new(web_dir.join("assets")))
        .nest_service("/saturn/assets", ServeDir::new(web_dir.join("assets")))
        .nest_service("/apps/saturn/assets", ServeDir::new(web_dir.join("assets")))
        .nest_service("/god-mode/assets", ServeDir::new(dir("admin").join("assets")))
        .nest_service("/spaces/assets", ServeDir::new(dir("space").join("assets")))
        .nest_service("/apps/saturn/", spa("web"))
        .nest_service("/god-mode", spa("admin"))
        .nest_service("/spaces", spa("space"))
        .fallback_service(root_static)
}

pub async fn health() -> Json<serde_json::Value> {
    Json(json!({"status": "OK"}))
}

/// Readiness probe checking PostgreSQL connectivity.
pub async fn ready(State(st): State<AppState>) -> Response {
    match sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&st.db).await {
        Ok(_) => (StatusCode::OK, Json(json!({"status": "OK"}))).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "readiness check failed");
            (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"status": "UNAVAILABLE"}))).into_response()
        }
    }
}

pub async fn robots_txt() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain")],
        "User-agent: *\nDisallow: /",
    )
}

/// Any `/api/...` route Saturn does not implement yet. Logged so gaps are visible.
pub async fn not_implemented(req: Request) -> Response {
    tracing::warn!(method = %req.method(), path = %req.uri().path(), "unported endpoint");
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({"error": "Not implemented in Saturn"})),
    )
        .into_response()
}

/// Cookie-authenticated writes must come from Saturn's own origin, the same rule as Plane's
/// `BaseSessionAuthentication.enforce_csrf`. Requests without an Origin header (API clients
/// using `X-Api-Key`, curl) pass.
pub async fn origin_check(State(st): State<AppState>, req: Request, next: Next) -> Response {
    if matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        return next.run(req).await;
    }
    if let Some(origin) = req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let host = req
            .headers()
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let origin_host = origin.split("://").nth(1).unwrap_or("").trim_end_matches('/');
        let web_host = st.cfg.web_url.split("://").nth(1).unwrap_or("").trim_end_matches('/');
        let extra_ok = ["APP_BASE_URL", "ADMIN_BASE_URL", "SPACE_BASE_URL", "LIVE_BASE_URL"]
            .into_iter()
            .chain(std::iter::once("CORS_ALLOWED_ORIGINS"))
            .any(|var| {
                std::env::var(var).ok().is_some_and(|raw| {
                    raw.split(',').any(|entry| {
                        entry
                            .trim()
                            .split("://")
                            .nth(1)
                            .unwrap_or("")
                            .trim_end_matches('/')
                            .eq_ignore_ascii_case(origin_host)
                    })
                })
            });
        let ok = !origin_host.is_empty()
            && (origin_host.eq_ignore_ascii_case(host) || origin_host.eq_ignore_ascii_case(web_host) || extra_ok);
        if !ok {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({"detail": "CSRF Failed: origin not allowed"})),
            )
                .into_response();
        }
    }
    next.run(req).await
}

/// Headers Plane's apps set through Next/React Router `headers()` exports and Django's middleware.
pub async fn security_headers(req: Request<Body>, next: Next) -> Response {
    let allow_iframe = req.uri().path().starts_with("/widget")
        || req.uri().path().starts_with("/app/widget")
        || req.uri().path().starts_with("/pulsar/widget")
        || req.uri().path().starts_with("/apps/pulsar/widget");
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    for (k, v) in [
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "origin-when-cross-origin"),
    ] {
        h.entry(k).or_insert(HeaderValue::from_static(v));
    }
    if !allow_iframe {
        h.entry("x-frame-options")
            .or_insert(HeaderValue::from_static("SAMEORIGIN"));
    }
    res
}
