mod access;
mod auth_bridge;
mod bridge;
mod databases;
mod login_logs;
mod templates;
mod theme;

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    middleware,
    response::{IntoResponse, Response},
    routing::{any, get},
};
use bridge::OrbitState;
use serde_json::json;
use std::sync::Arc;
use tower_http::{compression::CompressionLayer, trace::TraceLayer};

fn env(k: &str, d: &str) -> String {
    std::env::var(k)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| d.to_string())
}

async fn health(State(st): State<OrbitState>) -> Response {
    let p_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&st.pulsar.db)
        .await
        .is_ok();
    let s_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&st.saturn.db)
        .await
        .is_ok();
    let v_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&st.venus.db)
        .await
        .is_ok();
    let k_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&st.klyro.db)
        .await
        .is_ok();
    let m_ok = mercury::probe_db(st.mercury.db.as_ref()).await;
    let status = if p_ok && s_ok && v_ok && k_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(json!({
            "status": if p_ok && s_ok && v_ok && k_ok { "OK" } else { "UNAVAILABLE" },
            "pulsar": if p_ok { "ok" } else { "error" },
            "saturn": if s_ok { "ok" } else { "error" },
            "mercury": if m_ok { "ok" } else { "unavailable" },
            "venus": if v_ok { "ok" } else { "error" },
            "klyro": if k_ok { "ok" } else { "error" },
        })),
    )
        .into_response()
}

async fn favicon_ico() -> impl IntoResponse {
    (
        [
            (axum::http::header::CONTENT_TYPE, "image/x-icon"),
            (axum::http::header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        include_bytes!("favicon.ico").as_slice(),
    )
}

fn polaris_static_cache_control(upstream: Option<&axum::http::HeaderValue>) -> &'static str {
    let is_no_cache = upstream.and_then(|v| v.to_str().ok()).is_some_and(|s| {
        let lower = s.to_ascii_lowercase();
        lower.contains("no-cache") || lower.contains("no-store")
    });
    if is_no_cache {
        "private, no-cache"
    } else {
        "private, max-age=31536000, immutable"
    }
}

fn no_store_private(mut res: Response) -> Response {
    let h = res.headers_mut();
    h.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store, private"),
    );
    h.insert(axum::http::header::VARY, axum::http::HeaderValue::from_static("Cookie"));
    res
}

async fn master_hub(State(st): State<OrbitState>, headers: axum::http::HeaderMap) -> Response {
    let res = if auth_bridge::authenticate_browser_session(&st, &headers).await.is_some() {
        axum::response::Html(include_str!("master.html")).into_response()
    } else {
        axum::response::Redirect::to("/master/auth/login?next=%2Fmaster%2F").into_response()
    };
    no_store_private(res)
}

async fn master_auth() -> Response {
    no_store_private(axum::response::Html(include_str!("auth.html")).into_response())
}

async fn require_orbit_auth(
    State(st): State<OrbitState>,
    req: axum::http::Request<axum::body::Body>,
    next: middleware::Next,
) -> Response {
    let path = req.uri().path().to_owned();
    let method = req.method().clone();
    let full_next = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str().to_owned())
        .unwrap_or_else(|| path.clone());
    let login_redirect = |next_target: &str| {
        let encoded = mercury::jmap::percent_encode(next_target);
        no_store_private(axum::response::Redirect::to(&format!("/master/auth/login?next={encoded}")).into_response())
    };
    let forbidden_json = || no_store_private(pulsar::common::ApiError::forbidden().into_response());

    if path == "/master/auth" || path.starts_with("/master/auth/") {
        return next.run(req).await;
    }

    if method == axum::http::Method::POST
        && matches!(
            path.as_str(),
            "/auth/sign_in" | "/auth/sign-in/" | "/auth/sign-in" | "/super_admin/sign_in"
        )
    {
        return intercept_login_attempt(st, path, req, next).await;
    }

    if matches!(
        path.as_str(),
        "/apps/pulsar/login" | "/apps/pulsar/login/" | "/pulsar/login" | "/pulsar/login/"
    ) {
        let mut target = "/master/auth/login".to_string();
        if let Some(q) = req.uri().query() {
            target.push('?');
            target.push_str(q);
        }
        return no_store_private(axum::response::Redirect::to(&target).into_response());
    }
    if matches!(
        path.as_str(),
        "/apps/pulsar/login/sso" | "/apps/pulsar/login/sso/" | "/pulsar/login/sso" | "/pulsar/login/sso/"
    ) {
        let mut target = "/master/auth/sso".to_string();
        if let Some(q) = req.uri().query() {
            target.push('?');
            target.push_str(q);
        }
        return no_store_private(axum::response::Redirect::to(&target).into_response());
    }

    let is_veyra_tool = path == "/tools/veyra" || path.starts_with("/tools/veyra/");
    if is_veyra_tool {
        if let Some(user) = auth_bridge::authenticate_browser_session(&st, req.headers()).await {
            let acc = access::resolve_access(&st, &user.email).await;
            let impersonating = access::verify_impersonator_cookie(req.headers(), &st.saturn.cfg.secret_key).is_some();
            if acc.tools.veyra && !impersonating {
                let (mut parts, body) = req.into_parts();
                parts.extensions.insert(orbit_tool_veyra::VeyraActor {
                    email: user.email,
                    name: user.name,
                });
                let req = axum::http::Request::from_parts(parts, body);
                return no_store_private(next.run(req).await);
            }
            if orbit_tool_veyra::is_external_api_or_auth_request(&method, &path, req.uri().query(), req.headers())
                || orbit_tool_veyra::has_veyra_session_cookie(req.headers())
            {
                return no_store_private(next.run(req).await);
            }
            return access::forbidden_page("Veyra", &user.email);
        }
        if orbit_tool_veyra::is_external_api_or_auth_request(&method, &path, req.uri().query(), req.headers())
            || path == "/tools/veyra/ui"
            || orbit_tool_veyra::has_veyra_session_cookie(req.headers())
        {
            return no_store_private(next.run(req).await);
        }
        return login_redirect(&full_next);
    }

    if path == "/tools/relay" || path.starts_with("/tools/relay/") {
        // Provider callbacks and the health probe carry their own proof and have no Orbit session.
        if orbit_tool_relay::is_public_path(&path) {
            return next.run(req).await;
        }
        let Some(user) = auth_bridge::authenticate_browser_session(&st, req.headers()).await else {
            return login_redirect(&full_next);
        };
        let acc = access::resolve_access(&st, &user.email).await;
        let impersonating = access::verify_impersonator_cookie(req.headers(), &st.saturn.cfg.secret_key).is_some();
        if !acc.tools.relay || impersonating {
            return access::forbidden_page("Relay", &user.email);
        }
        let res = next.run(req).await;
        // Relay keys its assets by content hash, so they keep its own long cache header.
        return if path.starts_with("/tools/relay/static/") {
            res
        } else {
            no_store_private(res)
        };
    }

    if path == "/tools/strata" || path.starts_with("/tools/strata/") {
        // Strata has no public lane: every request, including its RC API, needs the Strata tool grant.
        let Some(user) = auth_bridge::authenticate_browser_session(&st, req.headers()).await else {
            return login_redirect(&full_next);
        };
        let acc = access::resolve_access(&st, &user.email).await;
        let impersonating = access::verify_impersonator_cookie(req.headers(), &st.saturn.cfg.secret_key).is_some();
        if !acc.tools.strata || impersonating {
            return access::forbidden_page("Strata", &user.email);
        }
        return no_store_private(next.run(req).await);
    }

    if path == "/tools/zenith" || path.starts_with("/tools/zenith/") {
        // Health, visitors of public dashboards and Bearer-token API calls carry no Orbit session: the
        // proxy adds no ticket to them. Zenith says how long the files of its pages may be kept.
        if orbit_tool_zenith::is_public_lane(req.method(), &path, req.headers()) {
            let res = next.run(req).await;
            return if orbit_tool_zenith::is_asset(&path) {
                res
            } else {
                no_store_private(res)
            };
        }
        let Some(user) = auth_bridge::authenticate_browser_session(&st, req.headers()).await else {
            if path.starts_with("/tools/zenith/api/") {
                return no_store_private(pulsar::common::ApiError::unauthorized().into_response());
            }
            return login_redirect(&full_next);
        };
        let acc = access::resolve_access(&st, &user.email).await;
        let impersonating = access::verify_impersonator_cookie(req.headers(), &st.saturn.cfg.secret_key).is_some();
        if !acc.tools.zenith || impersonating {
            return access::forbidden_page("Zenith", &user.email);
        }
        let (mut parts, body) = req.into_parts();
        parts.extensions.insert(orbit_tool_zenith::ZenithActor {
            email: user.email,
            name: user.name,
            is_superadmin: acc.is_superadmin,
        });
        let req = axum::http::Request::from_parts(parts, body);
        return no_store_private(next.run(req).await);
    }

    let is_polaris_tool_ui = (path == "/tools/polaris" || path.starts_with("/tools/polaris/"))
        && !orbit_tool_polaris::is_public_llm_api_path(&path);
    if is_polaris_tool_ui {
        let Some(user) = auth_bridge::authenticate_browser_session(&st, req.headers()).await else {
            return login_redirect(&full_next);
        };
        let acc = access::resolve_access(&st, &user.email).await;
        let impersonating = access::verify_impersonator_cookie(req.headers(), &st.saturn.cfg.secret_key).is_some();
        if !acc.tools.polaris || impersonating {
            return access::forbidden_page("Polaris", &user.email);
        }
        let mut res = next.run(req).await;
        if res.status() == StatusCode::OK {
            if path.starts_with("/tools/polaris/_next/static/") {
                let cc = polaris_static_cache_control(res.headers().get(axum::http::header::CACHE_CONTROL));
                res.headers_mut().insert(
                    axum::http::header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static(cc),
                );
                res.headers_mut()
                    .insert(axum::http::header::VARY, axum::http::HeaderValue::from_static("Cookie"));
                return res;
            }
            if path.starts_with("/tools/polaris/providers/") || path.starts_with("/tools/polaris/favicon") {
                res.headers_mut().insert(
                    axum::http::header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static("private, max-age=604800"),
                );
                res.headers_mut()
                    .insert(axum::http::header::VARY, axum::http::HeaderValue::from_static("Cookie"));
                return res;
            }
        }
        return no_store_private(res);
    }

    let is_klyro_tool = path == "/tools/klyro" || path.starts_with("/tools/klyro/");
    if is_klyro_tool {
        if orbit_tool_klyro::is_public_klyro_path(&path) {
            return next.run(req).await;
        }
        let is_api = path.starts_with("/tools/klyro/api/");
        if is_api && orbit_tool_klyro::has_api_key_header(req.headers()) {
            return no_store_private(next.run(req).await);
        }
        let Some(user) = auth_bridge::authenticate_browser_session(&st, req.headers()).await else {
            if is_api {
                return no_store_private(pulsar::common::ApiError::unauthorized().into_response());
            }
            return login_redirect(&full_next);
        };
        let acc = access::resolve_access(&st, &user.email).await;
        let impersonating = access::verify_impersonator_cookie(req.headers(), &st.saturn.cfg.secret_key).is_some();
        if !acc.tools.klyro || impersonating {
            if is_api {
                return forbidden_json();
            }
            return access::forbidden_page("Klyro", &user.email);
        }
        let (mut parts, body) = req.into_parts();
        parts.extensions.insert(orbit_tool_klyro::KlyroActor {
            email: user.email,
            name: user.name,
        });
        let req = axum::http::Request::from_parts(parts, body);
        return no_store_private(next.run(req).await);
    }

    let is_mercury_spa = path == "/apps/mercury"
        || path.starts_with("/apps/mercury/")
        || path == "/mercury"
        || path.starts_with("/mercury/");
    let is_saturn_spa = ((path == "/apps/saturn" || path.starts_with("/apps/saturn/"))
        && !path.starts_with("/apps/saturn/assets/"))
        || ((path == "/saturn" || path.starts_with("/saturn/"))
            && !path.starts_with("/saturn/assets/")
            && !path.starts_with("/saturn/icons/")
            && !path.starts_with("/saturn/favicon/"));
    let is_god_mode_spa =
        (path == "/god-mode" || path.starts_with("/god-mode/")) && !path.starts_with("/god-mode/assets/");
    let is_venus_spa = ((path == "/apps/venus" || path.starts_with("/apps/venus/"))
        || (path == "/venus" || path.starts_with("/venus/")))
        && !path.starts_with("/apps/venus/assets/")
        && !path.starts_with("/apps/venus/api/")
        && !path.starts_with("/apps/venus/q/")
        && !path.starts_with("/apps/venus/p/")
        && !path.starts_with("/apps/venus/share/")
        && !path.starts_with("/apps/venus/mcp")
        && !path.starts_with("/apps/venus/compat")
        && !path.starts_with("/venus/assets/")
        && !path.starts_with("/venus/api/")
        && !path.starts_with("/venus/q/")
        && !path.starts_with("/venus/p/")
        && !path.starts_with("/venus/share/")
        && !path.starts_with("/venus/mcp")
        && !path.starts_with("/venus/compat")
        && !matches!(
            path.as_str(),
            "/apps/venus/script.js"
                | "/apps/venus/recorder.js"
                | "/apps/venus/venus-mark.svg"
                | "/apps/venus/venus-mark-dark.svg"
                | "/apps/venus/favicon.ico"
                | "/apps/venus/health"
                | "/apps/venus/ready"
                | "/venus/script.js"
                | "/venus/recorder.js"
                | "/venus/venus-mark.svg"
                | "/venus/venus-mark-dark.svg"
                | "/venus/favicon.ico"
                | "/venus/health"
                | "/venus/ready"
        );

    if is_mercury_spa || is_saturn_spa || is_god_mode_spa || is_venus_spa {
        let Some(user) = auth_bridge::authenticate_browser_session(&st, req.headers()).await else {
            return login_redirect(&full_next);
        };
        let acc = access::resolve_access(&st, &user.email).await;
        if is_mercury_spa && !acc.mercury {
            return access::forbidden_page("Mercury", &user.email);
        }
        if is_saturn_spa && !acc.saturn {
            return access::forbidden_page("Saturn", &user.email);
        }
        if is_god_mode_spa && !acc.is_superadmin {
            return access::forbidden_page("Saturn God Mode", &user.email);
        }
        if is_venus_spa && !acc.venus {
            return access::forbidden_page("Venus", &user.email);
        }
        if is_venus_spa && (path == "/venus" || path.starts_with("/venus/")) {
            let tail = full_next.strip_prefix("/venus").unwrap_or("/");
            let target = format!("/apps/venus{tail}");
            return no_store_private(axum::response::Redirect::to(&target).into_response());
        }
        return no_store_private(next.run(req).await);
    }

    let is_pulsar_super_admin_page = (path == "/apps/pulsar/super_admin"
        || path.starts_with("/apps/pulsar/super_admin/")
        || path == "/pulsar/super_admin"
        || path.starts_with("/pulsar/super_admin/"))
        && !path.ends_with("/super_admin/sign_in");
    let is_pulsar_spa = (path == "/apps/pulsar"
        || path.starts_with("/apps/pulsar/")
        || path == "/pulsar"
        || path.starts_with("/pulsar/"))
        && !is_pulsar_super_admin_page
        && !path.starts_with("/apps/pulsar/super_admin")
        && !path.starts_with("/apps/pulsar/login")
        && !path.starts_with("/apps/pulsar/auth/")
        && !path.starts_with("/apps/pulsar/assets/")
        && !path.starts_with("/apps/pulsar/brand-assets/")
        && !path.starts_with("/apps/pulsar/fonts/")
        && !path.starts_with("/apps/pulsar/i18n/")
        && !path.starts_with("/apps/pulsar/widget")
        && !path.starts_with("/apps/pulsar/hc/")
        && !path.starts_with("/apps/pulsar/survey/")
        && !path.starts_with("/apps/pulsar/installation/")
        && !path.starts_with("/pulsar/super_admin")
        && !path.starts_with("/pulsar/login")
        && !path.starts_with("/pulsar/auth/")
        && !path.starts_with("/pulsar/assets/")
        && !path.starts_with("/pulsar/brand-assets/")
        && !path.starts_with("/pulsar/fonts/")
        && !path.starts_with("/pulsar/i18n/")
        && !path.starts_with("/pulsar/widget")
        && !path.starts_with("/pulsar/hc/")
        && !path.starts_with("/pulsar/survey/")
        && !path.starts_with("/pulsar/installation/")
        && !matches!(
            path.as_str(),
            "/apps/pulsar/favicon.ico"
                | "/apps/pulsar/favicon-32x32.png"
                | "/apps/pulsar/apple-touch-icon.png"
                | "/apps/pulsar/favicon.svg"
                | "/apps/pulsar/sdk.js"
                | "/pulsar/favicon.ico"
                | "/pulsar/favicon-32x32.png"
                | "/pulsar/apple-touch-icon.png"
                | "/pulsar/favicon.svg"
                | "/pulsar/sdk.js"
        );

    if is_pulsar_super_admin_page || is_pulsar_spa {
        if let Some(user) = auth_bridge::authenticate_browser_session(&st, req.headers()).await {
            let acc = access::resolve_access(&st, &user.email).await;
            if is_pulsar_super_admin_page && !acc.is_superadmin {
                return access::forbidden_page("Pulsar SuperAdmin", &user.email);
            }
            if is_pulsar_spa && !acc.pulsar {
                return access::forbidden_page("Pulsar", &user.email);
            }
        }
        return next.run(req).await;
    }

    if path == "/api/v1/mercury/relay/send" {
        return no_store_private(next.run(req).await);
    }

    if path.starts_with("/api/v1/mercury/") || path == "/.well-known/jmap" || path.starts_with("/jmap/") {
        let (mut parts, body) = req.into_parts();
        let Some(user) = auth_bridge::authenticate_request(&st, &mut parts).await else {
            return no_store_private(pulsar::common::ApiError::unauthorized().into_response());
        };
        let acc = access::resolve_access(&st, &user.email).await;
        if !acc.mercury {
            return forbidden_json();
        }
        parts.extensions.insert(mercury::MercuryOwner {
            email: user.email.to_ascii_lowercase(),
            is_superadmin: acc.is_superadmin,
        });
        let req = axum::http::Request::from_parts(parts, body);
        return no_store_private(next.run(req).await);
    }

    let is_saturn_api = (path.starts_with("/api/workspaces/") && !path.starts_with("/api/public/"))
        || path.starts_with("/api/users/")
        || path == "/api/v1/orbit/templates/apply";
    if is_saturn_api {
        let (parts, body) = req.into_parts();
        if let Some(user) = auth_bridge::authenticate_browser_session(&st, &parts.headers).await {
            let acc = access::resolve_access(&st, &user.email).await;
            if !acc.saturn {
                return forbidden_json();
            }
        }
        let req = axum::http::Request::from_parts(parts, body);
        return next.run(req).await;
    }

    let is_pulsar_api = ((path.starts_with("/api/v1/accounts/") || path.starts_with("/api/v2/accounts/"))
        && !(method == axum::http::Method::POST && matches!(path.as_str(), "/api/v1/accounts" | "/api/v2/accounts")))
        || path.starts_with("/api/v1/orbit/accounts/");
    if is_pulsar_api {
        let (mut parts, body) = req.into_parts();
        if let Some(user) = auth_bridge::authenticate_request(&st, &mut parts).await {
            let acc = access::resolve_access(&st, &user.email).await;
            if !acc.pulsar {
                return forbidden_json();
            }
        }
        let req = axum::http::Request::from_parts(parts, body);
        return next.run(req).await;
    }

    let is_venus_api = (path.starts_with("/apps/venus/api/") || path.starts_with("/venus/api/"))
        && !matches!(
            path.as_str(),
            "/apps/venus/api/send"
                | "/apps/venus/api/batch"
                | "/apps/venus/api/record"
                | "/apps/venus/api/config"
                | "/apps/venus/api/heartbeat"
                | "/venus/api/send"
                | "/venus/api/batch"
                | "/venus/api/record"
                | "/venus/api/config"
                | "/venus/api/heartbeat"
        )
        && !path.starts_with("/apps/venus/api/auth/")
        && !path.starts_with("/apps/venus/api/share/")
        && !path.starts_with("/venus/api/auth/")
        && !path.starts_with("/venus/api/share/");
    if is_venus_api {
        let (mut parts, body) = req.into_parts();
        if let Some(user) = auth_bridge::authenticate_request(&st, &mut parts).await {
            let acc = access::resolve_access(&st, &user.email).await;
            if !acc.venus {
                return forbidden_json();
            }
        }
        let req = axum::http::Request::from_parts(parts, body);
        return next.run(req).await;
    }

    next.run(req).await
}

async fn intercept_login_attempt(
    st: OrbitState,
    path: String,
    req: axum::http::Request<axum::body::Body>,
    next: middleware::Next,
) -> Response {
    let ip_address = login_logs::extract_client_ip(req.headers());
    let user_agent = login_logs::extract_user_agent(req.headers());
    let (parts, body) = req.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 16 * 1024).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };

    let (attempted_email, is_mfa) = if path == "/auth/sign-in/" || path == "/auth/sign-in" {
        let form_email = login_logs::extract_form_email(&bytes);
        if form_email.is_empty() {
            let json_email = serde_json::from_slice::<serde_json::Value>(&bytes)
                .ok()
                .and_then(|v| v["email"].as_str().map(str::to_string))
                .unwrap_or_default();
            (json_email, false)
        } else {
            (form_email, false)
        }
    } else {
        let json_val = serde_json::from_slice::<serde_json::Value>(&bytes).ok();
        let email = json_val
            .as_ref()
            .and_then(|v| v["email"].as_str())
            .map(str::to_string)
            .or_else(|| {
                parts
                    .headers
                    .get("email")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let mfa = json_val
            .as_ref()
            .is_some_and(|v| v.get("mfa_token").is_some_and(|m| !m.is_null()));
        (email, mfa)
    };

    let rebuilt = axum::http::Request::from_parts(parts, axum::body::Body::from(bytes));
    let res = next.run(rebuilt).await;
    let status = res.status().as_u16();
    let uid_hdr = res
        .headers()
        .get("uid")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let location = res
        .headers()
        .get(axum::http::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let sets_saturn_session = res
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|c| c.contains("session-id=") && !c.contains("session-id=;"));

    let email = uid_hdr.unwrap_or(attempted_email);
    let record: Option<(&'static str, &'static str, Option<String>)> = match path.as_str() {
        "/auth/sign_in" => {
            let method = if is_mfa { "mfa" } else { "password" };
            if status == 200 {
                Some(("login_success", method, None))
            } else if status == 206 {
                Some(("mfa_challenge", "password", Some("MFA required".to_string())))
            } else {
                let reason = match status {
                    429 => "rate_limited",
                    403 => "pending_or_rejected",
                    _ => "invalid_credentials",
                };
                Some(("login_failed", method, Some(reason.to_string())))
            }
        }
        "/auth/sign-in/" | "/auth/sign-in" => {
            if let Some(err_code) = extract_query_param(location, "error_code") {
                Some(("login_failed", "saturn_form", Some(err_code)))
            } else if status == 429 {
                Some(("login_failed", "saturn_form", Some("rate_limited".to_string())))
            } else if status >= 400 {
                Some(("login_failed", "saturn_form", Some("invalid_credentials".to_string())))
            } else if sets_saturn_session {
                Some(("login_success", "saturn_form", None))
            } else {
                None
            }
        }
        "/super_admin/sign_in" => {
            let has_err = extract_query_param(location, "error").is_some();
            if (status == 200 || ((300..400).contains(&status) && !has_err)) && !has_err {
                Some(("login_success", "super_admin", None))
            } else {
                Some(("login_failed", "super_admin", Some("invalid_credentials".to_string())))
            }
        }
        _ => None,
    };

    if let Some((event, method, reason)) = record {
        login_logs::spawn_record(
            st,
            login_logs::LoginLogInput {
                email,
                user_name: None,
                event,
                method,
                status_code: status,
                reason,
                ip_address,
                user_agent,
                meta: json!({ "path": path }),
            },
        );
    }

    res
}

fn extract_query_param(url: &str, key: &str) -> Option<String> {
    let (_, query) = url.split_once('?')?;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
            && !v.trim().is_empty()
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

async fn static_cache_headers(req: axum::http::Request<axum::body::Body>, next: middleware::Next) -> Response {
    let path = req.uri().path().to_owned();
    let mut res = next.run(req).await;
    if path.starts_with("/apps/mercury/") || path.starts_with("/mercury/") {
        res.headers_mut()
            .entry("cross-origin-opener-policy")
            .or_insert(axum::http::HeaderValue::from_static("same-origin"));
    }
    if res.status() != StatusCode::OK || res.headers().contains_key(axum::http::header::CACHE_CONTROL) {
        return res;
    }
    let val = if path.starts_with("/apps/pulsar/assets/")
        || path.starts_with("/pulsar/assets/")
        || path.starts_with("/assets/")
        || path.starts_with("/apps/saturn/assets/")
        || path.starts_with("/saturn/assets/")
        || path.starts_with("/apps/venus/assets/")
        || path.starts_with("/venus/assets/")
        || path.starts_with("/tools/klyro/assets/")
        || path.starts_with("/god-mode/assets/")
        || path.starts_with("/spaces/assets/")
        || ((path.starts_with("/apps/mercury/") || path.starts_with("/mercury/"))
            && (path.ends_with(".wasm") || path.ends_with(".js") || path.ends_with(".otf") || path.ends_with(".ico")))
    {
        Some("public, max-age=31536000, immutable")
    } else if path.starts_with("/apps/pulsar/fonts/")
        || path.starts_with("/apps/pulsar/brand-assets/")
        || path.starts_with("/pulsar/fonts/")
        || path.starts_with("/pulsar/brand-assets/")
        || path.starts_with("/fonts/")
    {
        Some("public, max-age=2592000")
    } else if res
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.starts_with("text/html"))
    {
        Some("no-cache")
    } else {
        None
    };
    if let Some(v) = val {
        res.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static(v),
        );
    }
    res
}

async fn klyro_short_domain_dispatch(
    State(st): State<OrbitState>,
    req: axum::http::Request<axum::body::Body>,
    next: middleware::Next,
) -> Response {
    if let Some(host) = req
        .headers()
        .get(axum::http::header::HOST)
        .and_then(|v| v.to_str().ok())
        && st.klyro.is_short_domain(host)
    {
        return orbit_tool_klyro::dispatch_short_domain(st.klyro.clone(), req).await;
    }
    next.run(req).await
}

pub fn build_router(state: OrbitState) -> Router {
    let orbit_api = Router::new()
        .nest("/api/v1/orbit/accounts/{account_id}", bridge::routes())
        .nest("/api/v1/orbit/auth", auth_bridge::routes())
        .nest("/api/v1/orbit/templates", templates::routes())
        .nest(
            "/api/v1/orbit",
            theme::routes()
                .merge(databases::routes())
                .merge(access::routes())
                .merge(login_logs::routes()),
        )
        .with_state(state.clone());

    let venus_router = Router::new()
        .route(
            "/apps/venus",
            get(|| async { axum::response::Redirect::to("/apps/venus/") }),
        )
        .nest("/apps/venus/", venus::router(state.venus.clone()))
        .nest("/venus/", venus::router(state.venus.clone()))
        .layer(venus::cors_layer());

    let core_router = Router::new()
        .route("/", get(|| async { axum::response::Redirect::temporary("/master/") }))
        .route("/master", get(|| async { axum::response::Redirect::to("/master/") }))
        .route("/master/", get(master_hub))
        .route(
            "/master/auth",
            get(|| async { axum::response::Redirect::to("/master/auth/login") }),
        )
        .route("/master/auth/", get(master_auth))
        .route("/master/auth/{*rest}", get(master_auth))
        .route("/health", get(health))
        .route("/ready", get(health))
        .route("/favicon.ico", get(favicon_ico))
        .route("/robots.txt", get(saturn::web::robots_txt))
        .with_state(state.clone())
        .merge(orbit_api)
        .merge(orbit_tool_veyra::router(state.veyra.clone()))
        .merge(orbit_tool_polaris::router(state.polaris.clone()))
        .merge(orbit_tool_relay::router(state.relay.clone()))
        .merge(orbit_tool_strata::router(state.strata.clone()))
        .merge(orbit_tool_zenith::router(state.zenith.clone()))
        .merge(orbit_tool_klyro::router(state.klyro.clone()))
        .merge(mercury::router(state.mercury.clone()))
        .merge(pulsar::router(state.pulsar.clone()))
        .merge(saturn::api_router(state.saturn.clone()))
        .route("/api/{*rest}", any(saturn::web::api_not_found))
        .route("/auth/{*rest}", any(saturn::web::not_implemented))
        .merge(saturn::spa_router(state.saturn.clone()))
        .layer(saturn::cors_layer());

    core_router
        .merge(venus_router)
        .layer(middleware::from_fn_with_state(state.clone(), require_orbit_auth))
        .layer(middleware::from_fn_with_state(state, klyro_short_domain_dispatch))
        .layer(middleware::from_fn(static_cache_headers))
        .layer(middleware::from_fn(saturn::web::security_headers))
        .layer(middleware::from_fn(saturn::web::peer_header))
        .layer(CompressionLayer::new())
        .layer(
            TraceLayer::new_for_http().make_span_with(|request: &axum::http::Request<_>| {
                tracing::info_span!("http", method = %request.method(), path = %request.uri().path())
            }),
        )
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(env("RUST_LOG", "info,tower_http=warn"))
        .init();

    let db_targets = databases::DbTargets::from_env();
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(String::as_str);

    if cmd == Some("init-db") {
        databases::ensure_databases(&db_targets).await?;
        tracing::info!(
            pulsar = %db_targets.meta.pulsar_name,
            saturn = %db_targets.meta.saturn_name,
            mercury = %db_targets.meta.mercury_name,
            venus = %db_targets.meta.venus_name,
            klyro = %db_targets.meta.klyro_name,
            polaris = %db_targets.meta.polaris_name,
            "orbit databases initialized"
        );
        return Ok(());
    }

    if db_targets.auto_create {
        databases::ensure_databases(&db_targets).await?;
    }

    let max_conns: u32 = env("DB_POOL", "10").parse()?;

    if cmd == Some("year-in-review") {
        let db = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .after_connect(|conn, _| {
                Box::pin(async move {
                    sqlx::query("SELECT set_config('statement_timeout', $1, false)")
                        .bind("600s")
                        .execute(conn)
                        .await?;
                    Ok(())
                })
            })
            .connect(&db_targets.pulsar_url)
            .await?;
        return pulsar::reports::year_in_review_task(&db, &args[2..]).await;
    }

    let pulsar_db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(max_conns)
        .connect(&db_targets.pulsar_url)
        .await?;
    let saturn_db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(max_conns)
        .connect(&db_targets.saturn_url)
        .await?;
    let mercury_db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(std::time::Duration::from_secs(3))
        .connect(&db_targets.mercury_url)
        .await
        .map_err(|e| {
            tracing::warn!(
                database = %db_targets.meta.mercury_name,
                error = %e,
                "mercury postgres pool unavailable; mail DB stats will show unavailable"
            );
            e
        })
        .ok();
    let venus_db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(max_conns)
        .connect(&db_targets.venus_url)
        .await?;
    let klyro_db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(max_conns)
        .connect(&db_targets.klyro_url)
        .await?;

    pulsar::migrate(&pulsar_db).await?;
    saturn::migrate(&saturn_db).await?;
    mercury::ensure_vault_schema(&pulsar_db).await?;
    access::ensure_schema(&pulsar_db).await?;
    login_logs::ensure_schema(&pulsar_db).await?;
    venus::migrate(&venus_db).await?;
    orbit_tool_klyro::migrate(&klyro_db).await?;

    let frontend_url = std::env::var("FRONTEND_URL")
        .or_else(|_| std::env::var("WEB_URL"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "http://localhost:3000".into());

    let pulsar_storage_dir = env("PULSAR_STORAGE_DIR", "storage/pulsar");
    std::fs::create_dir_all(&pulsar_storage_dir)?;
    // Pulsar's storage module reads STORAGE_DIR from env; set it if unset so files land in storage/pulsar.
    if std::env::var_os("STORAGE_DIR").is_none() {
        // Safety: invoked once on startup before worker tasks spawn.
        unsafe { std::env::set_var("STORAGE_DIR", &pulsar_storage_dir) };
    }

    let secret_key = std::env::var("SECRET_KEY")
        .or_else(|_| std::env::var("SECRET_KEY_BASE"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            tracing::warn!("SECRET_KEY / SECRET_KEY_BASE not set, using insecure dev key");
            "orbit-insecure-dev-key".into()
        });
    if std::env::var_os("SECRET_KEY_BASE").is_none() {
        // Safety: invoked once on startup before worker tasks spawn.
        unsafe { std::env::set_var("SECRET_KEY_BASE", &secret_key) };
    }

    let saturn_storage_dir = env("SATURN_STORAGE_DIR", "storage/saturn");
    std::fs::create_dir_all(&saturn_storage_dir)?;

    let pulsar_state = pulsar::common::AppState {
        db: pulsar_db.clone(),
        hub: pulsar::cable::Hub::with_db(pulsar_db.clone()),
        public_dir: env("PULSAR_WEB_DIR", "web/apps/pulsar/build/client").into(),
        frontend_url: frontend_url.clone(),
    };

    let live_server_secret_key = std::env::var("LIVE_SERVER_SECRET_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let saturn_cfg = saturn::common::Config {
        cookie_secure: frontend_url.starts_with("https://"),
        web_url: frontend_url.clone(),
        secret_key: secret_key.clone(),
        web_dir: env("SATURN_WEB_DIR", "web/apps/saturn").into(),
        storage_dir: saturn_storage_dir.into(),
        file_size_limit: env("FILE_SIZE_LIMIT", "5242880").parse()?,
        live_server_secret_key,
    };
    let saturn_state = saturn::common::AppState {
        db: saturn_db.clone(),
        cfg: Arc::new(saturn_cfg),
    };

    let mercury_state = mercury::AppState::new(
        mercury_db.clone(),
        db_targets.meta.mercury_name.clone(),
        "web/apps/mercury".into(),
        std::env::var("MERCURY_JMAP_URL").ok(),
    )
    .with_vault(pulsar_db.clone(), secret_key.clone())
    .with_relay(
        std::env::var("MERCURY_RELAY_API_KEY").ok(),
        std::env::var("MERCURY_RELAY_DEFAULT_FROM").ok(),
    );

    let venus_secret = std::env::var("APP_SECRET")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| secret_key.clone());
    let venus_cfg = Arc::new(venus::build_config_from_env(
        db_targets.venus_url.clone(),
        venus_secret,
        frontend_url.clone(),
        env("VENUS_WEB_DIR", "web/apps/venus/build/client"),
    )?);
    let venus_geoip = venus::common::GeoIpState::from_config(&venus_cfg);
    let venus_state = venus::common::AppState {
        db: venus_db.clone(),
        config: venus_cfg,
        geoip: venus_geoip,
    };

    let veyra_cfg = Arc::new(orbit_tool_veyra::VeyraConfig::from_env());
    let polaris_cfg = Arc::new(orbit_tool_polaris::PolarisConfig::from_env());
    let klyro_cfg = orbit_tool_klyro::KlyroConfig::from_env();
    let klyro_state = orbit_tool_klyro::KlyroState::new(klyro_db.clone(), klyro_cfg, veyra_cfg.clone());
    orbit_tool_klyro::seed_default_domains(&klyro_state).await?;

    let orbit_state = OrbitState {
        pulsar: pulsar_state.clone(),
        saturn: saturn_state.clone(),
        mercury: mercury_state.clone(),
        venus: venus_state.clone(),
        veyra: veyra_cfg,
        polaris: polaris_cfg,
        relay: Arc::new(orbit_tool_relay::RelayConfig::from_env()),
        strata: Arc::new(orbit_tool_strata::StrataConfig::from_env()),
        zenith: Arc::new(orbit_tool_zenith::ZenithConfig::from_env()),
        klyro: klyro_state,
        db_meta: db_targets.meta.clone(),
    };

    match cmd {
        Some("migrate") => return Ok(()),
        Some("seed") => {
            let seed_args = &args[2..];
            pulsar::seed::run(&pulsar_db, seed_args).await?;
            let seed_email = seed_args.first().map(String::as_str).unwrap_or("admin@orbit.local");
            sqlx::query(
                "UPDATE users SET \"type\" = 'SuperAdmin', approval_status = 'approved', confirmed_at = COALESCE(confirmed_at, now())
                 WHERE lower(email) = lower($1) AND provider = 'email'",
            )
            .bind(seed_email)
            .execute(&pulsar_db)
            .await?;
            access::ensure_schema(&pulsar_db).await?;
            saturn::users::seed(&saturn_state, seed_args).await?;
            venus::seed_admin(
                &venus_db,
                seed_email,
                seed_args.get(1).map(String::as_str).unwrap_or("OrbitPass123!"),
            )
            .await?;
            bridge::seed_default_hook(&orbit_state).await?;
            templates::seed_default_examples(&orbit_state, None).await?;
            return Ok(());
        }
        Some("seed-templates") => {
            let ws_slug = args.get(2).map(String::as_str);
            templates::seed_default_examples(&orbit_state, ws_slug).await?;
            return Ok(());
        }
        Some("mercury-add") => {
            use std::io::Read;
            let email = args.get(2).map(String::as_str).ok_or_else(|| {
                anyhow::anyhow!(
                    "Usage: orbit mercury-add <email> --password-stdin [--owner <email>] [--default] [display_name]"
                )
            })?;
            let rest = &args[3..];
            let is_default = rest.iter().any(|a| a == "--default");
            let from_stdin = rest.iter().any(|a| a == "--password-stdin");
            let mut owner_override: Option<&str> = None;
            let mut positional: Vec<&str> = Vec::new();
            let mut idx = 0;
            while idx < rest.len() {
                let cur = rest[idx].as_str();
                if cur == "--owner" {
                    owner_override = rest.get(idx + 1).map(String::as_str);
                    idx += 2;
                    continue;
                }
                if cur != "--default" && cur != "--password-stdin" {
                    positional.push(cur);
                }
                idx += 1;
            }
            let password = if from_stdin {
                let mut buf = String::new();
                std::io::stdin().read_to_string(&mut buf)?;
                buf.trim_end_matches(['\r', '\n']).to_string()
            } else {
                positional
                    .first()
                    .copied()
                    .ok_or_else(|| anyhow::anyhow!("Password required (pass --password-stdin or <password>)"))?
                    .to_string()
            };
            let display_name = if from_stdin {
                positional.first().copied()
            } else {
                positional.get(1).copied()
            };
            let owner_email = match owner_override {
                Some(o) if !o.trim().is_empty() => o.trim().to_ascii_lowercase(),
                _ => sqlx::query_scalar::<_, Option<String>>(
                    "SELECT COALESCE(
                        (SELECT lower(email) FROM users WHERE \"type\" = 'SuperAdmin' ORDER BY id ASC LIMIT 1),
                        (SELECT lower(email) FROM users ORDER BY id ASC LIMIT 1),
                        'admin@circleit.dev'
                     )",
                )
                .fetch_one(&pulsar_db)
                .await?
                .unwrap_or_else(|| "admin@circleit.dev".to_string()),
            };
            let acct = mercury_state
                .upsert_account_verified(&owner_email, email, &password, display_name, None, is_default)
                .await
                .map_err(|(code, msg)| anyhow::anyhow!("mercury-add failed ({code}): {msg}"))?;
            println!(
                "Added Mercury account id={} owner={} email={} default={}",
                acct.id, owner_email, acct.email, acct.is_default
            );
            return Ok(());
        }
        Some("set-avatar") => {
            let email = args
                .get(2)
                .map(String::as_str)
                .ok_or_else(|| anyhow::anyhow!("Usage: orbit set-avatar <email> <image-file>"))?;
            let path = args
                .get(3)
                .map(String::as_str)
                .ok_or_else(|| anyhow::anyhow!("Usage: orbit set-avatar <email> <image-file>"))?;
            let bytes = std::fs::read(path)?;
            let uid: i64 = sqlx::query_scalar(
                "SELECT id::bigint FROM users WHERE lower(email) = lower($1) AND provider = 'email' ORDER BY id ASC LIMIT 1",
            )
            .bind(email.trim())
            .fetch_optional(&pulsar_db)
            .await?
            .ok_or_else(|| anyhow::anyhow!("User not found: {email}"))?;
            let fname = std::path::Path::new(path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("avatar.png");
            let url = pulsar::storage::set_avatar_bytes(&pulsar_db, "User", uid, fname, &bytes)
                .await
                .map_err(|e| anyhow::anyhow!("set_avatar_bytes failed: {:?}", e))?;
            let _ = sqlx::query(
                "UPDATE users SET avatar = $1, avatar_asset_id = NULL, updated_at = now() WHERE lower(email) = lower($2)",
            )
            .bind(&url)
            .bind(email.trim())
            .execute(&saturn_db)
            .await;
            println!("Updated avatar for {email} (user_id={uid}): {url}");
            return Ok(());
        }
        _ => {}
    }

    pulsar::spawn_background(pulsar_state);
    saturn::spawn_background(saturn_state.clone());
    mercury::spawn_background(mercury_state);
    bridge::spawn_status_sync(orbit_state.clone());
    login_logs::spawn_cleanup_loop(pulsar_db.clone());

    let addr = env("BIND", "0.0.0.0:3000");
    tracing::info!(
        "orbit listening on {addr} (Apps at /apps/{{pulsar,saturn,mercury,venus}}/, Tools at /tools/{{veyra,polaris,relay,strata,zenith,klyro}}/)"
    );
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(
        listener,
        build_router(orbit_state).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    saturn::flush_shutdown(&saturn_state).await;
    pulsar_db.close().await;
    saturn_db.close().await;
    venus_db.close().await;
    klyro_db.close().await;
    if let Some(m_db) = mercury_db {
        m_db.close().await;
    }
    tracing::info!("orbit shutdown complete");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            sig.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lazy_test_state() -> OrbitState {
        let pulsar_db = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/db_orbit_pulsar")
            .expect("lazy pulsar pool");
        let saturn_db = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/db_orbit_saturn")
            .expect("lazy saturn pool");
        let pulsar_state = pulsar::common::AppState {
            db: pulsar_db,
            hub: pulsar::cable::Hub::default(),
            public_dir: "web/apps/pulsar/build/client".into(),
            frontend_url: "http://localhost:3000".into(),
        };
        let saturn_state = saturn::common::AppState {
            db: saturn_db,
            cfg: Arc::new(saturn::common::Config {
                cookie_secure: false,
                web_url: "http://localhost:3000".into(),
                secret_key: "test-key".into(),
                web_dir: "web/apps/saturn".into(),
                storage_dir: "storage/saturn".into(),
                file_size_limit: 5_242_880,
                live_server_secret_key: None,
            }),
        };
        let mercury_state =
            mercury::AppState::new(None, "db_orbit_mercury".to_string(), "web/apps/mercury".into(), None);
        let venus_db = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/db_orbit_venus")
            .expect("lazy venus pool");
        let venus_cfg = Arc::new(venus::common::Config {
            database_url: String::new(),
            bind: "127.0.0.1:0".into(),
            app_secret: "test-key".into(),
            derived_secret: venus::crypto::derive_secret("test-key"),
            web_url: "http://localhost:3000".into(),
            db_pool: 5,
            two_factor_encryption_key: None,
            disable_login: false,
            disable_bot_check: false,
            disable_ip_collection: false,
            skip_location_headers: false,
            ignore_ips: vec![],
            ignore_hostnames: vec![],
            ignore_asns: vec![],
            client_ip_header: None,
            trusted_proxy_presets: vec![],
            num_proxies: None,
            trusted_proxies: vec![],
            veyra_base_url: None,
            veyra_api_key: None,
            salt_rotation: "month".into(),
            tracker_script_names: vec![],
            collect_api_endpoint: Some("/apps/venus/api/send".into()),
            mcp_enabled: false,
            web_dir: "web/apps/venus/build/client".into(),
        });
        let venus_state = venus::common::AppState {
            db: venus_db,
            config: venus_cfg,
            geoip: Default::default(),
        };
        let klyro_db = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/db_orbit_klyro")
            .expect("lazy klyro pool");
        let veyra_cfg = Arc::new(orbit_tool_veyra::VeyraConfig::from_env());
        let klyro_state = orbit_tool_klyro::KlyroState::new(
            klyro_db,
            orbit_tool_klyro::KlyroConfig::from_lookup(|_| None),
            veyra_cfg.clone(),
        );
        OrbitState {
            pulsar: pulsar_state,
            saturn: saturn_state,
            mercury: mercury_state,
            venus: venus_state,
            veyra: veyra_cfg,
            polaris: Arc::new(orbit_tool_polaris::PolarisConfig::from_env()),
            relay: Arc::new(orbit_tool_relay::RelayConfig::from_env()),
            strata: Arc::new(orbit_tool_strata::StrataConfig::from_env()),
            zenith: Arc::new(orbit_tool_zenith::ZenithConfig::from_env()),
            klyro: klyro_state,
            db_meta: databases::DbMeta::default(),
        }
    }

    #[tokio::test]
    async fn orbit_router_builds_without_overlapping_routes() {
        let _router = build_router(lazy_test_state());
    }

    #[tokio::test]
    async fn master_hub_redirects_unauthenticated_to_login() {
        let res = master_hub(State(lazy_test_state()), axum::http::HeaderMap::new()).await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            res.headers()
                .get(axum::http::header::LOCATION)
                .and_then(|v| v.to_str().ok()),
            Some("/master/auth/login?next=%2Fmaster%2F")
        );
        assert_eq!(
            res.headers()
                .get(axum::http::header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store, private")
        );
        assert_eq!(
            res.headers()
                .get(axum::http::header::VARY)
                .and_then(|v| v.to_str().ok()),
            Some("Cookie")
        );
    }

    async fn raw_http_get(addr: std::net::SocketAddr, path: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect loopback");
        let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).await.expect("write request");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.expect("read response");
        String::from_utf8_lossy(&raw).into_owned()
    }

    /// Full middleware stack: the public lanes reach Zenith's proxy, everything else is gated, and a
    /// WebSocket upgrade survives every layer.
    #[tokio::test]
    async fn zenith_lanes_through_the_full_stack() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        async fn serve(app: axum::Router) -> std::net::SocketAddr {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("addr");
            tokio::spawn(async move { axum::serve(listener, app).await });
            addr
        }
        async fn read_head(stream: &mut tokio::net::TcpStream) -> Vec<u8> {
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                head.push(stream.read_u8().await.expect("head"));
            }
            head
        }
        // Stands in for Zenith: accepts the upgrade, then echoes one message.
        let zenith = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let upstream = zenith.local_addr().expect("addr");
        tokio::spawn(async move {
            let (mut io, _) = zenith.accept().await.expect("accept");
            read_head(&mut io).await;
            io.write_all(b"HTTP/1.1 101 Switching Protocols\r\nConnection: upgrade\r\nUpgrade: websocket\r\n\r\n")
                .await
                .expect("switch");
            let mut buf = [0u8; 4];
            io.read_exact(&mut buf).await.expect("read");
            io.write_all(&buf).await.expect("write");
        });

        let mut state = lazy_test_state();
        state.zenith = Arc::new(orbit_tool_zenith::ZenithConfig::new(None, None));
        let addr = serve(build_router(state.clone())).await;
        // Unconfigured Zenith errors on its own public lane only, Orbit's pages still answer.
        for path in ["health", "public-dashboards/t", "static/app.css"] {
            let answer = raw_http_get(addr, &format!("/tools/zenith/{path}")).await;
            assert!(answer.starts_with("HTTP/1.1 503 "), "{path}: {answer}");
        }
        assert!(raw_http_get(addr, "/robots.txt").await.starts_with("HTTP/1.1 200 "));
        assert!(
            raw_http_get(addr, "/tools/zenith/api/x")
                .await
                .starts_with("HTTP/1.1 401 ")
        );

        state.zenith = Arc::new(orbit_tool_zenith::ZenithConfig::new(
            Some(format!("http://{upstream}")),
            None,
        ));
        let addr = serve(build_router(state)).await;
        let mut ws = tokio::net::TcpStream::connect(addr).await.expect("connect");
        ws.write_all(
            b"GET /tools/zenith/api/live HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\n\
              Upgrade: websocket\r\nAuthorization: Bearer zt\r\n\r\n",
        )
        .await
        .expect("handshake");
        let head = read_head(&mut ws).await;
        assert!(head.starts_with(b"HTTP/1.1 101"), "{}", String::from_utf8_lossy(&head));
        ws.write_all(b"ping").await.expect("send");
        let mut echoed = [0u8; 4];
        ws.read_exact(&mut echoed).await.expect("echo");
        assert_eq!(&echoed, b"ping");
    }

    #[tokio::test]
    async fn auth_gates_block_unauthenticated_master_saturn_mercury_and_apis() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        let router = build_router(lazy_test_state());
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });

        for (path, expected_loc) in [
            ("/master/", "location: /master/auth/login?next=%2fmaster%2f"),
            (
                "/apps/mercury/",
                "location: /master/auth/login?next=%2fapps%2fmercury%2f",
            ),
            ("/apps/saturn/", "location: /master/auth/login?next=%2fapps%2fsaturn%2f"),
            (
                "/apps/saturn/orbitco/projects/",
                "location: /master/auth/login?next=%2fapps%2fsaturn%2forbitco%2fprojects%2f",
            ),
            ("/apps/venus/", "location: /master/auth/login?next=%2fapps%2fvenus%2f"),
            (
                "/apps/venus/dashboard",
                "location: /master/auth/login?next=%2fapps%2fvenus%2fdashboard",
            ),
            ("/tools/veyra/", "location: /master/auth/login?next=%2ftools%2fveyra%2f"),
            (
                "/tools/polaris/",
                "location: /master/auth/login?next=%2ftools%2fpolaris%2f",
            ),
            ("/tools/klyro/", "location: /master/auth/login?next=%2ftools%2fklyro%2f"),
            ("/tools/relay/", "location: /master/auth/login?next=%2ftools%2frelay%2f"),
            (
                "/tools/strata/",
                "location: /master/auth/login?next=%2ftools%2fstrata%2f",
            ),
            (
                "/tools/strata/operations/list",
                "location: /master/auth/login?next=%2ftools%2fstrata%2foperations%2flist",
            ),
            (
                "/tools/zenith/",
                "location: /master/auth/login?next=%2ftools%2fzenith%2f",
            ),
            (
                "/tools/zenith/d/1",
                "location: /master/auth/login?next=%2ftools%2fzenith%2fd%2f1",
            ),
            (
                "/tools/relay/api/channels",
                "location: /master/auth/login?next=%2ftools%2frelay%2fapi%2fchannels",
            ),
            (
                "/apps/pulsar/login?next=%2Fmaster%2F",
                "location: /master/auth/login?next=%2fmaster%2f",
            ),
        ] {
            let resp = raw_http_get(addr, path).await;
            let lower = resp.to_ascii_lowercase();
            assert!(resp.starts_with("HTTP/1.1 303 "), "path={path} resp={resp}");
            assert!(
                lower.contains(&expected_loc.to_ascii_lowercase()),
                "path={path} resp={resp}"
            );
            assert!(
                lower.contains("cache-control: no-store, private"),
                "path={path} resp={resp}"
            );
        }

        for api_path in [
            "/api/v1/mercury/accounts",
            "/api/v1/mercury/status",
            "/api/v1/orbit/databases",
            "/api/v1/orbit/admin/login-logs",
            "/tools/klyro/api/v1/links",
        ] {
            let resp = raw_http_get(addr, api_path).await;
            assert!(resp.starts_with("HTTP/1.1 401 "), "api_path={api_path} resp={resp}");
        }

        let klyro_health = raw_http_get(addr, "/tools/klyro/health").await;
        assert!(klyro_health.starts_with("HTTP/1.1 200 "), "resp={klyro_health}");
        assert!(klyro_health.contains("\"service\":\"klyro\""));

        // Host header matching go.circleit.dev must bypass Orbit auth cleanly.
        {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect loopback");
            stream
                .write_all(b"GET /robots.txt HTTP/1.1\r\nHost: go.circleit.dev\r\nConnection: close\r\n\r\n")
                .await
                .expect("write");
            let mut raw = Vec::new();
            stream.read_to_end(&mut raw).await.expect("read");
            let text = String::from_utf8_lossy(&raw);
            assert!(text.starts_with("HTTP/1.1 200 "), "go.circleit.dev resp={text}");
            assert!(text.contains("User-agent: *"));
        }

        let auth_resp = raw_http_get(addr, "/master/auth/login").await;
        assert!(auth_resp.starts_with("HTTP/1.1 200 "), "resp={auth_resp}");
        assert!(auth_resp.contains("Unified Workspace SSO"));

        let inkfolk = raw_http_get(addr, "/api/v1/orbit/inkfolk.min.js").await;
        assert!(inkfolk.starts_with("HTTP/1.1 200 "), "script status: {inkfolk:.100}");
        assert!(inkfolk.contains("createAvatarDataUri"));

        for s_path in ["/apps/venus/script.js", "/venus/script.js"] {
            let script_resp = raw_http_get(addr, s_path).await;
            assert!(
                script_resp.starts_with("HTTP/1.1 200 "),
                "path={s_path} resp={script_resp}"
            );
            assert!(script_resp.contains("/apps/venus/api/send"));
            assert!(!script_resp.contains("__COLLECT_API_"));
        }

        srv.abort();
    }

    #[tokio::test]
    async fn databases_endpoint_rejects_unauthenticated() {
        let req = axum::http::Request::builder()
            .uri("/api/v1/orbit/databases")
            .body(axum::body::Body::empty())
            .expect("empty request");
        let res = databases::get_databases(State(lazy_test_state()), req).await;
        match res {
            Err(pulsar::common::ApiError(code, _)) => assert_eq!(code, StatusCode::UNAUTHORIZED),
            other => panic!("expected 401 unauthorized, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn avatar_routes_reject_unauthenticated() {
        let req_post = axum::http::Request::builder()
            .method(axum::http::Method::POST)
            .uri("/api/v1/orbit/admin/users/1/avatar")
            .body(axum::body::Body::empty())
            .expect("req");
        match access::upload_user_avatar(State(lazy_test_state()), axum::extract::Path(1), req_post).await {
            Err(pulsar::common::ApiError(code, _)) => assert_eq!(code, StatusCode::UNAUTHORIZED),
            other => panic!("expected 401 unauthorized on upload, got {other:?}"),
        }

        let req_del = axum::http::Request::builder()
            .method(axum::http::Method::DELETE)
            .uri("/api/v1/orbit/admin/users/1/avatar")
            .body(axum::body::Body::empty())
            .expect("req");
        match access::delete_user_avatar(State(lazy_test_state()), axum::extract::Path(1), req_del).await {
            Err(pulsar::common::ApiError(code, _)) => assert_eq!(code, StatusCode::UNAUTHORIZED),
            other => panic!("expected 401 unauthorized on delete, got {other:?}"),
        }
    }

    #[test]
    fn polaris_static_cache_control_preserves_upstream_no_cache() {
        assert_eq!(
            polaris_static_cache_control(None),
            "private, max-age=31536000, immutable"
        );
        let immut = axum::http::HeaderValue::from_static("public, max-age=31536000, immutable");
        assert_eq!(
            polaris_static_cache_control(Some(&immut)),
            "private, max-age=31536000, immutable"
        );
        let no_cache = axum::http::HeaderValue::from_static("public, no-cache");
        assert_eq!(polaris_static_cache_control(Some(&no_cache)), "private, no-cache");
        let no_store = axum::http::HeaderValue::from_static("No-Store");
        assert_eq!(polaris_static_cache_control(Some(&no_store)), "private, no-cache");
    }

    #[test]
    fn master_hub_orbit_animation_avoids_smil_and_handles_tab_visibility() {
        let html = include_str!("master.html");
        assert!(!html.contains("<animateMotion"));
        assert!(html.contains("syncOrbitAnimation"));
        assert!(html.contains("visibilitychange"));
        assert!(html.contains("id=\"kavora-fabric-svg\""));
        assert!(html.contains("KAVORA"));
        assert!(html.contains("Independent Technology Ecosystem"));
        assert!(html.contains("Build tools. Connect possibilities."));
        assert!(html.contains("sampleRoundedRect"));
    }
}
