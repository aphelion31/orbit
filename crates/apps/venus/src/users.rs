use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{delete, get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    auth::{
        API_KEY_LENGTH, API_KEY_PREFIX, PERM_TEAM_UPDATE, ROLE_USER, RequireAuth, RequireAuthAllow2faSetup,
        has_permission, is_valid_user_role, require_user,
    },
    common::{ApiError, AppState, PageParams, PageResult},
    crypto,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/me", get(get_me))
        .route("/api/me/password", post(change_my_password))
        .route("/api/me/teams", get(get_my_teams))
        .route("/api/me/websites", get(get_my_websites))
        .route("/api/me/api-keys", get(list_api_keys).post(create_api_key))
        .route("/api/me/api-keys/{keyId}", delete(delete_api_key))
        .route("/api/users", post(create_user))
        .route(
            "/api/users/{userId}",
            get(get_user).post(update_user).delete(delete_user),
        )
        .route("/api/users/{userId}/teams", get(get_user_teams_route))
        .route("/api/users/{userId}/websites", get(get_user_websites_route))
}

async fn get_me(RequireAuthAllow2faSetup(auth): RequireAuthAllow2faSetup) -> Json<AuthContextResponse> {
    Json(AuthContextResponse::from(auth))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AuthContextResponse {
    token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    share_token: Option<Value>,
    user: Option<crate::auth::AuthUser>,
    auth_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_key: Option<crate::auth::ApiKeyMeta>,
    two_factor_setup_pending: bool,
    password_change_required: bool,
}

impl From<crate::auth::AuthContext> for AuthContextResponse {
    fn from(a: crate::auth::AuthContext) -> Self {
        Self {
            token: a.token,
            share_token: a.share_token,
            user: a.user,
            auth_type: a.auth_type,
            api_key: a.api_key,
            two_factor_setup_pending: a.two_factor_setup_pending,
            password_change_required: a.password_change_required,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangePasswordBody {
    current_password: String,
    new_password: String,
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct UserSummaryRow {
    pub id: Uuid,
    pub username: String,
    pub role: String,
    pub created_at: Option<DateTime<Utc>>,
}

async fn change_my_password(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<ChangePasswordBody>,
) -> Result<Json<Value>, ApiError> {
    if body.new_password.len() < 8 {
        return Err(ApiError::bad_request("New password must be at least 8 characters"));
    }
    let user = require_user(&auth)?;

    let row: Option<(String, String)> =
        sqlx::query_as(r#"SELECT password, role FROM "user" WHERE user_id = $1 AND deleted_at IS NULL"#)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    let Some((current_hash, role)) = row else {
        return Err(ApiError::not_found("Not found"));
    };

    if !crypto::verify_password(&body.current_password, &current_hash).valid {
        return Err(ApiError::bad_request("Current password is incorrect"));
    }

    let new_hash = crypto::hash_password(&body.new_password).map_err(|e| ApiError::server_error(e.to_string()))?;
    let updated = sqlx::query_as::<_, UserSummaryRow>(
        r#"
        UPDATE "user"
        SET password = $1, updated_at = now()
        WHERE user_id = $2
        RETURNING user_id AS id, username, role, created_at
        "#,
    )
    .bind(&new_hash)
    .bind(user.id)
    .fetch_one(&state.db)
    .await?;

    let pwd = crypto::hash_sha512(&[&new_hash]);
    let session = crate::auth::SessionJwtClaims {
        user_id: user.id,
        role,
        pwd: Some(pwd),
        two_factor_setup: None,
        token_type: None,
        exp: None,
    };
    let token = crypto::create_secure_token(&session, &state.config.derived_secret)
        .map_err(|e| ApiError::server_error(e.to_string()))?;

    Ok(Json(json!({
        "id": updated.id,
        "username": updated.username,
        "role": updated.role,
        "createdAt": updated.created_at,
        "token": token,
    })))
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyRow {
    pub id: Uuid,
    pub name: String,
    pub key_prefix: String,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_at: Option<DateTime<Utc>>,
}

async fn list_api_keys(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
) -> Result<Json<Vec<ApiKeyRow>>, ApiError> {
    let user = require_user(&auth)?;
    let rows = sqlx::query_as::<_, ApiKeyRow>(
        r#"
        SELECT api_key_id AS id, name, key_prefix, last_used_at, created_at
        FROM api_key
        WHERE user_id = $1
        ORDER BY created_at DESC NULLS LAST
        "#,
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct CreateApiKeyBody {
    name: String,
}

async fn create_api_key(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<CreateApiKeyBody>,
) -> Result<Json<Value>, ApiError> {
    let user = require_user(&auth)?;
    let name = body.name.trim();
    if name.is_empty() || name.len() > 255 {
        return Err(ApiError::bad_request("API key name must be 1..255 characters"));
    }

    let raw_key = format!("{API_KEY_PREFIX}{}", crypto::random_chars(API_KEY_LENGTH));
    let key_hash = crypto::hash_sha512(&[&raw_key]);
    let key_prefix: String = raw_key.chars().take(API_KEY_PREFIX.len() + 8).collect();
    let id = Uuid::new_v4();

    let created_at: Option<DateTime<Utc>> = sqlx::query_scalar(
        r#"
        INSERT INTO api_key (api_key_id, user_id, name, key_hash, key_prefix, created_at)
        VALUES ($1, $2, $3, $4, $5, now())
        RETURNING created_at
        "#,
    )
    .bind(id)
    .bind(user.id)
    .bind(name)
    .bind(&key_hash)
    .bind(&key_prefix)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(json!({
        "id": id,
        "name": name,
        "keyPrefix": key_prefix,
        "createdAt": created_at,
        "key": raw_key,
    })))
}

async fn delete_api_key(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(key_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let user = require_user(&auth)?;
    let res = sqlx::query("DELETE FROM api_key WHERE api_key_id = $1 AND user_id = $2")
        .bind(key_id)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("Not found"));
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct CreateUserBody {
    id: Option<Uuid>,
    username: String,
    password: String,
    role: Option<String>,
}

async fn create_user(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<CreateUserBody>,
) -> Result<Json<Value>, ApiError> {
    let actor = require_user(&auth)?;
    if !actor.is_admin {
        return Err(ApiError::unauthorized("Unauthorized"));
    }

    let username = body.username.trim().to_lowercase();
    if username.is_empty() || username.len() > 255 {
        return Err(ApiError::bad_request("Invalid username"));
    }
    if body.password.len() < 8 || body.password.len() > 255 {
        return Err(ApiError::bad_request("Password must be 8..255 characters"));
    }
    let role = body.role.as_deref().unwrap_or(ROLE_USER);
    if !is_valid_user_role(role) {
        return Err(ApiError::bad_request("Invalid role"));
    }

    let exists: (bool,) = sqlx::query_as(r#"SELECT EXISTS (SELECT 1 FROM "user" WHERE username = $1)"#)
        .bind(&username)
        .fetch_one(&state.db)
        .await?;
    if exists.0 {
        return Err(ApiError::bad_request("User already exists"));
    }

    let user_id = body.id.unwrap_or_else(Uuid::new_v4);
    let pw_hash = crypto::hash_password(&body.password).map_err(|e| ApiError::server_error(e.to_string()))?;

    sqlx::query(
        r#"
        INSERT INTO "user" (user_id, username, password, role, created_at)
        VALUES ($1, $2, $3, $4, now())
        "#,
    )
    .bind(user_id)
    .bind(&username)
    .bind(&pw_hash)
    .bind(role)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({
        "id": user_id,
        "username": username,
        "role": role,
    })))
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct UserDetailRow {
    pub id: Uuid,
    pub username: String,
    pub role: String,
    pub created_at: Option<DateTime<Utc>>,
    pub two_factor_required: bool,
}

async fn get_user(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(user_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let actor = require_user(&auth)?;
    if !actor.is_admin && actor.id != user_id {
        return Err(ApiError::unauthorized("Unauthorized"));
    }

    let row = sqlx::query_as::<_, UserDetailRow>(
        r#"
        SELECT user_id AS id, username, role, created_at, two_factor_required
        FROM "user"
        WHERE user_id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;

    Ok(Json(
        serde_json::to_value(row).map_err(|e| ApiError::server_error(e.to_string()))?,
    ))
}

#[derive(Deserialize)]
struct UpdateUserBody {
    username: Option<String>,
    password: Option<String>,
    role: Option<String>,
}

async fn update_user(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(user_id): Path<Uuid>,
    Json(body): Json<UpdateUserBody>,
) -> Result<Json<UserSummaryRow>, ApiError> {
    let actor = require_user(&auth)?;
    if !actor.is_admin && actor.id != user_id {
        return Err(ApiError::unauthorized("Unauthorized"));
    }

    let current = sqlx::query_as::<_, UserSummaryRow>(
        r#"
        SELECT user_id AS id, username, role, created_at
        FROM "user"
        WHERE user_id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Not found"))?;

    let mut next_username = current.username.clone();
    let mut next_role = current.role.clone();
    let mut next_password: Option<String> = None;

    if actor.is_admin {
        if let Some(u) = body.username.as_deref() {
            let trimmed = u.trim().to_lowercase();
            if trimmed.is_empty() || trimmed.len() > 255 {
                return Err(ApiError::bad_request("Invalid username"));
            }
            if trimmed != current.username {
                let conflict: (bool,) = sqlx::query_as(
                    r#"SELECT EXISTS (SELECT 1 FROM "user" WHERE username = $1 AND user_id <> $2 AND deleted_at IS NULL)"#,
                )
                .bind(&trimmed)
                .bind(user_id)
                .fetch_one(&state.db)
                .await?;
                if conflict.0 {
                    return Err(ApiError::bad_request("User already exists"));
                }
                next_username = trimmed;
            }
        }

        if let Some(r) = body.role.as_deref() {
            if !is_valid_user_role(r) {
                return Err(ApiError::bad_request("Invalid role"));
            }
            next_role = r.to_string();
        }

        if let Some(pw) = body.password.as_deref() {
            if pw.len() < 8 || pw.len() > 255 {
                return Err(ApiError::bad_request("Password must be 8..255 characters"));
            }
            next_password = Some(crypto::hash_password(pw).map_err(|e| ApiError::server_error(e.to_string()))?);
        }
    }

    let updated = if let Some(pw_hash) = next_password {
        sqlx::query_as::<_, UserSummaryRow>(
            r#"
            UPDATE "user"
            SET username = $1, role = $2, password = $3, updated_at = now()
            WHERE user_id = $4
            RETURNING user_id AS id, username, role, created_at
            "#,
        )
        .bind(&next_username)
        .bind(&next_role)
        .bind(&pw_hash)
        .bind(user_id)
        .fetch_one(&state.db)
        .await?
    } else {
        sqlx::query_as::<_, UserSummaryRow>(
            r#"
            UPDATE "user"
            SET username = $1, role = $2, updated_at = now()
            WHERE user_id = $3
            RETURNING user_id AS id, username, role, created_at
            "#,
        )
        .bind(&next_username)
        .bind(&next_role)
        .bind(user_id)
        .fetch_one(&state.db)
        .await?
    };

    Ok(Json(updated))
}

async fn delete_user(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(user_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let actor = require_user(&auth)?;
    if !actor.is_admin {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    if user_id == actor.id {
        return Err(ApiError::bad_request("You cannot delete yourself."));
    }

    let mut tx = state.db.begin().await?;
    let website_ids: Vec<Uuid> = sqlx::query_scalar("SELECT website_id FROM website WHERE user_id = $1")
        .bind(user_id)
        .fetch_all(&mut *tx)
        .await?;
    let team_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT team_id FROM team_user WHERE user_id = $1 AND role = 'team-owner'")
            .bind(user_id)
            .fetch_all(&mut *tx)
            .await?;

    if !website_ids.is_empty() {
        sqlx::query("DELETE FROM event_data WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM session_data WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM session_link WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM heatmap_event WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM session_replay_saved WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM session_replay WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM revenue WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM error_event WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM error_issue WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM error_rate_limit WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM website_event WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM session WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM report WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM segment WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM annotation WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM share WHERE entity_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM website WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
    }

    if !team_ids.is_empty() {
        sqlx::query("DELETE FROM team_user WHERE team_id = ANY($1)")
            .bind(&team_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM link WHERE team_id = ANY($1)")
            .bind(&team_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM pixel WHERE team_id = ANY($1)")
            .bind(&team_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM board WHERE team_id = ANY($1)")
            .bind(&team_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM team WHERE team_id = ANY($1)")
            .bind(&team_ids)
            .execute(&mut *tx)
            .await?;
    }

    sqlx::query("DELETE FROM team_user WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM report WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM link WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM pixel WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM board WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(r#"DELETE FROM "user" WHERE user_id = $1"#)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

async fn get_my_teams(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<Value>>, ApiError> {
    let user = require_user(&auth)?;
    fetch_user_teams_paged(&state.db, user.id, &params).await.map(Json)
}

async fn get_user_teams_route(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(user_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<Value>>, ApiError> {
    let actor = require_user(&auth)?;
    if !actor.is_admin && actor.id != user_id {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    fetch_user_teams_paged(&state.db, user_id, &params).await.map(Json)
}

async fn get_my_websites(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<Value>>, ApiError> {
    let user = require_user(&auth)?;
    fetch_user_websites_paged(&state.db, user.id, &params).await.map(Json)
}

async fn get_user_websites_route(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(user_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<Value>>, ApiError> {
    let actor = require_user(&auth)?;
    if !actor.is_admin && actor.id != user_id {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    fetch_user_websites_paged(&state.db, user_id, &params).await.map(Json)
}

#[derive(FromRow)]
struct PagedTeamRow {
    id: Uuid,
    name: String,
    access_code: Option<String>,
    logo_url: Option<String>,
    two_factor_required: bool,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    my_role: String,
    website_count: i64,
    member_count: i64,
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct TeamMemberSnippet {
    id: Uuid,
    team_id: Uuid,
    user_id: Uuid,
    role: String,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    username: String,
}

pub async fn fetch_user_teams_paged(
    db: &PgPool,
    user_id: Uuid,
    params: &PageParams,
) -> Result<PageResult<Value>, ApiError> {
    let search = params.search_pattern();
    let order_col = match params.order_by.as_deref() {
        Some("name") => "t.name",
        _ => "t.created_at",
    };
    let dir = if params.sort_desc(false) { "DESC" } else { "ASC" };
    let order_by_label = match params.order_by.as_deref() {
        Some("name") => Some("name".to_string()),
        Some("createdAt") => Some("createdAt".to_string()),
        _ => None,
    };

    let count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM team t
        INNER JOIN team_user tu ON tu.team_id = t.team_id
        WHERE t.deleted_at IS NULL
          AND tu.user_id = $1
          AND ($2::text IS NULL OR t.name ILIKE $2)
        "#,
    )
    .bind(user_id)
    .bind(search.as_deref())
    .fetch_one(db)
    .await?;

    let sql = format!(
        r#"
        SELECT
            t.team_id AS id,
            t.name,
            t.access_code,
            t.logo_url,
            t.two_factor_required,
            t.created_at,
            t.updated_at,
            tu.role AS my_role,
            (SELECT count(*) FROM website w WHERE w.team_id = t.team_id AND w.deleted_at IS NULL) AS website_count,
            (SELECT count(*) FROM team_user tu2 INNER JOIN "user" u2 ON u2.user_id = tu2.user_id WHERE tu2.team_id = t.team_id AND u2.deleted_at IS NULL) AS member_count
        FROM team t
        INNER JOIN team_user tu ON tu.team_id = t.team_id
        WHERE t.deleted_at IS NULL
          AND tu.user_id = $1
          AND ($2::text IS NULL OR t.name ILIKE $2)
        ORDER BY {order_col} {dir} NULLS LAST
        LIMIT $3 OFFSET $4
        "#
    );

    let rows = sqlx::query_as::<_, PagedTeamRow>(&sql)
        .bind(user_id)
        .bind(search.as_deref())
        .bind(params.page_size())
        .bind(params.offset())
        .fetch_all(db)
        .await?;

    let mut data = Vec::with_capacity(rows.len());
    for row in rows {
        let members = sqlx::query_as::<_, TeamMemberSnippet>(
            r#"
            SELECT tu.team_user_id AS id, tu.team_id, tu.user_id, tu.role, tu.created_at, tu.updated_at, u.username
            FROM team_user tu
            INNER JOIN "user" u ON u.user_id = tu.user_id
            WHERE tu.team_id = $1 AND u.deleted_at IS NULL
            ORDER BY tu.created_at ASC NULLS LAST
            "#,
        )
        .bind(row.id)
        .fetch_all(db)
        .await?;

        let members_json: Vec<Value> = members
            .into_iter()
            .map(|m| {
                json!({
                    "id": m.id,
                    "teamId": m.team_id,
                    "userId": m.user_id,
                    "role": m.role,
                    "createdAt": m.created_at,
                    "updatedAt": m.updated_at,
                    "user": { "id": m.user_id, "username": m.username },
                })
            })
            .collect();

        let mut obj = serde_json::Map::new();
        obj.insert("id".to_string(), json!(row.id));
        obj.insert("name".to_string(), json!(row.name));
        if has_permission(&row.my_role, PERM_TEAM_UPDATE) {
            obj.insert("accessCode".to_string(), json!(row.access_code));
        }
        obj.insert("logoUrl".to_string(), json!(row.logo_url));
        obj.insert("twoFactorRequired".to_string(), json!(row.two_factor_required));
        obj.insert("createdAt".to_string(), json!(row.created_at));
        obj.insert("updatedAt".to_string(), json!(row.updated_at));
        obj.insert("members".to_string(), json!(members_json));
        obj.insert(
            "_count".to_string(),
            json!({ "websites": row.website_count, "members": row.member_count }),
        );
        data.push(Value::Object(obj));
    }

    Ok(PageResult::from_params(data, count, params, order_by_label))
}

#[derive(FromRow)]
struct WebsiteRow {
    id: Uuid,
    name: String,
    domain: Option<String>,
    share_id: Option<String>,
    reset_at: Option<DateTime<Utc>>,
    user_id: Option<Uuid>,
    team_id: Option<Uuid>,
    created_by: Option<Uuid>,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    recorder_enabled: bool,
    owner_username: Option<String>,
}

pub async fn fetch_user_websites_paged(
    db: &PgPool,
    user_id: Uuid,
    params: &PageParams,
) -> Result<PageResult<Value>, ApiError> {
    let include_teams = params.include_teams.as_deref().is_some_and(|v| !v.is_empty());
    let search = params.search_pattern();
    let order_col = match params.order_by.as_deref() {
        Some("domain") => "w.domain",
        Some("createdAt") => "w.created_at",
        _ => "w.name",
    };
    let dir = if params.sort_desc(false) { "DESC" } else { "ASC" };
    let order_label = params.order_by.clone().or_else(|| Some("name".to_string()));

    let where_clause = if include_teams {
        r#"
        w.deleted_at IS NULL
        AND (
            w.user_id = $1
            OR EXISTS (
                SELECT 1
                FROM team t
                INNER JOIN team_user tu ON tu.team_id = t.team_id
                WHERE t.team_id = w.team_id AND t.deleted_at IS NULL AND tu.user_id = $1
            )
        )
        AND ($2::text IS NULL OR w.name ILIKE $2 OR w.domain ILIKE $2)
        "#
    } else {
        r#"
        w.deleted_at IS NULL
        AND w.user_id = $1
        AND ($2::text IS NULL OR w.name ILIKE $2 OR w.domain ILIKE $2)
        "#
    };

    let count_sql = format!("SELECT count(*) FROM website w WHERE {where_clause}");
    let count: i64 = sqlx::query_scalar(&count_sql)
        .bind(user_id)
        .bind(search.as_deref())
        .fetch_one(db)
        .await?;

    let select_sql = format!(
        r#"
        SELECT
            w.website_id AS id,
            w.name,
            w.domain,
            (SELECT s.slug FROM share s WHERE s.entity_id = w.website_id LIMIT 1) AS share_id,
            w.reset_at,
            w.user_id,
            w.team_id,
            w.created_by,
            w.created_at,
            w.updated_at,
            w.recorder_enabled,
            u.username AS owner_username
        FROM website w
        LEFT JOIN "user" u ON u.user_id = w.user_id
        WHERE {where_clause}
        ORDER BY {order_col} {dir} NULLS LAST
        LIMIT $3 OFFSET $4
        "#
    );

    let rows = sqlx::query_as::<_, WebsiteRow>(&select_sql)
        .bind(user_id)
        .bind(search.as_deref())
        .bind(params.page_size())
        .bind(params.offset())
        .fetch_all(db)
        .await?;

    let data: Vec<Value> = rows
        .into_iter()
        .map(|w| {
            let user_obj = w
                .owner_username
                .as_ref()
                .zip(w.user_id)
                .map(|(uname, uid)| json!({ "id": uid, "username": uname }));
            let mut obj = json!({
                "id": w.id,
                "name": w.name,
                "domain": w.domain,
                "shareId": w.share_id,
                "resetAt": w.reset_at,
                "userId": w.user_id,
                "teamId": w.team_id,
                "createdBy": w.created_by,
                "createdAt": w.created_at,
                "updatedAt": w.updated_at,
                "recorderEnabled": w.recorder_enabled,
            });
            if !include_teams && let Some(map) = obj.as_object_mut() {
                map.insert("user".to_string(), json!(user_obj));
            }
            obj
        })
        .collect();

    Ok(PageResult::from_params(data, count, params, order_label))
}
