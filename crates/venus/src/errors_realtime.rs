use std::collections::{HashMap, HashSet};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::{
    auth::RequireAuth,
    common::{ApiError, AppState, PageParams, PageResult},
    filters::{AnalyticsQuery, date_trunc_sql, push_event_filters},
    websites::{require_website_update, require_website_view},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/websites/{websiteId}/errors", get(list_error_issues))
        .route("/api/websites/{websiteId}/errors/stats", get(error_stats))
        .route("/api/websites/{websiteId}/errors/values", get(error_values))
        .route(
            "/api/websites/{websiteId}/errors/{issueId}",
            get(get_error_issue).post(update_error_issue).delete(delete_error_issue),
        )
        .route(
            "/api/websites/{websiteId}/errors/{issueId}/events",
            get(list_error_issue_events),
        )
        .route(
            "/api/websites/{websiteId}/errors/{issueId}/events/{eventId}",
            get(get_error_event_detail),
        )
        .route(
            "/api/websites/{websiteId}/errors/{issueId}/values",
            get(error_issue_values),
        )
        .route("/api/realtime/{websiteId}", get(website_realtime))
}

pub fn normalize_error_status(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "unresolved" => Some("unresolved"),
        "resolved" => Some("resolved"),
        "ignored" => Some("ignored"),
        _ => None,
    }
}

pub fn map_error_facet_column(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "release" => Some("release"),
        "environment" => Some("environment"),
        "browser" => Some("browser"),
        "urlPath" | "url_path" => Some("url_path"),
        _ => None,
    }
}

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ErrorIssueRow {
    id: Uuid,
    website_id: Uuid,
    fingerprint: String,
    grouping_version: i32,
    title: String,
    status: String,
    resolved_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    occurrences: i64,
    visits: i64,
    first_seen: Option<DateTime<Utc>>,
    last_seen: Option<DateTime<Utc>>,
}

fn push_error_filters<'a>(
    qb: &mut QueryBuilder<'a, Postgres>,
    website_id: Uuid,
    q: &'a AnalyticsQuery,
    raw: &'a HashMap<String, String>,
) {
    qb.push(" WHERE ee.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND ee.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);

    for (key, col) in [
        ("release", "release"),
        ("environment", "environment"),
        ("browser", "browser"),
        ("urlPath", "url_path"),
    ] {
        if let Some(val) = raw.get(key).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            qb.push(format!(" AND ee.{col} = "));
            qb.push_bind(val.to_string());
        }
    }
    if let Some(status) = raw.get("status").and_then(|s| normalize_error_status(s)) {
        qb.push(" AND ei.status = ");
        qb.push_bind(status);
    }
    if let Some(ref search) = q.search {
        let pat = format!("%{search}%");
        qb.push(" AND (ee.name || ': ' || ee.message) ILIKE ");
        qb.push_bind(pat);
    }
}

pub(crate) async fn query_error_issues_page(
    db: &PgPool,
    website_id: Uuid,
    q: &AnalyticsQuery,
    raw: &HashMap<String, String>,
) -> Result<PageResult<Value>, ApiError> {
    let page = PageParams {
        page: Some(q.page),
        page_size: Some(q.page_size),
        search: q.search.clone(),
        ..Default::default()
    };

    let mut count_qb = QueryBuilder::<Postgres>::new(
        "SELECT count(DISTINCT ee.issue_id)::bigint
         FROM error_event ee
         INNER JOIN error_issue ei ON ei.issue_id = ee.issue_id",
    );
    push_error_filters(&mut count_qb, website_id, q, raw);
    let count: i64 = count_qb.build_query_scalar().fetch_one(db).await?;

    let mut list_qb = QueryBuilder::<Postgres>::new(
        "SELECT
            ei.issue_id AS id,
            ei.website_id,
            ei.fingerprint,
            ei.grouping_version,
            ei.title,
            ei.status,
            ei.resolved_at,
            ei.created_at,
            count(*)::bigint AS occurrences,
            count(DISTINCT ee.visit_id)::bigint AS visits,
            min(ee.created_at) AS first_seen,
            max(ee.created_at) AS last_seen
         FROM error_event ee
         INNER JOIN error_issue ei ON ei.issue_id = ee.issue_id",
    );
    push_error_filters(&mut list_qb, website_id, q, raw);
    list_qb.push(" GROUP BY ei.issue_id ORDER BY last_seen DESC, ei.issue_id LIMIT ");
    list_qb.push_bind(page.page_size());
    list_qb.push(" OFFSET ");
    list_qb.push_bind(page.offset());

    let rows: Vec<ErrorIssueRow> = list_qb.build_query_as().fetch_all(db).await?;
    let data = rows
        .into_iter()
        .map(|r| serde_json::to_value(r).map_err(|e| ApiError::server_error(e.to_string())))
        .collect::<Result<Vec<Value>, ApiError>>()?;

    Ok(PageResult::from_params(data, count, &page, None))
}

async fn list_error_issues(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<PageResult<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    query_error_issues_page(&state.db, website_id, &q, &raw).await.map(Json)
}

async fn error_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;

    let mut qb = QueryBuilder::<Postgres>::new(
        "SELECT
            count(DISTINCT ee.issue_id)::bigint AS issues,
            count(*)::bigint AS occurrences,
            count(DISTINCT ee.visit_id)::bigint AS visits,
            count(DISTINCT ee.issue_id) FILTER (WHERE ei.status = 'unresolved')::bigint AS unresolved,
            count(DISTINCT ee.issue_id) FILTER (WHERE ei.status = 'resolved')::bigint AS resolved,
            count(DISTINCT ee.issue_id) FILTER (WHERE ei.status = 'ignored')::bigint AS ignored
         FROM error_event ee
         INNER JOIN error_issue ei ON ei.issue_id = ee.issue_id",
    );
    push_error_filters(&mut qb, website_id, &q, &raw);
    let (issues, occurrences, visits, unresolved, resolved, ignored): (i64, i64, i64, i64, i64, i64) =
        qb.build_query_as().fetch_one(&state.db).await?;

    Ok(Json(json!({
        "issues": issues,
        "occurrences": occurrences,
        "visits": visits,
        "unresolved": unresolved,
        "resolved": resolved,
        "ignored": ignored,
    })))
}

async fn error_values_inner(
    db: &PgPool,
    website_id: Uuid,
    issue_id: Option<Uuid>,
    q: &AnalyticsQuery,
    raw: &HashMap<String, String>,
) -> Result<Vec<Value>, ApiError> {
    let col = map_error_facet_column(raw.get("type").map(String::as_str).unwrap_or("urlPath"))
        .ok_or_else(|| ApiError::bad_request("Invalid error value type"))?;
    let filter_val = raw.get("value").map(|v| format!("%{}%", v.trim()));

    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT ee.{col} AS value, count(*)::bigint AS count
         FROM error_event ee
         INNER JOIN error_issue ei ON ei.issue_id = ee.issue_id"
    ));
    push_error_filters(&mut qb, website_id, q, raw);
    if let Some(iid) = issue_id {
        qb.push(" AND ee.issue_id = ");
        qb.push_bind(iid);
    }
    qb.push(format!(" AND coalesce(ee.{col}, '') != ''"));
    if let Some(pat) = filter_val {
        qb.push(format!(" AND ee.{col} ILIKE "));
        qb.push_bind(pat);
    }
    qb.push(" GROUP BY 1 ORDER BY 2 DESC LIMIT 50");

    let rows: Vec<(String, i64)> = qb.build_query_as().fetch_all(db).await?;
    Ok(rows
        .into_iter()
        .map(|(value, count)| json!({ "value": value, "count": count }))
        .collect())
}

async fn error_values(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    error_values_inner(&state.db, website_id, None, &q, &raw)
        .await
        .map(Json)
}

async fn error_issue_values(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, issue_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    error_values_inner(&state.db, website_id, Some(issue_id), &q, &raw)
        .await
        .map(Json)
}

async fn get_error_issue(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, issue_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ErrorIssueRow>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let row: ErrorIssueRow = sqlx::query_as(
        "SELECT
            ei.issue_id AS id,
            ei.website_id,
            ei.fingerprint,
            ei.grouping_version,
            ei.title,
            ei.status,
            ei.resolved_at,
            ei.created_at,
            count(ee.event_id)::bigint AS occurrences,
            count(DISTINCT ee.visit_id)::bigint AS visits,
            min(ee.created_at) AS first_seen,
            max(ee.created_at) AS last_seen
         FROM error_issue ei
         LEFT JOIN error_event ee ON ee.issue_id = ei.issue_id AND ee.website_id = ei.website_id
         WHERE ei.website_id = $1 AND ei.issue_id = $2
         GROUP BY ei.issue_id",
    )
    .bind(website_id)
    .bind(issue_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Error issue not found"))?;
    Ok(Json(row))
}

#[derive(Debug, Deserialize)]
struct UpdateErrorIssueRequest {
    status: String,
}

async fn update_error_issue(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, issue_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateErrorIssueRequest>,
) -> Result<Json<Value>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    let status = normalize_error_status(&body.status)
        .ok_or_else(|| ApiError::bad_request("status must be unresolved, resolved, or ignored"))?;
    let row: (Uuid, String, Option<DateTime<Utc>>) = sqlx::query_as(
        "UPDATE error_issue
         SET status = $3,
             resolved_at = CASE WHEN $3 = 'resolved' THEN now() ELSE NULL END
         WHERE website_id = $1 AND issue_id = $2
         RETURNING issue_id, status, resolved_at",
    )
    .bind(website_id)
    .bind(issue_id)
    .bind(status)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Error issue not found"))?;

    Ok(Json(json!({
        "id": row.0,
        "status": row.1,
        "resolvedAt": row.2,
    })))
}

async fn delete_error_issue(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, issue_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM error_event WHERE website_id = $1 AND issue_id = $2")
        .bind(website_id)
        .bind(issue_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM error_issue WHERE website_id = $1 AND issue_id = $2")
        .bind(website_id)
        .bind(issue_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ErrorEventRow {
    id: Uuid,
    website_id: Uuid,
    issue_id: Uuid,
    session_id: Uuid,
    visit_id: Uuid,
    created_at: DateTime<Utc>,
    received_at: DateTime<Utc>,
    name: String,
    message: String,
    stack: String,
    frames: Value,
    tags: Value,
    handled: bool,
    url_path: String,
    release: String,
    environment: String,
    browser: String,
    os: String,
    device: String,
}

async fn list_error_issue_events(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, issue_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<PageResult<ErrorEventRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let page = PageParams {
        page: Some(q.page),
        page_size: Some(q.page_size),
        search: q.search.clone(),
        ..Default::default()
    };

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM error_event
         WHERE website_id = $1 AND issue_id = $2 AND created_at BETWEEN $3 AND $4",
    )
    .bind(website_id)
    .bind(issue_id)
    .bind(q.start_date)
    .bind(q.end_date)
    .fetch_one(&state.db)
    .await?;

    let data: Vec<ErrorEventRow> = sqlx::query_as(
        "SELECT
            event_id AS id, website_id, issue_id, session_id, visit_id,
            created_at, received_at, name, message, stack, frames, tags,
            handled, url_path, release, environment, browser, os, device
         FROM error_event
         WHERE website_id = $1 AND issue_id = $2 AND created_at BETWEEN $3 AND $4
         ORDER BY created_at DESC
         LIMIT $5 OFFSET $6",
    )
    .bind(website_id)
    .bind(issue_id)
    .bind(q.start_date)
    .bind(q.end_date)
    .bind(page.page_size())
    .bind(page.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(data, count, &page, None)))
}

async fn get_error_event_detail(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, issue_id, event_id)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<Json<ErrorEventRow>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let row: ErrorEventRow = sqlx::query_as(
        "SELECT
            event_id AS id, website_id, issue_id, session_id, visit_id,
            created_at, received_at, name, message, stack, frames, tags,
            handled, url_path, release, environment, browser, os, device
         FROM error_event
         WHERE website_id = $1 AND issue_id = $2 AND event_id = $3",
    )
    .bind(website_id)
    .bind(issue_id)
    .bind(event_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Error event not found"))?;
    Ok(Json(row))
}

// --- Realtime (last 30 minutes) ---

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct RealtimeActivityRow {
    session_id: Uuid,
    created_at: DateTime<Utc>,
    url_path: String,
    referrer_domain: Option<String>,
    country: Option<String>,
    browser: Option<String>,
    os: Option<String>,
    device: Option<String>,
    event_name: Option<String>,
}

pub(crate) async fn compute_realtime_data(
    db: &PgPool,
    website_id: Uuid,
    raw: &HashMap<String, String>,
) -> Result<Value, ApiError> {
    let mut q = AnalyticsQuery::from_map(raw)?;
    let now = Utc::now();
    q.start_date = now - Duration::minutes(30);
    q.end_date = now;
    let unit = if raw.contains_key("unit") { q.unit } else { "minute" };
    let bucket_sql = date_trunc_sql("website_event.created_at", unit, &q.timezone);

    let mut act_qb = QueryBuilder::<Postgres>::new(
        "SELECT
            website_event.session_id,
            website_event.created_at,
            website_event.url_path,
            website_event.referrer_domain,
            session.country::text AS country,
            session.browser,
            session.os,
            session.device,
            website_event.event_name
         FROM website_event
         INNER JOIN session ON session.session_id = website_event.session_id
         WHERE website_event.website_id = ",
    );
    act_qb.push_bind(website_id);
    act_qb.push(" AND website_event.created_at BETWEEN ");
    act_qb.push_bind(q.start_date);
    act_qb.push(" AND ");
    act_qb.push_bind(q.end_date);
    act_qb.push(" AND website_event.event_type != 5");
    push_event_filters(&mut act_qb, &q);
    act_qb.push(" ORDER BY website_event.created_at DESC LIMIT 500");

    let activity: Vec<RealtimeActivityRow> = act_qb.build_query_as().fetch_all(db).await?;

    let mut series_qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT {bucket_sql} AS x, count(*) FILTER (WHERE website_event.event_type NOT IN (2, 5))::bigint AS views,
                count(DISTINCT website_event.session_id)::bigint AS visitors
         FROM website_event"
    ));
    if q.needs_session_join() {
        series_qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    series_qb.push(" WHERE website_event.website_id = ");
    series_qb.push_bind(website_id);
    series_qb.push(" AND website_event.created_at BETWEEN ");
    series_qb.push_bind(q.start_date);
    series_qb.push(" AND ");
    series_qb.push_bind(q.end_date);
    series_qb.push(" AND website_event.event_type != 5");
    push_event_filters(&mut series_qb, &q);
    series_qb.push(" GROUP BY 1 ORDER BY 1");
    let series_rows: Vec<(String, i64, i64)> = series_qb.build_query_as().fetch_all(db).await?;

    let mut countries: HashMap<String, i64> = HashMap::new();
    let mut urls: HashMap<String, i64> = HashMap::new();
    let mut referrers: HashMap<String, i64> = HashMap::new();
    let mut seen_sessions = HashSet::new();
    let mut events_out = Vec::new();
    let mut event_count = 0_i64;

    for item in activity.into_iter().rev() {
        if seen_sessions.insert(item.session_id)
            && let Some(ref c) = item.country
            && !c.is_empty()
        {
            *countries.entry(c.clone()).or_insert(0) += 1;
        }
        if !item.url_path.is_empty() {
            *urls.entry(item.url_path.clone()).or_insert(0) += 1;
        }
        if let Some(ref r) = item.referrer_domain
            && !r.is_empty()
        {
            *referrers.entry(r.clone()).or_insert(0) += 1;
        }
        if item.event_name.is_some() {
            event_count += 1;
        }
        let kind = if item.event_name.is_some() { "event" } else { "pageview" };
        let mut obj = serde_json::to_value(&item).unwrap_or_else(|_| json!({}));
        if let Some(map) = obj.as_object_mut() {
            map.insert("__type".into(), json!(kind));
        }
        events_out.push(obj);
    }
    events_out.reverse();

    let views_series: Vec<Value> = series_rows.iter().map(|(x, y, _)| json!({ "x": x, "y": y })).collect();
    let visitors_series: Vec<Value> = series_rows.iter().map(|(x, _, y)| json!({ "x": x, "y": y })).collect();
    let total_views: i64 = series_rows.iter().map(|r| r.1).sum();

    Ok(json!({
        "countries": countries,
        "urls": urls,
        "referrers": referrers,
        "events": events_out,
        "series": {
            "views": views_series,
            "visitors": visitors_series,
        },
        "totals": {
            "views": total_views,
            "visitors": seen_sessions.len(),
            "events": event_count,
            "countries": countries.len(),
        },
        "timestamp": now.timestamp_millis(),
    }))
}

async fn website_realtime(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    compute_realtime_data(&state.db, website_id, &raw).await.map(Json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_error_status_and_facet_columns() {
        assert_eq!(normalize_error_status("resolved"), Some("resolved"));
        assert_eq!(normalize_error_status("invalid"), None);
        assert_eq!(map_error_facet_column("urlPath"), Some("url_path"));
        assert_eq!(map_error_facet_column("browser"), Some("browser"));
        assert_eq!(map_error_facet_column("bad"), None);
    }
}
