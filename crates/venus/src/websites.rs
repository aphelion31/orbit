use std::collections::HashMap;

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
        AuthContext, PERM_WEBSITE_CREATE, PERM_WEBSITE_TRANSFER_TO_TEAM, PERM_WEBSITE_TRANSFER_TO_USER, RequireAuth,
        can_delete_website, can_update_website, can_view_website, get_team_user_role, has_permission, require_user,
    },
    common::{ApiError, AppState, PageParams, PageResult},
    filters::AnalyticsQuery,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/websites", get(list_websites).post(create_website))
        .route("/api/websites/charts", get(list_website_charts))
        .route(
            "/api/websites/{websiteId}",
            get(get_website).post(update_website).delete(delete_website),
        )
        .route("/api/websites/{websiteId}/reset", post(reset_website))
        .route("/api/websites/{websiteId}/transfer", post(transfer_website))
        .route("/api/websites/{websiteId}/daterange", get(get_website_daterange))
        .route("/api/websites/{websiteId}/active", get(get_website_active))
        .route("/api/websites/{websiteId}/values", get(get_website_values))
        .route(
            "/api/websites/{websiteId}/annotations",
            get(list_annotations).post(create_annotation),
        )
        .route(
            "/api/websites/{websiteId}/annotations/{annotationId}",
            get(get_annotation).post(update_annotation).delete(delete_annotation),
        )
        .route(
            "/api/websites/{websiteId}/segments",
            get(list_segments).post(create_segment),
        )
        .route(
            "/api/websites/{websiteId}/segments/{segmentId}",
            get(get_segment).post(update_segment).delete(delete_segment),
        )
}

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebsiteRow {
    pub id: Uuid,
    pub name: String,
    pub domain: Option<String>,
    pub share_id: Option<String>,
    pub reset_at: Option<DateTime<Utc>>,
    pub user_id: Option<Uuid>,
    pub team_id: Option<Uuid>,
    pub created_by: Option<Uuid>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub recorder_enabled: bool,
    pub replay_config: Option<Value>,
}

const WEBSITE_SELECT_SQL: &str = r#"
    SELECT
        w.website_id AS id,
        w.name,
        w.domain,
        s.slug AS share_id,
        w.reset_at,
        w.user_id,
        w.team_id,
        w.created_by,
        w.created_at,
        w.updated_at,
        w.deleted_at,
        w.recorder_enabled,
        w.replay_config
    FROM website w
    LEFT JOIN LATERAL (
        SELECT slug FROM share
        WHERE entity_id = w.website_id AND share_type = 1
        ORDER BY created_at DESC
        LIMIT 1
    ) s ON true
"#;

pub async fn require_website_view(db: &PgPool, auth: &AuthContext, website_id: Uuid) -> Result<(), ApiError> {
    if !can_view_website(db, auth, website_id).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    Ok(())
}

pub async fn require_website_update(db: &PgPool, auth: &AuthContext, website_id: Uuid) -> Result<(), ApiError> {
    if !can_update_website(db, auth, website_id).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    Ok(())
}

pub async fn require_website_delete(db: &PgPool, auth: &AuthContext, website_id: Uuid) -> Result<(), ApiError> {
    if !can_delete_website(db, auth, website_id).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }
    Ok(())
}

async fn fetch_website_by_id(db: &PgPool, website_id: Uuid) -> Result<Option<WebsiteRow>, ApiError> {
    let sql = format!("{WEBSITE_SELECT_SQL} WHERE w.website_id = $1 AND w.deleted_at IS NULL");
    let row = sqlx::query_as::<_, WebsiteRow>(&sql)
        .bind(website_id)
        .fetch_optional(db)
        .await?;
    Ok(row)
}

async fn list_websites(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<WebsiteRow>>, ApiError> {
    let user = require_user(&auth)?;
    let include_teams = params.include_teams.as_deref() == Some("true");
    let search = params.search_pattern();
    let order_by = params.order_by.clone().unwrap_or_else(|| "name".to_string());
    let dir = if params.sort_desc(false) { "DESC" } else { "ASC" };
    let order_col = match order_by.as_str() {
        "domain" => "w.domain",
        "createdAt" => "w.created_at",
        _ => "w.name",
    };

    let access_clause = if include_teams {
        "(w.user_id = $1 OR w.team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))"
    } else {
        "w.user_id = $1"
    };

    let count_sql = format!(
        "SELECT count(*) FROM website w
         WHERE w.deleted_at IS NULL
           AND {access_clause}
           AND ($2::text IS NULL OR w.name ILIKE $2 OR w.domain ILIKE $2)"
    );
    let count: i64 = sqlx::query_scalar(&count_sql)
        .bind(user.id)
        .bind(&search)
        .fetch_one(&state.db)
        .await?;

    let list_sql = format!(
        "{WEBSITE_SELECT_SQL}
         WHERE w.deleted_at IS NULL
           AND {access_clause}
           AND ($2::text IS NULL OR w.name ILIKE $2 OR w.domain ILIKE $2)
         ORDER BY {order_col} {dir}
         LIMIT $3 OFFSET $4"
    );
    let data = sqlx::query_as::<_, WebsiteRow>(&list_sql)
        .bind(user.id)
        .bind(&search)
        .bind(params.page_size())
        .bind(params.offset())
        .fetch_all(&state.db)
        .await?;

    Ok(Json(PageResult::from_params(data, count, &params, Some(order_by))))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateWebsiteRequest {
    id: Option<Uuid>,
    name: String,
    domain: String,
    share_id: Option<String>,
    team_id: Option<Uuid>,
}

async fn create_website(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<CreateWebsiteRequest>,
) -> Result<Json<WebsiteRow>, ApiError> {
    let user = require_user(&auth)?;
    let name = body.name.trim();
    let domain = body.domain.trim();
    if name.is_empty() || domain.is_empty() {
        return Err(ApiError::bad_request("name and domain are required"));
    }

    if let Some(team_id) = body.team_id {
        if !user.is_admin {
            let role = get_team_user_role(&state.db, team_id, user.id)
                .await?
                .ok_or_else(|| ApiError::unauthorized("Unauthorized"))?;
            if !has_permission(&role, PERM_WEBSITE_CREATE) {
                return Err(ApiError::unauthorized("Unauthorized"));
            }
        }
    } else if !user.is_admin && !has_permission(&user.role, PERM_WEBSITE_CREATE) {
        return Err(ApiError::unauthorized("Unauthorized"));
    }

    let website_id = body.id.unwrap_or_else(Uuid::new_v4);
    let owner_user_id = if body.team_id.is_some() { None } else { Some(user.id) };

    sqlx::query(
        r#"INSERT INTO website (website_id, name, domain, user_id, team_id, created_by, created_at)
           VALUES ($1, $2, $3, $4, $5, $6, now())"#,
    )
    .bind(website_id)
    .bind(name)
    .bind(domain)
    .bind(owner_user_id)
    .bind(body.team_id)
    .bind(user.id)
    .execute(&state.db)
    .await
    .map_err(|err| {
        if let Some(db_err) = err.as_database_error()
            && db_err.is_unique_violation()
        {
            return ApiError::bad_request("ID already in use.");
        }
        ApiError::from(err)
    })?;

    if let Some(slug) = body.share_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        sqlx::query(
            r#"INSERT INTO share (share_id, entity_id, share_type, name, slug, parameters, created_at)
               VALUES ($1, $2, 1, $3, $4, $5, now())"#,
        )
        .bind(Uuid::new_v4())
        .bind(website_id)
        .bind(name)
        .bind(slug)
        .bind(json!({ "overview": true, "events": true }))
        .execute(&state.db)
        .await?;
    }

    let website = fetch_website_by_id(&state.db, website_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Website not found"))?;
    Ok(Json(website))
}

async fn get_website(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
) -> Result<Json<WebsiteRow>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let website = fetch_website_by_id(&state.db, website_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Website not found"))?;
    Ok(Json(website))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateWebsiteRequest {
    name: Option<String>,
    domain: Option<String>,
    #[serde(default)]
    share_id: Option<Value>,
    #[serde(default)]
    replay_config: Option<Value>,
}

async fn update_website(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Json(body): Json<UpdateWebsiteRequest>,
) -> Result<Json<WebsiteRow>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    let current = fetch_website_by_id(&state.db, website_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Website not found"))?;

    let next_name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&current.name)
        .to_string();
    let next_domain = body
        .domain
        .as_deref()
        .map(str::trim)
        .map(ToString::to_string)
        .or(current.domain.clone());

    let (next_replay, next_enabled) = match body.replay_config {
        Some(Value::Null) => (Some(json!({})), false),
        Some(Value::Object(map)) => {
            let mut merged = current
                .replay_config
                .as_ref()
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            for (k, v) in map {
                merged.insert(k, v);
            }
            let enabled = merged.get("replayEnabled").and_then(Value::as_bool) == Some(true)
                || merged.get("heatmapEnabled").and_then(Value::as_bool) == Some(true);
            (Some(Value::Object(merged)), enabled)
        }
        _ => (current.replay_config.clone(), current.recorder_enabled),
    };

    sqlx::query(
        r#"UPDATE website
           SET name = $2,
               domain = $3,
               replay_config = $4,
               recorder_enabled = $5,
               updated_at = now()
           WHERE website_id = $1 AND deleted_at IS NULL"#,
    )
    .bind(website_id)
    .bind(&next_name)
    .bind(&next_domain)
    .bind(&next_replay)
    .bind(next_enabled)
    .execute(&state.db)
    .await?;

    if let Some(share_val) = body.share_id {
        match share_val {
            Value::Null => {
                sqlx::query("DELETE FROM share WHERE entity_id = $1 AND share_type = 1")
                    .bind(website_id)
                    .execute(&state.db)
                    .await?;
            }
            Value::String(slug) if !slug.trim().is_empty() => {
                sqlx::query("DELETE FROM share WHERE entity_id = $1 AND share_type = 1")
                    .bind(website_id)
                    .execute(&state.db)
                    .await?;
                sqlx::query(
                    r#"INSERT INTO share (share_id, entity_id, share_type, name, slug, parameters, created_at)
                       VALUES ($1, $2, 1, $3, $4, $5, now())"#,
                )
                .bind(Uuid::new_v4())
                .bind(website_id)
                .bind(&next_name)
                .bind(slug.trim())
                .bind(json!({ "overview": true, "events": true }))
                .execute(&state.db)
                .await?;
            }
            _ => {}
        }
    }

    let updated = fetch_website_by_id(&state.db, website_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Website not found"))?;
    Ok(Json(updated))
}

async fn delete_website(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_website_delete(&state.db, &auth, website_id).await?;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM share WHERE entity_id = $1")
        .bind(website_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE website SET deleted_at = now(), updated_at = now() WHERE website_id = $1")
        .bind(website_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

async fn reset_website(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    let mut tx = state.db.begin().await?;
    for table in [
        "event_data",
        "revenue",
        "session_data",
        "session_link",
        "session_replay_saved",
        "session_replay",
        "heatmap_event",
        "error_event",
        "error_issue",
        "error_rate_limit",
        "website_event",
        "session",
    ] {
        let sql = format!("DELETE FROM {table} WHERE website_id = $1");
        sqlx::query(&sql).bind(website_id).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE website SET reset_at = now(), updated_at = now() WHERE website_id = $1")
        .bind(website_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferWebsiteRequest {
    user_id: Option<Uuid>,
    team_id: Option<Uuid>,
}

async fn transfer_website(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Json(body): Json<TransferWebsiteRequest>,
) -> Result<Json<WebsiteRow>, ApiError> {
    let actor = require_user(&auth)?;
    let current = fetch_website_by_id(&state.db, website_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Website not found"))?;

    if let Some(target_team) = body.team_id {
        if !actor.is_admin {
            if current.user_id != Some(actor.id) {
                return Err(ApiError::unauthorized("Unauthorized"));
            }
            let role = get_team_user_role(&state.db, target_team, actor.id)
                .await?
                .ok_or_else(|| ApiError::unauthorized("Unauthorized"))?;
            if !has_permission(&role, PERM_WEBSITE_TRANSFER_TO_TEAM) {
                return Err(ApiError::unauthorized("Unauthorized"));
            }
        }
        sqlx::query("UPDATE website SET user_id = NULL, team_id = $2, updated_at = now() WHERE website_id = $1")
            .bind(website_id)
            .bind(target_team)
            .execute(&state.db)
            .await?;
    } else if let Some(target_user) = body.user_id {
        if !actor.is_admin {
            let team_id = current.team_id.ok_or_else(|| ApiError::unauthorized("Unauthorized"))?;
            let role = get_team_user_role(&state.db, team_id, actor.id)
                .await?
                .ok_or_else(|| ApiError::unauthorized("Unauthorized"))?;
            if !has_permission(&role, PERM_WEBSITE_TRANSFER_TO_USER) {
                return Err(ApiError::unauthorized("Unauthorized"));
            }
        }
        sqlx::query("UPDATE website SET user_id = $2, team_id = NULL, updated_at = now() WHERE website_id = $1")
            .bind(website_id)
            .bind(target_user)
            .execute(&state.db)
            .await?;
    } else {
        return Err(ApiError::bad_request("userId or teamId is required"));
    }

    let updated = fetch_website_by_id(&state.db, website_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Website not found"))?;
    Ok(Json(updated))
}

async fn get_website_daterange(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let row: (Option<DateTime<Utc>>, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT min(created_at), max(created_at) FROM website_event WHERE website_id = $1")
            .bind(website_id)
            .fetch_one(&state.db)
            .await?;

    Ok(Json(json!({
        "mindate": row.0,
        "maxdate": row.1,
    })))
}

async fn get_website_active(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let visitors: i64 = sqlx::query_scalar(
        "SELECT count(distinct session_id)
         FROM website_event
         WHERE website_id = $1
           AND created_at >= now() - interval '5 minutes'
           AND event_type != 5",
    )
    .bind(website_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(json!({ "visitors": visitors })))
}

async fn get_website_values(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let query = AnalyticsQuery::from_map(&raw)?;
    let field_type = raw
        .get("type")
        .map(String::as_str)
        .ok_or_else(|| ApiError::bad_request("type parameter is required"))?;
    let (table, column) = crate::filters::map_column(field_type)
        .ok_or_else(|| ApiError::bad_request(format!("Invalid type '{field_type}'")))?;
    let search = query.search.map(|s| format!("%{s}%"));

    let sql = if table == "session" {
        format!(
            "SELECT DISTINCT s.{column} AS value, count(*) AS count
             FROM website_event we
             INNER JOIN session s ON s.session_id = we.session_id
             WHERE we.website_id = $1
               AND we.created_at BETWEEN $2 AND $3
               AND s.{column} IS NOT NULL AND s.{column} != ''
               AND ($4::text IS NULL OR s.{column} ILIKE $4)
             GROUP BY 1
             ORDER BY 2 DESC
             LIMIT $5"
        )
    } else {
        format!(
            "SELECT we.{column} AS value, count(*) AS count
             FROM website_event we
             WHERE we.website_id = $1
               AND we.created_at BETWEEN $2 AND $3
               AND we.{column} IS NOT NULL AND we.{column} != ''
               AND ($4::text IS NULL OR we.{column} ILIKE $4)
             GROUP BY 1
             ORDER BY 2 DESC
             LIMIT $5"
        )
    };

    let rows: Vec<(String, i64)> = sqlx::query_as(&sql)
        .bind(website_id)
        .bind(query.start_date)
        .bind(query.end_date)
        .bind(search)
        .bind(query.limit.clamp(1, 500))
        .fetch_all(&state.db)
        .await?;

    Ok(Json(
        rows.into_iter()
            .map(|(value, count)| json!({ "value": value, "count": count }))
            .collect(),
    ))
}

async fn list_website_charts(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let user = require_user(&auth)?;
    let query = AnalyticsQuery::from_map(&raw)?;
    let sql = format!(
        "SELECT
            w.website_id,
            {},
            count(*) AS views
         FROM website w
         INNER JOIN website_event we ON we.website_id = w.website_id
         WHERE w.deleted_at IS NULL
           AND (w.user_id = $1 OR w.team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           AND we.created_at BETWEEN $2 AND $3
           AND we.event_type NOT IN (2, 5)
         GROUP BY 1, 2
         ORDER BY 1, 2",
        crate::filters::date_trunc_sql("we.created_at", query.unit, &query.timezone)
    );
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(&sql)
        .bind(user.id)
        .bind(query.start_date)
        .bind(query.end_date)
        .fetch_all(&state.db)
        .await?;

    let mut grouped: HashMap<Uuid, Vec<Value>> = HashMap::new();
    for (wid, x, y) in rows {
        grouped.entry(wid).or_default().push(json!({ "x": x, "y": y }));
    }
    Ok(Json(json!(grouped)))
}

// --- Annotations ---

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct AnnotationRow {
    id: Uuid,
    website_id: Uuid,
    user_id: Option<Uuid>,
    date: DateTime<Utc>,
    all_day: bool,
    note: String,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AnnotationRequest {
    date: DateTime<Utc>,
    #[serde(default = "default_true")]
    all_day: bool,
    note: String,
}

fn default_true() -> bool {
    true
}

async fn list_annotations(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<AnnotationRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM annotation WHERE website_id = $1 AND ($2::text IS NULL OR note ILIKE $2)",
    )
    .bind(website_id)
    .bind(&search)
    .fetch_one(&state.db)
    .await?;

    let data: Vec<AnnotationRow> = sqlx::query_as(
        "SELECT annotation_id AS id, website_id, user_id, date, all_day, note, created_at, updated_at
         FROM annotation
         WHERE website_id = $1 AND ($2::text IS NULL OR note ILIKE $2)
         ORDER BY date DESC
         LIMIT $3 OFFSET $4",
    )
    .bind(website_id)
    .bind(&search)
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(data, count, &params, None)))
}

async fn create_annotation(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Json(body): Json<AnnotationRequest>,
) -> Result<Json<AnnotationRow>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    let user = require_user(&auth)?;
    let row: AnnotationRow = sqlx::query_as(
        "INSERT INTO annotation (annotation_id, website_id, user_id, date, all_day, note, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, now())
         RETURNING annotation_id AS id, website_id, user_id, date, all_day, note, created_at, updated_at",
    )
    .bind(Uuid::new_v4())
    .bind(website_id)
    .bind(user.id)
    .bind(body.date)
    .bind(body.all_day)
    .bind(body.note.trim())
    .fetch_one(&state.db)
    .await?;
    Ok(Json(row))
}

async fn get_annotation(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, annotation_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<AnnotationRow>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let row: AnnotationRow = sqlx::query_as(
        "SELECT annotation_id AS id, website_id, user_id, date, all_day, note, created_at, updated_at
         FROM annotation WHERE website_id = $1 AND annotation_id = $2",
    )
    .bind(website_id)
    .bind(annotation_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Annotation not found"))?;
    Ok(Json(row))
}

async fn update_annotation(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, annotation_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<AnnotationRequest>,
) -> Result<Json<AnnotationRow>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    let row: AnnotationRow = sqlx::query_as(
        "UPDATE annotation
         SET date = $3, all_day = $4, note = $5, updated_at = now()
         WHERE website_id = $1 AND annotation_id = $2
         RETURNING annotation_id AS id, website_id, user_id, date, all_day, note, created_at, updated_at",
    )
    .bind(website_id)
    .bind(annotation_id)
    .bind(body.date)
    .bind(body.all_day)
    .bind(body.note.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Annotation not found"))?;
    Ok(Json(row))
}

async fn delete_annotation(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, annotation_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    sqlx::query("DELETE FROM annotation WHERE website_id = $1 AND annotation_id = $2")
        .bind(website_id)
        .bind(annotation_id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

// --- Segments / Cohorts ---

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct SegmentRow {
    id: Uuid,
    website_id: Uuid,
    #[serde(rename = "type")]
    kind: String,
    name: String,
    parameters: Value,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct SegmentQuery {
    #[serde(rename = "type")]
    kind: Option<String>,
    search: Option<String>,
    page: Option<i64>,
    #[serde(rename = "pageSize")]
    page_size: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct SegmentRequest {
    #[serde(rename = "type", default = "default_segment_type")]
    kind: String,
    name: String,
    #[serde(default)]
    parameters: Value,
}

fn default_segment_type() -> String {
    "segment".to_string()
}

async fn list_segments(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(query): Query<SegmentQuery>,
) -> Result<Json<PageResult<SegmentRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let page = PageParams {
        page: query.page,
        page_size: query.page_size,
        search: query.search.clone(),
        ..Default::default()
    };
    let search = page.search_pattern();
    let kind = query.kind.filter(|s| !s.is_empty());

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM segment
         WHERE website_id = $1
           AND ($2::text IS NULL OR type = $2)
           AND ($3::text IS NULL OR name ILIKE $3)",
    )
    .bind(website_id)
    .bind(&kind)
    .bind(&search)
    .fetch_one(&state.db)
    .await?;

    let data: Vec<SegmentRow> = sqlx::query_as(
        "SELECT segment_id AS id, website_id, type AS kind, name, parameters, created_at, updated_at
         FROM segment
         WHERE website_id = $1
           AND ($2::text IS NULL OR type = $2)
           AND ($3::text IS NULL OR name ILIKE $3)
         ORDER BY created_at DESC
         LIMIT $4 OFFSET $5",
    )
    .bind(website_id)
    .bind(&kind)
    .bind(&search)
    .bind(page.page_size())
    .bind(page.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(data, count, &page, None)))
}

async fn create_segment(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Json(body): Json<SegmentRequest>,
) -> Result<Json<SegmentRow>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    let params_val = if body.parameters.is_null() {
        json!({})
    } else {
        body.parameters
    };
    let row: SegmentRow = sqlx::query_as(
        "INSERT INTO segment (segment_id, website_id, type, name, parameters, created_at)
         VALUES ($1, $2, $3, $4, $5, now())
         RETURNING segment_id AS id, website_id, type AS kind, name, parameters, created_at, updated_at",
    )
    .bind(Uuid::new_v4())
    .bind(website_id)
    .bind(body.kind.trim())
    .bind(body.name.trim())
    .bind(params_val)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(row))
}

async fn get_segment(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, segment_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<SegmentRow>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let row: SegmentRow = sqlx::query_as(
        "SELECT segment_id AS id, website_id, type AS kind, name, parameters, created_at, updated_at
         FROM segment WHERE website_id = $1 AND segment_id = $2",
    )
    .bind(website_id)
    .bind(segment_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Segment not found"))?;
    Ok(Json(row))
}

async fn update_segment(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, segment_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<SegmentRequest>,
) -> Result<Json<SegmentRow>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    let params_val = if body.parameters.is_null() {
        json!({})
    } else {
        body.parameters
    };
    let row: SegmentRow = sqlx::query_as(
        "UPDATE segment
         SET name = $3, parameters = $4, updated_at = now()
         WHERE website_id = $1 AND segment_id = $2
         RETURNING segment_id AS id, website_id, type AS kind, name, parameters, created_at, updated_at",
    )
    .bind(website_id)
    .bind(segment_id)
    .bind(body.name.trim())
    .bind(params_val)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Segment not found"))?;
    Ok(Json(row))
}

async fn delete_segment(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, segment_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    sqlx::query("DELETE FROM segment WHERE website_id = $1 AND segment_id = $2")
        .bind(website_id)
        .bind(segment_id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}
