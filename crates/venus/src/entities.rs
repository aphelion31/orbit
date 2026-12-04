use std::collections::{HashMap, HashSet};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    auth::{
        AuthContext, PERM_WEBSITE_CREATE, PERM_WEBSITE_DELETE, PERM_WEBSITE_UPDATE, RequireAuth, SHARE_TOKEN_TYPE,
        get_team_user_role, has_permission, require_user,
    },
    common::{ApiError, AppState, PageParams, PageResult},
    crypto::{create_token, random_chars},
    filters::{AnalyticsQuery, date_trunc_sql},
    websites::{require_website_update, require_website_view},
};

const SHARE_WEBSITE: i32 = 1;
const SHARE_LINK: i32 = 2;
const SHARE_PIXEL: i32 = 3;
const SHARE_BOARD: i32 = 4;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/links", get(list_links).post(create_link))
        .route("/api/links/charts", get(list_link_charts))
        .route(
            "/api/links/{linkId}",
            get(get_link).post(update_link).delete(delete_link),
        )
        .route(
            "/api/links/{linkId}/shares",
            get(list_link_shares).post(create_link_share),
        )
        .route("/api/pixels", get(list_pixels).post(create_pixel))
        .route("/api/pixels/charts", get(list_pixel_charts))
        .route(
            "/api/pixels/{pixelId}",
            get(get_pixel).post(update_pixel).delete(delete_pixel),
        )
        .route(
            "/api/pixels/{pixelId}/shares",
            get(list_pixel_shares).post(create_pixel_share),
        )
        .route("/api/dashboard", get(get_dashboard).post(save_dashboard))
        .route("/api/boards", get(list_boards).post(create_board))
        .route(
            "/api/boards/{boardId}",
            get(get_board).post(update_board).delete(delete_board),
        )
        .route("/api/boards/{boardId}/clone", post(clone_board))
        .route(
            "/api/boards/{boardId}/shares",
            get(list_board_shares).post(create_board_share),
        )
        .route(
            "/api/websites/{websiteId}/shares",
            get(list_website_shares).post(create_website_share),
        )
        .route("/api/share", get(list_all_shares))
        .route("/api/share/{slug}", get(resolve_share_slug))
        .route(
            "/api/share/id/{shareId}",
            get(get_share_by_id).post(update_share_by_id).delete(delete_share_by_id),
        )
}

async fn can_access_owned(
    db: &PgPool,
    auth: &AuthContext,
    user_id: Option<Uuid>,
    team_id: Option<Uuid>,
    perm: &str,
) -> Result<bool, ApiError> {
    let Some(actor) = auth.user.as_ref() else {
        return Ok(false);
    };
    if actor.is_admin {
        return Ok(true);
    }
    if user_id == Some(actor.id) {
        return Ok(has_permission(&actor.role, perm));
    }
    if let Some(tid) = team_id
        && let Some(role) = get_team_user_role(db, tid, actor.id).await?
    {
        return Ok(has_permission(&role, perm));
    }
    Ok(false)
}

// --- Links ---

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct LinkRow {
    id: Uuid,
    name: String,
    url: String,
    slug: String,
    user_id: Option<Uuid>,
    team_id: Option<Uuid>,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LinkRequest {
    name: String,
    url: String,
    slug: Option<String>,
    team_id: Option<Uuid>,
}

async fn list_links(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<LinkRow>>, ApiError> {
    let user = require_user(&auth)?;
    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM link
         WHERE deleted_at IS NULL
           AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           AND ($2::text IS NULL OR name ILIKE $2 OR slug ILIKE $2 OR url ILIKE $2)",
    )
    .bind(user.id)
    .bind(&search)
    .fetch_one(&state.db)
    .await?;

    let data: Vec<LinkRow> = sqlx::query_as(
        "SELECT link_id AS id, name, url, slug, user_id, team_id, created_at, updated_at, deleted_at
         FROM link
         WHERE deleted_at IS NULL
           AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           AND ($2::text IS NULL OR name ILIKE $2 OR slug ILIKE $2 OR url ILIKE $2)
         ORDER BY created_at DESC
         LIMIT $3 OFFSET $4",
    )
    .bind(user.id)
    .bind(&search)
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(data, count, &params, None)))
}

async fn create_link(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<LinkRequest>,
) -> Result<Json<LinkRow>, ApiError> {
    let user = require_user(&auth)?;
    if !user.is_admin && !has_permission(&user.role, PERM_WEBSITE_CREATE) {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    let slug = body
        .slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| random_chars(8));

    let owner = if body.team_id.is_some() { None } else { Some(user.id) };
    let row: LinkRow = sqlx::query_as(
        "INSERT INTO link (link_id, name, url, slug, user_id, team_id, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, now())
         RETURNING link_id AS id, name, url, slug, user_id, team_id, created_at, updated_at, deleted_at",
    )
    .bind(Uuid::new_v4())
    .bind(body.name.trim())
    .bind(body.url.trim())
    .bind(slug)
    .bind(owner)
    .bind(body.team_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(row))
}

async fn fetch_link(db: &PgPool, link_id: Uuid) -> Result<LinkRow, ApiError> {
    sqlx::query_as(
        "SELECT link_id AS id, name, url, slug, user_id, team_id, created_at, updated_at, deleted_at
         FROM link WHERE link_id = $1 AND deleted_at IS NULL",
    )
    .bind(link_id)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| ApiError::not_found("Link not found"))
}

async fn get_link(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(link_id): Path<Uuid>,
) -> Result<Json<LinkRow>, ApiError> {
    let row = fetch_link(&state.db, link_id).await?;
    if !can_access_owned(&state.db, &auth, row.user_id, row.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    Ok(Json(row))
}

async fn update_link(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(link_id): Path<Uuid>,
    Json(body): Json<LinkRequest>,
) -> Result<Json<LinkRow>, ApiError> {
    let current = fetch_link(&state.db, link_id).await?;
    if !can_access_owned(&state.db, &auth, current.user_id, current.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    let next_slug = body
        .slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&current.slug)
        .to_string();

    let updated: LinkRow = sqlx::query_as(
        "UPDATE link SET name = $2, url = $3, slug = $4, updated_at = now()
         WHERE link_id = $1
         RETURNING link_id AS id, name, url, slug, user_id, team_id, created_at, updated_at, deleted_at",
    )
    .bind(link_id)
    .bind(body.name.trim())
    .bind(body.url.trim())
    .bind(next_slug)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(updated))
}

async fn delete_link(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(link_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let current = fetch_link(&state.db, link_id).await?;
    if !can_access_owned(&state.db, &auth, current.user_id, current.team_id, PERM_WEBSITE_DELETE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    sqlx::query("DELETE FROM share WHERE entity_id = $1 AND share_type = $2")
        .bind(link_id)
        .bind(SHARE_LINK)
        .execute(&state.db)
        .await?;
    sqlx::query("UPDATE link SET deleted_at = now(), updated_at = now() WHERE link_id = $1")
        .bind(link_id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

async fn list_link_charts(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    list_entity_charts(&state.db, &auth, &raw, "link", "link_id", 3)
        .await
        .map(Json)
}

// --- Pixels ---

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct PixelRow {
    id: Uuid,
    name: String,
    slug: String,
    user_id: Option<Uuid>,
    team_id: Option<Uuid>,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PixelRequest {
    name: String,
    slug: Option<String>,
    team_id: Option<Uuid>,
}

async fn list_pixels(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<PixelRow>>, ApiError> {
    let user = require_user(&auth)?;
    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM pixel
         WHERE deleted_at IS NULL
           AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           AND ($2::text IS NULL OR name ILIKE $2 OR slug ILIKE $2)",
    )
    .bind(user.id)
    .bind(&search)
    .fetch_one(&state.db)
    .await?;

    let data: Vec<PixelRow> = sqlx::query_as(
        "SELECT pixel_id AS id, name, slug, user_id, team_id, created_at, updated_at, deleted_at
         FROM pixel
         WHERE deleted_at IS NULL
           AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           AND ($2::text IS NULL OR name ILIKE $2 OR slug ILIKE $2)
         ORDER BY created_at DESC
         LIMIT $3 OFFSET $4",
    )
    .bind(user.id)
    .bind(&search)
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(data, count, &params, None)))
}

async fn create_pixel(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<PixelRequest>,
) -> Result<Json<PixelRow>, ApiError> {
    let user = require_user(&auth)?;
    if !user.is_admin && !has_permission(&user.role, PERM_WEBSITE_CREATE) {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    let slug = body
        .slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| random_chars(8));

    let owner = if body.team_id.is_some() { None } else { Some(user.id) };
    let row: PixelRow = sqlx::query_as(
        "INSERT INTO pixel (pixel_id, name, slug, user_id, team_id, created_at)
         VALUES ($1, $2, $3, $4, $5, now())
         RETURNING pixel_id AS id, name, slug, user_id, team_id, created_at, updated_at, deleted_at",
    )
    .bind(Uuid::new_v4())
    .bind(body.name.trim())
    .bind(slug)
    .bind(owner)
    .bind(body.team_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(row))
}

async fn fetch_pixel(db: &PgPool, pixel_id: Uuid) -> Result<PixelRow, ApiError> {
    sqlx::query_as(
        "SELECT pixel_id AS id, name, slug, user_id, team_id, created_at, updated_at, deleted_at
         FROM pixel WHERE pixel_id = $1 AND deleted_at IS NULL",
    )
    .bind(pixel_id)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| ApiError::not_found("Pixel not found"))
}

async fn get_pixel(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(pixel_id): Path<Uuid>,
) -> Result<Json<PixelRow>, ApiError> {
    let row = fetch_pixel(&state.db, pixel_id).await?;
    if !can_access_owned(&state.db, &auth, row.user_id, row.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    Ok(Json(row))
}

async fn update_pixel(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(pixel_id): Path<Uuid>,
    Json(body): Json<PixelRequest>,
) -> Result<Json<PixelRow>, ApiError> {
    let current = fetch_pixel(&state.db, pixel_id).await?;
    if !can_access_owned(&state.db, &auth, current.user_id, current.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    let next_slug = body
        .slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&current.slug)
        .to_string();

    let updated: PixelRow = sqlx::query_as(
        "UPDATE pixel SET name = $2, slug = $3, updated_at = now()
         WHERE pixel_id = $1
         RETURNING pixel_id AS id, name, slug, user_id, team_id, created_at, updated_at, deleted_at",
    )
    .bind(pixel_id)
    .bind(body.name.trim())
    .bind(next_slug)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(updated))
}

async fn delete_pixel(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(pixel_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let current = fetch_pixel(&state.db, pixel_id).await?;
    if !can_access_owned(&state.db, &auth, current.user_id, current.team_id, PERM_WEBSITE_DELETE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    sqlx::query("DELETE FROM share WHERE entity_id = $1 AND share_type = $2")
        .bind(pixel_id)
        .bind(SHARE_PIXEL)
        .execute(&state.db)
        .await?;
    sqlx::query("UPDATE pixel SET deleted_at = now(), updated_at = now() WHERE pixel_id = $1")
        .bind(pixel_id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

async fn list_pixel_charts(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    list_entity_charts(&state.db, &auth, &raw, "pixel", "pixel_id", 4)
        .await
        .map(Json)
}

async fn list_entity_charts(
    db: &PgPool,
    auth: &AuthContext,
    raw: &HashMap<String, String>,
    table: &str,
    id_col: &str,
    event_type: i32,
) -> Result<Value, ApiError> {
    let user = require_user(auth)?;
    let q = AnalyticsQuery::from_map(raw)?;
    let bucket = date_trunc_sql("we.created_at", q.unit, &q.timezone);
    let sql = format!(
        "SELECT e.{id_col}, {bucket} AS x, count(*)::bigint AS y
         FROM {table} e
         INNER JOIN website_event we ON we.website_id = e.{id_col}
         WHERE e.deleted_at IS NULL
           AND (e.user_id = $1 OR e.team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           AND we.event_type = $2
           AND we.created_at BETWEEN $3 AND $4
         GROUP BY 1, 2
         ORDER BY 1, 2"
    );
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(&sql)
        .bind(user.id)
        .bind(event_type)
        .bind(q.start_date)
        .bind(q.end_date)
        .fetch_all(db)
        .await?;

    let mut grouped: HashMap<Uuid, Vec<Value>> = HashMap::new();
    for (id, x, y) in rows {
        grouped.entry(id).or_default().push(json!({ "x": x, "y": y }));
    }
    Ok(json!(grouped))
}

// --- Dashboard & Boards ---

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct BoardRow {
    id: Uuid,
    #[serde(rename = "type")]
    kind: String,
    name: String,
    description: String,
    parameters: Value,
    user_id: Option<Uuid>,
    team_id: Option<Uuid>,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DashboardRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    parameters: Option<Value>,
}

async fn get_dashboard(State(state): State<AppState>, RequireAuth(auth): RequireAuth) -> Result<Json<Value>, ApiError> {
    let user = require_user(&auth)?;
    let row: Option<BoardRow> = sqlx::query_as(
        "SELECT board_id AS id, type AS kind, name, description, parameters, user_id, team_id, created_at, updated_at
         FROM board WHERE board_id = $1",
    )
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?;
    Ok(Json(json!(row)))
}

async fn save_dashboard(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<DashboardRequest>,
) -> Result<Json<BoardRow>, ApiError> {
    let user = require_user(&auth)?;
    let params = body.parameters.unwrap_or_else(|| json!({}));
    let row: BoardRow = sqlx::query_as(
        "INSERT INTO board (board_id, type, name, description, parameters, user_id, created_at)
         VALUES ($1, 'dashboard', $2, $3, $4, $1, now())
         ON CONFLICT (board_id) DO UPDATE SET
            name = COALESCE(NULLIF($2, ''), board.name),
            description = $3,
            parameters = $4,
            updated_at = now()
         RETURNING board_id AS id, type AS kind, name, description, parameters, user_id, team_id, created_at, updated_at",
    )
    .bind(user.id)
    .bind(body.name.unwrap_or_else(|| "Dashboard".to_string()))
    .bind(body.description.unwrap_or_default())
    .bind(params)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(row))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BoardRequest {
    #[serde(rename = "type", default = "default_board_type")]
    kind: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    parameters: Value,
    team_id: Option<Uuid>,
}

fn default_board_type() -> String {
    "mixed".to_string()
}

async fn list_boards(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<BoardRow>>, ApiError> {
    let user = require_user(&auth)?;
    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM board
         WHERE type != 'dashboard'
           AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           AND ($2::text IS NULL OR name ILIKE $2 OR description ILIKE $2)",
    )
    .bind(user.id)
    .bind(&search)
    .fetch_one(&state.db)
    .await?;

    let data: Vec<BoardRow> = sqlx::query_as(
        "SELECT board_id AS id, type AS kind, name, description, parameters, user_id, team_id, created_at, updated_at
         FROM board
         WHERE type != 'dashboard'
           AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           AND ($2::text IS NULL OR name ILIKE $2 OR description ILIKE $2)
         ORDER BY created_at DESC
         LIMIT $3 OFFSET $4",
    )
    .bind(user.id)
    .bind(&search)
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(data, count, &params, None)))
}

async fn create_board(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<BoardRequest>,
) -> Result<Json<BoardRow>, ApiError> {
    let user = require_user(&auth)?;
    let params = if body.parameters.is_null() {
        json!({})
    } else {
        body.parameters
    };
    let owner = if body.team_id.is_some() { None } else { Some(user.id) };
    let row: BoardRow = sqlx::query_as(
        "INSERT INTO board (board_id, type, name, description, parameters, user_id, team_id, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())
         RETURNING board_id AS id, type AS kind, name, description, parameters, user_id, team_id, created_at, updated_at",
    )
    .bind(Uuid::new_v4())
    .bind(body.kind.trim())
    .bind(body.name.trim())
    .bind(body.description.trim())
    .bind(params)
    .bind(owner)
    .bind(body.team_id)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(row))
}

async fn fetch_board(db: &PgPool, board_id: Uuid) -> Result<BoardRow, ApiError> {
    sqlx::query_as(
        "SELECT board_id AS id, type AS kind, name, description, parameters, user_id, team_id, created_at, updated_at
         FROM board WHERE board_id = $1",
    )
    .bind(board_id)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| ApiError::not_found("Board not found"))
}

async fn get_board(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(board_id): Path<Uuid>,
) -> Result<Json<BoardRow>, ApiError> {
    let row = fetch_board(&state.db, board_id).await?;
    if !can_access_owned(&state.db, &auth, row.user_id, row.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    Ok(Json(row))
}

async fn update_board(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(board_id): Path<Uuid>,
    Json(body): Json<BoardRequest>,
) -> Result<Json<BoardRow>, ApiError> {
    let current = fetch_board(&state.db, board_id).await?;
    if !can_access_owned(&state.db, &auth, current.user_id, current.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    let params = if body.parameters.is_null() {
        current.parameters
    } else {
        body.parameters
    };
    let row: BoardRow = sqlx::query_as(
        "UPDATE board SET name = $2, description = $3, parameters = $4, updated_at = now()
         WHERE board_id = $1
         RETURNING board_id AS id, type AS kind, name, description, parameters, user_id, team_id, created_at, updated_at",
    )
    .bind(board_id)
    .bind(body.name.trim())
    .bind(body.description.trim())
    .bind(params)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(row))
}

async fn delete_board(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(board_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let current = fetch_board(&state.db, board_id).await?;
    if !can_access_owned(&state.db, &auth, current.user_id, current.team_id, PERM_WEBSITE_DELETE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    sqlx::query("DELETE FROM share WHERE entity_id = $1 AND share_type = $2")
        .bind(board_id)
        .bind(SHARE_BOARD)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM board WHERE board_id = $1")
        .bind(board_id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

async fn clone_board(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(board_id): Path<Uuid>,
) -> Result<Json<BoardRow>, ApiError> {
    let user = require_user(&auth)?;
    let source = fetch_board(&state.db, board_id).await?;
    if !can_access_owned(&state.db, &auth, source.user_id, source.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    let cloned: BoardRow = sqlx::query_as(
        "INSERT INTO board (board_id, type, name, description, parameters, user_id, team_id, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())
         RETURNING board_id AS id, type AS kind, name, description, parameters, user_id, team_id, created_at, updated_at",
    )
    .bind(Uuid::new_v4())
    .bind(source.kind)
    .bind(format!("{} (Copy)", source.name))
    .bind(source.description)
    .bind(source.parameters)
    .bind(if source.team_id.is_some() { None } else { Some(user.id) })
    .bind(source.team_id)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(cloned))
}

// --- Shares ---

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ShareRow {
    id: Uuid,
    entity_id: Uuid,
    name: String,
    share_type: i32,
    slug: String,
    parameters: Value,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateShareRequest {
    name: String,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    parameters: Option<Value>,
}

async fn list_entity_shares_inner(
    db: &PgPool,
    entity_id: Uuid,
    share_type: i32,
    params: &PageParams,
) -> Result<PageResult<ShareRow>, ApiError> {
    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM share
         WHERE entity_id = $1 AND share_type = $2
           AND ($3::text IS NULL OR name ILIKE $3 OR slug ILIKE $3)",
    )
    .bind(entity_id)
    .bind(share_type)
    .bind(&search)
    .fetch_one(db)
    .await?;

    let data: Vec<ShareRow> = sqlx::query_as(
        "SELECT share_id AS id, entity_id, name, share_type, slug, parameters, created_at, updated_at
         FROM share
         WHERE entity_id = $1 AND share_type = $2
           AND ($3::text IS NULL OR name ILIKE $3 OR slug ILIKE $3)
         ORDER BY created_at DESC
         LIMIT $4 OFFSET $5",
    )
    .bind(entity_id)
    .bind(share_type)
    .bind(&search)
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(db)
    .await?;

    Ok(PageResult::from_params(data, count, params, None))
}

async fn create_entity_share_inner(
    db: &PgPool,
    entity_id: Uuid,
    share_type: i32,
    body: CreateShareRequest,
) -> Result<ShareRow, ApiError> {
    let slug = body
        .slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| random_chars(16));
    let parameters = body.parameters.unwrap_or_else(|| json!({}));

    let row: ShareRow = sqlx::query_as(
        "INSERT INTO share (share_id, entity_id, name, share_type, slug, parameters, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, now())
         RETURNING share_id AS id, entity_id, name, share_type, slug, parameters, created_at, updated_at",
    )
    .bind(Uuid::new_v4())
    .bind(entity_id)
    .bind(body.name.trim())
    .bind(share_type)
    .bind(slug)
    .bind(parameters)
    .fetch_one(db)
    .await?;
    Ok(row)
}

async fn list_website_shares(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<ShareRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    list_entity_shares_inner(&state.db, website_id, SHARE_WEBSITE, &params)
        .await
        .map(Json)
}

async fn create_website_share(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Json(body): Json<CreateShareRequest>,
) -> Result<Json<ShareRow>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    create_entity_share_inner(&state.db, website_id, SHARE_WEBSITE, body)
        .await
        .map(Json)
}

async fn list_link_shares(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(link_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<ShareRow>>, ApiError> {
    let row = fetch_link(&state.db, link_id).await?;
    if !can_access_owned(&state.db, &auth, row.user_id, row.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    list_entity_shares_inner(&state.db, link_id, SHARE_LINK, &params)
        .await
        .map(Json)
}

async fn create_link_share(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(link_id): Path<Uuid>,
    Json(body): Json<CreateShareRequest>,
) -> Result<Json<ShareRow>, ApiError> {
    let row = fetch_link(&state.db, link_id).await?;
    if !can_access_owned(&state.db, &auth, row.user_id, row.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    create_entity_share_inner(&state.db, link_id, SHARE_LINK, body)
        .await
        .map(Json)
}

async fn list_pixel_shares(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(pixel_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<ShareRow>>, ApiError> {
    let row = fetch_pixel(&state.db, pixel_id).await?;
    if !can_access_owned(&state.db, &auth, row.user_id, row.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    list_entity_shares_inner(&state.db, pixel_id, SHARE_PIXEL, &params)
        .await
        .map(Json)
}

async fn create_pixel_share(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(pixel_id): Path<Uuid>,
    Json(body): Json<CreateShareRequest>,
) -> Result<Json<ShareRow>, ApiError> {
    let row = fetch_pixel(&state.db, pixel_id).await?;
    if !can_access_owned(&state.db, &auth, row.user_id, row.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    create_entity_share_inner(&state.db, pixel_id, SHARE_PIXEL, body)
        .await
        .map(Json)
}

async fn list_board_shares(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(board_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<ShareRow>>, ApiError> {
    let row = fetch_board(&state.db, board_id).await?;
    if !can_access_owned(&state.db, &auth, row.user_id, row.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    list_entity_shares_inner(&state.db, board_id, SHARE_BOARD, &params)
        .await
        .map(Json)
}

async fn create_board_share(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(board_id): Path<Uuid>,
    Json(body): Json<CreateShareRequest>,
) -> Result<Json<ShareRow>, ApiError> {
    let row = fetch_board(&state.db, board_id).await?;
    if !can_access_owned(&state.db, &auth, row.user_id, row.team_id, PERM_WEBSITE_UPDATE).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    create_entity_share_inner(&state.db, board_id, SHARE_BOARD, body)
        .await
        .map(Json)
}

async fn list_all_shares(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<ShareRow>>, ApiError> {
    let user = require_user(&auth)?;
    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM share s
         WHERE ($2::text IS NULL OR s.name ILIKE $2 OR s.slug ILIKE $2)
           AND (
             s.entity_id IN (SELECT website_id FROM website WHERE deleted_at IS NULL AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1)))
             OR s.entity_id IN (SELECT link_id FROM link WHERE deleted_at IS NULL AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1)))
             OR s.entity_id IN (SELECT pixel_id FROM pixel WHERE deleted_at IS NULL AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1)))
             OR s.entity_id IN (SELECT board_id FROM board WHERE user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           )",
    )
    .bind(user.id)
    .bind(&search)
    .fetch_one(&state.db)
    .await?;

    let data: Vec<ShareRow> = sqlx::query_as(
        "SELECT s.share_id AS id, s.entity_id, s.name, s.share_type, s.slug, s.parameters, s.created_at, s.updated_at
         FROM share s
         WHERE ($2::text IS NULL OR s.name ILIKE $2 OR s.slug ILIKE $2)
           AND (
             s.entity_id IN (SELECT website_id FROM website WHERE deleted_at IS NULL AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1)))
             OR s.entity_id IN (SELECT link_id FROM link WHERE deleted_at IS NULL AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1)))
             OR s.entity_id IN (SELECT pixel_id FROM pixel WHERE deleted_at IS NULL AND (user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1)))
             OR s.entity_id IN (SELECT board_id FROM board WHERE user_id = $1 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           )
         ORDER BY s.created_at DESC
         LIMIT $3 OFFSET $4",
    )
    .bind(user.id)
    .bind(&search)
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(data, count, &params, None)))
}

fn collect_board_website_ids(val: &Value, out: &mut HashSet<String>) {
    match val {
        Value::Object(map) => {
            if let Some(wid) = map.get("websiteId").and_then(Value::as_str)
                && Uuid::parse_str(wid).is_ok()
            {
                out.insert(wid.to_string());
            }
            for v in map.values() {
                collect_board_website_ids(v, out);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_board_website_ids(item, out);
            }
        }
        _ => {}
    }
}

async fn resolve_share_slug(State(state): State<AppState>, Path(slug): Path<String>) -> Result<Json<Value>, ApiError> {
    let share: ShareRow = sqlx::query_as(
        "SELECT share_id AS id, entity_id, name, share_type, slug, parameters, created_at, updated_at
         FROM share WHERE slug = $1",
    )
    .bind(slug.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Share not found"))?;

    let (token_claims, entity_json) = match share.share_type {
        SHARE_WEBSITE => {
            let row: (Uuid, String, Option<String>) = sqlx::query_as(
                "SELECT website_id, name, domain FROM website WHERE website_id = $1 AND deleted_at IS NULL",
            )
            .bind(share.entity_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or_else(|| ApiError::not_found("Shared website not found"))?;
            (
                json!({
                    "type": SHARE_TOKEN_TYPE,
                    "shareId": share.id,
                    "shareType": SHARE_WEBSITE,
                    "websiteId": row.0,
                    "parameters": share.parameters,
                }),
                json!({ "id": row.0, "name": row.1, "domain": row.2 }),
            )
        }
        SHARE_LINK => {
            let row = fetch_link(&state.db, share.entity_id).await?;
            (
                json!({
                    "type": SHARE_TOKEN_TYPE,
                    "shareId": share.id,
                    "entityId": row.id,
                    "shareType": SHARE_LINK,
                    "parameters": share.parameters,
                }),
                serde_json::to_value(row).map_err(|e| ApiError::server_error(e.to_string()))?,
            )
        }
        SHARE_PIXEL => {
            let row = fetch_pixel(&state.db, share.entity_id).await?;
            (
                json!({
                    "type": SHARE_TOKEN_TYPE,
                    "shareId": share.id,
                    "entityId": row.id,
                    "shareType": SHARE_PIXEL,
                    "parameters": share.parameters,
                }),
                serde_json::to_value(row).map_err(|e| ApiError::server_error(e.to_string()))?,
            )
        }
        SHARE_BOARD => {
            let row = fetch_board(&state.db, share.entity_id).await?;
            let mut ids = HashSet::new();
            collect_board_website_ids(&row.parameters, &mut ids);
            let website_ids: Vec<String> = ids.into_iter().collect();
            (
                json!({
                    "type": SHARE_TOKEN_TYPE,
                    "shareId": share.id,
                    "shareType": SHARE_BOARD,
                    "boardId": row.id,
                    "websiteIds": website_ids,
                    "parameters": share.parameters,
                }),
                serde_json::to_value(row).map_err(|e| ApiError::server_error(e.to_string()))?,
            )
        }
        _ => return Err(ApiError::not_found("Share not found")),
    };

    let token = create_token(&token_claims, &state.config.derived_secret)
        .map_err(|err| ApiError::server_error(format!("share token error: {err}")))?;

    Ok(Json(json!({
        "id": share.id,
        "entityId": share.entity_id,
        "shareType": share.share_type,
        "name": share.name,
        "slug": share.slug,
        "parameters": share.parameters,
        "token": token,
        "entity": entity_json,
    })))
}

async fn get_share_by_id(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(share_id): Path<Uuid>,
) -> Result<Json<ShareRow>, ApiError> {
    let _ = require_user(&auth)?;
    let share: ShareRow = sqlx::query_as(
        "SELECT share_id AS id, entity_id, name, share_type, slug, parameters, created_at, updated_at
         FROM share WHERE share_id = $1",
    )
    .bind(share_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Share not found"))?;
    Ok(Json(share))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateShareRequest {
    name: Option<String>,
    slug: Option<String>,
    parameters: Option<Value>,
}

async fn update_share_by_id(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(share_id): Path<Uuid>,
    Json(body): Json<UpdateShareRequest>,
) -> Result<Json<ShareRow>, ApiError> {
    let _ = require_user(&auth)?;
    let current: ShareRow = sqlx::query_as(
        "SELECT share_id AS id, entity_id, name, share_type, slug, parameters, created_at, updated_at
         FROM share WHERE share_id = $1",
    )
    .bind(share_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Share not found"))?;

    let next_name = body.name.unwrap_or(current.name);
    let next_slug = body.slug.unwrap_or(current.slug);
    let next_params = body.parameters.unwrap_or(current.parameters);

    let updated: ShareRow = sqlx::query_as(
        "UPDATE share SET name = $2, slug = $3, parameters = $4, updated_at = now()
         WHERE share_id = $1
         RETURNING share_id AS id, entity_id, name, share_type, slug, parameters, created_at, updated_at",
    )
    .bind(share_id)
    .bind(next_name.trim())
    .bind(next_slug.trim())
    .bind(next_params)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(updated))
}

async fn delete_share_by_id(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(share_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let _ = require_user(&auth)?;
    sqlx::query("DELETE FROM share WHERE share_id = $1")
        .bind(share_id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}
