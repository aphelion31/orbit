use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::{
    auth::RequireAuth,
    common::{ApiError, AppState, PageParams, PageResult},
    filters::{AnalyticsQuery, push_event_filters},
    ingest::gunzip_json,
    websites::{require_website_update, require_website_view},
};

const REPLAY_FRAGMENT_TYPE: &str = "umami:rrweb-event-fragment";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/websites/{websiteId}/recorder", get(get_recorder_config))
        .route("/api/websites/{websiteId}/replays", get(list_replays))
        .route(
            "/api/websites/{websiteId}/replays/saved",
            get(list_saved_replays).post(create_saved_replay),
        )
        .route(
            "/api/websites/{websiteId}/replays/saved/{replayId}",
            delete(delete_saved_replay),
        )
        .route("/api/websites/{websiteId}/replays/{replayId}", get(get_replay))
        .route(
            "/api/websites/{websiteId}/sessions/{sessionId}/replays",
            get(list_session_replays),
        )
        .route("/api/websites/{websiteId}/heatmaps", get(get_heatmap))
}

async fn get_recorder_config(
    State(state): State<AppState>,
    Path(website_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let row: Option<(bool, Option<Value>)> = sqlx::query_as(
        "SELECT recorder_enabled, replay_config FROM website WHERE website_id = $1 AND deleted_at IS NULL",
    )
    .bind(website_id)
    .fetch_optional(&state.db)
    .await?;

    let payload = match row {
        Some((true, cfg)) => {
            let map = cfg.as_ref().and_then(Value::as_object);
            json!({
                "enabled": true,
                "replayEnabled": map.and_then(|m| m.get("replayEnabled")).and_then(Value::as_bool).unwrap_or(false),
                "heatmapEnabled": map.and_then(|m| m.get("heatmapEnabled")).and_then(Value::as_bool).unwrap_or(false),
                "sampleRate": map.and_then(|m| m.get("sampleRate")).and_then(Value::as_f64).unwrap_or(0.15),
                "heatmapSampleRate": map.and_then(|m| m.get("heatmapSampleRate")).and_then(Value::as_f64).unwrap_or(0.15),
                "maskLevel": map.and_then(|m| m.get("maskLevel")).and_then(Value::as_str).unwrap_or("moderate"),
                "maxDuration": map.and_then(|m| m.get("maxDuration")).and_then(Value::as_i64).unwrap_or(300_000),
                "blockSelector": map.and_then(|m| m.get("blockSelector")).and_then(Value::as_str).unwrap_or(""),
            })
        }
        _ => json!({ "enabled": false }),
    };

    let mut resp = (StatusCode::OK, Json(payload)).into_response();
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=60, stale-while-revalidate=300"),
    );
    Ok(resp)
}

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReplaySummaryRow {
    id: Uuid,
    session_id: Uuid,
    visit_id: Uuid,
    chunk_count: i64,
    event_count: i64,
    started_at: Option<DateTime<Utc>>,
    ended_at: Option<DateTime<Utc>>,
    duration: i64,
    browser: Option<String>,
    os: Option<String>,
    device: Option<String>,
    country: Option<String>,
    is_saved: bool,
    #[serde(default)]
    distinct_ids: Vec<String>,
}

async fn list_replays(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<PageResult<ReplaySummaryRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let page = PageParams {
        page: Some(q.page),
        page_size: Some(q.page_size),
        search: q.search.clone(),
        ..Default::default()
    };

    let count: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT visit_id)::bigint
         FROM session_replay
         WHERE website_id = $1 AND started_at BETWEEN $2 AND $3",
    )
    .bind(website_id)
    .bind(q.start_date)
    .bind(q.end_date)
    .fetch_one(&state.db)
    .await?;

    let mut data: Vec<ReplaySummaryRow> = sqlx::query_as(
        "SELECT
            sr.visit_id AS id,
            min(sr.session_id::text)::uuid AS session_id,
            sr.visit_id,
            count(*)::bigint AS chunk_count,
            coalesce(sum(sr.event_count), 0)::bigint AS event_count,
            min(sr.started_at) AS started_at,
            max(sr.ended_at) AS ended_at,
            coalesce(floor(extract(epoch FROM (max(sr.ended_at) - min(sr.started_at))))::bigint, 0) AS duration,
            max(s.browser) AS browser,
            max(s.os) AS os,
            max(s.device) AS device,
            max(s.country::text) AS country,
            EXISTS (SELECT 1 FROM session_replay_saved srs WHERE srs.website_id = $1 AND srs.visit_id = sr.visit_id) AS is_saved,
            ARRAY(
                SELECT DISTINCT sl.distinct_id
                FROM session_link sl
                WHERE sl.website_id = $1 AND sl.session_id = min(sr.session_id::text)::uuid
            ) AS distinct_ids
         FROM session_replay sr
         LEFT JOIN session s ON s.session_id = sr.session_id
         WHERE sr.website_id = $1 AND sr.started_at BETWEEN $2 AND $3
         GROUP BY sr.visit_id
         ORDER BY min(sr.started_at) DESC
         LIMIT $4 OFFSET $5",
    )
    .bind(website_id)
    .bind(q.start_date)
    .bind(q.end_date)
    .bind(page.page_size())
    .bind(page.offset())
    .fetch_all(&state.db)
    .await?;

    for row in &mut data {
        row.duration = row.duration.max(0);
    }

    Ok(Json(PageResult::from_params(data, count, &page, None)))
}

async fn list_session_replays(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, session_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Vec<ReplaySummaryRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let rows: Vec<ReplaySummaryRow> = sqlx::query_as(
        "SELECT
            sr.visit_id AS id,
            sr.session_id,
            sr.visit_id,
            count(*)::bigint AS chunk_count,
            coalesce(sum(sr.event_count), 0)::bigint AS event_count,
            min(sr.started_at) AS started_at,
            max(sr.ended_at) AS ended_at,
            coalesce(floor(extract(epoch FROM (max(sr.ended_at) - min(sr.started_at))))::bigint, 0) AS duration,
            max(s.browser) AS browser,
            max(s.os) AS os,
            max(s.device) AS device,
            max(s.country::text) AS country,
            EXISTS (SELECT 1 FROM session_replay_saved srs WHERE srs.website_id = $1 AND srs.visit_id = sr.visit_id) AS is_saved,
            ARRAY[]::text[] AS distinct_ids
         FROM session_replay sr
         LEFT JOIN session s ON s.session_id = sr.session_id
         WHERE sr.website_id = $1 AND sr.session_id = $2
         GROUP BY sr.session_id, sr.visit_id
         ORDER BY min(sr.started_at) DESC",
    )
    .bind(website_id)
    .bind(session_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

#[derive(Debug, Default)]
struct PendingFragment {
    total: usize,
    parts: HashMap<usize, String>,
}

/// Reassemble `umami:rrweb-event-fragment` events back into full rrweb event objects.
pub fn restore_replay_event_fragments(events: Vec<Value>) -> Vec<Value> {
    let mut restored = Vec::with_capacity(events.len());
    let mut pending: HashMap<String, PendingFragment> = HashMap::new();

    for ev in events {
        let is_fragment = ev.get("type").and_then(Value::as_str) == Some(REPLAY_FRAGMENT_TYPE);
        if !is_fragment {
            restored.push(ev);
            continue;
        }
        let Some(data) = ev.get("data").and_then(Value::as_object) else {
            continue;
        };
        let Some(id) = data.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(idx_u) = data.get("index").and_then(Value::as_u64).map(|n| n as usize) else {
            continue;
        };
        let Some(total_u) = data.get("total").and_then(Value::as_u64).map(|n| n as usize) else {
            continue;
        };
        let Some(val) = data.get("value").and_then(Value::as_str) else {
            continue;
        };
        if total_u == 0 || idx_u >= total_u {
            continue;
        }

        let entry = pending.entry(id.to_string()).or_insert_with(|| PendingFragment {
            total: total_u,
            parts: HashMap::new(),
        });
        if entry.total != total_u {
            entry.total = total_u;
            entry.parts.clear();
        }
        entry.parts.insert(idx_u, val.to_string());

        if entry.parts.len() == entry.total
            && let Some(done) = pending.remove(id)
        {
            let mut combined = String::new();
            for i in 0..done.total {
                if let Some(piece) = done.parts.get(&i) {
                    combined.push_str(piece);
                }
            }
            if let Ok(parsed) = serde_json::from_str::<Value>(&combined) {
                restored.push(parsed);
            }
        }
    }

    restored
}

async fn get_replay(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, replay_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let until = raw.get("until").and_then(|v| v.parse::<i64>().ok());
    let end_chunk = raw.get("chunkIndex").and_then(|v| v.parse::<i32>().ok());
    let end_event = raw.get("eventIndex").and_then(|v| v.parse::<usize>().ok());

    let chunks: Vec<(Uuid, Uuid, i32, Vec<u8>)> = sqlx::query_as(
        "SELECT session_id, visit_id, chunk_index, events
         FROM session_replay
         WHERE website_id = $1 AND (visit_id = $2 OR replay_id = $2)
         ORDER BY chunk_index ASC, created_at ASC",
    )
    .bind(website_id)
    .bind(replay_id)
    .fetch_all(&state.db)
    .await?;

    if chunks.is_empty() {
        return Err(ApiError::not_found("Replay not found"));
    }

    let session_id = chunks[0].0;
    let visit_id = chunks[0].1;
    let mut merged = Vec::new();
    let mut is_sorted = true;
    let mut last_ts = i64::MIN;

    for (_, _, chunk_idx, bytes) in chunks {
        if end_chunk.is_some_and(|max_c| chunk_idx > max_c) {
            continue;
        }
        let Ok(Value::Array(arr)) = gunzip_json(&bytes) else {
            continue;
        };
        for (ev_idx, ev) in arr.into_iter().enumerate() {
            if end_chunk == Some(chunk_idx) && end_event.is_some_and(|max_e| ev_idx > max_e) {
                continue;
            }
            let ts = ev.get("timestamp").and_then(Value::as_i64);
            if let (Some(u), Some(t)) = (until, ts)
                && t > u
            {
                continue;
            }
            if let Some(t) = ts {
                if t < last_ts {
                    is_sorted = false;
                } else {
                    last_ts = t;
                }
            }
            merged.push(ev);
        }
    }

    if !is_sorted {
        merged.sort_by_key(|e| e.get("timestamp").and_then(Value::as_i64).unwrap_or(0));
    }
    let events = restore_replay_event_fragments(merged);

    Ok(Json(json!({
        "id": replay_id,
        "sessionId": session_id,
        "visitId": visit_id,
        "events": events,
    })))
}

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedReplayRow {
    id: Uuid,
    name: String,
    website_id: Uuid,
    visit_id: Uuid,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveReplayRequest {
    visit_id: Uuid,
    name: Option<String>,
}

async fn list_saved_replays(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<SavedReplayRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM session_replay_saved
         WHERE website_id = $1 AND ($2::text IS NULL OR name ILIKE $2)",
    )
    .bind(website_id)
    .bind(&search)
    .fetch_one(&state.db)
    .await?;

    let data: Vec<SavedReplayRow> = sqlx::query_as(
        "SELECT saved_replay_id AS id, name, website_id, visit_id, created_at, updated_at
         FROM session_replay_saved
         WHERE website_id = $1 AND ($2::text IS NULL OR name ILIKE $2)
         ORDER BY created_at DESC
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

async fn create_saved_replay(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Json(body): Json<SaveReplayRequest>,
) -> Result<Json<SavedReplayRow>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    let name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Saved Replay");
    let row: SavedReplayRow = sqlx::query_as(
        "INSERT INTO session_replay_saved (saved_replay_id, name, website_id, visit_id, created_at)
         VALUES ($1, $2, $3, $4, now())
         RETURNING saved_replay_id AS id, name, website_id, visit_id, created_at, updated_at",
    )
    .bind(Uuid::new_v4())
    .bind(name)
    .bind(website_id)
    .bind(body.visit_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(row))
}

async fn delete_saved_replay(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, replay_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    require_website_update(&state.db, &auth, website_id).await?;
    sqlx::query("DELETE FROM session_replay_saved WHERE website_id = $1 AND (saved_replay_id = $2 OR visit_id = $2)")
        .bind(website_id)
        .bind(replay_id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

// --- Heatmaps ---

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct HeatmapPointRow {
    x: i32,
    y: i32,
    page_x: i32,
    page_y: i32,
    page_w: i32,
    page_h: i32,
    viewport_w: i32,
    viewport_h: i32,
    count: i64,
}

async fn get_heatmap(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let mode = if raw.get("mode").map(String::as_str) == Some("scroll") {
        "scroll"
    } else {
        "click"
    };
    let url_path = raw.get("urlPath").map(String::as_str).filter(|s| !s.is_empty());

    let mut pages_qb = QueryBuilder::<Postgres>::new(
        "SELECT url_path, count(*)::bigint, count(DISTINCT session_id)::bigint
         FROM heatmap_event
         WHERE website_id = ",
    );
    pages_qb.push_bind(website_id);
    pages_qb.push(" AND created_at BETWEEN ");
    pages_qb.push_bind(q.start_date);
    pages_qb.push(" AND ");
    pages_qb.push_bind(q.end_date);
    pages_qb.push(" GROUP BY 1 ORDER BY 2 DESC LIMIT 100");
    let page_rows: Vec<(String, i64, i64)> = pages_qb.build_query_as().fetch_all(&state.db).await?;
    let pages: Vec<Value> = page_rows
        .iter()
        .map(|(url_path, count, sessions)| json!({ "urlPath": url_path, "count": count, "sessions": sessions }))
        .collect();

    let mut points_qb = QueryBuilder::<Postgres>::new(
        "SELECT
            coalesce(h.x, 0) AS x,
            coalesce(h.y, 0) AS y,
            coalesce(h.page_x, 0) AS page_x,
            coalesce(h.page_y, 0) AS page_y,
            coalesce(h.page_w, 0) AS page_w,
            coalesce(h.page_h, 0) AS page_h,
            coalesce(h.viewport_w, 0) AS viewport_w,
            coalesce(h.viewport_h, 0) AS viewport_h,
            count(*)::bigint AS count
         FROM heatmap_event h",
    );
    if q.needs_session_join() {
        points_qb.push(" INNER JOIN session ON session.session_id = h.session_id");
    }
    points_qb.push(" WHERE h.website_id = ");
    points_qb.push_bind(website_id);
    points_qb.push(" AND h.event_type = 1 AND h.created_at BETWEEN ");
    points_qb.push_bind(q.start_date);
    points_qb.push(" AND ");
    points_qb.push_bind(q.end_date);
    if let Some(p) = url_path {
        points_qb.push(" AND h.url_path = ");
        points_qb.push_bind(p);
    }
    let _ = push_event_filters;
    points_qb.push(" GROUP BY 1, 2, 3, 4, 5, 6, 7, 8 ORDER BY 9 DESC LIMIT 5000");

    let points: Vec<HeatmapPointRow> = if mode == "click" {
        points_qb.build_query_as().fetch_all(&state.db).await?
    } else {
        Vec::new()
    };

    let mut scroll_qb = QueryBuilder::<Postgres>::new(
        "SELECT
            ((coalesce(scroll_pct, 0) / 10) * 10)::int AS depth,
            count(DISTINCT session_id)::bigint AS sessions,
            coalesce(avg(page_w)::int, 0) AS page_w,
            coalesce(avg(page_h)::int, 0) AS page_h,
            coalesce(avg(viewport_w)::int, 0) AS viewport_w,
            coalesce(avg(viewport_h)::int, 0) AS viewport_h
         FROM heatmap_event
         WHERE website_id = ",
    );
    scroll_qb.push_bind(website_id);
    scroll_qb.push(" AND event_type = 2 AND created_at BETWEEN ");
    scroll_qb.push_bind(q.start_date);
    scroll_qb.push(" AND ");
    scroll_qb.push_bind(q.end_date);
    if let Some(p) = url_path {
        scroll_qb.push(" AND url_path = ");
        scroll_qb.push_bind(p);
    }
    scroll_qb.push(" GROUP BY 1 ORDER BY 1 ASC");
    let scroll_rows: Vec<(i32, i64, i32, i32, i32, i32)> = scroll_qb.build_query_as().fetch_all(&state.db).await?;

    let buckets: Vec<Value> = scroll_rows
        .iter()
        .map(|(depth, sessions, pw, ph, vw, vh)| {
            json!({
                "depth": depth,
                "sessions": sessions,
                "pageW": pw,
                "pageH": ph,
                "viewportW": vw,
                "viewportH": vh,
            })
        })
        .collect();

    let total_sessions: i64 = scroll_rows.iter().map(|r| r.1).max().unwrap_or(0);

    Ok(Json(json!({
        "mode": mode,
        "pages": pages,
        "points": points,
        "snapshot": Value::Null,
        "scroll": {
            "buckets": buckets,
            "totalSessions": total_sessions,
            "pageW": scroll_rows.first().map(|r| r.2),
            "pageH": scroll_rows.first().map(|r| r.3),
            "viewportW": scroll_rows.first().map(|r| r.4),
            "viewportH": scroll_rows.first().map(|r| r.5),
        }
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reassembles_fragmented_rrweb_events() {
        let events = vec![
            json!({ "type": 4, "timestamp": 100 }),
            json!({
                "type": REPLAY_FRAGMENT_TYPE,
                "data": { "id": "frag1", "index": 0, "total": 2, "value": "{\"type\":2," }
            }),
            json!({
                "type": REPLAY_FRAGMENT_TYPE,
                "data": { "id": "frag1", "index": 1, "total": 2, "value": "\"timestamp\":200}" }
            }),
        ];
        let out = restore_replay_event_fragments(events);
        assert_eq!(out.len(), 2);
        assert_eq!(out[1], json!({ "type": 2, "timestamp": 200 }));
    }
}
