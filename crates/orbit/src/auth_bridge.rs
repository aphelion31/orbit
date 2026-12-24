use axum::{
    Json, Router,
    extract::{FromRequestParts, State},
    http::{HeaderMap, HeaderValue, header, request::Parts},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{access, bridge::OrbitState};

#[derive(Clone, Debug)]
pub struct OrbitSessionUser {
    pub email: String,
    pub name: String,
}

/// Validates a Saturn browser session cookie (`session-id` or `admin-session-id`) and ensures the user is active.
pub async fn authenticate_browser_session(st: &OrbitState, headers: &HeaderMap) -> Option<OrbitSessionUser> {
    let (key, require_admin) = match saturn::session::cookie(headers, saturn::session::COOKIE) {
        Some(k) => (k, false),
        None => (saturn::session::cookie(headers, saturn::session::ADMIN_COOKIE)?, true),
    };
    let saturn_uid = saturn::session::load(&st.saturn, &key, require_admin)
        .await
        .ok()
        .flatten()?;
    let row: (String, String) = sqlx::query_as(
        "SELECT email,
                COALESCE(NULLIF(display_name, ''), NULLIF(TRIM(COALESCE(first_name, '') || ' ' || COALESCE(last_name, '')), ''), email)
         FROM users
         WHERE id = $1 AND is_active",
    )
    .bind(saturn_uid)
    .fetch_optional(&st.saturn.db)
    .await
    .ok()??;
    Some(OrbitSessionUser {
        email: row.0,
        name: row.1,
    })
}

/// Authenticates either a Saturn browser session cookie or Pulsar devise_token_auth / API access headers.
pub async fn authenticate_request(st: &OrbitState, parts: &mut Parts) -> Option<OrbitSessionUser> {
    if let Some(user) = authenticate_browser_session(st, &parts.headers).await {
        return Some(user);
    }
    let pulsar_user =
        <pulsar::common::CurrentUser as FromRequestParts<sqlx::PgPool>>::from_request_parts(parts, &st.pulsar.db)
            .await
            .ok()?;
    Some(OrbitSessionUser {
        email: pulsar_user.email,
        name: pulsar_user.name,
    })
}

pub fn routes() -> Router<OrbitState> {
    Router::new()
        .route("/me", get(me))
        .route("/sync_saturn", post(sync_saturn))
        .route("/exchange_saturn", post(exchange_saturn))
        .route("/exchange_venus", post(exchange_venus))
        .route("/stop_impersonate", post(stop_impersonate))
        .route("/sign_out", post(sign_out))
}

pub async fn ensure_saturn_user(
    st: &OrbitState,
    email: &str,
    name: &str,
    auto_enroll_workspace: bool,
) -> Result<Uuid, pulsar::common::ApiError> {
    let norm = email.trim().to_lowercase();
    if norm.is_empty() {
        return Err(pulsar::common::ApiError::bad("User email is required for SSO"));
    }
    if let Some(id) =
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE lower(email) = $1 AND is_active LIMIT 1")
            .bind(&norm)
            .fetch_optional(&st.saturn.db)
            .await?
    {
        return Ok(id);
    }

    let mut parts = name.trim().splitn(2, ' ');
    let first_name = parts.next().filter(|s| !s.is_empty()).unwrap_or("Orbit");
    let last_name = parts.next().unwrap_or("");
    let random_pw = format!("{}Aa1!", Uuid::new_v4().simple());

    let uid = saturn::auth::create_user(&st.saturn.db, &norm, &random_pw, first_name, last_name)
        .await
        .map_err(|_| pulsar::common::ApiError::bad("Could not provision Saturn user"))?;

    let ws_id: Option<Uuid> = if auto_enroll_workspace {
        sqlx::query_scalar("SELECT id FROM workspaces WHERE deleted_at IS NULL ORDER BY created_at LIMIT 1")
            .fetch_optional(&st.saturn.db)
            .await?
    } else {
        None
    };

    if let Some(wid) = ws_id {
        sqlx::query(
            "INSERT INTO workspace_members (workspace_id, member_id, role, created_by_id, updated_by_id, is_active)
             SELECT $1, $2, 20, $2, $2, true
             WHERE NOT EXISTS (SELECT 1 FROM workspace_members WHERE workspace_id = $1 AND member_id = $2 AND deleted_at IS NULL)",
        )
        .bind(wid)
        .bind(uid)
        .execute(&st.saturn.db)
        .await?;

        sqlx::query(
            "INSERT INTO project_members (workspace_id, project_id, member_id, role, created_by_id, updated_by_id, is_active)
             SELECT $1, p.id, $2, 20, $2, $2, true
             FROM projects p
             WHERE p.workspace_id = $1 AND p.deleted_at IS NULL AND p.archived_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM project_members pm WHERE pm.project_id = p.id AND pm.member_id = $2 AND pm.deleted_at IS NULL)",
        )
        .bind(wid)
        .bind(uid)
        .execute(&st.saturn.db)
        .await?;
    }

    sqlx::query(
        "UPDATE profiles SET is_onboarded = true, is_tour_completed = true, last_workspace_id = COALESCE($2, last_workspace_id)
         WHERE user_id = $1",
    )
    .bind(uid)
    .bind(ws_id)
    .execute(&st.saturn.db)
    .await?;

    if let Ok(Some(pid)) = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT id::bigint FROM users WHERE lower(email) = $1 AND provider = 'email' ORDER BY id ASC LIMIT 1",
    )
    .bind(&norm)
    .fetch_optional(&st.pulsar.db)
    .await
        && let Some(pid) = pid
    {
        let avatar_url = pulsar::storage::avatar_url(&st.pulsar.db, "User", pid).await;
        if !avatar_url.is_empty() {
            let _ = sqlx::query("UPDATE users SET avatar = $1, updated_at = now() WHERE id = $2")
                .bind(&avatar_url)
                .bind(uid)
                .execute(&st.saturn.db)
                .await;
        }
    }

    Ok(uid)
}

async fn me(
    State(st): State<OrbitState>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<Response, pulsar::common::ApiError> {
    let (mut parts, _) = req.into_parts();
    let user = authenticate_request(&st, &mut parts)
        .await
        .ok_or_else(pulsar::common::ApiError::unauthorized)?;
    let acc = access::resolve_access(&st, &user.email).await;
    let pulsar_uid: Option<i64> = sqlx::query_scalar(
        "SELECT id::bigint FROM users WHERE lower(email) = $1 AND provider = 'email' ORDER BY id ASC LIMIT 1",
    )
    .bind(user.email.trim().to_ascii_lowercase())
    .fetch_optional(&st.pulsar.db)
    .await
    .ok()
    .flatten();
    let avatar_url = match pulsar_uid {
        Some(pid) => pulsar::storage::avatar_url(&st.pulsar.db, "User", pid).await,
        None => String::new(),
    };
    let imp = access::verify_impersonator_cookie(&parts.headers, &st.saturn.cfg.secret_key)
        .filter(|c| c.target_email.eq_ignore_ascii_case(&user.email))
        .map(|c| {
            json!({
                "active": true,
                "admin_email": c.admin_email,
            })
        });
    let (veyra_version, polaris_version) = tokio::join!(st.veyra.live_version(), st.polaris.live_version());
    let tools = if acc.tools.any() && imp.is_none() {
        let mut granted = serde_json::Map::new();
        if acc.tools.veyra {
            granted.insert(
                "veyra".into(),
                json!({
                    "enabled": true,
                    "configured": st.veyra.is_configured(),
                    "path": "/tools/veyra/",
                    "version": veyra_version,
                }),
            );
        }
        if acc.tools.polaris {
            granted.insert(
                "polaris".into(),
                json!({
                    "enabled": true,
                    "configured": st.polaris.is_configured(),
                    "path": "/tools/polaris/",
                    "api_base": "/tools/polaris/v1",
                    "version": polaris_version,
                }),
            );
        }
        if acc.tools.relay {
            granted.insert(
                "relay".into(),
                json!({
                    "enabled": true,
                    "configured": st.relay.is_configured(),
                    "path": "/tools/relay/",
                    "version": orbit_tool_relay::VERSION,
                }),
            );
        }
        if acc.tools.strata {
            granted.insert(
                "strata".into(),
                json!({
                    "enabled": true,
                    "configured": st.strata.is_configured(),
                    "path": "/tools/strata/",
                    "version": orbit_tool_strata::VERSION,
                }),
            );
        }
        if acc.tools.zenith {
            granted.insert(
                "zenith".into(),
                json!({
                    "enabled": true,
                    "configured": st.zenith.is_configured(),
                    "path": "/tools/zenith/",
                    "version": orbit_tool_zenith::VERSION,
                }),
            );
        }
        if acc.tools.klyro {
            granted.insert(
                "klyro".into(),
                json!({
                    "enabled": true,
                    "configured": true,
                    "path": "/tools/klyro/",
                    "short_domain": st.klyro.default_domain(),
                    "version": orbit_tool_klyro::VERSION,
                }),
            );
        }
        Value::Object(granted)
    } else {
        json!(null)
    };
    let mut res = Json(json!({
        "email": user.email,
        "name": user.name,
        "avatar_url": avatar_url,
        "is_superadmin": acc.is_superadmin,
        "apps": acc.grants(),
        "venus_role": acc.venus_role,
        "default_path": acc.default_path(),
        "impersonation": imp,
        "versions": {
            "orbit": env!("CARGO_PKG_VERSION"),
            "pulsar": pulsar::VERSION,
            "saturn": saturn::VERSION,
            "mercury": mercury::VERSION,
            "venus": venus::VERSION,
            "veyra": veyra_version,
            "polaris": polaris_version,
            "klyro": orbit_tool_klyro::VERSION,
            "relay": orbit_tool_relay::VERSION,
            "strata": orbit_tool_strata::VERSION,
            "zenith": orbit_tool_zenith::VERSION,
        },
        "tools": tools,
    }))
    .into_response();
    let hdrs = res.headers_mut();
    hdrs.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, private"));
    hdrs.insert(header::VARY, HeaderValue::from_static("Cookie"));
    Ok(res)
}

/// Issue a Saturn `session-id` cookie for an authenticated Pulsar user (1x login Pulsar -> Saturn).
async fn sync_saturn(
    State(st): State<OrbitState>,
    req_headers: HeaderMap,
    user: pulsar::common::CurrentUser,
) -> Result<Response, pulsar::common::ApiError> {
    let acc = access::resolve_access(&st, &user.email).await;
    let saturn_uid = ensure_saturn_user(&st, &user.email, &user.name, acc.is_superadmin).await?;
    let key = saturn::session::create(&st.saturn, saturn_uid, false, json!({ "source": "orbit_sso" }))
        .await
        .map_err(|_| pulsar::common::ApiError::bad("Could not create Saturn session"))?;

    let cookie = saturn::session::set_cookie(
        &st.saturn,
        saturn::session::COOKIE,
        Some(&key),
        saturn::session::AGE_SECS,
    );
    let mut headers = HeaderMap::new();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        headers.append(header::SET_COOKIE, val);
    }
    if let Some(clear_imp) = access::clear_impersonator_cookie(&st) {
        headers.append(header::SET_COOKIE, clear_imp);
    }
    crate::login_logs::spawn_record(
        st.clone(),
        crate::login_logs::LoginLogInput {
            email: user.email.clone(),
            user_name: Some(user.name.clone()),
            event: "sso_sync",
            method: "sso",
            status_code: 200,
            reason: None,
            ip_address: crate::login_logs::extract_client_ip(&req_headers),
            user_agent: crate::login_logs::extract_user_agent(&req_headers),
            meta: json!({ "saturn_user_id": saturn_uid }),
        },
    );
    Ok((
        headers,
        Json(json!({
            "synced": true,
            "saturn_user_id": saturn_uid,
            "is_superadmin": acc.is_superadmin,
            "apps": acc.grants(),
            "default_path": acc.default_path(),
        })),
    )
        .into_response())
}

/// Exchange an existing Saturn `session-id` cookie for Pulsar devise_token_auth headers (1x login Saturn -> Pulsar).
async fn exchange_saturn(
    State(st): State<OrbitState>,
    headers: HeaderMap,
) -> Result<Response, pulsar::common::ApiError> {
    let key = saturn::session::cookie(&headers, saturn::session::COOKIE)
        .ok_or_else(pulsar::common::ApiError::unauthorized)?;
    let saturn_uid = saturn::session::load(&st.saturn, &key, false)
        .await
        .map_err(|_| pulsar::common::ApiError::unauthorized())?
        .ok_or_else(pulsar::common::ApiError::unauthorized)?;

    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT email, COALESCE(display_name, ''), COALESCE(first_name, ''), COALESCE(last_name, '')
         FROM users WHERE id = $1 AND is_active",
    )
    .bind(saturn_uid)
    .fetch_optional(&st.saturn.db)
    .await?;
    let (email, display_name, first_name, last_name) = row.ok_or_else(pulsar::common::ApiError::unauthorized)?;

    let acc = access::resolve_access(&st, &email).await;
    if !acc.pulsar {
        return Err(pulsar::common::ApiError::forbidden());
    }

    let full_name = if !display_name.trim().is_empty() {
        display_name
    } else {
        format!("{first_name} {last_name}").trim().to_string()
    };

    let (pid, uid, tokens) = pulsar::auth::provision_sso_user(&st.pulsar.db, &email, &full_name).await?;
    let (client, token, expiry) = pulsar::auth::issue_token(&st.pulsar.db, pid, tokens).await?;
    let data = pulsar::auth::user_json(&st.pulsar.db, pid).await?;
    Ok((
        pulsar::auth::auth_headers(&uid, &client, &token, expiry),
        Json(json!({ "data": data })),
    )
        .into_response())
}

/// Issue a Venus JWT token for any authenticated Orbit session (Saturn cookie or Pulsar header).
async fn exchange_venus(
    State(st): State<OrbitState>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<Response, pulsar::common::ApiError> {
    let (mut parts, _body) = req.into_parts();
    let user = authenticate_request(&st, &mut parts)
        .await
        .ok_or_else(pulsar::common::ApiError::unauthorized)?;
    let acc = access::resolve_access(&st, &user.email).await;
    if !acc.venus {
        return Err(pulsar::common::ApiError::forbidden());
    }
    let (token, venus_user) =
        venus::auth::provision_and_issue_sso_token(&st.venus, &user.email, &user.name, &acc.venus_role)
            .await
            .map_err(|_| pulsar::common::ApiError::bad("Could not issue Venus SSO session"))?;
    let mut res = Json(json!({ "token": token, "user": venus_user })).into_response();
    let hdrs = res.headers_mut();
    hdrs.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, private"));
    hdrs.insert(header::VARY, HeaderValue::from_static("Cookie"));
    Ok(res)
}

async fn stop_impersonate(
    State(st): State<OrbitState>,
    headers: HeaderMap,
) -> Result<Response, pulsar::common::ApiError> {
    let claims = access::verify_impersonator_cookie(&headers, &st.saturn.cfg.secret_key)
        .ok_or_else(pulsar::common::ApiError::unauthorized)?;

    let row: Option<(i64, String, String, Option<String>, Option<Value>)> = sqlx::query_as(
        "SELECT id::bigint, uid, name, \"type\", tokens::jsonb
         FROM users
         WHERE lower(email) = $1 AND provider = 'email' AND approval_status = 'approved'
         LIMIT 1",
    )
    .bind(claims.admin_email.trim().to_ascii_lowercase())
    .fetch_optional(&st.pulsar.db)
    .await?;

    let Some((admin_id, admin_uid, admin_name, admin_type, tokens)) = row else {
        return Err(pulsar::common::ApiError::forbidden());
    };
    if admin_type.as_deref() != Some("SuperAdmin") {
        return Err(pulsar::common::ApiError::forbidden());
    }

    if let Some(old_key) = saturn::session::cookie(&headers, saturn::session::COOKIE) {
        let _ = saturn::session::destroy(&st.saturn, &old_key).await;
    }

    let saturn_uid = ensure_saturn_user(&st, &claims.admin_email, &admin_name, true).await?;
    let new_key = saturn::session::create(&st.saturn, saturn_uid, false, json!({ "source": "orbit_sso" }))
        .await
        .map_err(|_| pulsar::common::ApiError::bad("Could not restore SuperAdmin session"))?;
    let (client, token, expiry) = pulsar::auth::issue_token(&st.pulsar.db, admin_id, tokens).await?;

    let saturn_cookie = saturn::session::set_cookie(
        &st.saturn,
        saturn::session::COOKIE,
        Some(&new_key),
        saturn::session::AGE_SECS,
    );
    let mut out_headers = HeaderMap::new();
    if let Ok(val) = HeaderValue::from_str(&saturn_cookie) {
        out_headers.append(header::SET_COOKIE, val);
    }
    if let Some(clear_imp) = access::clear_impersonator_cookie(&st) {
        out_headers.append(header::SET_COOKIE, clear_imp);
    }

    crate::login_logs::spawn_record(
        st.clone(),
        crate::login_logs::LoginLogInput {
            email: claims.admin_email.clone(),
            user_name: Some(admin_name.clone()),
            event: "stop_impersonate",
            method: "impersonate",
            status_code: 200,
            reason: None,
            ip_address: crate::login_logs::extract_client_ip(&headers),
            user_agent: crate::login_logs::extract_user_agent(&headers),
            meta: json!({ "target_email": claims.target_email }),
        },
    );

    Ok((
        out_headers,
        Json(json!({
            "stopped": true,
            "pulsar_session": {
                "access-token": token,
                "client": client,
                "uid": admin_uid,
                "expiry": expiry.to_string(),
            },
            "redirect": "/master/#access",
        })),
    )
        .into_response())
}

/// Destroy Saturn session cookie when signing out from Pulsar.
async fn sign_out(State(st): State<OrbitState>, headers: HeaderMap) -> Response {
    let signing_out_user = authenticate_browser_session(&st, &headers).await;
    if let Some(key) = saturn::session::cookie(&headers, saturn::session::COOKIE) {
        let _ = saturn::session::destroy(&st.saturn, &key).await;
    }
    if let Some(u) = signing_out_user {
        crate::login_logs::spawn_record(
            st.clone(),
            crate::login_logs::LoginLogInput {
                email: u.email,
                user_name: Some(u.name),
                event: "sign_out",
                method: "session",
                status_code: 200,
                reason: None,
                ip_address: crate::login_logs::extract_client_ip(&headers),
                user_agent: crate::login_logs::extract_user_agent(&headers),
                meta: json!({}),
            },
        );
    }
    let clear = saturn::session::set_cookie(&st.saturn, saturn::session::COOKIE, None, 0);
    let mut out_headers = HeaderMap::new();
    if let Ok(val) = HeaderValue::from_str(&clear) {
        out_headers.append(header::SET_COOKIE, val);
    }
    if let Some(clear_imp) = access::clear_impersonator_cookie(&st) {
        out_headers.append(header::SET_COOKIE, clear_imp);
    }
    (out_headers, Json(json!({ "signed_out": true }))).into_response()
}
