use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::{
    auth::RequireAuth,
    common::{ApiError, AppState, PageParams, PageResult},
    filters::{AnalyticsQuery, date_trunc_sql, push_event_filters},
    websites::require_website_view,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/websites/{websiteId}/sessions", get(list_sessions))
        .route("/api/websites/{websiteId}/sessions/stats", get(session_stats))
        .route("/api/websites/{websiteId}/sessions/weekly", get(session_weekly))
        .route("/api/websites/{websiteId}/sessions/{sessionId}", get(get_session))
        .route(
            "/api/websites/{websiteId}/sessions/{sessionId}/activity",
            get(get_session_activity),
        )
        .route(
            "/api/websites/{websiteId}/sessions/{sessionId}/properties",
            get(get_session_properties),
        )
        .route(
            "/api/websites/{websiteId}/session-data/properties",
            get(session_data_properties),
        )
        .route(
            "/api/websites/{websiteId}/session-data/values",
            get(session_data_values),
        )
        .route("/api/websites/{websiteId}/session-data/stats", get(session_data_stats))
        .route(
            "/api/websites/{websiteId}/session-data/property-series",
            get(session_data_property_series),
        )
        .route(
            "/api/websites/{websiteId}/session-data/numeric-series",
            get(session_data_numeric_series),
        )
        .route(
            "/api/websites/{websiteId}/session-data/numeric-stats",
            get(session_data_numeric_stats),
        )
        .route(
            "/api/websites/{websiteId}/session-data/date-series",
            get(session_data_date_series),
        )
        .route(
            "/api/websites/{websiteId}/session-data/array-series",
            get(session_data_array_series),
        )
        .route("/api/websites/{websiteId}/session-data-pivot", get(session_data_pivot))
        .route("/api/websites/{websiteId}/events", get(list_events))
        .route("/api/websites/{websiteId}/events/series", get(events_series))
        .route("/api/websites/{websiteId}/events/stats", get(events_stats))
        .route("/api/websites/{websiteId}/event-data", get(list_event_data))
        .route("/api/websites/{websiteId}/event-data/events", get(event_data_events))
        .route("/api/websites/{websiteId}/event-data/fields", get(event_data_fields))
        .route(
            "/api/websites/{websiteId}/event-data/properties",
            get(event_data_properties),
        )
        .route("/api/websites/{websiteId}/event-data/values", get(event_data_values))
        .route("/api/websites/{websiteId}/event-data/stats", get(event_data_stats))
        .route(
            "/api/websites/{websiteId}/event-data/{eventId}",
            get(get_event_data_by_event),
        )
        .route("/api/websites/{websiteId}/event-data-pivot", get(event_data_pivot))
        .route(
            "/api/websites/{websiteId}/event-data-pivot/property-series",
            get(event_data_property_series),
        )
        .route(
            "/api/websites/{websiteId}/event-data-pivot/numeric-series",
            get(event_data_numeric_series),
        )
        .route(
            "/api/websites/{websiteId}/event-data-pivot/numeric-stats",
            get(event_data_numeric_stats),
        )
        .route(
            "/api/websites/{websiteId}/event-data-pivot/date-series",
            get(event_data_date_series),
        )
        .route(
            "/api/websites/{websiteId}/event-data-pivot/array-series",
            get(event_data_array_series),
        )
}

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionListRow {
    id: Uuid,
    website_id: Uuid,
    browser: Option<String>,
    os: Option<String>,
    device: Option<String>,
    screen: Option<String>,
    language: Option<String>,
    country: Option<String>,
    region: Option<String>,
    city: Option<String>,
    created_at: Option<DateTime<Utc>>,
    distinct_id: Option<String>,
    views: i64,
    visits: i64,
    first_at: Option<DateTime<Utc>>,
    last_at: Option<DateTime<Utc>>,
}

async fn list_sessions(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<PageResult<SessionListRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let page = PageParams {
        page: Some(q.page),
        page_size: Some(q.page_size),
        search: q.search.clone(),
        ..Default::default()
    };

    let mut count_qb = QueryBuilder::<Postgres>::new(
        "SELECT count(DISTINCT website_event.session_id)::bigint
         FROM website_event
         INNER JOIN session ON session.session_id = website_event.session_id
         WHERE website_event.website_id = ",
    );
    count_qb.push_bind(website_id);
    count_qb.push(" AND website_event.created_at BETWEEN ");
    count_qb.push_bind(q.start_date);
    count_qb.push(" AND ");
    count_qb.push_bind(q.end_date);
    push_event_filters(&mut count_qb, &q);
    if let Some(ref s) = q.search {
        let pat = format!("%{s}%");
        count_qb.push(" AND (coalesce(session.city, '') ILIKE ");
        count_qb.push_bind(pat.clone());
        count_qb.push(" OR coalesce(session.distinct_id, '') ILIKE ");
        count_qb.push_bind(pat);
        count_qb.push(")");
    }
    let count: i64 = count_qb.build_query_scalar().fetch_one(&state.db).await?;

    let mut list_qb = QueryBuilder::<Postgres>::new(
        "SELECT
            session.session_id AS id,
            session.website_id,
            session.browser,
            session.os,
            session.device,
            session.screen,
            session.language,
            session.country,
            session.region,
            session.city,
            session.created_at,
            session.distinct_id,
            count(*)::bigint AS views,
            count(DISTINCT website_event.visit_id)::bigint AS visits,
            min(website_event.created_at) AS first_at,
            max(website_event.created_at) AS last_at
         FROM website_event
         INNER JOIN session ON session.session_id = website_event.session_id
         WHERE website_event.website_id = ",
    );
    list_qb.push_bind(website_id);
    list_qb.push(" AND website_event.created_at BETWEEN ");
    list_qb.push_bind(q.start_date);
    list_qb.push(" AND ");
    list_qb.push_bind(q.end_date);
    push_event_filters(&mut list_qb, &q);
    if let Some(ref s) = q.search {
        let pat = format!("%{s}%");
        list_qb.push(" AND (coalesce(session.city, '') ILIKE ");
        list_qb.push_bind(pat.clone());
        list_qb.push(" OR coalesce(session.distinct_id, '') ILIKE ");
        list_qb.push_bind(pat);
        list_qb.push(")");
    }
    list_qb.push(" GROUP BY session.session_id ORDER BY last_at DESC LIMIT ");
    list_qb.push_bind(page.page_size());
    list_qb.push(" OFFSET ");
    list_qb.push_bind(page.offset());

    let data = list_qb.build_query_as::<SessionListRow>().fetch_all(&state.db).await?;

    Ok(Json(PageResult::from_params(data, count, &page, None)))
}

async fn session_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let mut qb = QueryBuilder::<Postgres>::new(
        "SELECT
            count(*) FILTER (WHERE website_event.event_type NOT IN (2, 5))::bigint AS pageviews,
            count(DISTINCT website_event.session_id)::bigint AS visitors,
            count(DISTINCT website_event.visit_id)::bigint AS visits,
            count(DISTINCT session.country)::bigint AS countries,
            count(*) FILTER (WHERE website_event.event_type = 2)::bigint AS events
         FROM website_event
         INNER JOIN session ON session.session_id = website_event.session_id
         WHERE website_event.website_id = ",
    );
    qb.push_bind(website_id);
    qb.push(" AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    push_event_filters(&mut qb, &q);

    let (pageviews, visitors, visits, countries, events): (i64, i64, i64, i64, i64) =
        qb.build_query_as().fetch_one(&state.db).await?;

    Ok(Json(json!({
        "pageviews": pageviews,
        "visitors": visitors,
        "visits": visits,
        "countries": countries,
        "events": events,
    })))
}

async fn session_weekly(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Vec<i64>>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let tz = &q.timezone;
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT
            extract(dow FROM (website_event.created_at AT TIME ZONE '{tz}'))::int AS dow,
            extract(hour FROM (website_event.created_at AT TIME ZONE '{tz}'))::int AS hr,
            count(DISTINCT website_event.session_id)::bigint AS cnt
         FROM website_event"
    ));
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
    qb.push(" GROUP BY 1, 2");

    let rows: Vec<(i32, i32, i64)> = qb.build_query_as().fetch_all(&state.db).await?;
    let mut grid = vec![vec![0_i64; 24]; 7];
    for (dow, hr, cnt) in rows {
        if let (Ok(d), Ok(h)) = (usize::try_from(dow), usize::try_from(hr))
            && d < 7
            && h < 24
        {
            grid[d][h] = cnt;
        }
    }
    Ok(Json(grid))
}

async fn get_session(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, session_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let row: SessionListRow = sqlx::query_as(
        "SELECT
            s.session_id AS id,
            s.website_id,
            s.browser,
            s.os,
            s.device,
            s.screen,
            s.language,
            s.country,
            s.region,
            s.city,
            s.created_at,
            s.distinct_id,
            count(we.event_id)::bigint AS views,
            count(DISTINCT we.visit_id)::bigint AS visits,
            min(we.created_at) AS first_at,
            max(we.created_at) AS last_at
         FROM session s
         LEFT JOIN website_event we ON we.session_id = s.session_id
         WHERE s.website_id = $1 AND s.session_id = $2
         GROUP BY s.session_id",
    )
    .bind(website_id)
    .bind(session_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Session not found"))?;

    let totaltime: i64 = sqlx::query_scalar(
        "SELECT coalesce(sum(t.secs), 0)::bigint FROM (
            SELECT coalesce(floor(extract(epoch FROM (max(created_at) - min(created_at)))), 0)::bigint AS secs
            FROM website_event
            WHERE website_id = $1 AND session_id = $2
            GROUP BY visit_id
         ) t",
    )
    .bind(website_id)
    .bind(session_id)
    .fetch_one(&state.db)
    .await?;

    let mut val = serde_json::to_value(row).map_err(|e| ApiError::server_error(e.to_string()))?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("totaltime".to_string(), json!(totaltime));
    }
    Ok(Json(val))
}

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionActivityRow {
    id: Uuid,
    website_id: Uuid,
    session_id: Uuid,
    visit_id: Uuid,
    created_at: Option<DateTime<Utc>>,
    url_path: String,
    url_query: Option<String>,
    referrer_domain: Option<String>,
    page_title: Option<String>,
    event_type: i32,
    event_name: Option<String>,
    has_data: i64,
}

async fn get_session_activity(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, session_id)): Path<(Uuid, Uuid)>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<SessionActivityRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let rows: Vec<SessionActivityRow> = sqlx::query_as(
        "SELECT
            we.event_id AS id,
            we.website_id,
            we.session_id,
            we.visit_id,
            we.created_at,
            we.url_path,
            we.url_query,
            we.referrer_domain,
            we.page_title,
            we.event_type,
            we.event_name,
            (SELECT count(*) FROM event_data ed WHERE ed.website_event_id = we.event_id) AS has_data
         FROM website_event we
         WHERE we.website_id = $1
           AND we.session_id = $2
           AND we.created_at BETWEEN $3 AND $4
         ORDER BY we.created_at DESC
         LIMIT 500",
    )
    .bind(website_id)
    .bind(session_id)
    .bind(q.start_date)
    .bind(q.end_date)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionPropertyRow {
    data_key: String,
    string_value: Option<String>,
    number_value: Option<f64>,
    date_value: Option<DateTime<Utc>>,
    data_type: i32,
    created_at: Option<DateTime<Utc>>,
}

async fn get_session_properties(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, session_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Vec<SessionPropertyRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let rows: Vec<SessionPropertyRow> = sqlx::query_as(
        "SELECT data_key, string_value, number_value::double precision AS number_value, date_value, data_type, created_at
         FROM session_data
         WHERE website_id = $1 AND session_id = $2
         ORDER BY created_at DESC",
    )
    .bind(website_id)
    .bind(session_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

// --- Events & Event Data ---

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct EventListRow {
    id: Uuid,
    website_id: Uuid,
    session_id: Uuid,
    visit_id: Uuid,
    created_at: Option<DateTime<Utc>>,
    url_path: String,
    url_query: Option<String>,
    referrer_path: Option<String>,
    referrer_query: Option<String>,
    referrer_domain: Option<String>,
    page_title: Option<String>,
    event_type: i32,
    event_name: Option<String>,
    tag: Option<String>,
    hostname: Option<String>,
    browser: Option<String>,
    os: Option<String>,
    device: Option<String>,
    country: Option<String>,
    has_data: i64,
}

async fn list_events(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<PageResult<EventListRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let page = PageParams {
        page: Some(q.page),
        page_size: Some(q.page_size),
        search: q.search.clone(),
        ..Default::default()
    };

    let mut count_qb = QueryBuilder::<Postgres>::new(
        "SELECT count(*)::bigint
         FROM website_event
         INNER JOIN session ON session.session_id = website_event.session_id
         WHERE website_event.website_id = ",
    );
    count_qb.push_bind(website_id);
    count_qb.push(" AND website_event.created_at BETWEEN ");
    count_qb.push_bind(q.start_date);
    count_qb.push(" AND ");
    count_qb.push_bind(q.end_date);
    push_event_filters(&mut count_qb, &q);
    if let Some(ref s) = q.search {
        let pat = format!("%{s}%");
        count_qb.push(" AND (coalesce(website_event.event_name, '') ILIKE ");
        count_qb.push_bind(pat.clone());
        count_qb.push(" OR website_event.url_path ILIKE ");
        count_qb.push_bind(pat);
        count_qb.push(")");
    }
    let count: i64 = count_qb.build_query_scalar().fetch_one(&state.db).await?;

    let mut list_qb = QueryBuilder::<Postgres>::new(
        "SELECT
            website_event.event_id AS id,
            website_event.website_id,
            website_event.session_id,
            website_event.visit_id,
            website_event.created_at,
            website_event.url_path,
            website_event.url_query,
            website_event.referrer_path,
            website_event.referrer_query,
            website_event.referrer_domain,
            website_event.page_title,
            website_event.event_type,
            website_event.event_name,
            website_event.tag,
            website_event.hostname,
            session.browser,
            session.os,
            session.device,
            session.country,
            (SELECT count(*) FROM event_data ed WHERE ed.website_event_id = website_event.event_id) AS has_data
         FROM website_event
         INNER JOIN session ON session.session_id = website_event.session_id
         WHERE website_event.website_id = ",
    );
    list_qb.push_bind(website_id);
    list_qb.push(" AND website_event.created_at BETWEEN ");
    list_qb.push_bind(q.start_date);
    list_qb.push(" AND ");
    list_qb.push_bind(q.end_date);
    push_event_filters(&mut list_qb, &q);
    if let Some(ref s) = q.search {
        let pat = format!("%{s}%");
        list_qb.push(" AND (coalesce(website_event.event_name, '') ILIKE ");
        list_qb.push_bind(pat.clone());
        list_qb.push(" OR website_event.url_path ILIKE ");
        list_qb.push_bind(pat);
        list_qb.push(")");
    }
    list_qb.push(" ORDER BY website_event.created_at DESC LIMIT ");
    list_qb.push_bind(page.page_size());
    list_qb.push(" OFFSET ");
    list_qb.push_bind(page.offset());

    let data = list_qb.build_query_as::<EventListRow>().fetch_all(&state.db).await?;

    Ok(Json(PageResult::from_params(data, count, &page, None)))
}

#[derive(Debug, FromRow, Serialize)]
struct EventSeriesPoint {
    x: String,
    t: String,
    y: i64,
}

async fn events_series(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<EventSeriesPoint>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let bucket_sql = date_trunc_sql("website_event.created_at", q.unit, &q.timezone);
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT
            website_event.event_name AS x,
            {bucket_sql} AS t,
            count(*)::bigint AS y
         FROM website_event"
    ));
    if q.needs_session_join() {
        qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    qb.push(" WHERE website_event.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    qb.push(" AND website_event.event_type = 2 AND coalesce(website_event.event_name, '') != ''");
    push_event_filters(&mut qb, &q);
    qb.push(" GROUP BY 1, 2 ORDER BY 2");

    let rows = qb.build_query_as::<EventSeriesPoint>().fetch_all(&state.db).await?;
    Ok(Json(rows))
}

async fn events_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let mut qb = QueryBuilder::<Postgres>::new(
        "SELECT
            count(*) FILTER (WHERE event_type = 2)::bigint AS events,
            count(DISTINCT session_id)::bigint AS visitors,
            count(DISTINCT visit_id)::bigint AS visits,
            count(DISTINCT event_name) FILTER (WHERE event_type = 2)::bigint AS unique_events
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
    push_event_filters(&mut qb, &q);

    let (events, visitors, visits, unique_events): (i64, i64, i64, i64) =
        qb.build_query_as().fetch_one(&state.db).await?;
    Ok(Json(json!({
        "events": events,
        "visitors": visitors,
        "visits": visits,
        "uniqueEvents": unique_events,
    })))
}

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct EventDataRow {
    id: Uuid,
    website_id: Uuid,
    website_event_id: Uuid,
    data_key: String,
    string_value: Option<String>,
    number_value: Option<f64>,
    date_value: Option<DateTime<Utc>>,
    data_type: i32,
    created_at: Option<DateTime<Utc>>,
}

async fn list_event_data(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<PageResult<EventDataRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let page = PageParams {
        page: Some(q.page),
        page_size: Some(q.page_size),
        search: q.search.clone(),
        ..Default::default()
    };
    let pat = q.search.map(|s| format!("%{s}%"));

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM event_data
         WHERE website_id = $1 AND created_at BETWEEN $2 AND $3
           AND ($4::text IS NULL OR data_key ILIKE $4 OR string_value ILIKE $4)",
    )
    .bind(website_id)
    .bind(q.start_date)
    .bind(q.end_date)
    .bind(&pat)
    .fetch_one(&state.db)
    .await?;

    let data: Vec<EventDataRow> = sqlx::query_as(
        "SELECT event_data_id AS id, website_id, website_event_id, data_key, string_value,
                number_value::double precision AS number_value, date_value, data_type, created_at
         FROM event_data
         WHERE website_id = $1 AND created_at BETWEEN $2 AND $3
           AND ($4::text IS NULL OR data_key ILIKE $4 OR string_value ILIKE $4)
         ORDER BY created_at DESC
         LIMIT $5 OFFSET $6",
    )
    .bind(website_id)
    .bind(q.start_date)
    .bind(q.end_date)
    .bind(&pat)
    .bind(page.page_size())
    .bind(page.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(data, count, &page, None)))
}

async fn get_event_data_by_event(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((website_id, event_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Vec<EventDataRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let rows: Vec<EventDataRow> = sqlx::query_as(
        "SELECT event_data_id AS id, website_id, website_event_id, data_key, string_value,
                number_value::double precision AS number_value, date_value, data_type, created_at
         FROM event_data
         WHERE website_id = $1 AND website_event_id = $2
         ORDER BY data_key ASC",
    )
    .bind(website_id)
    .bind(event_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

async fn event_data_events(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT we.event_name, ed.data_key, count(*)::bigint
         FROM event_data ed
         INNER JOIN website_event we ON we.event_id = ed.website_event_id
         WHERE ed.website_id = $1
           AND ed.created_at BETWEEN $2 AND $3
           AND coalesce(we.event_name, '') != ''
         GROUP BY 1, 2
         ORDER BY 3 DESC
         LIMIT $4",
    )
    .bind(website_id)
    .bind(q.start_date)
    .bind(q.end_date)
    .bind(q.limit)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|(event_name, property_name, total)| {
                json!({ "eventName": event_name, "propertyName": property_name, "total": total })
            })
            .collect(),
    ))
}

async fn event_data_fields(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let event_name = raw.get("event").map(String::as_str);
    let rows: Vec<(String, i32, i64)> = sqlx::query_as(
        "SELECT ed.data_key, max(ed.data_type) AS data_type, count(*)::bigint
         FROM event_data ed
         INNER JOIN website_event we ON we.event_id = ed.website_event_id
         WHERE ed.website_id = $1
           AND ed.created_at BETWEEN $2 AND $3
           AND ($4::text IS NULL OR we.event_name = $4)
         GROUP BY 1
         ORDER BY 3 DESC
         LIMIT $5",
    )
    .bind(website_id)
    .bind(q.start_date)
    .bind(q.end_date)
    .bind(event_name)
    .bind(q.limit)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|(property_name, data_type, total)| {
                json!({ "propertyName": property_name, "dataType": data_type, "total": total })
            })
            .collect(),
    ))
}

// --- Shared EAV property/series/pivot helpers for `event_data` & `session_data` ---

#[derive(Clone, Copy)]
enum EavTable {
    EventData,
    SessionData,
}

impl EavTable {
    fn table_name(self) -> &'static str {
        match self {
            Self::EventData => "event_data",
            Self::SessionData => "session_data",
        }
    }
}

async fn eav_properties(
    db: &PgPool,
    table: EavTable,
    website_id: Uuid,
    q: &AnalyticsQuery,
    property_filter: Option<&str>,
) -> Result<Vec<Value>, ApiError> {
    let tbl = table.table_name();
    let sql = format!(
        "SELECT data_key, count(*)::bigint AS total
         FROM {tbl}
         WHERE website_id = $1
           AND created_at BETWEEN $2 AND $3
           AND ($4::text IS NULL OR data_key = $4)
         GROUP BY 1
         ORDER BY 2 DESC
         LIMIT $5"
    );
    let rows: Vec<(String, i64)> = sqlx::query_as(&sql)
        .bind(website_id)
        .bind(q.start_date)
        .bind(q.end_date)
        .bind(property_filter)
        .bind(q.limit)
        .fetch_all(db)
        .await?;

    Ok(rows
        .into_iter()
        .map(|(property_name, total)| json!({ "propertyName": property_name, "total": total }))
        .collect())
}

async fn eav_values(
    db: &PgPool,
    table: EavTable,
    website_id: Uuid,
    q: &AnalyticsQuery,
    property_name: Option<&str>,
) -> Result<Vec<Value>, ApiError> {
    let tbl = table.table_name();
    let prop = property_name.ok_or_else(|| ApiError::bad_request("propertyName is required"))?;
    let sql = format!(
        "SELECT coalesce(string_value, '') AS val, count(*)::bigint AS total
         FROM {tbl}
         WHERE website_id = $1
           AND data_key = $2
           AND created_at BETWEEN $3 AND $4
         GROUP BY 1
         ORDER BY 2 DESC
         LIMIT $5"
    );
    let rows: Vec<(String, i64)> = sqlx::query_as(&sql)
        .bind(website_id)
        .bind(prop)
        .bind(q.start_date)
        .bind(q.end_date)
        .bind(q.limit)
        .fetch_all(db)
        .await?;

    Ok(rows
        .into_iter()
        .map(|(value, total)| json!({ "value": value, "total": total }))
        .collect())
}

async fn eav_stats(db: &PgPool, table: EavTable, website_id: Uuid, q: &AnalyticsQuery) -> Result<Value, ApiError> {
    let tbl = table.table_name();
    let sql = format!(
        "SELECT count(DISTINCT data_key)::bigint, count(*)::bigint
         FROM {tbl}
         WHERE website_id = $1 AND created_at BETWEEN $2 AND $3"
    );
    let (properties, records): (i64, i64) = sqlx::query_as(&sql)
        .bind(website_id)
        .bind(q.start_date)
        .bind(q.end_date)
        .fetch_one(db)
        .await?;
    Ok(json!({ "properties": properties, "records": records }))
}

async fn eav_property_series(
    db: &PgPool,
    table: EavTable,
    website_id: Uuid,
    q: &AnalyticsQuery,
    property_name: Option<&str>,
) -> Result<Vec<Value>, ApiError> {
    let tbl = table.table_name();
    let prop = property_name.ok_or_else(|| ApiError::bad_request("propertyName is required"))?;
    let bucket = date_trunc_sql("created_at", q.unit, &q.timezone);
    let sql = format!(
        "SELECT {bucket} AS t, coalesce(string_value, '') AS x, count(*)::bigint AS y
         FROM {tbl}
         WHERE website_id = $1 AND data_key = $2 AND created_at BETWEEN $3 AND $4
         GROUP BY 1, 2 ORDER BY 1, 3 DESC"
    );
    let rows: Vec<(String, String, i64)> = sqlx::query_as(&sql)
        .bind(website_id)
        .bind(prop)
        .bind(q.start_date)
        .bind(q.end_date)
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(t, x, y)| json!({ "t": t, "x": x, "y": y }))
        .collect())
}

async fn eav_numeric_series(
    db: &PgPool,
    table: EavTable,
    website_id: Uuid,
    q: &AnalyticsQuery,
    property_name: Option<&str>,
) -> Result<Vec<Value>, ApiError> {
    let tbl = table.table_name();
    let prop = property_name.ok_or_else(|| ApiError::bad_request("propertyName is required"))?;
    let bucket = date_trunc_sql("created_at", q.unit, &q.timezone);
    let sql = format!(
        "SELECT {bucket} AS t, coalesce(avg(number_value)::double precision, 0) AS avg, coalesce(sum(number_value)::double precision, 0) AS sum
         FROM {tbl}
         WHERE website_id = $1 AND data_key = $2 AND number_value IS NOT NULL AND created_at BETWEEN $3 AND $4
         GROUP BY 1 ORDER BY 1"
    );
    let rows: Vec<(String, f64, f64)> = sqlx::query_as(&sql)
        .bind(website_id)
        .bind(prop)
        .bind(q.start_date)
        .bind(q.end_date)
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(t, avg, sum)| json!({ "t": t, "avg": avg, "sum": sum }))
        .collect())
}

async fn eav_numeric_stats(
    db: &PgPool,
    table: EavTable,
    website_id: Uuid,
    q: &AnalyticsQuery,
    property_name: Option<&str>,
) -> Result<Value, ApiError> {
    let tbl = table.table_name();
    let prop = property_name.ok_or_else(|| ApiError::bad_request("propertyName is required"))?;
    let sql = format!(
        "SELECT
            coalesce(sum(number_value)::double precision, 0),
            coalesce(avg(number_value)::double precision, 0),
            coalesce(min(number_value)::double precision, 0),
            coalesce(max(number_value)::double precision, 0),
            count(*)::bigint
         FROM {tbl}
         WHERE website_id = $1 AND data_key = $2 AND number_value IS NOT NULL AND created_at BETWEEN $3 AND $4"
    );
    let (sum, avg, min, max, count): (f64, f64, f64, f64, i64) = sqlx::query_as(&sql)
        .bind(website_id)
        .bind(prop)
        .bind(q.start_date)
        .bind(q.end_date)
        .fetch_one(db)
        .await?;
    Ok(json!({ "sum": sum, "avg": avg, "min": min, "max": max, "count": count }))
}

async fn eav_date_series(
    db: &PgPool,
    table: EavTable,
    website_id: Uuid,
    q: &AnalyticsQuery,
    property_name: Option<&str>,
) -> Result<Vec<Value>, ApiError> {
    let tbl = table.table_name();
    let prop = property_name.ok_or_else(|| ApiError::bad_request("propertyName is required"))?;
    let bucket = date_trunc_sql("date_value", q.unit, &q.timezone);
    let sql = format!(
        "SELECT {bucket} AS t, count(*)::bigint AS y
         FROM {tbl}
         WHERE website_id = $1 AND data_key = $2 AND date_value IS NOT NULL AND created_at BETWEEN $3 AND $4
         GROUP BY 1 ORDER BY 1"
    );
    let rows: Vec<(String, i64)> = sqlx::query_as(&sql)
        .bind(website_id)
        .bind(prop)
        .bind(q.start_date)
        .bind(q.end_date)
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().map(|(t, y)| json!({ "t": t, "y": y })).collect())
}

async fn eav_array_series(
    db: &PgPool,
    table: EavTable,
    website_id: Uuid,
    q: &AnalyticsQuery,
    property_name: Option<&str>,
) -> Result<Vec<Value>, ApiError> {
    let tbl = table.table_name();
    let prop = property_name.ok_or_else(|| ApiError::bad_request("propertyName is required"))?;
    let sql = format!(
        "SELECT coalesce(string_value, '') AS value, count(*)::bigint AS y
         FROM {tbl}
         WHERE website_id = $1 AND data_key = $2 AND data_type = 5 AND created_at BETWEEN $3 AND $4
         GROUP BY 1 ORDER BY 2 DESC LIMIT $5"
    );
    let rows: Vec<(String, i64)> = sqlx::query_as(&sql)
        .bind(website_id)
        .bind(prop)
        .bind(q.start_date)
        .bind(q.end_date)
        .bind(q.limit)
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(value, y)| json!({ "value": value, "y": y }))
        .collect())
}

async fn eav_pivot(
    db: &PgPool,
    table: EavTable,
    website_id: Uuid,
    q: &AnalyticsQuery,
    raw: &HashMap<String, String>,
) -> Result<Vec<Value>, ApiError> {
    let tbl = table.table_name();
    let row_key = raw
        .get("rowKey")
        .or_else(|| raw.get("propertyName"))
        .map(String::as_str)
        .ok_or_else(|| ApiError::bad_request("rowKey or propertyName is required"))?;
    let col_key = raw.get("columnKey").map(String::as_str);

    if let Some(col_key) = col_key {
        let join_col = match table {
            EavTable::EventData => "website_event_id",
            EavTable::SessionData => "session_id",
        };
        let sql = format!(
            "SELECT coalesce(a.string_value, '') AS row_val, coalesce(b.string_value, '') AS col_val, count(*)::bigint
             FROM {tbl} a
             INNER JOIN {tbl} b ON a.{join_col} = b.{join_col} AND a.website_id = b.website_id
             WHERE a.website_id = $1 AND a.data_key = $2 AND b.data_key = $3 AND a.created_at BETWEEN $4 AND $5
             GROUP BY 1, 2
             ORDER BY 3 DESC
             LIMIT $6"
        );
        let rows: Vec<(String, String, i64)> = sqlx::query_as(&sql)
            .bind(website_id)
            .bind(row_key)
            .bind(col_key)
            .bind(q.start_date)
            .bind(q.end_date)
            .bind(q.limit)
            .fetch_all(db)
            .await?;
        Ok(rows
            .into_iter()
            .map(|(r, c, count)| json!({ "rowValue": r, "columnValue": c, "count": count }))
            .collect())
    } else {
        eav_values(db, table, website_id, q, Some(row_key)).await
    }
}

macro_rules! eav_handler {
    ($fn_name:ident, $table:expr, $helper:ident) => {
        async fn $fn_name(
            State(state): State<AppState>,
            RequireAuth(auth): RequireAuth,
            Path(website_id): Path<Uuid>,
            Query(raw): Query<HashMap<String, String>>,
        ) -> Result<Json<Value>, ApiError> {
            require_website_view(&state.db, &auth, website_id).await?;
            let q = AnalyticsQuery::from_map(&raw)?;
            let prop = raw
                .get("propertyName")
                .or_else(|| raw.get("property"))
                .map(String::as_str);
            Ok(Json(json!(
                $helper(&state.db, $table, website_id, &q, prop).await?
            )))
        }
    };
}

eav_handler!(session_data_properties, EavTable::SessionData, eav_properties);
eav_handler!(session_data_values, EavTable::SessionData, eav_values);
eav_handler!(session_data_property_series, EavTable::SessionData, eav_property_series);
eav_handler!(session_data_numeric_series, EavTable::SessionData, eav_numeric_series);
eav_handler!(session_data_numeric_stats, EavTable::SessionData, eav_numeric_stats);
eav_handler!(session_data_date_series, EavTable::SessionData, eav_date_series);
eav_handler!(session_data_array_series, EavTable::SessionData, eav_array_series);

eav_handler!(event_data_properties, EavTable::EventData, eav_properties);
eav_handler!(event_data_values, EavTable::EventData, eav_values);
eav_handler!(event_data_property_series, EavTable::EventData, eav_property_series);
eav_handler!(event_data_numeric_series, EavTable::EventData, eav_numeric_series);
eav_handler!(event_data_numeric_stats, EavTable::EventData, eav_numeric_stats);
eav_handler!(event_data_date_series, EavTable::EventData, eav_date_series);
eav_handler!(event_data_array_series, EavTable::EventData, eav_array_series);

async fn session_data_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    Ok(Json(eav_stats(&state.db, EavTable::SessionData, website_id, &q).await?))
}

async fn event_data_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    Ok(Json(eav_stats(&state.db, EavTable::EventData, website_id, &q).await?))
}

async fn session_data_pivot(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    Ok(Json(
        eav_pivot(&state.db, EavTable::SessionData, website_id, &q, &raw).await?,
    ))
}

async fn event_data_pivot(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    Ok(Json(
        eav_pivot(&state.db, EavTable::EventData, website_id, &q, &raw).await?,
    ))
}
