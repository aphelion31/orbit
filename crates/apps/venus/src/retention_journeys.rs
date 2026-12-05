use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::{FromRow, Postgres, QueryBuilder};
use uuid::Uuid;

#[derive(Debug, FromRow)]
struct AttributionEventRow {
    session_id: Uuid,
    visit_id: Uuid,
    created_at: chrono::DateTime<chrono::Utc>,
    referrer_domain: Option<String>,
    utm_source: Option<String>,
    utm_medium: Option<String>,
    utm_campaign: Option<String>,
    utm_content: Option<String>,
    utm_term: Option<String>,
    gclid: Option<String>,
    fbclid: Option<String>,
    msclkid: Option<String>,
    ttclid: Option<String>,
    li_fat_id: Option<String>,
    twclid: Option<String>,
}

use crate::{
    auth::RequireAuth,
    common::{ApiError, AppState},
    filters::{AnalyticsQuery, date_trunc_sql, push_event_filters},
    websites::require_website_view,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/websites/{websiteId}/retention", get(website_retention))
        .route("/api/websites/{websiteId}/attribution", get(website_attribution))
        .route("/api/websites/{websiteId}/journeys", get(website_journeys))
}

async fn website_retention(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let day_expr = date_trunc_sql("website_event.created_at", "day", &q.timezone);
    let act_day_expr = date_trunc_sql("we.created_at", "day", &q.timezone);

    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "WITH cohort_items AS (
            SELECT min({day_expr}) AS cohort_date, website_event.session_id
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
    qb.push(format!(
        " GROUP BY website_event.session_id),
          user_activities AS (
            SELECT DISTINCT we.session_id,
                (({act_day_expr})::date - (cohort_items.cohort_date)::date)::int AS day_number
            FROM website_event we
            INNER JOIN cohort_items ON we.session_id = cohort_items.session_id
            WHERE we.website_id = "
    ));
    qb.push_bind(website_id);
    qb.push(" AND we.created_at BETWEEN ");
    qb.push_bind(q.start_date);
    qb.push(" AND ");
    qb.push_bind(q.end_date);
    qb.push(
        "), cohort_size AS (
            SELECT cohort_date, count(*)::bigint AS visitors FROM cohort_items GROUP BY 1
         ), cohort_date AS (
            SELECT c.cohort_date, a.day_number, count(*)::bigint AS visitors
            FROM user_activities a INNER JOIN cohort_items c ON a.session_id = c.session_id
            GROUP BY 1, 2
         )
         SELECT
            cd.cohort_date,
            cd.day_number,
            cs.visitors,
            cd.visitors AS return_visitors,
            CASE WHEN cs.visitors > 0 THEN (cd.visitors::double precision / cs.visitors::double precision) * 100.0 ELSE 0.0 END AS percentage
         FROM cohort_date cd
         INNER JOIN cohort_size cs ON cs.cohort_date = cd.cohort_date
         WHERE cd.day_number >= 0
         ORDER BY 1, 2",
    );

    let rows: Vec<(String, i32, i64, i64, f64)> = qb.build_query_as().fetch_all(&state.db).await?;
    Ok(Json(
        rows.into_iter()
            .map(|(date, day, visitors, return_visitors, percentage)| {
                json!({
                    "date": date,
                    "day": day,
                    "visitors": visitors,
                    "returnVisitors": return_visitors,
                    "percentage": percentage,
                })
            })
            .collect(),
    ))
}

async fn website_attribution(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let model = raw.get("model").map(String::as_str).unwrap_or("first-click");
    let step_type = raw.get("type").map(String::as_str).unwrap_or("path");
    let step = raw.get("step").map(String::as_str).unwrap_or("/");

    let (event_type, step_col) = if step_type == "event" {
        (2_i32, "event_name")
    } else {
        (1_i32, "url_path")
    };

    let mut events_qb = QueryBuilder::<Postgres>::new(
        "SELECT DISTINCT website_event.session_id, max(website_event.created_at) AS max_dt
         FROM website_event",
    );
    if q.needs_session_join() {
        events_qb.push(" INNER JOIN session ON session.session_id = website_event.session_id");
    }
    events_qb.push(" WHERE website_event.website_id = ");
    events_qb.push_bind(website_id);
    events_qb.push(" AND website_event.created_at BETWEEN ");
    events_qb.push_bind(q.start_date);
    events_qb.push(" AND ");
    events_qb.push_bind(q.end_date);
    events_qb.push(" AND website_event.event_type = ");
    events_qb.push_bind(event_type);
    events_qb.push(format!(" AND website_event.{step_col} = "));
    events_qb.push_bind(step);
    push_event_filters(&mut events_qb, &q);
    events_qb.push(" GROUP BY 1");

    let converted_sessions: Vec<(Uuid, chrono::DateTime<chrono::Utc>)> =
        events_qb.build_query_as().fetch_all(&state.db).await?;

    if converted_sessions.is_empty() {
        return Ok(Json(json!({
            "referrer": [],
            "paidAds": [],
            "utm_source": [],
            "utm_medium": [],
            "utm_campaign": [],
            "utm_content": [],
            "utm_term": [],
            "total": { "pageviews": 0, "visitors": 0, "visits": 0 },
        })));
    }

    let first_click = model == "first-click";
    let session_ids: Vec<Uuid> = converted_sessions.iter().map(|s| s.0).collect();
    let total_visitors = session_ids.len() as i64;
    let max_by_session: HashMap<Uuid, chrono::DateTime<chrono::Utc>> = converted_sessions.into_iter().collect();

    let all_events: Vec<AttributionEventRow> = sqlx::query_as(
        "SELECT
            session_id, visit_id, created_at,
            referrer_domain, utm_source, utm_medium, utm_campaign, utm_content, utm_term,
            gclid, fbclid, msclkid, ttclid, li_fat_id, twclid
         FROM website_event
         WHERE website_id = $1
           AND session_id = ANY($2)
           AND created_at BETWEEN $3 AND $4
         ORDER BY session_id, created_at ASC",
    )
    .bind(website_id)
    .bind(&session_ids)
    .bind(q.start_date)
    .bind(q.end_date)
    .fetch_all(&state.db)
    .await?;

    let mut pageviews = 0_i64;
    let mut visits_set = std::collections::HashSet::new();
    let mut chosen: HashMap<Uuid, &AttributionEventRow> = HashMap::new();

    for ev in &all_events {
        pageviews += 1;
        visits_set.insert(ev.visit_id);
        let sid = ev.session_id;
        if first_click {
            chosen.entry(sid).or_insert(ev);
        } else if let Some(&max_dt) = max_by_session.get(&sid)
            && ev.created_at <= max_dt
        {
            chosen.insert(sid, ev);
        }
    }

    let mut referrer: HashMap<String, i64> = HashMap::new();
    let mut paid_ads: HashMap<String, i64> = HashMap::new();
    let mut utm_source: HashMap<String, i64> = HashMap::new();
    let mut utm_medium: HashMap<String, i64> = HashMap::new();
    let mut utm_campaign: HashMap<String, i64> = HashMap::new();
    let mut utm_content: HashMap<String, i64> = HashMap::new();
    let mut utm_term: HashMap<String, i64> = HashMap::new();

    for ev in chosen.values() {
        if let Some(r) = ev.referrer_domain.as_deref().filter(|s| !s.is_empty()) {
            *referrer.entry(r.to_string()).or_insert(0) += 1;
        }
        if let Some(s) = ev.utm_source.as_deref().filter(|s| !s.is_empty()) {
            *utm_source.entry(s.to_string()).or_insert(0) += 1;
        }
        if let Some(m) = ev.utm_medium.as_deref().filter(|s| !s.is_empty()) {
            *utm_medium.entry(m.to_string()).or_insert(0) += 1;
        }
        if let Some(c) = ev.utm_campaign.as_deref().filter(|s| !s.is_empty()) {
            *utm_campaign.entry(c.to_string()).or_insert(0) += 1;
        }
        if let Some(ct) = ev.utm_content.as_deref().filter(|s| !s.is_empty()) {
            *utm_content.entry(ct.to_string()).or_insert(0) += 1;
        }
        if let Some(tm) = ev.utm_term.as_deref().filter(|s| !s.is_empty()) {
            *utm_term.entry(tm.to_string()).or_insert(0) += 1;
        }
        for (label, val) in [
            ("Google Ads", ev.gclid.as_deref()),
            ("Facebook Ads", ev.fbclid.as_deref()),
            ("Microsoft Ads", ev.msclkid.as_deref()),
            ("TikTok Ads", ev.ttclid.as_deref()),
            ("LinkedIn Ads", ev.li_fat_id.as_deref()),
            ("X Ads", ev.twclid.as_deref()),
        ] {
            if val.is_some_and(|v| !v.is_empty()) {
                *paid_ads.entry(label.to_string()).or_insert(0) += 1;
            }
        }
    }

    let to_sorted = |map: HashMap<String, i64>| -> Vec<Value> {
        let mut items: Vec<(String, i64)> = map.into_iter().collect();
        items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        items.truncate(20);
        items
            .into_iter()
            .map(|(name, value)| json!({ "name": name, "value": value }))
            .collect()
    };

    Ok(Json(json!({
        "referrer": to_sorted(referrer),
        "paidAds": to_sorted(paid_ads),
        "utm_source": to_sorted(utm_source),
        "utm_medium": to_sorted(utm_medium),
        "utm_campaign": to_sorted(utm_campaign),
        "utm_content": to_sorted(utm_content),
        "utm_term": to_sorted(utm_term),
        "total": {
            "pageviews": pageviews,
            "visitors": total_visitors,
            "visits": visits_set.len(),
        }
    })))
}

async fn website_journeys(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(raw): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let q = AnalyticsQuery::from_map(&raw)?;
    let steps = raw
        .get("steps")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(5)
        .clamp(2, 7);
    let start_step = raw.get("startStep").map(|s| s.trim()).filter(|s| !s.is_empty());
    let end_step = raw.get("endStep").map(|s| s.trim()).filter(|s| !s.is_empty());

    let mut qb = QueryBuilder::<Postgres>::new(
        "SELECT
            website_event.visit_id,
            CASE WHEN website_event.event_type = 2 THEN coalesce(website_event.event_name, website_event.url_path)
                 ELSE website_event.url_path END AS step_item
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
    qb.push(" AND website_event.event_type IN (1, 2)");
    push_event_filters(&mut qb, &q);
    qb.push(" ORDER BY website_event.visit_id, website_event.created_at ASC");

    let rows: Vec<(Uuid, String)> = qb.build_query_as().fetch_all(&state.db).await?;
    let mut by_visit: HashMap<Uuid, Vec<String>> = HashMap::new();
    for (vid, item) in rows {
        let seq = by_visit.entry(vid).or_default();
        if seq.last() != Some(&item) && seq.len() < steps {
            seq.push(item);
        }
    }

    let mut counts: HashMap<Vec<String>, i64> = HashMap::new();
    for (_, seq) in by_visit {
        if let Some(s) = start_step
            && seq.first().map(String::as_str) != Some(s)
        {
            continue;
        }
        if let Some(e) = end_step
            && seq.last().map(String::as_str) != Some(e)
        {
            continue;
        }
        *counts.entry(seq).or_insert(0) += 1;
    }

    let mut out: Vec<(Vec<String>, i64)> = counts.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out.truncate(500);

    Ok(Json(
        out.into_iter()
            .map(|(items, count)| json!({ "items": items, "count": count }))
            .collect(),
    ))
}
