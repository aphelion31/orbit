use std::net::IpAddr;
use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Utc};
use orbit_tool_veyra::{VeyraIpIntel, is_local_or_private_ip};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};

use crate::{access, bridge::OrbitState};

pub const RETENTION_DAYS: i64 = 7;
pub const MAX_TABLE_BYTES: i64 = 10 * 1024 * 1024;
const TARGET_LIVE_BYTES: i64 = 8 * 1024 * 1024;

const VALID_EVENTS: &[&str] = &[
    "login_success",
    "login_failed",
    "mfa_challenge",
    "impersonate",
    "stop_impersonate",
    "sign_out",
];

#[derive(Clone, Debug)]
pub struct LoginLogInput {
    pub email: String,
    pub user_name: Option<String>,
    pub event: &'static str,
    pub method: &'static str,
    pub status_code: u16,
    pub reason: Option<String>,
    pub ip_address: String,
    pub user_agent: String,
    pub meta: Value,
}

#[derive(Debug, Default, Deserialize)]
pub struct LoginLogsQuery {
    pub limit: Option<i64>,
    pub q: Option<String>,
    pub event: Option<String>,
}

pub fn routes() -> Router<OrbitState> {
    Router::new().route("/admin/login-logs", get(list_login_logs).delete(clear_login_logs))
}

pub async fn ensure_schema(pulsar_db: &PgPool) -> anyhow::Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS orbit_login_logs (
            id BIGSERIAL PRIMARY KEY,
            email TEXT NOT NULL DEFAULT '',
            user_name TEXT,
            event TEXT NOT NULL,
            method TEXT NOT NULL,
            status_code SMALLINT NOT NULL DEFAULT 200,
            reason TEXT,
            ip_address TEXT NOT NULL DEFAULT '',
            user_agent TEXT NOT NULL DEFAULT '',
            browser TEXT,
            os TEXT,
            device TEXT,
            country TEXT,
            country_code TEXT,
            city TEXT,
            subdivision TEXT,
            latitude DOUBLE PRECISION,
            longitude DOUBLE PRECISION,
            time_zone TEXT,
            asn TEXT,
            asn_org TEXT,
            asn_type TEXT,
            is_vpn BOOLEAN NOT NULL DEFAULT FALSE,
            is_proxy BOOLEAN NOT NULL DEFAULT FALSE,
            is_tor BOOLEAN NOT NULL DEFAULT FALSE,
            is_hosting BOOLEAN NOT NULL DEFAULT FALSE,
            is_abuser BOOLEAN NOT NULL DEFAULT FALSE,
            is_satellite BOOLEAN NOT NULL DEFAULT FALSE,
            is_bogon BOOLEAN NOT NULL DEFAULT FALSE,
            veyra_source TEXT,
            meta JSONB NOT NULL DEFAULT '{}'::jsonb,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .execute(pulsar_db)
    .await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_orbit_login_logs_created_at
         ON orbit_login_logs (created_at DESC, id DESC)",
    )
    .execute(pulsar_db)
    .await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_orbit_login_logs_email_created
         ON orbit_login_logs (lower(email), created_at DESC)",
    )
    .execute(pulsar_db)
    .await?;

    Ok(())
}

fn parse_clean_ip(raw: &str) -> Option<IpAddr> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        return Some(ip);
    }
    if let Some(rest) = trimmed.strip_prefix('[')
        && let Some((host, _)) = rest.split_once(']')
    {
        return host.parse::<IpAddr>().ok();
    }
    // Strip IPv4 host:port while leaving unbracketed IPv6 intact (which has multiple colons).
    if trimmed.bytes().filter(|&b| b == b':').count() == 1
        && let Some((host, _)) = trimmed.split_once(':')
    {
        return host.parse::<IpAddr>().ok();
    }
    None
}

/// Extract best client IP from CDN/reverse-proxy headers, falling back to socket peer.
pub fn extract_client_ip(headers: &HeaderMap) -> String {
    for hdr_name in ["cf-connecting-ip", "true-client-ip"] {
        if let Some(ip) = headers
            .get(hdr_name)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_clean_ip)
        {
            return ip.to_string();
        }
    }

    if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        let mut first_valid: Option<IpAddr> = None;
        for part in xff.split(',') {
            if let Some(ip) = parse_clean_ip(part) {
                if !is_local_or_private_ip(ip) {
                    return ip.to_string();
                }
                if first_valid.is_none() {
                    first_valid = Some(ip);
                }
            }
        }
        if let Some(ip) = first_valid {
            return ip.to_string();
        }
    }

    for hdr_name in ["x-real-ip", saturn::web::PEER_HEADER] {
        if let Some(ip) = headers
            .get(hdr_name)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_clean_ip)
        {
            return ip.to_string();
        }
    }

    String::new()
}

pub fn extract_user_agent(headers: &HeaderMap) -> String {
    headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .unwrap_or("")
        .chars()
        .take(512)
        .collect()
}

pub fn parse_user_agent(ua: &str) -> (Option<&'static str>, Option<&'static str>, Option<&'static str>) {
    if ua.trim().is_empty() {
        return (None, None, None);
    }

    let lower = ua.to_ascii_lowercase();

    let browser = if ua.contains("Edg/") || ua.contains("EdgiOS/") || ua.contains("Edge/") {
        Some("Edge")
    } else if ua.contains("OPR/") || ua.contains("Opera/") {
        Some("Opera")
    } else if ua.contains("Firefox/") || ua.contains("FxiOS/") {
        Some("Firefox")
    } else if ua.contains("Chrome/") || ua.contains("Chromium/") || ua.contains("CriOS/") {
        Some("Chrome")
    } else if ua.contains("Safari/") && ua.contains("Version/") {
        Some("Safari")
    } else if lower.contains("curl/") {
        Some("curl")
    } else {
        None
    };

    let os = if ua.contains("iPhone OS") || ua.contains("CPU OS") || ua.contains("iPad; CPU") {
        Some("iOS")
    } else if ua.contains("Android") {
        Some("Android")
    } else if ua.contains("Windows") {
        Some("Windows")
    } else if ua.contains("CrOS") {
        Some("ChromeOS")
    } else if ua.contains("Mac OS X") || ua.contains("Macintosh") {
        Some("macOS")
    } else if ua.contains("Linux") {
        Some("Linux")
    } else {
        None
    };

    let device = if lower.contains("bot")
        || lower.contains("spider")
        || lower.contains("crawl")
        || lower.contains("curl/")
        || lower.contains("wget/")
        || lower.contains("python-requests")
        || lower.contains("httpx/")
    {
        Some("bot")
    } else if lower.contains("ipad")
        || lower.contains("tablet")
        || (lower.contains("android") && !lower.contains("mobile"))
    {
        Some("tablet")
    } else if lower.contains("iphone")
        || lower.contains("ipod")
        || lower.contains("mobile")
        || lower.contains("android")
    {
        Some("mobile")
    } else {
        Some("desktop")
    };

    (browser, os, device)
}

fn percent_decode_form(raw: &str) -> String {
    let mut bytes = Vec::with_capacity(raw.len());
    let src = raw.as_bytes();
    let mut i = 0;
    while i < src.len() {
        match src[i] {
            b'+' => {
                bytes.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < src.len() => {
                let hex = &raw[i + 1..i + 3];
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    bytes.push(val);
                    i += 3;
                } else {
                    bytes.push(b'%');
                    i += 1;
                }
            }
            b => {
                bytes.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn extract_form_email(bytes: &[u8]) -> String {
    let Ok(body) = std::str::from_utf8(bytes) else {
        return String::new();
    };
    for pair in body.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if percent_decode_form(k).eq_ignore_ascii_case("email") {
            return percent_decode_form(v).trim().to_string();
        }
    }
    String::new()
}

pub fn spawn_record(st: OrbitState, input: LoginLogInput) {
    tokio::spawn(async move {
        record_inner(st, input).await;
    });
}

async fn record_inner(st: OrbitState, input: LoginLogInput) {
    let email = input.email.trim().to_ascii_lowercase();
    let (event, method): (&str, &str) = if input.event == "sso_sync" {
        let recent_login: bool = sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1 FROM orbit_login_logs
                WHERE lower(email) = $1
                  AND ip_address = $2
                  AND event = 'login_success'
                  AND created_at > now() - interval '15 seconds'
            )",
        )
        .bind(&email)
        .bind(&input.ip_address)
        .fetch_one(&st.pulsar.db)
        .await
        .unwrap_or(false);
        if recent_login {
            return;
        }
        ("login_success", "sso")
    } else {
        (input.event, input.method)
    };

    let intel: Option<VeyraIpIntel> = if input.ip_address.is_empty() {
        None
    } else {
        st.veyra.lookup_ip(&input.ip_address).await
    };

    let user_name = match input.user_name.filter(|s| !s.trim().is_empty()) {
        Some(name) => Some(name.trim().to_string()),
        None if !email.is_empty() => sqlx::query_scalar::<_, Option<String>>(
            "SELECT NULLIF(TRIM(name), '') FROM users WHERE lower(email) = $1 ORDER BY id ASC LIMIT 1",
        )
        .bind(&email)
        .fetch_optional(&st.pulsar.db)
        .await
        .ok()
        .flatten()
        .flatten(),
        None => None,
    };

    let (browser, os, device) = parse_user_agent(&input.user_agent);
    let i_ref = intel.as_ref();

    let inserted_id: Result<i64, _> = sqlx::query_scalar(
        "INSERT INTO orbit_login_logs (
            email, user_name, event, method, status_code, reason,
            ip_address, user_agent, browser, os, device,
            country, country_code, city, subdivision, latitude, longitude, time_zone,
            asn, asn_org, asn_type,
            is_vpn, is_proxy, is_tor, is_hosting, is_abuser, is_satellite, is_bogon,
            veyra_source, meta
         ) VALUES (
            $1, $2, $3, $4, $5, $6,
            $7, $8, $9, $10, $11,
            $12, $13, $14, $15, $16, $17, $18,
            $19, $20, $21,
            $22, $23, $24, $25, $26, $27, $28,
            $29, $30
         ) RETURNING id",
    )
    .bind(&email)
    .bind(user_name.as_deref())
    .bind(event)
    .bind(method)
    .bind(i16::try_from(input.status_code).unwrap_or(500))
    .bind(input.reason.as_deref())
    .bind(&input.ip_address)
    .bind(&input.user_agent)
    .bind(browser)
    .bind(os)
    .bind(device)
    .bind(i_ref.and_then(|x| x.country.as_deref()))
    .bind(i_ref.and_then(|x| x.country_code.as_deref()))
    .bind(i_ref.and_then(|x| x.city.as_deref()))
    .bind(i_ref.and_then(|x| x.subdivision.as_deref()))
    .bind(i_ref.and_then(|x| x.latitude))
    .bind(i_ref.and_then(|x| x.longitude))
    .bind(i_ref.and_then(|x| x.time_zone.as_deref()))
    .bind(i_ref.and_then(|x| x.asn.as_deref()))
    .bind(i_ref.and_then(|x| x.asn_org.as_deref()))
    .bind(i_ref.and_then(|x| x.asn_type.as_deref()))
    .bind(i_ref.is_some_and(|x| x.is_vpn))
    .bind(i_ref.is_some_and(|x| x.is_proxy))
    .bind(i_ref.is_some_and(|x| x.is_tor))
    .bind(i_ref.is_some_and(|x| x.is_hosting))
    .bind(i_ref.is_some_and(|x| x.is_abuser))
    .bind(i_ref.is_some_and(|x| x.is_satellite))
    .bind(i_ref.is_some_and(|x| x.is_bogon))
    .bind(i_ref.and_then(|x| x.source.as_deref()))
    .bind(input.meta)
    .fetch_one(&st.pulsar.db)
    .await;

    match inserted_id {
        Ok(id) if id % 25 == 0 => prune_logs(&st.pulsar.db).await,
        Ok(_) => {}
        Err(err) => tracing::warn!(error = %err, %email, event, "failed to record orbit login log"),
    }
}

pub async fn prune_logs(db: &PgPool) {
    if let Err(err) =
        sqlx::query("DELETE FROM orbit_login_logs WHERE created_at < now() - ($1::bigint * interval '1 day')")
            .bind(RETENTION_DAYS)
            .execute(db)
            .await
    {
        tracing::warn!(error = %err, "failed time-based prune on orbit_login_logs");
        return;
    }

    let total_bytes: i64 = sqlx::query_scalar("SELECT COALESCE(pg_total_relation_size('orbit_login_logs')::bigint, 0)")
        .fetch_one(db)
        .await
        .unwrap_or(0);

    if total_bytes < MAX_TABLE_BYTES {
        return;
    }

    for _ in 0..4 {
        let live_bytes: i64 =
            sqlx::query_scalar("SELECT COALESCE(SUM(pg_column_size(t))::bigint, 0) FROM orbit_login_logs t")
                .fetch_one(db)
                .await
                .unwrap_or(0);
        if live_bytes < TARGET_LIVE_BYTES {
            break;
        }
        let del = sqlx::query(
            "DELETE FROM orbit_login_logs
             WHERE id IN (
                 SELECT id FROM orbit_login_logs
                 ORDER BY id ASC
                 LIMIT GREATEST(50, (SELECT COUNT(*) / 4 FROM orbit_login_logs))
             )",
        )
        .execute(db)
        .await;
        if let Err(err) = del {
            tracing::warn!(error = %err, "failed size-cap prune on orbit_login_logs");
            break;
        }
    }

    if let Err(err) = sqlx::query("VACUUM orbit_login_logs").execute(db).await {
        tracing::debug!(error = %err, "vacuum orbit_login_logs skipped");
    }
}

pub fn spawn_cleanup_loop(pulsar_db: PgPool) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            prune_logs(&pulsar_db).await;
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });
}

pub(crate) async fn clear_login_logs(
    State(st): State<OrbitState>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<Response, pulsar::common::ApiError> {
    let (mut parts, _) = req.into_parts();
    access::require_superadmin(&st, &mut parts).await?;

    let deleted: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM orbit_login_logs")
        .fetch_one(&st.pulsar.db)
        .await?;
    sqlx::query("TRUNCATE TABLE orbit_login_logs RESTART IDENTITY")
        .execute(&st.pulsar.db)
        .await?;

    let mut res = Json(json!({
        "cleared": true,
        "deleted": deleted,
    }))
    .into_response();
    let hdrs = res.headers_mut();
    hdrs.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, private"));
    hdrs.insert(header::VARY, HeaderValue::from_static("Cookie"));
    Ok(res)
}

pub(crate) async fn list_login_logs(
    State(st): State<OrbitState>,
    Query(query): Query<LoginLogsQuery>,
    req: axum::http::Request<axum::body::Body>,
) -> Result<Response, pulsar::common::ApiError> {
    let (mut parts, _) = req.into_parts();
    access::require_superadmin(&st, &mut parts).await?;

    let limit = query.limit.unwrap_or(100).clamp(1, 500);
    let event_filter = query
        .event
        .as_deref()
        .map(str::trim)
        .filter(|e| VALID_EVENTS.contains(e))
        .map(str::to_string);
    let search_pattern = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{s}%"));

    let rows = sqlx::query(
        "SELECT id, email, user_name, event, method, status_code, reason,
                ip_address, user_agent, browser, os, device,
                country, country_code, city, subdivision,
                latitude, longitude, time_zone,
                asn, asn_org, asn_type,
                is_vpn, is_proxy, is_tor, is_hosting, is_abuser, is_satellite, is_bogon,
                veyra_source, meta, created_at
         FROM orbit_login_logs
         WHERE ($1::text IS NULL OR event = $1)
           AND (
             $2::text IS NULL
             OR email ILIKE $2
             OR COALESCE(user_name, '') ILIKE $2
             OR ip_address ILIKE $2
             OR COALESCE(city, '') ILIKE $2
             OR COALESCE(country, '') ILIKE $2
             OR COALESCE(asn_org, '') ILIKE $2
             OR COALESCE(asn, '') ILIKE $2
           )
         ORDER BY created_at DESC, id DESC
         LIMIT $3",
    )
    .bind(event_filter.as_deref())
    .bind(search_pattern.as_deref())
    .bind(limit)
    .fetch_all(&st.pulsar.db)
    .await?;

    let logs: Vec<Value> = rows
        .iter()
        .map(|row| {
            let created_at: DateTime<Utc> = row.get("created_at");
            let status_code: i16 = row.get("status_code");
            json!({
                "id": row.get::<i64, _>("id"),
                "email": row.get::<String, _>("email"),
                "user_name": row.get::<Option<String>, _>("user_name"),
                "event": row.get::<String, _>("event"),
                "method": row.get::<String, _>("method"),
                "status_code": status_code,
                "reason": row.get::<Option<String>, _>("reason"),
                "ip_address": row.get::<String, _>("ip_address"),
                "user_agent": row.get::<String, _>("user_agent"),
                "browser": row.get::<Option<String>, _>("browser"),
                "os": row.get::<Option<String>, _>("os"),
                "device": row.get::<Option<String>, _>("device"),
                "country": row.get::<Option<String>, _>("country"),
                "country_code": row.get::<Option<String>, _>("country_code"),
                "city": row.get::<Option<String>, _>("city"),
                "subdivision": row.get::<Option<String>, _>("subdivision"),
                "latitude": row.get::<Option<f64>, _>("latitude"),
                "longitude": row.get::<Option<f64>, _>("longitude"),
                "time_zone": row.get::<Option<String>, _>("time_zone"),
                "asn": row.get::<Option<String>, _>("asn"),
                "asn_org": row.get::<Option<String>, _>("asn_org"),
                "asn_type": row.get::<Option<String>, _>("asn_type"),
                "is_vpn": row.get::<bool, _>("is_vpn"),
                "is_proxy": row.get::<bool, _>("is_proxy"),
                "is_tor": row.get::<bool, _>("is_tor"),
                "is_hosting": row.get::<bool, _>("is_hosting"),
                "is_abuser": row.get::<bool, _>("is_abuser"),
                "is_satellite": row.get::<bool, _>("is_satellite"),
                "is_bogon": row.get::<bool, _>("is_bogon"),
                "veyra_source": row.get::<Option<String>, _>("veyra_source"),
                "meta": row.get::<Value, _>("meta"),
                "created_at": created_at.to_rfc3339(),
            })
        })
        .collect();

    let summary_row: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT
            COUNT(*)::bigint,
            COUNT(*) FILTER (WHERE event = 'login_success')::bigint,
            COUNT(*) FILTER (WHERE event = 'login_failed')::bigint,
            COUNT(DISTINCT NULLIF(ip_address, ''))::bigint,
            COUNT(*) FILTER (WHERE is_vpn OR is_proxy OR is_tor OR is_abuser)::bigint
         FROM orbit_login_logs
         WHERE created_at >= now() - interval '24 hours'",
    )
    .fetch_one(&st.pulsar.db)
    .await?;

    let table_size_bytes: i64 =
        sqlx::query_scalar("SELECT COALESCE(pg_total_relation_size('orbit_login_logs')::bigint, 0)")
            .fetch_one(&st.pulsar.db)
            .await
            .unwrap_or(0);

    let mut res = Json(json!({
        "logs": logs,
        "summary": {
            "total_24h": summary_row.0,
            "success_24h": summary_row.1,
            "failed_24h": summary_row.2,
            "unique_ips_24h": summary_row.3,
            "flagged_24h": summary_row.4,
            "veyra_configured": st.veyra.is_configured(),
            "table_size_bytes": table_size_bytes,
            "max_size_bytes": MAX_TABLE_BYTES,
            "retention_days": RETENTION_DAYS,
        }
    }))
    .into_response();
    let hdrs = res.headers_mut();
    hdrs.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, private"));
    hdrs.insert(header::VARY, HeaderValue::from_static("Cookie"));
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use std::sync::Arc;

    #[test]
    fn extract_client_ip_precedence_and_port_stripping() {
        let mut h = HeaderMap::new();
        h.insert("cf-connecting-ip", HeaderValue::from_static("203.0.113.9"));
        h.insert("x-forwarded-for", HeaderValue::from_static("10.0.0.1, 198.51.100.7"));
        h.insert("x-real-ip", HeaderValue::from_static("127.0.0.1"));
        assert_eq!(extract_client_ip(&h), "203.0.113.9");

        let mut h_xff = HeaderMap::new();
        h_xff.insert(
            "x-forwarded-for",
            HeaderValue::from_static("127.0.0.1, 10.0.0.5, 1.1.1.1:443"),
        );
        h_xff.insert("x-real-ip", HeaderValue::from_static("172.16.0.2"));
        assert_eq!(extract_client_ip(&h_xff), "1.1.1.1");

        let mut h_v6 = HeaderMap::new();
        h_v6.insert(
            "x-forwarded-for",
            HeaderValue::from_static("10.0.0.1, [2606:4700:4700::1111]:8443"),
        );
        assert_eq!(extract_client_ip(&h_v6), "2606:4700:4700::1111");

        let mut h_peer = HeaderMap::new();
        h_peer.insert(saturn::web::PEER_HEADER, HeaderValue::from_static("192.168.10.22"));
        assert_eq!(extract_client_ip(&h_peer), "192.168.10.22");
    }

    #[test]
    fn extract_form_email_and_user_agent_parsing() {
        let body = b"csrf=abc&email=admin%2Btest%40circleit.dev&password=secret";
        assert_eq!(extract_form_email(body), "admin+test@circleit.dev");

        assert_eq!(
            parse_user_agent(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
            ),
            (Some("Chrome"), Some("macOS"), Some("desktop"))
        );
        assert_eq!(
            parse_user_agent(
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1"
            ),
            (Some("Safari"), Some("iOS"), Some("mobile"))
        );
        assert_eq!(parse_user_agent("curl/8.7.1"), (Some("curl"), None, Some("bot")));
    }

    #[tokio::test]
    async fn login_logs_endpoint_rejects_unauthenticated() {
        let pulsar_db = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/db_orbit_pulsar")
            .expect("lazy pulsar pool");
        let saturn_db = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/db_orbit_saturn")
            .expect("lazy saturn pool");
        let venus_db = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/db_orbit_venus")
            .expect("lazy venus pool");
        let saturn_cfg = Arc::new(saturn::common::Config {
            cookie_secure: false,
            web_url: "http://localhost:3000".into(),
            secret_key: "test-key".into(),
            web_dir: "web/apps/saturn".into(),
            storage_dir: "storage/saturn".into(),
            file_size_limit: 5_242_880,
            live_server_secret_key: None,
        });
        let venus_cfg = Arc::new(venus::common::Config {
            database_url: String::new(),
            bind: "127.0.0.1:0".into(),
            app_secret: "test-key".into(),
            derived_secret: venus::crypto::derive_secret("test-key"),
            web_url: "http://localhost:3000".into(),
            db_pool: 5,
            two_factor_encryption_key: None,
            disable_login: false,
            disable_bot_check: false,
            disable_ip_collection: false,
            skip_location_headers: false,
            ignore_ips: vec![],
            ignore_hostnames: vec![],
            ignore_asns: vec![],
            client_ip_header: None,
            trusted_proxy_presets: vec![],
            num_proxies: None,
            trusted_proxies: vec![],
            veyra_base_url: None,
            veyra_api_key: None,
            salt_rotation: "month".into(),
            tracker_script_names: vec![],
            collect_api_endpoint: Some("/apps/venus/api/send".into()),
            mcp_enabled: false,
            web_dir: "web/apps/venus/build/client".into(),
        });
        let klyro_db = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/db_orbit_klyro")
            .expect("lazy klyro pool");
        let veyra_cfg = Arc::new(orbit_tool_veyra::VeyraConfig::from_env());
        let klyro = orbit_tool_klyro::KlyroState::new(
            klyro_db,
            orbit_tool_klyro::KlyroConfig::from_lookup(|_| None),
            veyra_cfg.clone(),
        );
        let st = OrbitState {
            pulsar: pulsar::common::AppState {
                db: pulsar_db,
                hub: pulsar::cable::Hub::default(),
                public_dir: "web/apps/pulsar/build/client".into(),
                frontend_url: "http://localhost:3000".into(),
            },
            saturn: saturn::common::AppState {
                db: saturn_db,
                cfg: saturn_cfg,
            },
            mercury: mercury::AppState::new(None, "db_orbit_mercury".into(), "web/apps/mercury".into(), None),
            venus: venus::common::AppState {
                db: venus_db,
                config: venus_cfg,
                geoip: Default::default(),
            },
            veyra: veyra_cfg,
            polaris: Arc::new(orbit_tool_polaris::PolarisConfig::from_env()),
            relay: Arc::new(orbit_tool_relay::RelayConfig::from_env()),
            strata: Arc::new(orbit_tool_strata::StrataConfig::from_env()),
            zenith: Arc::new(orbit_tool_zenith::ZenithConfig::from_env()),
            klyro,
            db_meta: crate::databases::DbMeta::default(),
        };

        let req = axum::http::Request::builder()
            .uri("/api/v1/orbit/admin/login-logs")
            .body(axum::body::Body::empty())
            .expect("empty req");
        let res = list_login_logs(State(st.clone()), Query(LoginLogsQuery::default()), req).await;
        match res {
            Err(pulsar::common::ApiError(code, _)) => assert_eq!(code, StatusCode::UNAUTHORIZED),
            other => panic!("expected 401 unauthorized, got {other:?}"),
        }

        let del_req = axum::http::Request::builder()
            .method("DELETE")
            .uri("/api/v1/orbit/admin/login-logs")
            .body(axum::body::Body::empty())
            .expect("empty del req");
        let del_res = clear_login_logs(State(st), del_req).await;
        match del_res {
            Err(pulsar::common::ApiError(code, _)) => assert_eq!(code, StatusCode::UNAUTHORIZED),
            other => panic!("expected 401 unauthorized on DELETE, got {other:?}"),
        }
    }
}
