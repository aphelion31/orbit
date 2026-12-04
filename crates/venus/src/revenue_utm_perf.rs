use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::{
    analytics::{ChartPoint, channel_case_sql},
    auth::RequireAuth,
    common::{ApiError, AppState, PageParams, PageResult},
    filters::{AnalyticsQuery, date_trunc_sql, map_column, push_event_filters},
    websites::require_website_view,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/websites/{websiteId}/revenue/stats", get(revenue_stats))
        .route("/api/websites/{websiteId}/revenue/chart", get(revenue_chart))
        .route("/api/websites/{websiteId}/revenue/metrics", get(revenue_metrics))
        .route("/api/websites/{websiteId}/revenue/sessions", get(revenue_sessions))
        .route("/api/websites/{websiteId}/utm/metrics", get(utm_metrics))
        .route("/api/websites/{websiteId}/performance/stats", get(performance_stats))
        .route("/api/websites/{websiteId}/performance/chart", get(performance_chart))
        .route(
            "/api/websites/{websiteId}/performance/metrics",
            get(performance_metrics),
        )
}

fn push_currency_filter<'a>(qb: &mut QueryBuilder<'a, Postgres>, currency: Option<&'a str>) {
    if let Some(cur) = currency.map(str::trim).filter(|c| !c.is_empty()) {
        qb.push(" AND upper(r.currency) = ");
        qb.push_bind(cur.to_ascii_uppercase());
    }
}

async fn revenue_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let currency = raw.get("currency").map(String::as_str);

    let mut qb = QueryBuilder::<Postgres>::new(
        "WITH filtered_sessions AS (
            SELECT DISTINCT website_event.website_id, website_event.session_id
            FROM website_event",
    );
    if q.needs_session_join() {
        qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    qb.push(" WHERE website_event.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND website_event.event_type != 5 AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    push_event_filters(&mut qb, &q);
    qb.push(
        "), filtered_rev AS (
            SELECT r.session_id, r.revenue
            FROM revenue r
            INNER JOIN filtered_sessions fs ON fs.website_id = r.website_id AND fs.session_id = r.session_id
            WHERE r.website_id = ",
    );
    qb.push_bind(website_id);
    qb.push(" AND r.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    push_currency_filter(&mut qb, currency);
    qb.push(
        ")
        SELECT
            coalesce(sum(revenue)::double precision, 0) AS sum,
            count(*) FILTER (WHERE revenue > 0)::bigint AS count,
            count(DISTINCT session_id)::bigint AS unique_count,
            (SELECT count(*)::bigint FROM filtered_sessions) AS total_sessions
        FROM filtered_rev",
    );

    let (sum, count, unique_count, total_sessions): (f64, i64, i64, i64) =
        qb.build_query_as().fetch_one(&state.db).await?;
    let average = if count > 0 { sum / count as f64 } else { 0.0 };
    let arpu = if total_sessions > 0 {
        sum / total_sessions as f64
    } else {
        0.0
    };

    Ok(Json(json!({
        "sum": sum,
        "count": count,
        "average": average,
        "unique_count": unique_count,
        "arpu": arpu,
    })))
}

async fn revenue_chart(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let currency = raw.get("currency").map(String::as_str);
    let bucket = date_trunc_sql("r.created_at", q.unit, &q.timezone);

    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT r.event_name AS x, {bucket} AS t, coalesce(sum(r.revenue)::double precision, 0) AS y, count(*)::bigint AS count
         FROM revenue r
         WHERE r.website_id = "
    ));
    qb.push_bind(website_id);
    qb.push(" AND r.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    push_currency_filter(&mut qb, currency);
    qb.push(" GROUP BY 1, 2 ORDER BY 2, 3 DESC");

    let rows: Vec<(String, String, f64, i64)> = qb.build_query_as().fetch_all(&state.db).await?;
    let chart: Vec<Value> = rows
        .into_iter()
        .map(|(x, t, y, count)| json!({ "x": x, "t": t, "y": y, "count": count }))
        .collect();
    Ok(Json(json!({ "chart": chart })))
}

async fn revenue_metrics(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let currency = raw.get("currency").map(String::as_str);
    let kind = raw.get("type").map(String::as_str).unwrap_or("country");

    match kind {
        "region" => {
            let mut qb = QueryBuilder::<Postgres>::new(
                "SELECT coalesce(s.region, '') AS name, coalesce(s.country, '') AS country, coalesce(sum(r.revenue)::double precision, 0) AS val
                 FROM revenue r
                 INNER JOIN session s ON s.session_id = r.session_id
                 WHERE r.website_id = ",
            );
            qb.push_bind(website_id);
            qb.push(" AND r.created_at BETWEEN ");
            qb.push_bind(q.start_date);
            qb.push(" AND ");
            qb.push_bind(q.end_date);
            push_currency_filter(&mut qb, currency);
            qb.push(" AND coalesce(s.region, '') != '' GROUP BY 1, 2 ORDER BY 3 DESC LIMIT 50");
            let rows: Vec<(String, String, f64)> = qb.build_query_as().fetch_all(&state.db).await?;
            Ok(Json(
                rows.into_iter()
                    .map(|(name, country, value)| json!({ "name": name, "country": country, "value": value }))
                    .collect(),
            ))
        }
        "channel" => {
            let mut qb = QueryBuilder::<Postgres>::new(
                "WITH prefix AS (
                    SELECT
                        CASE WHEN we.utm_medium LIKE 'p%' OR we.utm_medium LIKE '%ppc%' OR we.utm_medium LIKE '%paid%'
                             THEN 'paid' ELSE 'organic' END AS prefix,
                        we.referrer_domain, we.url_query, we.utm_medium, we.utm_source, we.hostname, r.revenue_id, r.revenue
                    FROM revenue r
                    LEFT JOIN website_event we ON we.event_id = r.event_id
                    WHERE r.website_id = ",
            );
            qb.push_bind(website_id);
            qb.push(" AND r.created_at BETWEEN ");
            qb.push_bind(q.start_date);
            qb.push(" AND ");
            qb.push_bind(q.end_date);
            push_currency_filter(&mut qb, currency);
            qb.push(format!(
                ") SELECT {} AS name, coalesce(sum(revenue)::double precision, 0) AS value FROM prefix GROUP BY 1 ORDER BY 2 DESC",
                channel_case_sql()
            ));
            let rows: Vec<(String, f64)> = qb.build_query_as().fetch_all(&state.db).await?;
            Ok(Json(
                rows.into_iter()
                    .map(|(name, value)| json!({ "name": name, "value": value }))
                    .collect(),
            ))
        }
        "referrer" => {
            let mut qb = QueryBuilder::<Postgres>::new(
                "SELECT coalesce(we.referrer_domain, '') AS name, coalesce(sum(r.revenue)::double precision, 0) AS value
                 FROM revenue r
                 INNER JOIN website_event we ON we.event_id = r.event_id
                 WHERE r.website_id = ",
            );
            qb.push_bind(website_id);
            qb.push(" AND r.created_at BETWEEN ");
            qb.push_bind(q.start_date);
            qb.push(" AND ");
            qb.push_bind(q.end_date);
            push_currency_filter(&mut qb, currency);
            qb.push(" AND coalesce(we.referrer_domain, '') != '' GROUP BY 1 ORDER BY 2 DESC LIMIT 50");
            let rows: Vec<(String, f64)> = qb.build_query_as().fetch_all(&state.db).await?;
            Ok(Json(
                rows.into_iter()
                    .map(|(name, value)| json!({ "name": name, "value": value }))
                    .collect(),
            ))
        }
        _ => {
            let col = if kind == "currency" {
                "r.currency"
            } else {
                "coalesce(s.country, '')"
            };
            let mut qb = QueryBuilder::<Postgres>::new(format!(
                "SELECT {col}::text AS name, coalesce(sum(r.revenue)::double precision, 0) AS value
                 FROM revenue r
                 INNER JOIN session s ON s.session_id = r.session_id
                 WHERE r.website_id = "
            ));
            qb.push_bind(website_id);
            qb.push(" AND r.created_at BETWEEN ");
            qb.push_bind(q.start_date);
            qb.push(" AND ");
            qb.push_bind(q.end_date);
            push_currency_filter(&mut qb, currency);
            qb.push(format!(" AND {col}::text != '' GROUP BY 1 ORDER BY 2 DESC LIMIT 50"));
            let rows: Vec<(String, f64)> = qb.build_query_as().fetch_all(&state.db).await?;
            Ok(Json(
                rows.into_iter()
                    .map(|(name, value)| json!({ "name": name, "value": value }))
                    .collect(),
            ))
        }
    }
}

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct RevenueSessionRow {
    id: Uuid,
    session_id: Uuid,
    event_id: Uuid,
    event_name: String,
    currency: String,
    revenue: Option<f64>,
    created_at: Option<DateTime<Utc>>,
    browser: Option<String>,
    os: Option<String>,
    device: Option<String>,
    country: Option<String>,
}

async fn revenue_sessions(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<PageResult<RevenueSessionRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let page = PageParams {
        page: Some(q.page),
        page_size: Some(q.page_size),
        search: q.search.clone(),
        ..Default::default()
    };
    let currency = raw.get("currency").map(String::as_str);

    let mut count_qb = QueryBuilder::<Postgres>::new("SELECT count(*)::bigint FROM revenue r WHERE r.website_id = ");
    count_qb.push_bind(website_id);
    count_qb.push(" AND r.created_at BETWEEN ");
    count_qb.push_bind(q.start_date);
    count_qb.push(" AND ");
    count_qb.push_bind(q.end_date);
    push_currency_filter(&mut count_qb, currency);
    let count: i64 = count_qb.build_query_scalar().fetch_one(&state.db).await?;

    let mut list_qb = QueryBuilder::<Postgres>::new(
        "SELECT
            r.revenue_id AS id, r.session_id, r.event_id, r.event_name, r.currency,
            r.revenue::double precision AS revenue, r.created_at,
            s.browser, s.os, s.device, s.country
         FROM revenue r
         LEFT JOIN session s ON s.session_id = r.session_id
         WHERE r.website_id = ",
    );
    list_qb.push_bind(website_id);
    list_qb.push(" AND r.created_at BETWEEN ");
    list_qb.push_bind(q.start_date);
    list_qb.push(" AND ");
    list_qb.push_bind(q.end_date);
    push_currency_filter(&mut list_qb, currency);
    list_qb.push(" ORDER BY r.created_at DESC LIMIT ");
    list_qb.push_bind(page.page_size());
    list_qb.push(" OFFSET ");
    list_qb.push_bind(page.offset());

    let data = list_qb
        .build_query_as::<RevenueSessionRow>()
        .fetch_all(&state.db)
        .await?;
    Ok(Json(PageResult::from_params(data, count, &page, None)))
}

// --- UTM ---

pub fn map_utm_column(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "utm_source" | "utmSource" => Some("utm_source"),
        "utm_medium" | "utmMedium" => Some("utm_medium"),
        "utm_campaign" | "utmCampaign" => Some("utm_campaign"),
        "utm_content" | "utmContent" => Some("utm_content"),
        "utm_term" | "utmTerm" => Some("utm_term"),
        _ => None,
    }
}

async fn utm_metrics(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<ChartPoint>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let col = map_utm_column(raw.get("type").map(String::as_str).unwrap_or("utm_source"))
        .ok_or_else(|| ApiError::bad_request("Invalid UTM type"))?;

    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT website_event.{col} AS x, count(*)::bigint AS y FROM website_event"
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
    qb.push(format!(
        " AND website_event.event_type != 5 AND coalesce(website_event.{col}, '') != ''"
    ));
    push_event_filters(&mut qb, &q);
    qb.push(" GROUP BY 1 ORDER BY 2 DESC LIMIT ");
    qb.push_bind(q.limit);

    Ok(Json(qb.build_query_as::<ChartPoint>().fetch_all(&state.db).await?))
}

// --- Performance (Core Web Vitals) ---

pub fn map_cwv_metric(raw: Option<&str>) -> Option<&'static str> {
    match raw.map(str::trim).unwrap_or("lcp") {
        "lcp" => Some("lcp"),
        "inp" => Some("inp"),
        "cls" => Some("cls"),
        "fcp" => Some("fcp"),
        "ttfb" => Some("ttfb"),
        _ => None,
    }
}

#[derive(Debug, Serialize)]
struct MetricPercentiles {
    p50: f64,
    p75: f64,
    p95: f64,
}

#[derive(Debug, FromRow)]
struct PerfStatsRow {
    lcp_p50: f64,
    lcp_p75: f64,
    lcp_p95: f64,
    inp_p50: f64,
    inp_p75: f64,
    inp_p95: f64,
    cls_p50: f64,
    cls_p75: f64,
    cls_p95: f64,
    fcp_p50: f64,
    fcp_p75: f64,
    fcp_p95: f64,
    ttfb_p50: f64,
    ttfb_p75: f64,
    ttfb_p95: f64,
    count: i64,
}

async fn performance_stats(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let metric = map_cwv_metric(raw.get("metric").map(String::as_str))
        .ok_or_else(|| ApiError::bad_request("Invalid performance metric"))?;

    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT
            coalesce(percentile_cont(0.5) WITHIN GROUP (ORDER BY website_event.lcp)::double precision, 0) AS lcp_p50,
            coalesce(percentile_cont(0.75) WITHIN GROUP (ORDER BY website_event.lcp)::double precision, 0) AS lcp_p75,
            coalesce(percentile_cont(0.95) WITHIN GROUP (ORDER BY website_event.lcp)::double precision, 0) AS lcp_p95,
            coalesce(percentile_cont(0.5) WITHIN GROUP (ORDER BY website_event.inp)::double precision, 0) AS inp_p50,
            coalesce(percentile_cont(0.75) WITHIN GROUP (ORDER BY website_event.inp)::double precision, 0) AS inp_p75,
            coalesce(percentile_cont(0.95) WITHIN GROUP (ORDER BY website_event.inp)::double precision, 0) AS inp_p95,
            coalesce(percentile_cont(0.5) WITHIN GROUP (ORDER BY website_event.cls)::double precision, 0) AS cls_p50,
            coalesce(percentile_cont(0.75) WITHIN GROUP (ORDER BY website_event.cls)::double precision, 0) AS cls_p75,
            coalesce(percentile_cont(0.95) WITHIN GROUP (ORDER BY website_event.cls)::double precision, 0) AS cls_p95,
            coalesce(percentile_cont(0.5) WITHIN GROUP (ORDER BY website_event.fcp)::double precision, 0) AS fcp_p50,
            coalesce(percentile_cont(0.75) WITHIN GROUP (ORDER BY website_event.fcp)::double precision, 0) AS fcp_p75,
            coalesce(percentile_cont(0.95) WITHIN GROUP (ORDER BY website_event.fcp)::double precision, 0) AS fcp_p95,
            coalesce(percentile_cont(0.5) WITHIN GROUP (ORDER BY website_event.ttfb)::double precision, 0) AS ttfb_p50,
            coalesce(percentile_cont(0.75) WITHIN GROUP (ORDER BY website_event.ttfb)::double precision, 0) AS ttfb_p75,
            coalesce(percentile_cont(0.95) WITHIN GROUP (ORDER BY website_event.ttfb)::double precision, 0) AS ttfb_p95,
            count(website_event.{metric})::bigint AS count
         FROM website_event"
    ));
    if q.needs_session_join() {
        qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    qb.push(" WHERE website_event.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND website_event.event_type = 5 AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    push_event_filters(&mut qb, &q);

    let r: PerfStatsRow = qb.build_query_as().fetch_one(&state.db).await?;

    Ok(Json(json!({
        "lcp": MetricPercentiles { p50: r.lcp_p50, p75: r.lcp_p75, p95: r.lcp_p95 },
        "inp": MetricPercentiles { p50: r.inp_p50, p75: r.inp_p75, p95: r.inp_p95 },
        "cls": MetricPercentiles { p50: r.cls_p50, p75: r.cls_p75, p95: r.cls_p95 },
        "fcp": MetricPercentiles { p50: r.fcp_p50, p75: r.fcp_p75, p95: r.fcp_p95 },
        "ttfb": MetricPercentiles { p50: r.ttfb_p50, p75: r.ttfb_p75, p95: r.ttfb_p95 },
        "count": r.count,
    })))
}

async fn performance_chart(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let metric = map_cwv_metric(raw.get("metric").map(String::as_str))
        .ok_or_else(|| ApiError::bad_request("Invalid performance metric"))?;
    let bucket = date_trunc_sql("website_event.created_at", q.unit, &q.timezone);

    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT
            {bucket} AS t,
            coalesce(percentile_cont(0.5) WITHIN GROUP (ORDER BY website_event.{metric})::double precision, 0) AS p50,
            coalesce(percentile_cont(0.75) WITHIN GROUP (ORDER BY website_event.{metric})::double precision, 0) AS p75,
            coalesce(percentile_cont(0.95) WITHIN GROUP (ORDER BY website_event.{metric})::double precision, 0) AS p95,
            count(website_event.{metric})::bigint AS count
         FROM website_event"
    ));
    if q.needs_session_join() {
        qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    qb.push(" WHERE website_event.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND website_event.event_type = 5 AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    push_event_filters(&mut qb, &q);
    qb.push(" GROUP BY 1 ORDER BY 1");

    let rows: Vec<(String, f64, f64, f64, i64)> = qb.build_query_as().fetch_all(&state.db).await?;
    let chart: Vec<Value> = rows
        .into_iter()
        .map(|(t, p50, p75, p95, count)| json!({ "t": t, "p50": p50, "p75": p75, "p95": p95, "count": count }))
        .collect();
    Ok(Json(json!({ "chart": chart })))
}

async fn performance_metrics(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let metric = map_cwv_metric(raw.get("metric").map(String::as_str))
        .ok_or_else(|| ApiError::bad_request("Invalid performance metric"))?;
    let dim = raw.get("type").map(String::as_str).unwrap_or("path");
    let (tbl, col) = map_column(dim)
        .ok_or_else(|| ApiError::bad_request(format!("Invalid performance metric dimension '{dim}'")))?;

    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT
            coalesce({tbl}.{col}::text, '') AS name,
            coalesce(percentile_cont(0.5) WITHIN GROUP (ORDER BY website_event.{metric})::double precision, 0) AS p50,
            coalesce(percentile_cont(0.75) WITHIN GROUP (ORDER BY website_event.{metric})::double precision, 0) AS p75,
            coalesce(percentile_cont(0.95) WITHIN GROUP (ORDER BY website_event.{metric})::double precision, 0) AS p95,
            count(website_event.{metric})::bigint AS count
         FROM website_event"
    ));
    if tbl == "session" || q.needs_session_join() {
        qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    qb.push(" WHERE website_event.website_id = ");
    qb.push_bind(website_id);
    qb.push(" AND website_event.event_type = 5 AND website_event.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    push_event_filters(&mut qb, &q);
    qb.push(format!(
        " AND coalesce({tbl}.{col}::text, '') != '' GROUP BY 1 ORDER BY p75 DESC LIMIT "
    ));
    qb.push_bind(q.limit);

    let rows: Vec<(String, f64, f64, f64, i64)> = qb.build_query_as().fetch_all(&state.db).await?;
    Ok(Json(
        rows.into_iter()
            .map(|(name, p50, p75, p95, count)| json!({ "name": name, "p50": p50, "p75": p75, "p95": p95, "count": count }))
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitelists_cwv_and_utm_columns() {
        assert_eq!(map_cwv_metric(None), Some("lcp"));
        assert_eq!(map_cwv_metric(Some("ttfb")), Some("ttfb"));
        assert_eq!(map_cwv_metric(Some("bad")), None);
        assert_eq!(map_utm_column("utmSource"), Some("utm_source"));
        assert_eq!(map_utm_column("utm_campaign"), Some("utm_campaign"));
        assert_eq!(map_utm_column("evil"), None);
    }
}
