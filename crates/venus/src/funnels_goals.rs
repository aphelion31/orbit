use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::{
    auth::{RequireAuth, require_user},
    common::{ApiError, AppState, PageParams, PageResult},
    filters::{AnalyticsQuery, date_trunc_sql, map_column, push_event_filters},
    websites::{require_website_update, require_website_view},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/websites/{websiteId}/funnels",
            get(list_funnels).post(create_funnel),
        )
        .route("/api/websites/{websiteId}/funnels/stats", get(list_funnel_stats))
        .route(
            "/api/websites/{websiteId}/funnels/{funnelId}",
            get(get_funnel).post(update_funnel).delete(delete_funnel),
        )
        .route("/api/websites/{websiteId}/funnels/{funnelId}/stats", get(funnel_stats))
        .route("/api/websites/{websiteId}/funnels/{funnelId}/chart", get(funnel_chart))
        .route("/api/websites/{websiteId}/funnels/{funnelId}/times", get(funnel_times))
        .route(
            "/api/websites/{websiteId}/funnels/{funnelId}/breakdown",
            get(funnel_breakdown),
        )
        .route("/api/websites/{websiteId}/goals", get(list_goals).post(create_goal))
        .route("/api/websites/{websiteId}/goals/stats", get(list_goal_stats))
        .route(
            "/api/websites/{websiteId}/goals/{goalId}",
            get(get_goal).post(update_goal).delete(delete_goal),
        )
        .route("/api/websites/{websiteId}/goals/{goalId}/stats", get(goal_stats))
        .route("/api/websites/{websiteId}/goals/{goalId}/summary", get(goal_summary))
        .route("/api/websites/{websiteId}/goals/{goalId}/chart", get(goal_chart))
        .route(
            "/api/websites/{websiteId}/goals/{goalId}/breakdown",
            get(goal_breakdown),
        )
}

#[derive(Debug, Clone, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReportRow {
    id: Uuid,
    user_id: Uuid,
    website_id: Uuid,
    #[serde(rename = "type")]
    kind: String,
    name: String,
    description: String,
    parameters: Value,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct DefinitionRequest {
    name: String,
    #[serde(default)]
    description: String,
    parameters: Value,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct FunnelStep {
    #[serde(rename = "type")]
    kind: String,
    value: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FunnelParams {
    #[serde(default = "default_window")]
    window: i64,
    steps: Vec<FunnelStep>,
    #[serde(default)]
    strict: bool,
}

fn default_window() -> i64 {
    60
}

#[derive(Debug, Clone, Deserialize)]
struct GoalParams {
    #[serde(rename = "type")]
    kind: String,
    value: String,
}

/// Convert Umami wildcard `*` pattern into SQL `LIKE` pattern, escaping `%` and `_`.
pub fn wildcard_to_like(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    for ch in pattern.chars() {
        match ch {
            '*' => out.push('%'),
            '%' => out.push_str("\\%"),
            '_' => out.push_str("\\_"),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out
}

async fn list_reports_by_type(
    db: &PgPool,
    website_id: Uuid,
    kind: &str,
    params: &PageParams,
) -> Result<PageResult<ReportRow>, ApiError> {
    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM report
         WHERE website_id = $1 AND type = $2
           AND ($3::text IS NULL OR name ILIKE $3 OR description ILIKE $3)",
    )
    .bind(website_id)
    .bind(kind)
    .bind(&search)
    .fetch_one(db)
    .await?;

    let data: Vec<ReportRow> = sqlx::query_as(
        "SELECT report_id AS id, user_id, website_id, type AS kind, name, description, parameters, created_at, updated_at
         FROM report
         WHERE website_id = $1 AND type = $2
           AND ($3::text IS NULL OR name ILIKE $3 OR description ILIKE $3)
         ORDER BY created_at DESC
         LIMIT $4 OFFSET $5",
    )
    .bind(website_id)
    .bind(kind)
    .bind(&search)
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(db)
    .await?;

    Ok(PageResult::from_params(data, count, params, None))
}

async fn fetch_report(db: &PgPool, website_id: Uuid, id: Uuid, kind: &str) -> Result<ReportRow, ApiError> {
    sqlx::query_as(
        "SELECT report_id AS id, user_id, website_id, type AS kind, name, description, parameters, created_at, updated_at
         FROM report WHERE report_id = $1 AND website_id = $2 AND type = $3",
    )
    .bind(id)
    .bind(website_id)
    .bind(kind)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| ApiError::not_found(format!("{kind} not found")))
}

async fn create_report(
    db: &PgPool,
    website_id: Uuid,
    user_id: Uuid,
    kind: &str,
    body: DefinitionRequest,
) -> Result<ReportRow, ApiError> {
    let row: ReportRow = sqlx::query_as(
        "INSERT INTO report (report_id, user_id, website_id, type, name, description, parameters, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())
         RETURNING report_id AS id, user_id, website_id, type AS kind, name, description, parameters, created_at, updated_at",
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(website_id)
    .bind(kind)
    .bind(body.name.trim())
    .bind(body.description.trim())
    .bind(body.parameters)
    .fetch_one(db)
    .await?;
    Ok(row)
}

async fn update_report(
    db: &PgPool,
    website_id: Uuid,
    id: Uuid,
    kind: &str,
    body: DefinitionRequest,
) -> Result<ReportRow, ApiError> {
    let row: ReportRow = sqlx::query_as(
        "UPDATE report
         SET name = $4, description = $5, parameters = $6, updated_at = now()
         WHERE report_id = $1 AND website_id = $2 AND type = $3
         RETURNING report_id AS id, user_id, website_id, type AS kind, name, description, parameters, created_at, updated_at",
    )
    .bind(id)
    .bind(website_id)
    .bind(kind)
    .bind(body.name.trim())
    .bind(body.description.trim())
    .bind(body.parameters)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| ApiError::not_found(format!("{kind} not found")))?;
    Ok(row)
}

async fn delete_report(db: &PgPool, website_id: Uuid, id: Uuid, kind: &str) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM report WHERE report_id = $1 AND website_id = $2 AND type = $3")
        .bind(id)
        .bind(website_id)
        .bind(kind)
        .execute(db)
        .await?;
    Ok(())
}

// --- Funnel handlers & progression engine ---

async fn list_funnels(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<ReportRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    list_reports_by_type(&state.db, website_id, "funnel", &params)
        .await
        .map(Json)
}

async fn create_funnel(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Json(body): Json<DefinitionRequest>,
) -> Result<Json<ReportRow>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    let user = require_user(&auth)?;
    create_report(&state.db, website_id, user.id, "funnel", body)
        .await
        .map(Json)
}

async fn get_funnel(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, funnel_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ReportRow>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    fetch_report(&state.db, website_id, funnel_id, "funnel").await.map(Json)
}

async fn update_funnel(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, funnel_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<DefinitionRequest>,
) -> Result<Json<ReportRow>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    update_report(&state.db, website_id, funnel_id, "funnel", body)
        .await
        .map(Json)
}

async fn delete_funnel(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, funnel_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    delete_report(&state.db, website_id, funnel_id, "funnel").await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Clone)]
struct SessionStepMatch {
    breakdown: Option<String>,
    step_times: Vec<Option<DateTime<Utc>>>,
}

#[derive(Debug, FromRow)]
struct FunnelEventRow {
    session_id: Uuid,
    created_at: DateTime<Utc>,
    event_type: i32,
    url_path: String,
    event_name: Option<String>,
    bd: String,
}

type SessionEventItem = (DateTime<Utc>, i32, String, Option<String>);
type SessionEventBucket = (Option<String>, Vec<SessionEventItem>);

fn step_matches(step: &FunnelStep, event_type: i32, url_path: &str, event_name: Option<&str>) -> bool {
    let target = if step.kind == "path" {
        if event_type != 1 {
            return false;
        }
        url_path
    } else {
        if event_type != 2 {
            return false;
        }
        event_name.unwrap_or("")
    };
    wildcard_matches(&step.value, target)
}

fn wildcard_matches(pattern: &str, text: &str) -> bool {
    if !pattern.contains('*') {
        return pattern == text;
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    let mut rest = text;
    if !parts[0].is_empty() {
        let Some(after) = rest.strip_prefix(parts[0]) else {
            return false;
        };
        rest = after;
    }
    for middle in &parts[1..parts.len() - 1] {
        if middle.is_empty() {
            continue;
        }
        let Some(idx) = rest.find(middle) else {
            return false;
        };
        rest = &rest[idx + middle.len()..];
    }
    let last = parts[parts.len() - 1];
    last.is_empty() || rest.ends_with(last)
}

async fn evaluate_funnel(
    db: &PgPool,
    website_id: Uuid,
    params: &FunnelParams,
    q: &AnalyticsQuery,
    breakdown_field: Option<&str>,
) -> Result<Vec<SessionStepMatch>, ApiError> {
    if params.steps.is_empty() {
        return Ok(Vec::new());
    }

    let (bd_expr, bd_needs_session) = if let Some(field) = breakdown_field {
        let (tbl, col) =
            map_column(field).ok_or_else(|| ApiError::bad_request(format!("Invalid breakdown field '{field}'")))?;
        (format!("coalesce({tbl}.{col}::text, '')"), tbl == "session")
    } else {
        ("''::text".to_string(), false)
    };

    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT
            website_event.session_id,
            website_event.created_at,
            website_event.event_type,
            website_event.url_path,
            website_event.event_name,
            {bd_expr} AS bd
         FROM website_event"
    ));
    if bd_needs_session || q.needs_session_join() {
        qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    qb.push(" WHERE website_event.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    qb.push(" AND website_event.event_type IN (1, 2)");
    push_event_filters(&mut qb, q);
    qb.push(" ORDER BY website_event.session_id, website_event.created_at ASC");

    let rows: Vec<FunnelEventRow> = qb.build_query_as().fetch_all(db).await?;

    let window = chrono::Duration::minutes(params.window.max(1));
    let mut by_session: HashMap<Uuid, SessionEventBucket> = HashMap::new();
    for row in rows {
        let entry = by_session
            .entry(row.session_id)
            .or_insert_with(|| (if row.bd.is_empty() { None } else { Some(row.bd) }, Vec::new()));
        entry
            .1
            .push((row.created_at, row.event_type, row.url_path, row.event_name));
    }

    let step_count = params.steps.len();
    let mut out = Vec::new();

    for (_, (bd, events)) in by_session {
        let Some((first_idx, first_ts)) = events
            .iter()
            .enumerate()
            .find(|(_, (ts, et, path, name))| {
                let _ = ts;
                step_matches(&params.steps[0], *et, path, name.as_deref())
            })
            .map(|(i, (ts, _, _, _))| (i, *ts))
        else {
            continue;
        };

        let mut times = vec![None; step_count];
        times[0] = Some(first_ts);
        let mut cursor = first_idx + 1;
        let mut prev_ts = first_ts;

        for (step_idx, step) in params.steps.iter().enumerate().skip(1) {
            if params.strict {
                let Some((ts, et, path, name)) = events.get(cursor) else {
                    break;
                };
                if *ts - prev_ts > window || !step_matches(step, *et, path, name.as_deref()) {
                    break;
                }
                times[step_idx] = Some(*ts);
                prev_ts = *ts;
                cursor += 1;
            } else {
                let Some((rel_idx, ts)) = events[cursor..]
                    .iter()
                    .enumerate()
                    .find(|(_, (ts, et, path, name))| {
                        *ts - prev_ts <= window && step_matches(step, *et, path, name.as_deref())
                    })
                    .map(|(i, (ts, _, _, _))| (i, *ts))
                else {
                    break;
                };
                times[step_idx] = Some(ts);
                prev_ts = ts;
                cursor += rel_idx + 1;
            }
        }

        out.push(SessionStepMatch {
            breakdown: bd,
            step_times: times,
        });
    }

    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
struct FunnelStepStat {
    #[serde(rename = "type")]
    kind: String,
    value: String,
    visitors: i64,
    previous: i64,
    dropped: i64,
    dropoff: f64,
    remaining: f64,
}

fn summarize_funnel_steps(steps: &[FunnelStep], matches: &[SessionStepMatch]) -> Vec<FunnelStepStat> {
    let total_entered = matches
        .iter()
        .filter(|m| m.step_times.first().is_some_and(Option::is_some))
        .count() as i64;
    let mut prev = 0_i64;
    let mut out = Vec::with_capacity(steps.len());

    for (idx, step) in steps.iter().enumerate() {
        let visitors = matches
            .iter()
            .filter(|m| m.step_times.get(idx).and_then(|t| *t).is_some())
            .count() as i64;
        let previous = if idx == 0 { 0 } else { prev };
        let dropped = if idx == 0 { 0 } else { (previous - visitors).max(0) };
        let dropoff = if previous > 0 {
            1.0 - (visitors as f64 / previous as f64)
        } else {
            0.0
        };
        let remaining = if total_entered > 0 {
            visitors as f64 / total_entered as f64
        } else {
            0.0
        };
        out.push(FunnelStepStat {
            kind: step.kind.clone(),
            value: step.value.clone(),
            visitors,
            previous,
            dropped,
            dropoff,
            remaining,
        });
        prev = visitors;
    }

    out
}

async fn list_funnel_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let list = list_reports_by_type(&state.db, website_id, "funnel", &PageParams::default()).await?;
    let mut out = Vec::with_capacity(list.data.len());
    for report in list.data {
        let Ok(fp) = serde_json::from_value::<FunnelParams>(report.parameters.clone()) else {
            continue;
        };
        let matches = evaluate_funnel(&state.db, website_id, &fp, &q, None).await?;
        let stats = summarize_funnel_steps(&fp.steps, &matches);
        out.push(json!({
            "id": report.id,
            "name": report.name,
            "description": report.description,
            "parameters": report.parameters,
            "stats": stats,
        }));
    }
    Ok(Json(out))
}

async fn funnel_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, funnel_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<FunnelStepStat>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let report = fetch_report(&state.db, website_id, funnel_id, "funnel").await?;
    let fp: FunnelParams = serde_json::from_value(report.parameters)
        .map_err(|err| ApiError::bad_request(format!("Invalid funnel parameters: {err}")))?;
    let matches = evaluate_funnel(&state.db, website_id, &fp, &q, None).await?;
    Ok(Json(summarize_funnel_steps(&fp.steps, &matches)))
}

async fn funnel_chart(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, funnel_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let report = fetch_report(&state.db, website_id, funnel_id, "funnel").await?;
    let fp: FunnelParams = serde_json::from_value(report.parameters)
        .map_err(|err| ApiError::bad_request(format!("Invalid funnel parameters: {err}")))?;
    let matches = evaluate_funnel(&state.db, website_id, &fp, &q, None).await?;

    let mut buckets: HashMap<String, (i64, i64)> = HashMap::new();
    for m in matches {
        let Some(first) = m.step_times.first().and_then(|t| *t) else {
            continue;
        };
        let converted = m.step_times.last().and_then(|t| *t).is_some();
        let key = match q.unit {
            "minute" => first.format("%Y-%m-%dT%H:%M:00Z").to_string(),
            "hour" => first.format("%Y-%m-%dT%H:00:00Z").to_string(),
            "month" => first.format("%Y-%m-01T00:00:00Z").to_string(),
            "year" => first.format("%Y-01-01T00:00:00Z").to_string(),
            _ => first.format("%Y-%m-%dT00:00:00Z").to_string(),
        };
        let entry = buckets.entry(key).or_insert((0, 0));
        entry.0 += 1;
        if converted {
            entry.1 += 1;
        }
    }
    let mut keys: Vec<String> = buckets.keys().cloned().collect();
    keys.sort();
    Ok(Json(
        keys.into_iter()
            .map(|t| {
                let (entered, converted) = buckets[&t];
                json!({ "t": t, "entered": entered, "converted": converted })
            })
            .collect(),
    ))
}

fn median_f64(mut vals: Vec<f64>) -> Option<f64> {
    if vals.is_empty() {
        return None;
    }
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = vals.len() / 2;
    if vals.len().is_multiple_of(2) {
        Some((vals[mid - 1] + vals[mid]) / 2.0)
    } else {
        Some(vals[mid])
    }
}

async fn funnel_times(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, funnel_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let report = fetch_report(&state.db, website_id, funnel_id, "funnel").await?;
    let fp: FunnelParams = serde_json::from_value(report.parameters)
        .map_err(|err| ApiError::bad_request(format!("Invalid funnel parameters: {err}")))?;
    let matches = evaluate_funnel(&state.db, website_id, &fp, &q, None).await?;

    let mut per_step: Vec<Vec<f64>> = vec![Vec::new(); fp.steps.len()];
    let mut totals = Vec::new();
    for m in matches {
        if let (Some(first), Some(last)) = (
            m.step_times.first().and_then(|t| *t),
            m.step_times.last().and_then(|t| *t),
        ) {
            totals.push((last - first).num_seconds() as f64);
        }
        for (i, slot) in per_step.iter_mut().enumerate().skip(1) {
            if let (Some(a), Some(b)) = (m.step_times[i - 1], m.step_times[i]) {
                slot.push((b - a).num_seconds() as f64);
            }
        }
    }
    let steps: Vec<Option<f64>> = per_step.into_iter().map(median_f64).collect();
    Ok(Json(json!({
        "total": median_f64(totals),
        "steps": steps,
    })))
}

async fn funnel_breakdown(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, funnel_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let field = raw.get("field").map(String::as_str).unwrap_or("country");
    let report = fetch_report(&state.db, website_id, funnel_id, "funnel").await?;
    let fp: FunnelParams = serde_json::from_value(report.parameters)
        .map_err(|err| ApiError::bad_request(format!("Invalid funnel parameters: {err}")))?;
    let matches = evaluate_funnel(&state.db, website_id, &fp, &q, Some(field)).await?;

    let step_len = fp.steps.len();
    let mut grouped: HashMap<String, Vec<i64>> = HashMap::new();
    for m in matches {
        let name = m.breakdown.unwrap_or_else(|| "Unknown".to_string());
        let counts = grouped.entry(name).or_insert_with(|| vec![0; step_len]);
        for (i, t) in m.step_times.iter().enumerate() {
            if t.is_some() {
                counts[i] += 1;
            }
        }
    }

    let mut entries: Vec<(String, Vec<i64>)> = grouped.into_iter().collect();
    entries.sort_by(|a, b| {
        b.1.first()
            .unwrap_or(&0)
            .cmp(a.1.first().unwrap_or(&0))
            .then_with(|| a.0.cmp(&b.0))
    });
    entries.truncate(10);

    Ok(Json(
        entries
            .into_iter()
            .map(|(name, visitors)| json!({ "name": name, "visitors": visitors }))
            .collect(),
    ))
}

// --- Goals ---

async fn list_goals(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<ReportRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    list_reports_by_type(&state.db, website_id, "goal", &params)
        .await
        .map(Json)
}

async fn create_goal(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Json(body): Json<DefinitionRequest>,
) -> Result<Json<ReportRow>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    let user = require_user(&auth)?;
    create_report(&state.db, website_id, user.id, "goal", body)
        .await
        .map(Json)
}

async fn get_goal(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, goal_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ReportRow>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    fetch_report(&state.db, website_id, goal_id, "goal").await.map(Json)
}

async fn update_goal(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, goal_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<DefinitionRequest>,
) -> Result<Json<ReportRow>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    update_report(&state.db, website_id, goal_id, "goal", body)
        .await
        .map(Json)
}

async fn delete_goal(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, goal_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    delete_report(&state.db, website_id, goal_id, "goal").await?;
    Ok(Json(json!({ "ok": true })))
}

fn push_goal_match<'a>(qb: &mut QueryBuilder<'a, Postgres>, gp: &'a GoalParams) {
    let like_pat = wildcard_to_like(&gp.value);
    if gp.kind == "path" {
        qb.push(" AND website_event.event_type = 1 AND website_event.url_path LIKE ");
        qb.push_bind(like_pat);
    } else {
        qb.push(" AND website_event.event_type = 2 AND website_event.event_name LIKE ");
        qb.push_bind(like_pat);
    }
}

async fn compute_goal_stats(
    db: &PgPool,
    website_id: Uuid,
    gp: &GoalParams,
    q: &AnalyticsQuery,
) -> Result<(i64, i64), ApiError> {
    let mut num_qb =
        QueryBuilder::<Postgres>::new("SELECT count(DISTINCT website_event.session_id)::bigint FROM website_event");
    if q.needs_session_join() {
        num_qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    num_qb.push(" WHERE website_event.website_id = ");
    num_qb.push_bind(website_id);
    num_qb.push(" AND website_event.created_at BETWEEN ");
    num_qb.push_bind(q.start_date);
    num_qb.push(" AND ");
    num_qb.push_bind(q.end_date);
    push_event_filters(&mut num_qb, q);
    push_goal_match(&mut num_qb, gp);
    let num: i64 = num_qb.build_query_scalar().fetch_one(db).await?;

    let mut tot_qb =
        QueryBuilder::<Postgres>::new("SELECT count(DISTINCT website_event.session_id)::bigint FROM website_event");
    if q.needs_session_join() {
        tot_qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    tot_qb.push(" WHERE website_event.website_id = ");
    tot_qb.push_bind(website_id);
    tot_qb.push(" AND website_event.created_at BETWEEN ");
    tot_qb.push_bind(q.start_date);
    tot_qb.push(" AND ");
    tot_qb.push_bind(q.end_date);
    tot_qb.push(" AND website_event.event_type != 5");
    push_event_filters(&mut tot_qb, q);
    let total: i64 = tot_qb.build_query_scalar().fetch_one(db).await?;

    Ok((num, total))
}

async fn list_goal_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let list = list_reports_by_type(&state.db, website_id, "goal", &PageParams::default()).await?;
    let mut out = Vec::with_capacity(list.data.len());
    for report in list.data {
        let Ok(gp) = serde_json::from_value::<GoalParams>(report.parameters.clone()) else {
            continue;
        };
        let (num, total) = compute_goal_stats(&state.db, website_id, &gp, &q).await?;
        out.push(json!({
            "id": report.id,
            "name": report.name,
            "description": report.description,
            "parameters": report.parameters,
            "num": num,
            "total": total,
        }));
    }
    Ok(Json(out))
}

async fn goal_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, goal_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let report = fetch_report(&state.db, website_id, goal_id, "goal").await?;
    let gp: GoalParams = serde_json::from_value(report.parameters)
        .map_err(|err| ApiError::bad_request(format!("Invalid goal parameters: {err}")))?;
    let (num, total) = compute_goal_stats(&state.db, website_id, &gp, &q).await?;
    Ok(Json(json!({ "num": num, "total": total })))
}

async fn goal_summary(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, goal_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let report = fetch_report(&state.db, website_id, goal_id, "goal").await?;
    let gp: GoalParams = serde_json::from_value(report.parameters)
        .map_err(|err| ApiError::bad_request(format!("Invalid goal parameters: {err}")))?;

    let mut qb = QueryBuilder::<Postgres>::new(
        "WITH first_seen AS (
            SELECT session_id, min(created_at) AS first_at
            FROM website_event
            WHERE website_id = ",
    );
    qb.push_bind(website_id);
    qb.push(" AND created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    qb.push(" GROUP BY session_id), converted AS (SELECT website_event.session_id, min(website_event.created_at) AS conv_at FROM website_event");
    if q.needs_session_join() {
        qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    qb.push(" WHERE website_event.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    push_event_filters(&mut qb, &q);
    push_goal_match(&mut qb, &gp);
    qb.push(
        " GROUP BY 1)
         SELECT count(*)::bigint, percentile_cont(0.5) WITHIN GROUP (ORDER BY extract(epoch FROM (c.conv_at - f.first_at)))::double precision
         FROM converted c INNER JOIN first_seen f ON f.session_id = c.session_id",
    );

    let (completions, median): (i64, Option<f64>) = qb.build_query_as().fetch_one(&state.db).await?;
    Ok(Json(json!({ "completions": completions, "median": median })))
}

async fn goal_chart(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, goal_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let report = fetch_report(&state.db, website_id, goal_id, "goal").await?;
    let gp: GoalParams = serde_json::from_value(report.parameters)
        .map_err(|err| ApiError::bad_request(format!("Invalid goal parameters: {err}")))?;
    let bucket = date_trunc_sql("starts.first_at", q.unit, &q.timezone);

    let mut qb = QueryBuilder::<Postgres>::new(
        "WITH starts AS (
            SELECT website_event.session_id, min(website_event.created_at) AS first_at
            FROM website_event",
    );
    if q.needs_session_join() {
        qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    qb.push(" WHERE website_event.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    qb.push(" AND website_event.event_type != 5");
    push_event_filters(&mut qb, &q);
    qb.push(" GROUP BY 1), goal_sessions AS (SELECT DISTINCT website_event.session_id FROM website_event WHERE website_event.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    push_goal_match(&mut qb, &gp);
    qb.push(format!(
        ") SELECT {bucket} AS t, count(*)::bigint AS entered, count(g.session_id)::bigint AS converted
           FROM starts LEFT JOIN goal_sessions g ON g.session_id = starts.session_id
           GROUP BY 1 ORDER BY 1"
    ));

    let rows: Vec<(String, i64, i64)> = qb.build_query_as().fetch_all(&state.db).await?;
    Ok(Json(
        rows.into_iter()
            .map(|(t, entered, converted)| json!({ "t": t, "entered": entered, "converted": converted }))
            .collect(),
    ))
}

async fn goal_breakdown(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, goal_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let field = raw.get("field").map(String::as_str).unwrap_or("country");
    let (tbl, col) =
        map_column(field).ok_or_else(|| ApiError::bad_request(format!("Invalid breakdown field '{field}'")))?;
    let report = fetch_report(&state.db, website_id, goal_id, "goal").await?;
    let gp: GoalParams = serde_json::from_value(report.parameters)
        .map_err(|err| ApiError::bad_request(format!("Invalid goal parameters: {err}")))?;
    let col_expr = format!("coalesce({tbl}.{col}::text, '')");

    let mut qb = QueryBuilder::<Postgres>::new(
        "WITH goal_sessions AS (SELECT DISTINCT website_event.session_id FROM website_event WHERE website_event.website_id = ",
    );
    qb.push_bind(website_id);
    qb.push(" AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    push_goal_match(&mut qb, &gp);
    qb.push(format!(") SELECT {col_expr} AS name, count(DISTINCT website_event.session_id)::bigint AS visitors, count(DISTINCT g.session_id)::bigint AS converted FROM website_event"));
    if tbl == "session" || q.needs_session_join() {
        qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    qb.push(" LEFT JOIN goal_sessions g ON g.session_id = website_event.session_id WHERE website_event.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    qb.push(" AND website_event.event_type != 5");
    push_event_filters(&mut qb, &q);
    qb.push(format!(" AND {col_expr} != '' GROUP BY 1 ORDER BY 2 DESC LIMIT 10"));

    let rows: Vec<(String, i64, i64)> = qb.build_query_as().fetch_all(&state.db).await?;
    Ok(Json(
        rows.into_iter()
            .map(|(name, visitors, converted)| json!({ "name": name, "visitors": visitors, "converted": converted }))
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_wildcards_and_evaluates_funnel_dropoff() {
        assert_eq!(wildcard_to_like("/blog/*_post%"), "/blog/%\\_post\\%");
        assert!(wildcard_matches("/docs/*", "/docs/getting-started"));
        assert!(!wildcard_matches("/docs/*", "/blog/hello"));

        let steps = vec![
            FunnelStep {
                kind: "path".into(),
                value: "/".into(),
            },
            FunnelStep {
                kind: "event".into(),
                value: "signup".into(),
            },
        ];
        let now = Utc::now();
        let matches = vec![
            SessionStepMatch {
                breakdown: None,
                step_times: vec![Some(now), Some(now + chrono::Duration::seconds(10))],
            },
            SessionStepMatch {
                breakdown: None,
                step_times: vec![Some(now), None],
            },
        ];
        let stats = summarize_funnel_steps(&steps, &matches);
        assert_eq!(stats[0].visitors, 2);
        assert_eq!(stats[1].visitors, 1);
        assert_eq!(stats[1].dropped, 1);
        assert!((stats[1].dropoff - 0.5).abs() < 1e-9);
        assert!((stats[1].remaining - 0.5).abs() < 1e-9);
    }
}
