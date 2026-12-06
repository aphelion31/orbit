use axum::{
    Json,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::Response,
};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    KlyroState,
    api::{ApiError, resolve_actor},
    config::normalize_domain_host,
};

#[derive(Deserialize)]
pub struct AnalyticsFilter {
    pub range: Option<String>,
    pub link_id: Option<Uuid>,
    pub domain: Option<String>,
    pub group_by: Option<String>,
    pub limit: Option<i64>,
}

fn parse_range_cutoff(raw: Option<&str>) -> (&'static str, Option<DateTime<Utc>>, &'static str) {
    let now = Utc::now();
    match raw.unwrap_or("30d").trim() {
        "24h" => ("24h", Some(now - Duration::hours(24)), "hour"),
        "7d" => ("7d", Some(now - Duration::days(7)), "day"),
        "90d" => ("90d", Some(now - Duration::days(90)), "day"),
        "all" => ("all", None, "day"),
        _ => ("30d", Some(now - Duration::days(30)), "day"),
    }
}

pub async fn get_summary(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Query(q): Query<AnalyticsFilter>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let (range_label, cutoff, _) = parse_range_cutoff(q.range.as_deref());
    let domain = q
        .domain
        .as_deref()
        .map(normalize_domain_host)
        .filter(|d| !d.is_empty());

    let (clicks, unique_visitors, qr_scans, bot_clicks): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT
            COUNT(*)::bigint,
            COUNT(DISTINCT ip_hash)::bigint,
            COUNT(*) FILTER (WHERE is_qr)::bigint,
            COUNT(*) FILTER (WHERE is_bot)::bigint
         FROM klyro_clicks
         WHERE ($1::timestamptz IS NULL OR clicked_at >= $1)
           AND ($2::uuid IS NULL OR link_id = $2)
           AND ($3::text IS NULL OR lower(domain) = lower($3))",
    )
    .bind(cutoff)
    .bind(q.link_id)
    .bind(domain.as_deref())
    .fetch_one(&st.db)
    .await
    .map_err(ApiError::db)?;

    let (total_links, active_links): (i64, i64) = sqlx::query_as(
        "SELECT
            COUNT(*)::bigint,
            COUNT(*) FILTER (WHERE NOT archived AND disabled_at IS NULL)::bigint
         FROM klyro_links
         WHERE ($1::text IS NULL OR lower(domain) = lower($1))",
    )
    .bind(domain.as_deref())
    .fetch_one(&st.db)
    .await
    .map_err(ApiError::db)?;

    Ok(axum::response::IntoResponse::into_response(Json(json!({
        "range": range_label,
        "clicks": clicks,
        "unique_visitors": unique_visitors,
        "qr_scans": qr_scans,
        "bot_clicks": bot_clicks,
        "total_links": total_links,
        "active_links": active_links,
    }))))
}

pub async fn get_timeseries(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Query(q): Query<AnalyticsFilter>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let (range_label, cutoff, bucket_unit) = parse_range_cutoff(q.range.as_deref());
    let domain = q
        .domain
        .as_deref()
        .map(normalize_domain_host)
        .filter(|d| !d.is_empty());

    let points = query_timeseries_rows(&st, cutoff, q.link_id, domain.as_deref(), bucket_unit).await?;
    Ok(axum::response::IntoResponse::into_response(Json(json!({
        "range": range_label,
        "granularity": bucket_unit,
        "points": points,
    }))))
}

async fn query_timeseries_rows(
    st: &KlyroState,
    cutoff: Option<DateTime<Utc>>,
    link_id: Option<Uuid>,
    domain: Option<&str>,
    granularity: &str,
) -> Result<Vec<Value>, ApiError> {
    let rows = sqlx::query(
        "SELECT
            date_trunc($4, clicked_at) AS bucket,
            COUNT(*)::bigint AS clicks,
            COUNT(DISTINCT ip_hash)::bigint AS unique_visitors,
            COUNT(*) FILTER (WHERE is_qr)::bigint AS qr_scans
         FROM klyro_clicks
         WHERE ($1::timestamptz IS NULL OR clicked_at >= $1)
           AND ($2::uuid IS NULL OR link_id = $2)
           AND ($3::text IS NULL OR lower(domain) = lower($3))
         GROUP BY 1
         ORDER BY 1 ASC",
    )
    .bind(cutoff)
    .bind(link_id)
    .bind(domain)
    .bind(granularity)
    .fetch_all(&st.db)
    .await
    .map_err(ApiError::db)?;

    Ok(rows
        .into_iter()
        .map(|r| {
            let bucket: DateTime<Utc> = r.get("bucket");
            json!({
                "bucket": bucket.to_rfc3339(),
                "clicks": r.get::<i64, _>("clicks"),
                "unique_visitors": r.get::<i64, _>("unique_visitors"),
                "qr_scans": r.get::<i64, _>("qr_scans"),
            })
        })
        .collect())
}

pub async fn get_breakdown(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Query(q): Query<AnalyticsFilter>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let (range_label, cutoff, _) = parse_range_cutoff(q.range.as_deref());
    let domain = q
        .domain
        .as_deref()
        .map(normalize_domain_host)
        .filter(|d| !d.is_empty());
    let limit = q.limit.unwrap_or(12).clamp(1, 100);
    let group_by = q.group_by.as_deref().unwrap_or("country");

    let items = query_breakdown_rows(&st, cutoff, q.link_id, domain.as_deref(), group_by, limit).await?;
    Ok(axum::response::IntoResponse::into_response(Json(json!({
        "range": range_label,
        "group_by": group_by,
        "items": items,
    }))))
}

async fn query_breakdown_rows(
    st: &KlyroState,
    cutoff: Option<DateTime<Utc>>,
    link_id: Option<Uuid>,
    domain: Option<&str>,
    group_by: &str,
    limit: i64,
) -> Result<Vec<Value>, ApiError> {
    let rows: Vec<(String, i64, i64)> = match group_by {
        "city" => {
            sqlx::query_as(
                "SELECT COALESCE(NULLIF(city, ''), 'Unknown') AS dim,
                        COUNT(*)::bigint AS clicks,
                        COUNT(DISTINCT ip_hash)::bigint AS uniq
                 FROM klyro_clicks
                 WHERE ($1::timestamptz IS NULL OR clicked_at >= $1)
                   AND ($2::uuid IS NULL OR link_id = $2)
                   AND ($3::text IS NULL OR lower(domain) = lower($3))
                 GROUP BY 1 ORDER BY 2 DESC, 1 ASC LIMIT $4",
            )
            .bind(cutoff)
            .bind(link_id)
            .bind(domain)
            .bind(limit)
            .fetch_all(&st.db)
            .await
            .map_err(ApiError::db)?
        }
        "device" => {
            sqlx::query_as(
                "SELECT COALESCE(NULLIF(device, ''), 'Unknown'), COUNT(*)::bigint, COUNT(DISTINCT ip_hash)::bigint
                 FROM klyro_clicks
                 WHERE ($1::timestamptz IS NULL OR clicked_at >= $1)
                   AND ($2::uuid IS NULL OR link_id = $2)
                   AND ($3::text IS NULL OR lower(domain) = lower($3))
                 GROUP BY 1 ORDER BY 2 DESC, 1 ASC LIMIT $4",
            )
            .bind(cutoff)
            .bind(link_id)
            .bind(domain)
            .bind(limit)
            .fetch_all(&st.db)
            .await
            .map_err(ApiError::db)?
        }
        "os" => {
            sqlx::query_as(
                "SELECT COALESCE(NULLIF(os, ''), 'Unknown'), COUNT(*)::bigint, COUNT(DISTINCT ip_hash)::bigint
                 FROM klyro_clicks
                 WHERE ($1::timestamptz IS NULL OR clicked_at >= $1)
                   AND ($2::uuid IS NULL OR link_id = $2)
                   AND ($3::text IS NULL OR lower(domain) = lower($3))
                 GROUP BY 1 ORDER BY 2 DESC, 1 ASC LIMIT $4",
            )
            .bind(cutoff)
            .bind(link_id)
            .bind(domain)
            .bind(limit)
            .fetch_all(&st.db)
            .await
            .map_err(ApiError::db)?
        }
        "browser" => {
            sqlx::query_as(
                "SELECT COALESCE(NULLIF(browser, ''), 'Other'), COUNT(*)::bigint, COUNT(DISTINCT ip_hash)::bigint
                 FROM klyro_clicks
                 WHERE ($1::timestamptz IS NULL OR clicked_at >= $1)
                   AND ($2::uuid IS NULL OR link_id = $2)
                   AND ($3::text IS NULL OR lower(domain) = lower($3))
                 GROUP BY 1 ORDER BY 2 DESC, 1 ASC LIMIT $4",
            )
            .bind(cutoff)
            .bind(link_id)
            .bind(domain)
            .bind(limit)
            .fetch_all(&st.db)
            .await
            .map_err(ApiError::db)?
        }
        "referer" => {
            sqlx::query_as(
                "SELECT COALESCE(NULLIF(referer_domain, ''), 'Direct / None'), COUNT(*)::bigint, COUNT(DISTINCT ip_hash)::bigint
                 FROM klyro_clicks
                 WHERE ($1::timestamptz IS NULL OR clicked_at >= $1)
                   AND ($2::uuid IS NULL OR link_id = $2)
                   AND ($3::text IS NULL OR lower(domain) = lower($3))
                 GROUP BY 1 ORDER BY 2 DESC, 1 ASC LIMIT $4",
            )
            .bind(cutoff)
            .bind(link_id)
            .bind(domain)
            .bind(limit)
            .fetch_all(&st.db)
            .await
            .map_err(ApiError::db)?
        }
        "utm_source" => {
            sqlx::query_as(
                "SELECT COALESCE(NULLIF(utm_source, ''), '(none)'), COUNT(*)::bigint, COUNT(DISTINCT ip_hash)::bigint
                 FROM klyro_clicks
                 WHERE ($1::timestamptz IS NULL OR clicked_at >= $1)
                   AND ($2::uuid IS NULL OR link_id = $2)
                   AND ($3::text IS NULL OR lower(domain) = lower($3))
                 GROUP BY 1 ORDER BY 2 DESC, 1 ASC LIMIT $4",
            )
            .bind(cutoff)
            .bind(link_id)
            .bind(domain)
            .bind(limit)
            .fetch_all(&st.db)
            .await
            .map_err(ApiError::db)?
        }
        "utm_campaign" => {
            sqlx::query_as(
                "SELECT COALESCE(NULLIF(utm_campaign, ''), '(none)'), COUNT(*)::bigint, COUNT(DISTINCT ip_hash)::bigint
                 FROM klyro_clicks
                 WHERE ($1::timestamptz IS NULL OR clicked_at >= $1)
                   AND ($2::uuid IS NULL OR link_id = $2)
                   AND ($3::text IS NULL OR lower(domain) = lower($3))
                 GROUP BY 1 ORDER BY 2 DESC, 1 ASC LIMIT $4",
            )
            .bind(cutoff)
            .bind(link_id)
            .bind(domain)
            .bind(limit)
            .fetch_all(&st.db)
            .await
            .map_err(ApiError::db)?
        }
        "link" => {
            sqlx::query_as(
                "SELECT domain || '/' || key, COUNT(*)::bigint, COUNT(DISTINCT ip_hash)::bigint
                 FROM klyro_clicks
                 WHERE ($1::timestamptz IS NULL OR clicked_at >= $1)
                   AND ($2::uuid IS NULL OR link_id = $2)
                   AND ($3::text IS NULL OR lower(domain) = lower($3))
                 GROUP BY 1 ORDER BY 2 DESC, 1 ASC LIMIT $4",
            )
            .bind(cutoff)
            .bind(link_id)
            .bind(domain)
            .bind(limit)
            .fetch_all(&st.db)
            .await
            .map_err(ApiError::db)?
        }
        _ => {
            sqlx::query_as(
                "SELECT COALESCE(NULLIF(country, ''), 'Unknown'), COUNT(*)::bigint, COUNT(DISTINCT ip_hash)::bigint
                 FROM klyro_clicks
                 WHERE ($1::timestamptz IS NULL OR clicked_at >= $1)
                   AND ($2::uuid IS NULL OR link_id = $2)
                   AND ($3::text IS NULL OR lower(domain) = lower($3))
                 GROUP BY 1 ORDER BY 2 DESC, 1 ASC LIMIT $4",
            )
            .bind(cutoff)
            .bind(link_id)
            .bind(domain)
            .bind(limit)
            .fetch_all(&st.db)
            .await
            .map_err(ApiError::db)?
        }
    };

    Ok(rows
        .into_iter()
        .map(|(label, clicks, unique_visitors)| {
            json!({
                "label": label,
                "clicks": clicks,
                "unique_visitors": unique_visitors,
            })
        })
        .collect())
}

pub async fn get_events(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Query(q): Query<AnalyticsFilter>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let domain = q
        .domain
        .as_deref()
        .map(normalize_domain_host)
        .filter(|d| !d.is_empty());

    let rows = sqlx::query(
        "SELECT id, link_id, domain, key, clicked_at, country, region, city, asn, isp,
                device, os, browser, referer_domain, utm_source, utm_medium, utm_campaign,
                is_qr, is_bot, target_url
         FROM klyro_clicks
         WHERE ($1::uuid IS NULL OR link_id = $1)
           AND ($2::text IS NULL OR lower(domain) = lower($2))
         ORDER BY clicked_at DESC
         LIMIT $3",
    )
    .bind(q.link_id)
    .bind(domain.as_deref())
    .bind(limit)
    .fetch_all(&st.db)
    .await
    .map_err(ApiError::db)?;

    let events: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<i64, _>("id"),
                "link_id": r.get::<Uuid, _>("link_id"),
                "domain": r.get::<String, _>("domain"),
                "key": r.get::<String, _>("key"),
                "clicked_at": r.get::<DateTime<Utc>, _>("clicked_at").to_rfc3339(),
                "country": r.get::<Option<String>, _>("country"),
                "region": r.get::<Option<String>, _>("region"),
                "city": r.get::<Option<String>, _>("city"),
                "asn": r.get::<Option<String>, _>("asn"),
                "isp": r.get::<Option<String>, _>("isp"),
                "device": r.get::<String, _>("device"),
                "os": r.get::<String, _>("os"),
                "browser": r.get::<String, _>("browser"),
                "referer_domain": r.get::<Option<String>, _>("referer_domain"),
                "utm_source": r.get::<Option<String>, _>("utm_source"),
                "utm_medium": r.get::<Option<String>, _>("utm_medium"),
                "utm_campaign": r.get::<Option<String>, _>("utm_campaign"),
                "is_qr": r.get::<bool, _>("is_qr"),
                "is_bot": r.get::<bool, _>("is_bot"),
                "target_url": r.get::<String, _>("target_url"),
            })
        })
        .collect();

    Ok(axum::response::IntoResponse::into_response(Json(json!({ "events": events }))))
}

pub async fn get_public_stats(
    State(st): State<KlyroState>,
    Path((raw_domain, raw_key)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let domain = normalize_domain_host(&raw_domain);
    let key = raw_key.trim();

    let row = sqlx::query(
        "SELECT id, domain, key, title, clicks, last_clicked_at, created_at
         FROM klyro_links
         WHERE lower(domain) = lower($1) AND key = $2 AND public_stats = TRUE AND archived = FALSE
         LIMIT 1",
    )
    .bind(&domain)
    .bind(key)
    .fetch_optional(&st.db)
    .await
    .map_err(ApiError::db)?
    .ok_or_else(|| ApiError::not_found("Public stats are not available for this link"))?;

    let link_id: Uuid = row.get("id");
    let cutoff = Some(Utc::now() - Duration::days(30));
    let timeseries = query_timeseries_rows(&st, cutoff, Some(link_id), None, "day").await?;
    let countries = query_breakdown_rows(&st, cutoff, Some(link_id), None, "country", 8).await?;
    let devices = query_breakdown_rows(&st, cutoff, Some(link_id), None, "device", 6).await?;
    let referrers = query_breakdown_rows(&st, cutoff, Some(link_id), None, "referer", 8).await?;

    Ok(axum::response::IntoResponse::into_response(Json(json!({
        "link": {
            "domain": row.get::<String, _>("domain"),
            "key": row.get::<String, _>("key"),
            "title": row.get::<Option<String>, _>("title"),
            "clicks": row.get::<i64, _>("clicks"),
            "last_clicked_at": row.get::<Option<DateTime<Utc>>, _>("last_clicked_at").map(|t| t.to_rfc3339()),
            "created_at": row.get::<DateTime<Utc>, _>("created_at").to_rfc3339(),
        },
        "timeseries": timeseries,
        "countries": countries,
        "devices": devices,
        "referrers": referrers,
    }))))
}
