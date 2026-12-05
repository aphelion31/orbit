use axum::{
    Json, Router,
    extract::{FromRequestParts, State},
    http::{HeaderMap, StatusCode, request::Parts},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    common::{ApiError, AppState},
    crypto, two_factor,
};

pub const API_KEY_PREFIX: &str = "umami_";
pub const API_KEY_LENGTH: usize = 32;
#[allow(dead_code)]
pub const API_KEY_DISPLAY_LENGTH: usize = API_KEY_PREFIX.len() + 8;

pub const SHARE_TOKEN_HEADER: &str = "x-umami-share-token";
pub const SHARE_CONTEXT_HEADER: &str = "x-umami-share-context";
pub const SHARE_TOKEN_TYPE: &str = "share";
pub const PARTIAL_AUTH_TOKEN_TYPE: &str = "partial-auth";

pub const ROLE_ADMIN: &str = "admin";
pub const ROLE_USER: &str = "user";
pub const ROLE_VIEW_ONLY: &str = "view-only";
pub const ROLE_TEAM_OWNER: &str = "team-owner";
pub const ROLE_TEAM_MANAGER: &str = "team-manager";
pub const ROLE_TEAM_MEMBER: &str = "team-member";
pub const ROLE_TEAM_VIEW_ONLY: &str = "team-view-only";

#[allow(dead_code)]
pub const PERM_ALL: &str = "all";
pub const PERM_WEBSITE_CREATE: &str = "website:create";
pub const PERM_WEBSITE_UPDATE: &str = "website:update";
pub const PERM_WEBSITE_DELETE: &str = "website:delete";
pub const PERM_WEBSITE_TRANSFER_TO_TEAM: &str = "website:transfer-to-team";
pub const PERM_WEBSITE_TRANSFER_TO_USER: &str = "website:transfer-to-user";
pub const PERM_TEAM_CREATE: &str = "team:create";
pub const PERM_TEAM_UPDATE: &str = "team:update";
pub const PERM_TEAM_DELETE: &str = "team:delete";

const API_KEY_BLOCKED_PATHS: &[&str] = &[
    "/api/me/password",
    "/api/me/api-keys",
    "/api/2fa",
    "/api/auth",
    "/api/users",
    "/api/admin",
];

pub fn team_role_rank(role: &str) -> i32 {
    match role {
        ROLE_TEAM_VIEW_ONLY => 0,
        ROLE_TEAM_MEMBER => 1,
        ROLE_TEAM_MANAGER => 2,
        ROLE_TEAM_OWNER => 3,
        _ => -1,
    }
}

pub fn has_permission(role: &str, permission: &str) -> bool {
    match role {
        ROLE_ADMIN => true,
        ROLE_USER => matches!(
            permission,
            PERM_WEBSITE_CREATE | PERM_WEBSITE_UPDATE | PERM_WEBSITE_DELETE | PERM_TEAM_CREATE
        ),
        ROLE_TEAM_OWNER => matches!(
            permission,
            PERM_TEAM_UPDATE
                | PERM_TEAM_DELETE
                | PERM_WEBSITE_CREATE
                | PERM_WEBSITE_UPDATE
                | PERM_WEBSITE_DELETE
                | PERM_WEBSITE_TRANSFER_TO_TEAM
                | PERM_WEBSITE_TRANSFER_TO_USER
        ),
        ROLE_TEAM_MANAGER => matches!(
            permission,
            PERM_TEAM_UPDATE
                | PERM_WEBSITE_CREATE
                | PERM_WEBSITE_UPDATE
                | PERM_WEBSITE_DELETE
                | PERM_WEBSITE_TRANSFER_TO_TEAM
        ),
        ROLE_TEAM_MEMBER => matches!(
            permission,
            PERM_WEBSITE_CREATE | PERM_WEBSITE_UPDATE | PERM_WEBSITE_DELETE
        ),
        _ => false,
    }
}

pub fn is_valid_user_role(role: &str) -> bool {
    matches!(role, ROLE_ADMIN | ROLE_USER | ROLE_VIEW_ONLY)
}

pub fn is_valid_team_role(role: &str) -> bool {
    matches!(
        role,
        ROLE_TEAM_OWNER | ROLE_TEAM_MANAGER | ROLE_TEAM_MEMBER | ROLE_TEAM_VIEW_ONLY
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthUser {
    pub id: Uuid,
    pub username: String,
    pub role: String,
    pub logo_url: Option<String>,
    pub display_name: Option<String>,
    pub two_factor_required: bool,
    pub created_at: Option<DateTime<Utc>>,
    pub is_admin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyMeta {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthContext {
    pub token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share_token: Option<Value>,
    pub user: Option<AuthUser>,
    pub auth_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<ApiKeyMeta>,
    pub two_factor_setup_pending: bool,
    pub password_change_required: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionJwtClaims {
    pub user_id: Uuid,
    pub role: String,
    #[serde(default)]
    pub pwd: Option<String>,
    #[serde(default)]
    pub two_factor_setup: Option<bool>,
    #[serde(rename = "type", default)]
    pub token_type: Option<String>,
    #[serde(default)]
    pub exp: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartialJwtClaims {
    pub user_id: Uuid,
    #[serde(rename = "type")]
    pub token_type: String,
    pub exp: i64,
}

#[derive(Debug, FromRow)]
struct DbUserAuthRow {
    user_id: Uuid,
    username: String,
    password: String,
    role: String,
    logo_url: Option<String>,
    display_name: Option<String>,
    two_factor_required: bool,
    created_at: Option<DateTime<Utc>>,
}

impl DbUserAuthRow {
    fn into_auth_user(self) -> AuthUser {
        let is_admin = self.role == ROLE_ADMIN;
        AuthUser {
            id: self.user_id,
            username: self.username,
            role: self.role,
            logo_url: self.logo_url,
            display_name: self.display_name,
            two_factor_required: self.two_factor_required,
            created_at: self.created_at,
            is_admin,
        }
    }
}

#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TeamBrief {
    pub id: Uuid,
    pub name: String,
    pub logo_url: Option<String>,
}

pub async fn get_all_user_teams(db: &PgPool, user_id: Uuid) -> Result<Vec<TeamBrief>, ApiError> {
    let rows = sqlx::query_as::<_, TeamBrief>(
        r#"
        SELECT t.team_id AS id, t.name, t.logo_url
        FROM team t
        INNER JOIN team_user tu ON tu.team_id = t.team_id
        WHERE t.deleted_at IS NULL AND tu.user_id = $1
        ORDER BY t.created_at ASC NULLS LAST
        "#,
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

pub fn get_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(axum::http::header::AUTHORIZATION)?.to_str().ok()?;
    raw.split(' ').nth(1).filter(|t| !t.is_empty())
}

pub fn is_api_key_blocked_path(raw_path: &str) -> bool {
    let Some(mut path) = percent_decode_path(raw_path) else {
        return true;
    };
    // Collapse repeated slashes and backslashes
    while path.contains("//") || path.contains('\\') {
        path = path.replace('\\', "/").replace("//", "/");
    }
    let mut lower = path.to_ascii_lowercase();
    // Strip /teams/:teamId prefix if present before /api/...
    if let Some(rest) = lower.strip_prefix("/teams/")
        && let Some(idx) = rest.find('/')
    {
        lower = rest[idx..].to_string();
    }
    API_KEY_BLOCKED_PATHS
        .iter()
        .any(|blocked| lower == *blocked || lower.starts_with(&format!("{blocked}/")))
}

fn percent_decode_path(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hex_pair = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            let val = u8::from_str_radix(hex_pair, 16).ok()?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

async fn resolve_api_key_auth(state: &AppState, path: &str, token: &str) -> Option<AuthContext> {
    if is_api_key_blocked_path(path) {
        return None;
    }

    let key_hash = crypto::hash_sha512(&[token]);
    let row: Option<(Uuid, Uuid, String, Option<DateTime<Utc>>)> = sqlx::query_as(
        r#"
        SELECT api_key_id, user_id, name, last_used_at
        FROM api_key
        WHERE key_hash = $1
        "#,
    )
    .bind(&key_hash)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let (api_key_id, user_id, key_name, last_used_at) = row?;

    let user_row = sqlx::query_as::<_, DbUserAuthRow>(
        r#"
        SELECT user_id, username, password, role, logo_url, display_name, two_factor_required, created_at
        FROM "user"
        WHERE user_id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()?;

    let should_touch = last_used_at.is_none_or(|ts| (Utc::now() - ts).num_seconds() > 300);
    if should_touch {
        let db = state.db.clone();
        tokio::spawn(async move {
            let _ = sqlx::query("UPDATE api_key SET last_used_at = now() WHERE api_key_id = $1")
                .bind(api_key_id)
                .execute(&db)
                .await;
        });
    }

    let password_change_required = crypto::has_default_password(user_row.user_id, &user_row.password);
    Some(AuthContext {
        token: token.to_string(),
        share_token: None,
        user: Some(user_row.into_auth_user()),
        auth_type: "api-key",
        api_key: Some(ApiKeyMeta {
            id: api_key_id,
            name: key_name,
        }),
        two_factor_setup_pending: false,
        password_change_required,
    })
}

async fn resolve_share_token(state: &AppState, headers: &HeaderMap) -> Option<Value> {
    let raw = headers.get(SHARE_TOKEN_HEADER)?.to_str().ok()?;
    let claims: Value = crypto::parse_token(raw, &state.config.derived_secret)?;
    if claims.get("type").and_then(Value::as_str) != Some(SHARE_TOKEN_TYPE) {
        return None;
    }
    let share_id_str = claims.get("shareId").and_then(Value::as_str)?;
    let share_id = Uuid::parse_str(share_id_str).ok()?;
    let share_type = claims.get("shareType").and_then(Value::as_i64)? as i32;
    let entity_id_str = claims
        .get("boardId")
        .or_else(|| claims.get("websiteId"))
        .or_else(|| claims.get("entityId"))
        .and_then(Value::as_str)?;
    let entity_id = Uuid::parse_str(entity_id_str).ok()?;

    let row: Option<(i32, Uuid, Value)> =
        sqlx::query_as("SELECT share_type, entity_id, parameters FROM share WHERE share_id = $1")
            .bind(share_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();

    let (db_share_type, db_entity_id, parameters) = row?;
    if db_share_type != share_type || db_entity_id != entity_id {
        return None;
    }

    let mut current = claims;
    if let Some(obj) = current.as_object_mut() {
        obj.insert("parameters".to_string(), parameters);
    }
    Some(current)
}

async fn resolve_auth(state: &AppState, headers: &HeaderMap, path: &str) -> Option<AuthContext> {
    if let Some(token) = get_bearer_token(headers) {
        if token.starts_with(API_KEY_PREFIX) {
            return resolve_api_key_auth(state, path, token).await;
        }

        if let Some(claims) = crypto::parse_secure_token::<SessionJwtClaims>(token, &state.config.derived_secret) {
            if claims.token_type.as_deref() == Some(PARTIAL_AUTH_TOKEN_TYPE) {
                return None;
            }
            let user_row = sqlx::query_as::<_, DbUserAuthRow>(
                r#"
                SELECT user_id, username, password, role, logo_url, display_name, two_factor_required, created_at
                FROM "user"
                WHERE user_id = $1 AND deleted_at IS NULL
                "#,
            )
            .bind(claims.user_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()?;

            if let Some(pwd) = claims.pwd.as_deref()
                && crypto::hash_sha512(&[&user_row.password]) != pwd
            {
                return None;
            }

            let two_factor_setup_pending = if claims.two_factor_setup == Some(true) {
                let enabled: Option<(bool,)> =
                    sqlx::query_as("SELECT is_enabled FROM two_factor_auth WHERE user_id = $1")
                        .bind(user_row.user_id)
                        .fetch_optional(&state.db)
                        .await
                        .ok()
                        .flatten();
                !enabled.is_some_and(|r| r.0)
            } else {
                false
            };

            let password_change_required = crypto::has_default_password(user_row.user_id, &user_row.password);
            return Some(AuthContext {
                token: token.to_string(),
                share_token: None,
                user: Some(user_row.into_auth_user()),
                auth_type: "session",
                api_key: None,
                two_factor_setup_pending,
                password_change_required,
            });
        }
    }

    if let Some(share_token) = resolve_share_token(state, headers).await {
        headers.get(SHARE_CONTEXT_HEADER)?;
        return Some(AuthContext {
            token: String::new(),
            share_token: Some(share_token),
            user: None,
            auth_type: "share",
            api_key: None,
            two_factor_setup_pending: false,
            password_change_required: false,
        });
    }

    None
}

/// Extractor requiring an authenticated session/API-key/share without pending 2FA enrollment.
pub struct RequireAuth(pub AuthContext);

impl FromRequestParts<AppState> for RequireAuth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let auth = resolve_auth(state, &parts.headers, parts.uri.path())
            .await
            .ok_or_else(|| ApiError::unauthorized("Unauthorized"))?;

        if auth.two_factor_setup_pending {
            return Err(ApiError::with_code(
                StatusCode::FORBIDDEN,
                "two-factor-error-setup-required",
                "Two-factor authentication setup is required",
            ));
        }

        Ok(Self(auth))
    }
}

/// Extractor allowing sessions whose 2FA enrollment is still pending (for `/api/auth/verify`, `/api/2fa/*`).
pub struct RequireAuthAllow2faSetup(pub AuthContext);

impl FromRequestParts<AppState> for RequireAuthAllow2faSetup {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let auth = resolve_auth(state, &parts.headers, parts.uri.path())
            .await
            .ok_or_else(|| ApiError::unauthorized("Unauthorized"))?;
        Ok(Self(auth))
    }
}

// --- Shared authorization helpers across Waves 1-5 ---

pub fn require_user(auth: &AuthContext) -> Result<&AuthUser, ApiError> {
    auth.user.as_ref().ok_or_else(|| ApiError::unauthorized("Unauthorized"))
}

pub async fn get_team_user_role(db: &PgPool, team_id: Uuid, user_id: Uuid) -> Result<Option<String>, ApiError> {
    let row: Option<(String,)> = sqlx::query_as(
        r#"
        SELECT tu.role
        FROM team_user tu
        INNER JOIN team t ON t.team_id = tu.team_id
        WHERE tu.team_id = $1 AND tu.user_id = $2 AND t.deleted_at IS NULL
        "#,
    )
    .bind(team_id)
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| r.0))
}

pub async fn can_view_team(db: &PgPool, auth: &AuthContext, team_id: Uuid) -> Result<bool, ApiError> {
    let Some(user) = auth.user.as_ref() else {
        return Ok(false);
    };
    if user.is_admin {
        return Ok(true);
    }
    Ok(get_team_user_role(db, team_id, user.id).await?.is_some())
}

pub async fn can_update_team(db: &PgPool, auth: &AuthContext, team_id: Uuid) -> Result<bool, ApiError> {
    let Some(user) = auth.user.as_ref() else {
        return Ok(false);
    };
    if user.is_admin {
        return Ok(true);
    }
    if !has_permission(&user.role, PERM_WEBSITE_UPDATE) {
        return Ok(false);
    }
    let Some(role) = get_team_user_role(db, team_id, user.id).await? else {
        return Ok(false);
    };
    Ok(has_permission(&role, PERM_TEAM_UPDATE))
}

pub async fn can_delete_team(db: &PgPool, auth: &AuthContext, team_id: Uuid) -> Result<bool, ApiError> {
    let Some(user) = auth.user.as_ref() else {
        return Ok(false);
    };
    if user.is_admin {
        return Ok(true);
    }
    if !has_permission(&user.role, PERM_WEBSITE_DELETE) {
        return Ok(false);
    }
    let Some(role) = get_team_user_role(db, team_id, user.id).await? else {
        return Ok(false);
    };
    Ok(has_permission(&role, PERM_TEAM_DELETE))
}

pub async fn can_delete_team_user(
    db: &PgPool,
    auth: &AuthContext,
    team_id: Uuid,
    remove_user_id: Uuid,
) -> Result<bool, ApiError> {
    let Some(user) = auth.user.as_ref() else {
        return Ok(false);
    };
    if user.is_admin {
        return Ok(true);
    }
    if remove_user_id == user.id {
        return Ok(get_team_user_role(db, team_id, user.id).await?.is_some());
    }
    can_update_team(db, auth, team_id).await
}

pub async fn can_view_website(db: &PgPool, auth: &AuthContext, website_id: Uuid) -> Result<bool, ApiError> {
    if let Some(user) = auth.user.as_ref() {
        if user.is_admin {
            return Ok(true);
        }
        let owner: Option<(Option<Uuid>, Option<Uuid>)> =
            sqlx::query_as("SELECT user_id, team_id FROM website WHERE website_id = $1 AND deleted_at IS NULL")
                .bind(website_id)
                .fetch_optional(db)
                .await?;
        let Some((owner_user_id, team_id)) = owner else {
            return Ok(false);
        };
        if owner_user_id == Some(user.id) {
            return Ok(true);
        }
        if let Some(tid) = team_id {
            return Ok(get_team_user_role(db, tid, user.id).await?.is_some());
        }
        return Ok(false);
    }

    if let Some(share) = auth.share_token.as_ref() {
        let id_str = website_id.to_string();
        if share.get("websiteId").and_then(Value::as_str) == Some(id_str.as_str()) {
            return Ok(true);
        }
        if let Some(arr) = share.get("websiteIds").and_then(Value::as_array) {
            return Ok(arr.iter().any(|v| v.as_str() == Some(id_str.as_str())));
        }
    }

    Ok(false)
}

pub async fn can_update_website(db: &PgPool, auth: &AuthContext, website_id: Uuid) -> Result<bool, ApiError> {
    let Some(user) = auth.user.as_ref() else {
        return Ok(false);
    };
    if user.is_admin {
        return Ok(true);
    }
    if !has_permission(&user.role, PERM_WEBSITE_UPDATE) {
        return Ok(false);
    }
    let owner: Option<(Option<Uuid>, Option<Uuid>)> =
        sqlx::query_as("SELECT user_id, team_id FROM website WHERE website_id = $1 AND deleted_at IS NULL")
            .bind(website_id)
            .fetch_optional(db)
            .await?;
    let Some((owner_user_id, team_id)) = owner else {
        return Ok(false);
    };
    if owner_user_id == Some(user.id) {
        return Ok(true);
    }
    if let Some(tid) = team_id
        && let Some(role) = get_team_user_role(db, tid, user.id).await?
    {
        return Ok(has_permission(&role, PERM_WEBSITE_UPDATE));
    }
    Ok(false)
}

pub async fn can_delete_website(db: &PgPool, auth: &AuthContext, website_id: Uuid) -> Result<bool, ApiError> {
    let Some(user) = auth.user.as_ref() else {
        return Ok(false);
    };
    if user.is_admin {
        return Ok(true);
    }
    if !has_permission(&user.role, PERM_WEBSITE_DELETE) {
        return Ok(false);
    }
    let owner: Option<(Option<Uuid>, Option<Uuid>)> =
        sqlx::query_as("SELECT user_id, team_id FROM website WHERE website_id = $1 AND deleted_at IS NULL")
            .bind(website_id)
            .fetch_optional(db)
            .await?;
    let Some((owner_user_id, team_id)) = owner else {
        return Ok(false);
    };
    if owner_user_id == Some(user.id) {
        return Ok(true);
    }
    if let Some(tid) = team_id
        && let Some(role) = get_team_user_role(db, tid, user.id).await?
    {
        return Ok(has_permission(&role, PERM_WEBSITE_DELETE));
    }
    Ok(false)
}

// --- Auth HTTP Handlers ---

#[derive(Deserialize)]
struct LoginRequest {
    username: String,
    password: String,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/verify", post(verify))
        .route("/api/auth/sso", post(sso))
        .route("/api/auth/subscription", get(subscription))
}

async fn login(State(state): State<AppState>, Json(body): Json<LoginRequest>) -> Result<Json<Value>, ApiError> {
    if state.config.disable_login {
        return Err(ApiError::forbidden("Login is disabled"));
    }

    let user = sqlx::query_as::<_, DbUserAuthRow>(
        r#"
        SELECT user_id, username, password, role, logo_url, display_name, two_factor_required, created_at
        FROM "user"
        WHERE username = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(body.username.trim().to_lowercase())
    .fetch_optional(&state.db)
    .await?;

    let Some(mut user) = user else {
        return Err(ApiError::with_code(
            StatusCode::UNAUTHORIZED,
            "incorrect-username-password",
            "Incorrect username or password",
        ));
    };

    let check = crypto::verify_password(&body.password, &user.password);
    if !check.valid {
        return Err(ApiError::with_code(
            StatusCode::UNAUTHORIZED,
            "incorrect-username-password",
            "Incorrect username or password",
        ));
    }

    if check.needs_upgrade
        && let Ok(argon_hash) = crypto::hash_password(&body.password)
    {
        let _ = sqlx::query(r#"UPDATE "user" SET password = $1, updated_at = now() WHERE user_id = $2"#)
            .bind(&argon_hash)
            .bind(user.user_id)
            .execute(&state.db)
            .await;
        user.password = argon_hash;
    }

    let password_change_required = crypto::has_default_password(user.user_id, &user.password);

    let two_factor_enabled: Option<(bool,)> =
        sqlx::query_as("SELECT is_enabled FROM two_factor_auth WHERE user_id = $1")
            .bind(user.user_id)
            .fetch_optional(&state.db)
            .await?;

    if two_factor_enabled.is_some_and(|r| r.0) {
        if state.config.two_factor_encryption_key.is_none() {
            return Err(ApiError::with_code(
                StatusCode::SERVICE_UNAVAILABLE,
                "two-factor-error-not-configured",
                "TWO_FACTOR_ENCRYPTION_KEY is missing or invalid",
            ));
        }

        let partial = PartialJwtClaims {
            user_id: user.user_id,
            token_type: PARTIAL_AUTH_TOKEN_TYPE.to_string(),
            exp: Utc::now().timestamp() + 300,
        };
        let partial_token = crypto::create_secure_token(&partial, &state.config.derived_secret)
            .map_err(|e| ApiError::server_error(e.to_string()))?;

        return Ok(Json(json!({
            "requiresTwoFactor": true,
            "partialToken": partial_token,
        })));
    }

    let two_factor_setup = state.config.two_factor_encryption_key.is_some()
        && two_factor::get_required_reason(&state.db, user.user_id)
            .await?
            .is_some();

    let pwd = crypto::hash_sha512(&[&user.password]);
    let session = SessionJwtClaims {
        user_id: user.user_id,
        role: user.role.clone(),
        pwd: Some(pwd),
        two_factor_setup: two_factor_setup.then_some(true),
        token_type: None,
        exp: None,
    };
    let token = crypto::create_secure_token(&session, &state.config.derived_secret)
        .map_err(|e| ApiError::server_error(e.to_string()))?;

    let teams = get_all_user_teams(&state.db, user.user_id).await?;
    let is_admin = user.role == ROLE_ADMIN;

    Ok(Json(json!({
        "token": token,
        "user": {
            "id": user.user_id,
            "username": user.username,
            "role": user.role,
            "createdAt": user.created_at,
            "isAdmin": is_admin,
            "passwordChangeRequired": password_change_required,
            "teams": teams,
        }
    })))
}

async fn logout(_auth: RequireAuthAllow2faSetup) -> Json<Value> {
    Json(json!({ "ok": true }))
}

async fn verify(
    State(state): State<AppState>,
    RequireAuthAllow2faSetup(auth): RequireAuthAllow2faSetup,
) -> Result<Json<Value>, ApiError> {
    let user = require_user(&auth)?;
    let teams = get_all_user_teams(&state.db, user.id).await?;
    let mut obj = serde_json::to_value(user).map_err(|e| ApiError::server_error(e.to_string()))?;
    if let Some(map) = obj.as_object_mut() {
        map.insert(
            "passwordChangeRequired".to_string(),
            json!(auth.password_change_required),
        );
        map.insert("teams".to_string(), json!(teams));
    }
    Ok(Json(obj))
}

async fn sso() -> ApiError {
    ApiError::not_found("Not found")
}

async fn subscription(_auth: RequireAuth) -> Json<Value> {
    Json(json!({ "hasSubscription": false }))
}

/// Provision or look up a Venus user from an authenticated Orbit SSO identity and mint a session JWT.
pub async fn provision_and_issue_sso_token(
    state: &AppState,
    email: &str,
    display_name: &str,
    role: &str,
) -> Result<(String, AuthUser), ApiError> {
    let username = email.trim().to_lowercase();
    if username.is_empty() {
        return Err(ApiError::bad_request("User email is required for SSO"));
    }
    let effective_role = if is_valid_user_role(role) { role } else { ROLE_USER };

    let existing = sqlx::query_as::<_, DbUserAuthRow>(
        r#"
        SELECT user_id, username, password, role, logo_url, display_name, two_factor_required, created_at
        FROM "user"
        WHERE lower(username) = $1 AND deleted_at IS NULL
        LIMIT 1
        "#,
    )
    .bind(&username)
    .fetch_optional(&state.db)
    .await?;

    let row = match existing {
        Some(mut r) => {
            if r.role != effective_role {
                sqlx::query(r#"UPDATE "user" SET "role" = $1, "updated_at" = now() WHERE user_id = $2"#)
                    .bind(effective_role)
                    .bind(r.user_id)
                    .execute(&state.db)
                    .await?;
                r.role = effective_role.to_string();
            }
            r
        }
        None => {
            let random_pw = format!("{}Aa1!", Uuid::new_v4().simple());
            let hash = crypto::hash_password(&random_pw).map_err(|e| ApiError::server_error(e.to_string()))?;
            let new_id = Uuid::new_v4();
            let disp = (!display_name.trim().is_empty()).then_some(display_name.trim());
            sqlx::query_as::<_, DbUserAuthRow>(
                r#"
                INSERT INTO "user" ("user_id", "username", "password", "role", "display_name")
                VALUES ($1, $2, $3, $4, $5)
                ON CONFLICT ("username") DO UPDATE
                SET "deleted_at" = NULL,
                    "role" = EXCLUDED."role",
                    "display_name" = COALESCE(EXCLUDED."display_name", "user"."display_name"),
                    "updated_at" = now()
                RETURNING user_id, username, password, role, logo_url, display_name, two_factor_required, created_at
                "#,
            )
            .bind(new_id)
            .bind(&username)
            .bind(&hash)
            .bind(effective_role)
            .bind(disp)
            .fetch_one(&state.db)
            .await?
        }
    };

    let pwd = crypto::hash_sha512(&[&row.password]);
    let session = SessionJwtClaims {
        user_id: row.user_id,
        role: row.role.clone(),
        pwd: Some(pwd),
        two_factor_setup: None,
        token_type: None,
        exp: None,
    };
    let token = crypto::create_secure_token(&session, &state.config.derived_secret)
        .map_err(|e| ApiError::server_error(e.to_string()))?;
    Ok((token, row.into_auth_user()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_sensitive_paths_even_with_encoding_or_team_prefix() {
        assert!(is_api_key_blocked_path("/api/admin/users"));
        assert!(is_api_key_blocked_path("/api//ADMIN/users"));
        assert!(is_api_key_blocked_path("/api/%61dmin/users"));
        assert!(is_api_key_blocked_path("/teams/1234/api/2fa/status"));
        assert!(is_api_key_blocked_path("/api/me/password"));
        assert!(is_api_key_blocked_path("/api/me/api-keys"));
        assert!(is_api_key_blocked_path("/api/users"));
        assert!(!is_api_key_blocked_path("/api/me"));
        assert!(!is_api_key_blocked_path("/api/me/websites"));
        assert!(!is_api_key_blocked_path("/api/websites/abc/stats"));
    }

    #[test]
    fn verifies_role_permissions_matrix() {
        assert!(has_permission(ROLE_ADMIN, PERM_TEAM_DELETE));
        assert!(has_permission(ROLE_USER, PERM_TEAM_CREATE));
        assert!(!has_permission(ROLE_USER, PERM_TEAM_DELETE));
        assert!(!has_permission(ROLE_VIEW_ONLY, PERM_WEBSITE_CREATE));
        assert!(has_permission(ROLE_TEAM_OWNER, PERM_TEAM_DELETE));
        assert!(!has_permission(ROLE_TEAM_MANAGER, PERM_TEAM_DELETE));
        assert!(has_permission(ROLE_TEAM_MANAGER, PERM_TEAM_UPDATE));
        assert!(!has_permission(ROLE_TEAM_MEMBER, PERM_TEAM_UPDATE));
    }
}
