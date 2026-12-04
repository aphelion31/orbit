use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{RequireAuth, require_user},
    common::{ApiError, AppState, PageParams, PageResult},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/users", get(list_users))
        .route("/api/admin/websites", get(list_websites))
        .route("/api/admin/teams", get(list_teams))
        .route("/api/admin/2fa/global", post(set_global_2fa))
        .route(
            "/api/admin/users/{userId}/2fa",
            get(get_user_2fa).post(set_user_2fa).delete(reset_user_2fa),
        )
        .route("/api/admin/teams/{teamId}/2fa", post(set_team_2fa))
}

fn require_admin(auth: &crate::auth::AuthContext) -> Result<(), ApiError> {
    let user = require_user(auth)?;
    if !user.is_admin {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    Ok(())
}

fn require_2fa_configured(state: &AppState) -> Result<(), ApiError> {
    if state.config.two_factor_encryption_key.is_none() {
        return Err(ApiError::with_code(
            StatusCode::SERVICE_UNAVAILABLE,
            "two-factor-error-not-configured",
            "TWO_FACTOR_ENCRYPTION_KEY is missing or invalid",
        ));
    }
    Ok(())
}

#[derive(FromRow)]
struct AdminUserRow {
    id: Uuid,
    username: String,
    role: String,
    created_at: Option<DateTime<Utc>>,
    two_factor_required: bool,
    website_count: i64,
}

async fn list_users(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<Value>>, ApiError> {
    require_admin(&auth)?;
    let search = params.search_pattern();
    let order_col = match params.order_by.as_deref() {
        Some("username") => "u.username",
        Some("role") => "u.role",
        _ => "u.created_at",
    };
    let dir = if params.sort_desc(true) { "DESC" } else { "ASC" };
    let order_label = params.order_by.clone().or_else(|| Some("createdAt".to_string()));

    let count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM "user" u
        WHERE u.deleted_at IS NULL AND ($1::text IS NULL OR u.username ILIKE $1)
        "#,
    )
    .bind(search.as_deref())
    .fetch_one(&state.db)
    .await?;

    let sql = format!(
        r#"
        SELECT
            u.user_id AS id,
            u.username,
            u.role,
            u.created_at,
            u.two_factor_required,
            (SELECT count(*) FROM website w WHERE w.user_id = u.user_id AND w.deleted_at IS NULL) AS website_count
        FROM "user" u
        WHERE u.deleted_at IS NULL AND ($1::text IS NULL OR u.username ILIKE $1)
        ORDER BY {order_col} {dir} NULLS LAST
        LIMIT $2 OFFSET $3
        "#
    );

    let rows = sqlx::query_as::<_, AdminUserRow>(&sql)
        .bind(search.as_deref())
        .bind(params.page_size())
        .bind(params.offset())
        .fetch_all(&state.db)
        .await?;

    let data: Vec<Value> = rows
        .into_iter()
        .map(|u| {
            json!({
                "id": u.id,
                "username": u.username,
                "role": u.role,
                "createdAt": u.created_at,
                "twoFactorRequired": u.two_factor_required,
                "_count": { "websites": u.website_count },
            })
        })
        .collect();

    Ok(Json(PageResult::from_params(data, count, &params, order_label)))
}

#[derive(FromRow)]
struct AdminWebsiteRow {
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

async fn list_websites(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<Value>>, ApiError> {
    require_admin(&auth)?;
    let search = params.search_pattern();
    let order_col = match params.order_by.as_deref() {
        Some("name") => "w.name",
        Some("domain") => "w.domain",
        _ => "w.created_at",
    };
    let dir = if params.sort_desc(true) { "DESC" } else { "ASC" };
    let order_label = params.order_by.clone();

    let count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM website w
        WHERE w.deleted_at IS NULL
          AND ($1::text IS NULL OR w.name ILIKE $1 OR w.domain ILIKE $1)
        "#,
    )
    .bind(search.as_deref())
    .fetch_one(&state.db)
    .await?;

    let sql = format!(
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
        LEFT JOIN "user" u ON u.user_id = w.user_id AND u.deleted_at IS NULL
        WHERE w.deleted_at IS NULL
          AND ($1::text IS NULL OR w.name ILIKE $1 OR w.domain ILIKE $1)
        ORDER BY {order_col} {dir} NULLS LAST
        LIMIT $2 OFFSET $3
        "#
    );

    let rows = sqlx::query_as::<_, AdminWebsiteRow>(&sql)
        .bind(search.as_deref())
        .bind(params.page_size())
        .bind(params.offset())
        .fetch_all(&state.db)
        .await?;

    let data: Vec<Value> = rows
        .into_iter()
        .map(|w| {
            let user_obj = w
                .owner_username
                .as_ref()
                .zip(w.user_id)
                .map(|(uname, uid)| json!({ "id": uid, "username": uname }));
            json!({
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
                "user": user_obj,
            })
        })
        .collect();

    Ok(Json(PageResult::from_params(data, count, &params, order_label)))
}

#[derive(FromRow)]
struct AdminTeamRow {
    id: Uuid,
    name: String,
    access_code: Option<String>,
    logo_url: Option<String>,
    two_factor_required: bool,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    website_count: i64,
    member_count: i64,
}

async fn list_teams(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<Value>>, ApiError> {
    require_admin(&auth)?;
    let search = params.search_pattern();
    let order_col = match params.order_by.as_deref() {
        Some("name") => "t.name",
        _ => "t.created_at",
    };
    let dir = if params.sort_desc(true) { "DESC" } else { "ASC" };
    let order_label = params.order_by.clone();

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM team t WHERE t.deleted_at IS NULL AND ($1::text IS NULL OR t.name ILIKE $1)",
    )
    .bind(search.as_deref())
    .fetch_one(&state.db)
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
            (SELECT count(*) FROM website w WHERE w.team_id = t.team_id AND w.deleted_at IS NULL) AS website_count,
            (SELECT count(*) FROM team_user tu INNER JOIN "user" u ON u.user_id = tu.user_id WHERE tu.team_id = t.team_id AND u.deleted_at IS NULL) AS member_count
        FROM team t
        WHERE t.deleted_at IS NULL AND ($1::text IS NULL OR t.name ILIKE $1)
        ORDER BY {order_col} {dir} NULLS LAST
        LIMIT $2 OFFSET $3
        "#
    );

    let rows = sqlx::query_as::<_, AdminTeamRow>(&sql)
        .bind(search.as_deref())
        .bind(params.page_size())
        .bind(params.offset())
        .fetch_all(&state.db)
        .await?;

    let data: Vec<Value> = rows
        .into_iter()
        .map(|t| {
            json!({
                "id": t.id,
                "name": t.name,
                "accessCode": t.access_code,
                "logoUrl": t.logo_url,
                "twoFactorRequired": t.two_factor_required,
                "createdAt": t.created_at,
                "updatedAt": t.updated_at,
                "_count": { "websites": t.website_count, "members": t.member_count },
            })
        })
        .collect();

    Ok(Json(PageResult::from_params(data, count, &params, order_label)))
}

#[derive(Deserialize)]
struct RequiredBody {
    required: bool,
}

async fn set_global_2fa(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<RequiredBody>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&auth)?;
    if body.required {
        require_2fa_configured(&state)?;
    }

    let val = if body.required { "true" } else { "false" };
    sqlx::query(
        r#"
        INSERT INTO app_setting (key, value)
        VALUES ('twoFactorRequiredGlobal', $1)
        ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value
        "#,
    )
    .bind(val)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({ "ok": true, "required": body.required })))
}

async fn get_user_2fa(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(user_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&auth)?;
    let enabled: Option<(bool,)> = sqlx::query_as("SELECT is_enabled FROM two_factor_auth WHERE user_id = $1")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await?;

    Ok(Json(json!({ "isEnabled": enabled.is_some_and(|r| r.0) })))
}

async fn set_user_2fa(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(user_id): Path<Uuid>,
    Json(body): Json<RequiredBody>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&auth)?;
    if body.required {
        require_2fa_configured(&state)?;
    }

    let updated: Option<Uuid> = sqlx::query_scalar(
        r#"UPDATE "user" SET two_factor_required = $1, updated_at = now() WHERE user_id = $2 RETURNING user_id"#,
    )
    .bind(body.required)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;

    let uid = updated.ok_or_else(|| ApiError::not_found("User not found"))?;
    Ok(Json(json!({
        "ok": true,
        "userId": uid,
        "twoFactorRequired": body.required,
    })))
}

async fn reset_user_2fa(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(user_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&auth)?;

    let mut tx = state.db.begin().await?;
    let a = sqlx::query("DELETE FROM two_factor_auth WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    let b = sqlx::query("DELETE FROM two_factor_backup_code WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    let c = sqlx::query("DELETE FROM two_factor_otp_used WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    let d = sqlx::query("DELETE FROM two_factor_rate_limit WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;

    Ok(Json(json!({
        "ok": true,
        "userId": user_id,
        "reset": {
            "twoFactorAuth": a,
            "backupCodes": b,
            "otpUsed": c,
            "rateLimit": d,
        }
    })))
}

async fn set_team_2fa(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(team_id): Path<Uuid>,
    Json(body): Json<RequiredBody>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&auth)?;
    if body.required {
        require_2fa_configured(&state)?;
    }

    let updated: Option<Uuid> = sqlx::query_scalar(
        "UPDATE team SET two_factor_required = $1, updated_at = now() WHERE team_id = $2 RETURNING team_id",
    )
    .bind(body.required)
    .bind(team_id)
    .fetch_optional(&state.db)
    .await?;

    let tid = updated.ok_or_else(|| ApiError::not_found("Team not found"))?;
    Ok(Json(json!({
        "ok": true,
        "teamId": tid,
        "twoFactorRequired": body.required,
    })))
}
