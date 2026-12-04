use std::{collections::HashMap, io::Write};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use flate2::{Compression, write::DeflateEncoder};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::{
    auth::RequireAuth,
    common::{ApiError, AppState},
    filters::{AnalyticsQuery, compare_range, date_trunc_sql, map_column, push_event_filters},
    websites::require_website_view,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/websites/{websiteId}/stats", get(website_stats))
        .route("/api/websites/{websiteId}/pageviews", get(website_pageviews))
        .route("/api/websites/{websiteId}/metrics", get(website_metrics))
        .route(
            "/api/websites/{websiteId}/metrics/expanded",
            get(website_metrics_expanded),
        )
        .route("/api/websites/{websiteId}/breakdown", get(website_breakdown))
        .route("/api/websites/{websiteId}/export", get(website_export))
}

#[derive(Debug, Clone, Default, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsTotals {
    pub pageviews: i64,
    pub visitors: i64,
    pub visits: i64,
    pub bounces: i64,
    pub totaltime: i64,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ChartPoint {
    pub x: String,
    pub y: i64,
}

fn push_base_where<'a>(
    qb: &mut QueryBuilder<'a, Postgres>,
    website_id: Uuid,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    q: &'a AnalyticsQuery,
    needs_session: bool,
) {
    if needs_session || q.needs_session_join() {
        qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    if q.exclude_bounce {
        qb.push(" INNER JOIN (SELECT visit_id FROM website_event WHERE website_id = ");
        qb.push_bind(website_id);
        qb.push(" AND created_at BETWEEN ");
        qb.push_bind(start);
        qb.push(" AND ");
        qb.push_bind(end);
        qb.push(" GROUP BY visit_id HAVING count(*) > 1) eb ON eb.visit_id = website_event.visit_id");
    }
    qb.push(" WHERE website_event.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND website_event.created_at BETWEEN ");
    qb.push_bind(start);
    qb.push(" AND ");
    qb.push_bind(end);
    push_event_filters(qb, q);
}

async fn query_stats_totals(
    db: &PgPool,
    website_id: Uuid,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    q: &AnalyticsQuery,
) -> Result<StatsTotals, ApiError> {
    let bounce_expr = if q.exclude_bounce {
        "0::bigint"
    } else {
        "coalesce(sum(CASE WHEN t.c = 1 AND t.has_custom_event = 0 THEN 1 ELSE 0 END), 0)::bigint"
    };
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT
            coalesce(sum(t.c), 0)::bigint AS pageviews,
            count(DISTINCT t.session_id)::bigint AS visitors,
            count(DISTINCT t.visit_id)::bigint AS visits,
            {bounce_expr} AS bounces,
            coalesce(sum(floor(extract(epoch FROM (t.max_time - t.min_time)))), 0)::bigint AS totaltime
         FROM (
            SELECT
                website_event.session_id,
                website_event.visit_id,
                sum(CASE WHEN website_event.event_type NOT IN (2, 5) THEN 1 ELSE 0 END) AS c,
                min(website_event.created_at) AS min_time,
                max(website_event.created_at) AS max_time,
                max(CASE WHEN website_event.event_type = 2 THEN 1 ELSE 0 END) AS has_custom_event
            FROM website_event"
    ));
    push_base_where(&mut qb, website_id, start, end, q, false);
    qb.push(
        " AND website_event.event_type != 5
          GROUP BY 1, 2
          HAVING sum(CASE WHEN website_event.event_type NOT IN (2, 5) THEN 1 ELSE 0 END) > 0
         ) AS t",
    );

    let row = qb.build_query_as::<StatsTotals>().fetch_one(db).await?;
    Ok(row)
}

async fn website_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;

    let current = query_stats_totals(&state.db, website_id, q.start_date, q.end_date, &q).await?;
    let cmp_mode = q.compare.as_deref().unwrap_or("prev");
    let (cmp_start, cmp_end) = compare_range(cmp_mode, q.start_date, q.end_date);
    let comparison = query_stats_totals(&state.db, website_id, cmp_start, cmp_end, &q).await?;

    Ok(Json(json!({
        "pageviews": current.pageviews,
        "visitors": current.visitors,
        "visits": current.visits,
        "bounces": current.bounces,
        "totaltime": current.totaltime,
        "comparison": comparison,
    })))
}

async fn query_series(
    db: &PgPool,
    website_id: Uuid,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    q: &AnalyticsQuery,
    distinct_sessions: bool,
) -> Result<Vec<ChartPoint>, ApiError> {
    let bucket_expr = date_trunc_sql("website_event.created_at", q.unit, &q.timezone);
    let agg = if distinct_sessions {
        "count(DISTINCT website_event.session_id)::bigint"
    } else {
        "count(*)::bigint"
    };
    let mut qb = QueryBuilder::<Postgres>::new(format!("SELECT {bucket_expr} AS x, {agg} AS y FROM website_event"));
    push_base_where(&mut qb, website_id, start, end, q, false);
    qb.push(" AND website_event.event_type NOT IN (2, 5) GROUP BY 1 ORDER BY 1");
    Ok(qb.build_query_as::<ChartPoint>().fetch_all(db).await?)
}

async fn website_pageviews(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;

    let (pageviews, sessions) = tokio::try_join!(
        query_series(&state.db, website_id, q.start_date, q.end_date, &q, false),
        query_series(&state.db, website_id, q.start_date, q.end_date, &q, true),
    )?;

    if let Some(cmp) = q.compare.as_deref() {
        let (cmp_start, cmp_end) = compare_range(cmp, q.start_date, q.end_date);
        let (cmp_pv, cmp_sess) = tokio::try_join!(
            query_series(&state.db, website_id, cmp_start, cmp_end, &q, false),
            query_series(&state.db, website_id, cmp_start, cmp_end, &q, true),
        )?;
        return Ok(Json(json!({
            "pageviews": pageviews,
            "sessions": sessions,
            "startDate": q.start_date,
            "endDate": q.end_date,
            "compare": {
                "pageviews": cmp_pv,
                "sessions": cmp_sess,
                "startDate": cmp_start,
                "endDate": cmp_end,
            }
        })));
    }

    Ok(Json(json!({
        "pageviews": pageviews,
        "sessions": sessions,
    })))
}

pub(crate) fn channel_case_sql() -> &'static str {
    "CASE
        WHEN coalesce(referrer_domain, '') = '' AND coalesce(url_query, '') = '' THEN 'direct'
        WHEN url_query ~* '(gclid|fbclid|msclkid|ttclid|li_fat_id|twclid|utm_medium=(cpc|ppc|paid))' THEN 'paidAds'
        WHEN lower(coalesce(utm_medium, '')) IN ('referral', 'app', 'link') THEN 'referral'
        WHEN coalesce(utm_medium, '') ILIKE '%affiliate%' THEN 'affiliate'
        WHEN coalesce(utm_medium, '') ILIKE '%sms%' OR coalesce(utm_source, '') ILIKE '%sms%' THEN 'sms'
        WHEN referrer_domain ~* '(chatgpt\\.com|openai\\.com|claude\\.ai|perplexity\\.ai|gemini\\.google\\.com|copilot\\.microsoft\\.com)' THEN 'llm'
        WHEN referrer_domain ~* '(google\\.|bing\\.com|duckduckgo\\.com|yahoo\\.com|baidu\\.com|yandex\\.)' OR coalesce(utm_medium, '') ILIKE '%organic%' THEN concat(prefix, 'Search')
        WHEN referrer_domain ~* '(facebook\\.com|instagram\\.com|twitter\\.com|x\\.com|linkedin\\.com|reddit\\.com|tiktok\\.com|threads\\.net)' THEN concat(prefix, 'Social')
        WHEN referrer_domain ~* '(mail\\.google|outlook\\.live|mail\\.yahoo)' OR coalesce(utm_medium, '') ILIKE '%mail%' THEN 'email'
        WHEN referrer_domain ~* '(amazon\\.|shopify\\.|ebay\\.|etsy\\.)' OR coalesce(utm_medium, '') ILIKE '%shop%' THEN concat(prefix, 'Shopping')
        WHEN referrer_domain ~* '(youtube\\.com|youtu\\.be|vimeo\\.com|twitch\\.tv)' OR coalesce(utm_medium, '') ILIKE '%video%' THEN concat(prefix, 'Video')
        WHEN coalesce(referrer_domain, '') != regexp_replace(coalesce(hostname, ''), '^www\\.', '') AND coalesce(referrer_domain, '') != '' THEN 'referral'
        ELSE 'direct'
    END"
}

pub async fn query_metric_pairs(
    db: &PgPool,
    website_id: Uuid,
    metric_type: &str,
    q: &AnalyticsQuery,
) -> Result<Vec<ChartPoint>, ApiError> {
    if metric_type == "channel" {
        let mut qb = QueryBuilder::<Postgres>::new(
            "WITH prefix AS (
                SELECT
                    CASE WHEN website_event.utm_medium LIKE 'p%'
                           OR website_event.utm_medium LIKE '%ppc%'
                           OR website_event.utm_medium LIKE '%retargeting%'
                           OR website_event.utm_medium LIKE '%paid%'
                         THEN 'paid' ELSE 'organic' END AS prefix,
                    website_event.referrer_domain,
                    website_event.url_query,
                    website_event.utm_medium,
                    website_event.utm_source,
                    website_event.session_id,
                    website_event.visit_id,
                    website_event.event_id,
                    website_event.created_at,
                    website_event.hostname
                FROM website_event",
        );
        push_base_where(&mut qb, website_id, q.start_date, q.end_date, q, false);
        qb.push(format!(
            " AND website_event.event_type NOT IN (2, 5)
            ),
            ranked AS (
                SELECT session_id, visit_id,
                    {} AS channel,
                    row_number() OVER (PARTITION BY session_id, visit_id ORDER BY created_at, event_id) AS rn
                FROM prefix
            )
            SELECT channel AS x, count(DISTINCT session_id)::bigint AS y
            FROM ranked
            WHERE rn = 1
            GROUP BY 1
            ORDER BY 2 DESC
            LIMIT ",
            channel_case_sql()
        ));
        qb.push_bind(q.limit);
        qb.push(" OFFSET ");
        qb.push_bind(q.offset);
        return Ok(qb.build_query_as::<ChartPoint>().fetch_all(db).await?);
    }

    if metric_type == "entry" || metric_type == "exit" {
        let dir = if metric_type == "entry" { "ASC" } else { "DESC" };
        let mut qb = QueryBuilder::<Postgres>::new(
            "WITH first_last AS (
                SELECT DISTINCT ON (website_event.visit_id)
                    website_event.visit_id,
                    website_event.session_id,
                    website_event.url_path AS x
                FROM website_event",
        );
        push_base_where(&mut qb, website_id, q.start_date, q.end_date, q, false);
        qb.push(format!(
            " AND website_event.event_type NOT IN (2, 5)
              AND coalesce(website_event.url_path, '') != ''
              ORDER BY website_event.visit_id, website_event.created_at {dir}
            )
            SELECT x, count(DISTINCT session_id)::bigint AS y
            FROM first_last
            GROUP BY 1
            ORDER BY 2 DESC
            LIMIT "
        ));
        qb.push_bind(q.limit);
        qb.push(" OFFSET ");
        qb.push_bind(q.offset);
        return Ok(qb.build_query_as::<ChartPoint>().fetch_all(db).await?);
    }

    let (expr, needs_session, event_filter) = if metric_type == "fullPath" {
        (
            "CASE WHEN coalesce(website_event.url_query, '') != '' THEN website_event.url_path || '?' || website_event.url_query ELSE website_event.url_path END".to_string(),
            false,
            "AND website_event.event_type NOT IN (2, 5)",
        )
    } else if metric_type == "event" || metric_type == "eventName" {
        (
            "website_event.event_name".to_string(),
            false,
            "AND website_event.event_type = 2",
        )
    } else {
        let (tbl, col) = map_column(metric_type)
            .ok_or_else(|| ApiError::bad_request(format!("Invalid metric type '{metric_type}'")))?;
        (
            format!("{tbl}.{col}"),
            tbl == "session",
            "AND website_event.event_type NOT IN (2, 5)",
        )
    };

    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT {expr}::text AS x, count(DISTINCT website_event.session_id)::bigint AS y FROM website_event"
    ));
    push_base_where(&mut qb, website_id, q.start_date, q.end_date, q, needs_session);
    qb.push(format!(" {event_filter} AND coalesce({expr}::text, '') != ''"));
    if metric_type == "referrer" {
        qb.push(
            " AND website_event.referrer_domain != regexp_replace(coalesce(website_event.hostname, ''), '^www\\.', '')",
        );
    }
    if let Some(search) = q.search.as_deref() {
        qb.push(format!(" AND {expr}::text ILIKE "));
        qb.push_bind(format!("%{search}%"));
    }
    qb.push(" GROUP BY 1 ORDER BY 2 DESC LIMIT ");
    qb.push_bind(q.limit);
    qb.push(" OFFSET ");
    qb.push_bind(q.offset);

    Ok(qb.build_query_as::<ChartPoint>().fetch_all(db).await?)
}

async fn website_metrics(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<ChartPoint>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let metric_type = q
        .metric_type
        .as_deref()
        .ok_or_else(|| ApiError::bad_request("type parameter is required"))?;
    let rows = query_metric_pairs(&state.db, website_id, metric_type, &q).await?;
    Ok(Json(rows))
}

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExpandedMetricRow {
    name: String,
    pageviews: i64,
    visitors: i64,
    visits: i64,
    bounces: i64,
    totaltime: i64,
}

async fn website_metrics_expanded(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<ExpandedMetricRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let metric_type = q
        .metric_type
        .as_deref()
        .ok_or_else(|| ApiError::bad_request("type parameter is required"))?;

    let (tbl, col) =
        map_column(metric_type).ok_or_else(|| ApiError::bad_request(format!("Invalid metric type '{metric_type}'")))?;
    let col_expr = format!("{tbl}.{col}::text");
    let ev_filter = if metric_type == "event" || metric_type == "eventName" {
        "AND website_event.event_type = 2"
    } else {
        "AND website_event.event_type NOT IN (2, 5)"
    };
    let bounce_expr = if q.exclude_bounce {
        "0::bigint"
    } else {
        "coalesce(sum(CASE WHEN t.c = 1 AND t.has_custom_event = 0 THEN 1 ELSE 0 END), 0)::bigint"
    };

    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT
            t.name,
            coalesce(sum(t.c), 0)::bigint AS pageviews,
            count(DISTINCT t.session_id)::bigint AS visitors,
            count(DISTINCT t.visit_id)::bigint AS visits,
            {bounce_expr} AS bounces,
            coalesce(sum(floor(extract(epoch FROM (t.max_time - t.min_time)))), 0)::bigint AS totaltime
         FROM (
            SELECT
                {col_expr} AS name,
                website_event.session_id,
                website_event.visit_id,
                sum(CASE WHEN website_event.event_type NOT IN (2, 5) THEN 1 ELSE 0 END) AS c,
                min(website_event.created_at) AS min_time,
                max(website_event.created_at) AS max_time,
                max(CASE WHEN website_event.event_type = 2 THEN 1 ELSE 0 END) AS has_custom_event
            FROM website_event"
    ));
    push_base_where(&mut qb, website_id, q.start_date, q.end_date, &q, tbl == "session");
    qb.push(format!(" {ev_filter} AND coalesce({col_expr}, '') != ''"));
    if let Some(search) = q.search.as_deref() {
        qb.push(format!(" AND {col_expr} ILIKE "));
        qb.push_bind(format!("%{search}%"));
    }
    qb.push(" GROUP BY 1, 2, 3) t GROUP BY t.name ORDER BY 3 DESC, 2 DESC LIMIT ");
    qb.push_bind(q.limit);
    qb.push(" OFFSET ");
    qb.push_bind(q.offset);

    let rows = qb.build_query_as::<ExpandedMetricRow>().fetch_all(&state.db).await?;
    Ok(Json(rows))
}

async fn website_breakdown(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let mut q = AnalyticsQuery::from_map(&raw)?;
    if q.fields.is_empty() {
        q.fields = vec!["path".to_string()];
    }
    if q.fields.len() > 5 {
        return Err(ApiError::bad_request("Maximum 5 breakdown fields allowed"));
    }

    let mut mapped_fields = Vec::with_capacity(q.fields.len());
    let mut needs_session = false;
    for field in &q.fields {
        let (tbl, col) =
            map_column(field).ok_or_else(|| ApiError::bad_request(format!("Invalid breakdown field '{field}'")))?;
        if tbl == "session" {
            needs_session = true;
        }
        mapped_fields.push((field.clone(), format!("coalesce({tbl}.{col}::text, '')")));
    }

    let select_inner: Vec<String> = mapped_fields
        .iter()
        .enumerate()
        .map(|(i, (_, expr))| format!("{expr} AS f{i}"))
        .collect();
    let select_outer: Vec<String> = (0..mapped_fields.len()).map(|i| format!("t.f{i}")).collect();
    let group_inner: Vec<String> = (1..=mapped_fields.len()).map(|i| i.to_string()).collect();

    let bounce_expr = if q.exclude_bounce {
        "0::bigint"
    } else {
        "coalesce(sum(CASE WHEN t.c = 1 AND t.has_custom_event = 0 THEN 1 ELSE 0 END), 0)::bigint"
    };

    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT
            coalesce(sum(t.c), 0)::bigint AS views,
            count(DISTINCT t.session_id)::bigint AS visitors,
            count(DISTINCT t.visit_id)::bigint AS visits,
            {bounce_expr} AS bounces,
            coalesce(sum(floor(extract(epoch FROM (t.max_time - t.min_time)))), 0)::bigint AS totaltime,
            {}
         FROM (
            SELECT
                {},
                website_event.session_id,
                website_event.visit_id,
                sum(CASE WHEN website_event.event_type NOT IN (2, 5) THEN 1 ELSE 0 END) AS c,
                min(website_event.created_at) AS min_time,
                max(website_event.created_at) AS max_time,
                max(CASE WHEN website_event.event_type = 2 THEN 1 ELSE 0 END) AS has_custom_event
            FROM website_event",
        select_outer.join(", "),
        select_inner.join(", ")
    ));
    push_base_where(&mut qb, website_id, q.start_date, q.end_date, &q, needs_session);
    qb.push(format!(
        " AND website_event.event_type != 5
          GROUP BY {}, website_event.session_id, website_event.visit_id
          HAVING sum(CASE WHEN website_event.event_type NOT IN (2, 5) THEN 1 ELSE 0 END) > 0
         ) AS t
         GROUP BY {}
         ORDER BY 2 DESC, 1 DESC
         LIMIT 500",
        group_inner.join(", "),
        select_outer.join(", "),
    ));

    let rows = qb.build().fetch_all(&state.db).await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut obj = Map::new();
        obj.insert("views".into(), json!(row.try_get::<i64, _>("views")?));
        obj.insert("visitors".into(), json!(row.try_get::<i64, _>("visitors")?));
        obj.insert("visits".into(), json!(row.try_get::<i64, _>("visits")?));
        obj.insert("bounces".into(), json!(row.try_get::<i64, _>("bounces")?));
        obj.insert("totaltime".into(), json!(row.try_get::<i64, _>("totaltime")?));
        for (i, (field_name, _)) in mapped_fields.iter().enumerate() {
            let alias = format!("f{i}");
            let val: String = row.try_get(alias.as_str())?;
            obj.insert(field_name.clone(), Value::String(val));
        }
        out.push(Value::Object(obj));
    }
    Ok(Json(out))
}

async fn website_export(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;

    let (events, pages, referrers, browsers, os, devices, countries) = tokio::try_join!(
        query_metric_pairs(&state.db, website_id, "event", &q),
        query_metric_pairs(&state.db, website_id, "path", &q),
        query_metric_pairs(&state.db, website_id, "referrer", &q),
        query_metric_pairs(&state.db, website_id, "browser", &q),
        query_metric_pairs(&state.db, website_id, "os", &q),
        query_metric_pairs(&state.db, website_id, "device", &q),
        query_metric_pairs(&state.db, website_id, "country", &q),
    )?;

    let files: Vec<(&str, Vec<u8>)> = [
        ("events.csv", events),
        ("pages.csv", pages),
        ("referrers.csv", referrers),
        ("browsers.csv", browsers),
        ("os.csv", os),
        ("devices.csv", devices),
        ("countries.csv", countries),
    ]
    .into_iter()
    .map(|(name, rows)| (name, chart_points_to_csv(&rows).into_bytes()))
    .collect();

    let zip_bytes =
        build_zip_archive(&files).map_err(|err| ApiError::server_error(format!("export zip error: {err}")))?;

    Ok(Json(json!({ "zip": STANDARD.encode(zip_bytes) })))
}

fn sanitize_csv_cell(raw: &str) -> String {
    let guarded = match raw.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{raw}"),
        _ => raw.to_string(),
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn chart_points_to_csv(rows: &[ChartPoint]) -> String {
    let mut out = String::from("x,y\r\n");
    for r in rows {
        out.push_str(&sanitize_csv_cell(&r.x));
        out.push(',');
        out.push_str(&r.y.to_string());
        out.push_str("\r\n");
    }
    out
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Build a standard PKZIP archive with Deflate-compressed entries using `flate2`.
pub fn build_zip_archive(entries: &[(&str, Vec<u8>)]) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut central_dir = Vec::new();

    for (name, raw) in entries {
        let crc = crc32_ieee(raw);
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(raw)?;
        let compressed = enc.finish()?;

        let local_offset = u32::try_from(out.len())?;
        let uncomp_len = u32::try_from(raw.len())?;
        let comp_len = u32::try_from(compressed.len())?;
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len())?;

        // Local file header
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&8u16.to_le_bytes()); // method: deflate
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0x5421u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp_len.to_le_bytes());
        out.extend_from_slice(&uncomp_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&compressed);

        // Central directory header
        central_dir.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // needed
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // flags
        central_dir.extend_from_slice(&8u16.to_le_bytes()); // method: deflate
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0x5421u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&comp_len.to_le_bytes());
        central_dir.extend_from_slice(&uncomp_len.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // int attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // ext attrs
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(out.len())?;
    let cd_size = u32::try_from(central_dir.len())?;
    let entry_count = u16::try_from(entries.len())?;
    out.extend_from_slice(&central_dir);

    // End of central directory
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_csv_formula_injection_and_builds_valid_zip() {
        let csv = chart_points_to_csv(&[
            ChartPoint {
                x: "=CMD|'/C calc'!A0".to_string(),
                y: 4,
            },
            ChartPoint {
                x: "/home,pricing".to_string(),
                y: 9,
            },
        ]);
        assert!(csv.contains("'=CMD"));
        assert!(csv.contains("\"/home,pricing\""));

        let zip = build_zip_archive(&[("pages.csv", csv.into_bytes())]).unwrap();
        assert_eq!(&zip[..4], b"PK\x03\x04");
        assert!(zip.windows(9).any(|w| w == b"pages.csv"));
        assert!(zip.windows(4).any(|w| w == b"PK\x05\x06"));
    }
}
