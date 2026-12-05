use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{Read, Write},
    net::SocketAddr,
    sync::OnceLock,
};

use axum::{
    Json, Router,
    extract::{ConnectInfo, FromRequestParts, Path, Query, State},
    http::{HeaderMap, HeaderValue, header, request::Parts},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use chrono::{DateTime, Datelike, Duration, TimeZone, Utc};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use url::{Url, form_urlencoded};
use uuid::Uuid;

use crate::{
    common::{ApiError, AppState, Config},
    crypto::{create_token, hash_sha512, parse_token, uuid_v5},
    detect::{
        ClientInfo, clean_opt_str, get_client_info, get_ip_address, has_blocked_ip, is_bot, is_ignored_asn,
        truncate_chars,
    },
};

const TRACKER_JS: &str = include_str!("../assets/tracker/script.js");
const RECORDER_JS: &str = include_str!("../assets/tracker/recorder.js");

const TRANSPARENT_GIF: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00,
    0x21, 0xF9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x02,
    0x02, 0x44, 0x01, 0x00, 0x3B,
];

const VISIT_TTL_SECONDS: i64 = 1800;
const MAX_BATCH_SIZE: usize = 20;
const MAX_RECORD_BODY_BYTES: usize = 1_048_576;
const ERROR_QUOTA_PER_MINUTE: i32 = 100;

const EVENT_TYPE_PAGE_VIEW: i32 = 1;
const EVENT_TYPE_CUSTOM_EVENT: i32 = 2;
const EVENT_TYPE_LINK_EVENT: i32 = 3;
const EVENT_TYPE_PIXEL_EVENT: i32 = 4;
const EVENT_TYPE_PERFORMANCE: i32 = 5;

const DATA_TYPE_STRING: i32 = 1;
const DATA_TYPE_NUMBER: i32 = 2;
const DATA_TYPE_BOOLEAN: i32 = 3;
const DATA_TYPE_DATE: i32 = 4;
const DATA_TYPE_ARRAY: i32 = 5;

const REPLAY_FRAGMENT_TYPE: &str = "umami:rrweb-event-fragment";

pub fn routes(config: &Config) -> Router<AppState> {
    let mut router = Router::new()
        .route("/script.js", get(serve_tracker_script))
        .route("/recorder.js", get(serve_recorder_script))
        .route("/api/send", post(collect_send))
        .route("/api/batch", post(collect_batch))
        .route("/api/record", post(collect_record))
        .route("/q/{slug}", get(collect_link))
        .route("/p/{slug}", get(collect_pixel));

    let mut seen_scripts = HashSet::from(["/script.js".to_string(), "/recorder.js".to_string()]);
    for raw_name in &config.tracker_script_names {
        let normalized = if raw_name.starts_with('/') {
            raw_name.clone()
        } else {
            format!("/{raw_name}")
        };
        if seen_scripts.insert(normalized.clone()) {
            router = router.route(&normalized, get(serve_tracker_script));
        }
    }

    if let Some(custom_collect) = config.collect_api_endpoint.as_deref() {
        let normalized = if custom_collect.starts_with('/') {
            custom_collect.to_string()
        } else {
            format!("/{custom_collect}")
        };
        if normalized != "/api/send" && normalized != "/api/batch" && normalized != "/api/record" {
            router = router.route(&normalized, post(collect_send));
        }
    }

    router
}

fn js_response(body: impl Into<axum::body::Body>) -> Response {
    let mut resp = Response::new(body.into());
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/javascript; charset=utf-8"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=3600"));
    resp
}

pub fn render_tracker_script(config: &Config) -> String {
    let host = config.web_url.trim_end_matches('/');
    let endpoint = config.collect_api_endpoint.as_deref().unwrap_or("/apps/venus/api/send");
    TRACKER_JS
        .replace("__COLLECT_API_HOST__", host)
        .replace("__COLLECT_API_ENDPOINT__", endpoint)
}

async fn serve_tracker_script(State(state): State<AppState>) -> Response {
    js_response(render_tracker_script(&state.config))
}

async fn serve_recorder_script() -> Response {
    js_response(RECORDER_JS)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CacheTokenPayload {
    source_id: Uuid,
    session_id: Uuid,
    visit_id: Uuid,
    iat: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    distinct_id: Option<String>,
}

/// Deterministic rotation salt matching Umami's `getSalt`.
pub fn get_salt(rotation: &str, created_at: DateTime<Utc>) -> String {
    match rotation.trim().to_ascii_lowercase().as_str() {
        "day" | "daily" => {
            let key = created_at.format("%Y-%m-%d").to_string();
            hash_sha512(&[&key])
        }
        "week" | "weekly" => {
            let days_from_sun = i64::from(created_at.weekday().num_days_from_sunday());
            let start = (created_at - Duration::days(days_from_sun))
                .format("%Y-%m-%d")
                .to_string();
            hash_sha512(&[&start])
        }
        "month" | "monthly" | "" => {
            let key = created_at.format("%Y-%m-01").to_string();
            hash_sha512(&[&key])
        }
        fixed => hash_sha512(&[fixed]),
    }
}

#[derive(Debug, Clone)]
struct FlattenedField {
    key: String,
    data_type: i32,
    string_value: Option<String>,
    number_value: Option<f64>,
    date_value: Option<DateTime<Utc>>,
}

/// Flatten arbitrary JSON into typed Umami key/value records (`FIELD_LENGTH.dataKey/stringValue = 500`).
fn flatten_json(value: &Value) -> Vec<FlattenedField> {
    let mut out = Vec::new();
    let Some(obj) = value.as_object() else {
        return out;
    };
    flatten_object("", obj, &mut out, 0);
    out
}

fn flatten_object(prefix: &str, obj: &Map<String, Value>, out: &mut Vec<FlattenedField>, depth: usize) {
    if depth > 8 {
        return;
    }
    for (k, v) in obj {
        let key = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        let key = truncate_chars(&key, 500);
        match v {
            Value::Null => {}
            Value::Bool(b) => out.push(FlattenedField {
                key,
                data_type: DATA_TYPE_BOOLEAN,
                string_value: Some(b.to_string()),
                number_value: None,
                date_value: None,
            }),
            Value::Number(n) => {
                let num = n.as_f64();
                let str_val = num.map(|f| {
                    if f.fract() == 0.0 && f.abs() <= 9e15 {
                        format!("{f:.0}")
                    } else {
                        f.to_string()
                    }
                });
                out.push(FlattenedField {
                    key,
                    data_type: DATA_TYPE_NUMBER,
                    string_value: str_val.map(|s| truncate_chars(&s, 500)),
                    number_value: num,
                    date_value: None,
                });
            }
            Value::String(s) => {
                if let Some(dt) = parse_iso_date_string(s) {
                    out.push(FlattenedField {
                        key,
                        data_type: DATA_TYPE_DATE,
                        string_value: Some(truncate_chars(&dt.to_rfc3339(), 500)),
                        number_value: None,
                        date_value: Some(dt),
                    });
                } else {
                    out.push(FlattenedField {
                        key,
                        data_type: DATA_TYPE_STRING,
                        string_value: Some(truncate_chars(s, 500)),
                        number_value: None,
                        date_value: None,
                    });
                }
            }
            Value::Array(arr) => {
                let serialized = Value::Array(arr.clone()).to_string();
                out.push(FlattenedField {
                    key,
                    data_type: DATA_TYPE_ARRAY,
                    string_value: Some(truncate_chars(&serialized, 500)),
                    number_value: None,
                    date_value: None,
                });
            }
            Value::Object(nested) => flatten_object(&key, nested, out, depth + 1),
        }
    }
}

fn parse_iso_date_string(s: &str) -> Option<DateTime<Utc>> {
    if s.len() < 10 || !s.contains('-') {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc));
    }
    None
}

#[derive(Debug, Default)]
struct ParsedUrl {
    path: String,
    query: Option<String>,
    host: Option<String>,
    params: HashMap<String, String>,
}

fn parse_url_parts(raw: &str, max_len: usize) -> ParsedUrl {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ParsedUrl {
            path: "/".to_string(),
            ..Default::default()
        };
    }

    let parsed = Url::parse(trimmed)
        .ok()
        .or_else(|| Url::parse(&format!("https://localhost{}", ensure_leading_slash(trimmed))).ok());

    let Some(url) = parsed else {
        return ParsedUrl {
            path: truncate_chars(trimmed, max_len),
            ..Default::default()
        };
    };

    let path = truncate_chars(url.path(), max_len);
    let query = url
        .query()
        .filter(|q| !q.is_empty())
        .map(|q| truncate_chars(q, max_len));
    let mut params = HashMap::new();
    for (k, v) in url.query_pairs() {
        if !k.is_empty() {
            params.entry(k.to_string()).or_insert_with(|| v.to_string());
        }
    }
    let host = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        url.host_str().map(|h| truncate_chars(h, 500))
    } else {
        None
    };

    ParsedUrl {
        path,
        query,
        host,
        params,
    }
}

fn ensure_leading_slash(s: &str) -> String {
    if s.starts_with('/') {
        s.to_string()
    } else {
        format!("/{s}")
    }
}

fn extract_timestamp(ts_secs: Option<i64>) -> DateTime<Utc> {
    ts_secs
        .and_then(|s| Utc.timestamp_opt(s, 0).single())
        .unwrap_or_else(Utc::now)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendEnvelope {
    #[serde(rename = "type")]
    kind: String,
    payload: Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventPayload {
    website: Uuid,
    #[serde(default)]
    hostname: Option<String>,
    #[serde(default)]
    screen: Option<String>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    referrer: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    tag: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    data: Option<Value>,
    #[serde(default)]
    timestamp: Option<i64>,
    #[serde(default)]
    lcp: Option<f64>,
    #[serde(default)]
    inp: Option<f64>,
    #[serde(default)]
    cls: Option<f64>,
    #[serde(default)]
    fcp: Option<f64>,
    #[serde(default)]
    ttfb: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdentifyPayload {
    website: Uuid,
    #[serde(default)]
    hostname: Option<String>,
    #[serde(default)]
    screen: Option<String>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    data: Option<Value>,
    #[serde(default)]
    timestamp: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ErrorPayload {
    #[allow(dead_code)]
    #[serde(default = "default_error_version")]
    version: u8,
    website: Uuid,
    event_id: Uuid,
    #[allow(dead_code)]
    timestamp: i64,
    name: String,
    message: String,
    #[serde(default)]
    stack: String,
    #[serde(default)]
    handled: bool,
    url: String,
    #[serde(default)]
    release: String,
    #[serde(default = "default_environment")]
    environment: String,
    #[serde(default)]
    tags: HashMap<String, String>,
    #[serde(default)]
    fingerprint: Option<Vec<String>>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    screen: Option<String>,
}

fn default_error_version() -> u8 {
    1
}

fn default_environment() -> String {
    "production".to_string()
}

struct PeerIp(Option<SocketAddr>);

impl<S: Send + Sync> FromRequestParts<S> for PeerIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0)))
    }
}

async fn collect_send(
    State(state): State<AppState>,
    PeerIp(peer): PeerIp,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let envelope: SendEnvelope = serde_json::from_value(body)
        .map_err(|err| ApiError::bad_request(format!("Invalid collection payload: {err}")))?;
    let result = process_send_item(&state, peer, &headers, envelope).await?;
    Ok(Json(result))
}

async fn collect_batch(
    State(state): State<AppState>,
    PeerIp(peer): PeerIp,
    headers: HeaderMap,
    Json(items): Json<Vec<Value>>,
) -> Result<Json<Value>, ApiError> {
    if items.len() > MAX_BATCH_SIZE {
        return Err(ApiError::bad_request(format!(
            "Batch payload exceeds maximum of {MAX_BATCH_SIZE} items"
        )));
    }
    let mut results = Vec::with_capacity(items.len());
    for item in items {
        let envelope: SendEnvelope =
            serde_json::from_value(item).map_err(|err| ApiError::bad_request(format!("Invalid batch item: {err}")))?;
        let out = process_send_item(&state, peer, &headers, envelope).await?;
        results.push(out);
    }
    Ok(Json(Value::Array(results)))
}

async fn process_send_item(
    state: &AppState,
    peer: Option<SocketAddr>,
    headers: &HeaderMap,
    envelope: SendEnvelope,
) -> Result<Value, ApiError> {
    let ip = get_ip_address(headers, peer, &state.config);
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();

    if !state.config.disable_bot_check && is_bot(ua) {
        return Ok(json!({ "beep": "boop" }));
    }
    if has_blocked_ip(&ip, &state.config.ignore_ips)
        || is_ignored_asn(&ip, &state.geoip, &state.config.ignore_asns).await
    {
        return Ok(json!({ "beep": "boop" }));
    }

    match envelope.kind.as_str() {
        "event" | "performance" => {
            let payload: EventPayload = serde_json::from_value(envelope.payload)
                .map_err(|err| ApiError::bad_request(format!("Invalid event payload: {err}")))?;
            if is_ignored_hostname(payload.hostname.as_deref(), &state.config.ignore_hostnames) {
                return Ok(json!({ "beep": "boop" }));
            }
            ensure_website_exists(state, payload.website).await?;

            let created_at = extract_timestamp(payload.timestamp);
            let client = get_client_info(headers, &ip, payload.screen.as_deref(), &state.config, &state.geoip).await;
            let distinct_id = clean_opt_str(payload.id.as_deref(), 50);
            let (session_id, visit_id, cache) = resolve_and_upsert_session(
                state,
                payload.website,
                &ip,
                &client,
                payload.screen.as_deref(),
                payload.language.as_deref(),
                distinct_id.as_deref(),
                created_at,
                headers,
            )
            .await?;

            let event_type = if envelope.kind == "performance" {
                EVENT_TYPE_PERFORMANCE
            } else if payload.name.is_some() {
                EVENT_TYPE_CUSTOM_EVENT
            } else {
                EVENT_TYPE_PAGE_VIEW
            };
            let event_id = save_website_event(state, session_id, visit_id, event_type, &payload, created_at).await?;

            if let Some(ref data) = payload.data {
                let fields = flatten_json(data);
                save_event_data(state, payload.website, event_id, &fields, created_at).await?;
                maybe_save_revenue(
                    state,
                    payload.website,
                    session_id,
                    event_id,
                    payload.name.as_deref(),
                    &fields,
                    created_at,
                )
                .await?;
            }

            Ok(json!({
                "cache": cache,
                "sessionId": session_id,
                "visitId": visit_id,
            }))
        }
        "identify" => {
            let payload: IdentifyPayload = serde_json::from_value(envelope.payload)
                .map_err(|err| ApiError::bad_request(format!("Invalid identify payload: {err}")))?;
            if is_ignored_hostname(payload.hostname.as_deref(), &state.config.ignore_hostnames) {
                return Ok(json!({ "beep": "boop" }));
            }
            ensure_website_exists(state, payload.website).await?;

            let created_at = extract_timestamp(payload.timestamp);
            let client = get_client_info(headers, &ip, payload.screen.as_deref(), &state.config, &state.geoip).await;
            let distinct_id = clean_opt_str(payload.id.as_deref(), 50);
            let (session_id, visit_id, cache) = resolve_and_upsert_session(
                state,
                payload.website,
                &ip,
                &client,
                payload.screen.as_deref(),
                payload.language.as_deref(),
                distinct_id.as_deref(),
                created_at,
                headers,
            )
            .await?;

            if let Some(ref data) = payload.data {
                let fields = flatten_json(data);
                save_session_data(
                    state,
                    payload.website,
                    session_id,
                    distinct_id.as_deref(),
                    &fields,
                    created_at,
                )
                .await?;
            }

            Ok(json!({
                "cache": cache,
                "sessionId": session_id,
                "visitId": visit_id,
            }))
        }
        "error" => {
            let payload: ErrorPayload = serde_json::from_value(envelope.payload)
                .map_err(|err| ApiError::bad_request(format!("Invalid error payload: {err}")))?;
            ensure_website_exists(state, payload.website).await?;

            let created_at = extract_timestamp(Some(payload.timestamp));
            let client = get_client_info(headers, &ip, payload.screen.as_deref(), &state.config, &state.geoip).await;
            let distinct_id = clean_opt_str(payload.id.as_deref(), 50);
            let (session_id, visit_id, cache) = resolve_and_upsert_session(
                state,
                payload.website,
                &ip,
                &client,
                payload.screen.as_deref(),
                payload.language.as_deref(),
                distinct_id.as_deref(),
                created_at,
                headers,
            )
            .await?;

            let allowed = check_error_quota(&state.db, payload.website, ERROR_QUOTA_PER_MINUTE).await?;
            if allowed {
                let normalized = normalize_error(&payload);
                save_error_issue_and_event(state, &payload, &normalized, session_id, visit_id, &client, created_at)
                    .await?;
            }

            Ok(json!({
                "cache": cache,
                "sessionId": session_id,
                "visitId": visit_id,
            }))
        }
        other => Err(ApiError::bad_request(format!("Unsupported collection type '{other}'"))),
    }
}

fn is_ignored_hostname(hostname: Option<&str>, ignored: &[String]) -> bool {
    let Some(host) = hostname.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    ignored.iter().any(|entry| entry.eq_ignore_ascii_case(host))
}

async fn ensure_website_exists(state: &AppState, website_id: Uuid) -> Result<(), ApiError> {
    let exists: Option<Uuid> =
        sqlx::query_scalar("SELECT website_id FROM website WHERE website_id = $1 AND deleted_at IS NULL")
            .bind(website_id)
            .fetch_optional(&state.db)
            .await?;

    if exists.is_none() {
        return Err(ApiError::not_found("Website not found."));
    }
    Ok(())
}

fn parse_cache_header(headers: &HeaderMap, secret: &str) -> Option<CacheTokenPayload> {
    let token = headers.get("x-umami-cache")?.to_str().ok()?.trim();
    if token.is_empty() {
        return None;
    }
    parse_token(token, secret)
}

#[allow(clippy::too_many_arguments)]
async fn resolve_and_upsert_session(
    state: &AppState,
    source_id: Uuid,
    ip: &str,
    client: &ClientInfo,
    screen: Option<&str>,
    language: Option<&str>,
    distinct_id: Option<&str>,
    created_at: DateTime<Utc>,
    headers: &HeaderMap,
) -> Result<(Uuid, Uuid, String), ApiError> {
    let now_secs = created_at.timestamp();
    let salt = get_salt(&state.config.salt_rotation, created_at);
    let cached = parse_cache_header(headers, &state.config.derived_secret).filter(|c| c.source_id == source_id);

    let (session_id, visit_id) = match (cached, distinct_id) {
        (Some(c), Some(did)) => {
            let can_reuse = if c.distinct_id.as_deref() == Some(did) {
                true
            } else {
                try_claim_anonymous_session(&state.db, source_id, c.session_id, did, created_at).await?
            };
            if can_reuse {
                let vid = if (now_secs - c.iat).abs() <= VISIT_TTL_SECONDS {
                    c.visit_id
                } else {
                    Uuid::new_v4()
                };
                (c.session_id, vid)
            } else {
                let sid = uuid_v5(
                    &[&source_id.to_string(), ip, &client.user_agent, &salt, did],
                    &state.config.derived_secret,
                );
                save_session_link(&state.db, source_id, sid, did, created_at).await?;
                (sid, Uuid::new_v4())
            }
        }
        (Some(c), None) => {
            let vid = if (now_secs - c.iat).abs() <= VISIT_TTL_SECONDS {
                c.visit_id
            } else {
                Uuid::new_v4()
            };
            (c.session_id, vid)
        }
        (None, Some(did)) => {
            let sid = uuid_v5(
                &[&source_id.to_string(), ip, &client.user_agent, &salt, did],
                &state.config.derived_secret,
            );
            save_session_link(&state.db, source_id, sid, did, created_at).await?;
            (sid, Uuid::new_v4())
        }
        (None, None) => {
            let sid = uuid_v5(
                &[&source_id.to_string(), ip, &client.user_agent, &salt, ""],
                &state.config.derived_secret,
            );
            (sid, Uuid::new_v4())
        }
    };

    upsert_session(
        &state.db,
        session_id,
        source_id,
        client,
        clean_opt_str(screen, 11),
        clean_opt_str(language, 35),
        distinct_id,
        created_at,
    )
    .await?;

    let token_payload = CacheTokenPayload {
        source_id,
        session_id,
        visit_id,
        iat: now_secs,
        distinct_id: distinct_id.map(ToString::to_string),
    };
    let cache_token = create_token(&token_payload, &state.config.derived_secret)
        .map_err(|err| ApiError::server_error(format!("cache token error: {err}")))?;
    Ok((session_id, visit_id, cache_token))
}

async fn try_claim_anonymous_session(
    db: &sqlx::PgPool,
    website_id: Uuid,
    session_id: Uuid,
    distinct_id: &str,
    created_at: DateTime<Utc>,
) -> Result<bool, ApiError> {
    let mut tx = db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(('x' || substr(replace($1::text, '-', ''), 1, 16))::bit(64)::bigint)")
        .bind(session_id)
        .execute(&mut *tx)
        .await?;

    let linked: Vec<String> =
        sqlx::query_scalar("SELECT distinct_id FROM session_link WHERE website_id = $1 AND session_id = $2")
            .bind(website_id)
            .bind(session_id)
            .fetch_all(&mut *tx)
            .await?;

    let session_distinct: Option<Option<String>> =
        sqlx::query_scalar("SELECT distinct_id FROM session WHERE website_id = $1 AND session_id = $2")
            .bind(website_id)
            .bind(session_id)
            .fetch_optional(&mut *tx)
            .await?;

    let mut existing = linked;
    if let Some(Some(sd)) = session_distinct {
        existing.push(sd);
    }

    let can_reuse = existing.is_empty() || existing.iter().all(|id| id == distinct_id);
    if can_reuse {
        sqlx::query(
            "INSERT INTO session_link (website_id, session_id, distinct_id, created_at)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (website_id, distinct_id, session_id) DO NOTHING",
        )
        .bind(website_id)
        .bind(session_id)
        .bind(distinct_id)
        .bind(created_at)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(can_reuse)
}

async fn save_session_link(
    db: &sqlx::PgPool,
    website_id: Uuid,
    session_id: Uuid,
    distinct_id: &str,
    created_at: DateTime<Utc>,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO session_link (website_id, session_id, distinct_id, created_at)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (website_id, distinct_id, session_id) DO NOTHING",
    )
    .bind(website_id)
    .bind(session_id)
    .bind(distinct_id)
    .bind(created_at)
    .execute(db)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn upsert_session(
    db: &sqlx::PgPool,
    session_id: Uuid,
    website_id: Uuid,
    client: &ClientInfo,
    screen: Option<String>,
    language: Option<String>,
    distinct_id: Option<&str>,
    created_at: DateTime<Utc>,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO session (
            session_id, website_id, browser, os, device, screen, language, country, region, city, created_at, distinct_id
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
         ON CONFLICT (session_id) DO NOTHING",
    )
    .bind(session_id)
    .bind(website_id)
    .bind(&client.browser)
    .bind(&client.os)
    .bind(&client.device)
    .bind(screen)
    .bind(language)
    .bind(&client.country)
    .bind(&client.region)
    .bind(&client.city)
    .bind(created_at)
    .bind(distinct_id)
    .execute(db)
    .await?;

    if let Some(did) = distinct_id {
        sqlx::query("UPDATE session SET distinct_id = $2 WHERE session_id = $1 AND distinct_id IS NULL")
            .bind(session_id)
            .bind(did)
            .execute(db)
            .await?;
    }

    Ok(())
}

async fn save_website_event(
    state: &AppState,
    session_id: Uuid,
    visit_id: Uuid,
    event_type: i32,
    payload: &EventPayload,
    created_at: DateTime<Utc>,
) -> Result<Uuid, ApiError> {
    let event_id = Uuid::new_v4();
    let url_parts = parse_url_parts(payload.url.as_deref().unwrap_or("/"), 500);
    let hostname = clean_opt_str(payload.hostname.as_deref(), 100)
        .or_else(|| url_parts.host.as_deref().map(|h| truncate_chars(h, 100)));

    let ref_parts = payload
        .referrer
        .as_deref()
        .filter(|r| !r.trim().is_empty())
        .map(|r| parse_url_parts(r, 500));

    let referrer_domain = ref_parts
        .as_ref()
        .and_then(|r| r.host.as_deref())
        .filter(|h| !h.eq_ignore_ascii_case("localhost"))
        .map(|h| truncate_chars(h, 500));
    let referrer_path = ref_parts.as_ref().map(|r| r.path.clone());
    let referrer_query = ref_parts.as_ref().and_then(|r| r.query.clone());

    let param = |key: &str| -> Option<String> {
        url_parts
            .params
            .get(key)
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .map(|v| truncate_chars(v, 255))
    };

    sqlx::query(
        "INSERT INTO website_event (
            event_id, website_id, session_id, visit_id, created_at,
            url_path, url_query, referrer_path, referrer_query, referrer_domain,
            page_title, event_type, event_name, tag, hostname,
            utm_source, utm_medium, utm_campaign, utm_content, utm_term,
            gclid, fbclid, msclkid, ttclid, li_fat_id, twclid,
            lcp, inp, cls, fcp, ttfb
         ) VALUES (
            $1, $2, $3, $4, $5,
            $6, $7, $8, $9, $10,
            $11, $12, $13, $14, $15,
            $16, $17, $18, $19, $20,
            $21, $22, $23, $24, $25, $26,
            $27::double precision::numeric, $28::double precision::numeric, $29::double precision::numeric,
            $30::double precision::numeric, $31::double precision::numeric
         )",
    )
    .bind(event_id)
    .bind(payload.website)
    .bind(session_id)
    .bind(visit_id)
    .bind(created_at)
    .bind(&url_parts.path)
    .bind(&url_parts.query)
    .bind(referrer_path)
    .bind(referrer_query)
    .bind(referrer_domain)
    .bind(clean_opt_str(payload.title.as_deref(), 500))
    .bind(event_type)
    .bind(clean_opt_str(payload.name.as_deref(), 50))
    .bind(clean_opt_str(payload.tag.as_deref(), 50))
    .bind(hostname)
    .bind(param("utm_source"))
    .bind(param("utm_medium"))
    .bind(param("utm_campaign"))
    .bind(param("utm_content"))
    .bind(param("utm_term"))
    .bind(param("gclid"))
    .bind(param("fbclid"))
    .bind(param("msclkid"))
    .bind(param("ttclid"))
    .bind(param("li_fat_id"))
    .bind(param("twclid"))
    .bind(payload.lcp)
    .bind(payload.inp)
    .bind(payload.cls)
    .bind(payload.fcp)
    .bind(payload.ttfb)
    .execute(&state.db)
    .await?;

    Ok(event_id)
}

async fn save_event_data(
    state: &AppState,
    website_id: Uuid,
    event_id: Uuid,
    fields: &[FlattenedField],
    created_at: DateTime<Utc>,
) -> Result<(), ApiError> {
    for field in fields {
        sqlx::query(
            "INSERT INTO event_data (
                event_data_id, website_id, website_event_id, data_key, string_value, number_value, date_value, data_type, created_at
             ) VALUES ($1, $2, $3, $4, $5, $6::double precision::numeric, $7, $8, $9)",
        )
        .bind(Uuid::new_v4())
        .bind(website_id)
        .bind(event_id)
        .bind(&field.key)
        .bind(&field.string_value)
        .bind(field.number_value)
        .bind(field.date_value)
        .bind(field.data_type)
        .bind(created_at)
        .execute(&state.db)
        .await?;
    }
    Ok(())
}

async fn maybe_save_revenue(
    state: &AppState,
    website_id: Uuid,
    session_id: Uuid,
    event_id: Uuid,
    event_name: Option<&str>,
    fields: &[FlattenedField],
    created_at: DateTime<Utc>,
) -> Result<(), ApiError> {
    let Some(name) = event_name.and_then(|n| clean_opt_str(Some(n), 50)) else {
        return Ok(());
    };
    let rev = fields
        .iter()
        .find(|f| f.key == "revenue" || f.key == "amount" || f.key == "value")
        .and_then(|f| f.number_value);
    let currency = fields
        .iter()
        .find(|f| f.key == "currency")
        .and_then(|f| f.string_value.as_deref())
        .and_then(|c| clean_opt_str(Some(c), 10));

    let (Some(revenue_val), Some(currency_val)) = (rev, currency) else {
        return Ok(());
    };

    sqlx::query(
        "INSERT INTO revenue (revenue_id, website_id, session_id, event_id, event_name, currency, revenue, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7::double precision::numeric, $8)",
    )
    .bind(Uuid::new_v4())
    .bind(website_id)
    .bind(session_id)
    .bind(event_id)
    .bind(name)
    .bind(currency_val.to_uppercase())
    .bind(revenue_val)
    .bind(created_at)
    .execute(&state.db)
    .await?;

    Ok(())
}

async fn save_session_data(
    state: &AppState,
    website_id: Uuid,
    session_id: Uuid,
    distinct_id: Option<&str>,
    fields: &[FlattenedField],
    created_at: DateTime<Utc>,
) -> Result<(), ApiError> {
    for field in fields {
        sqlx::query(
            "INSERT INTO session_data (
                session_data_id, website_id, session_id, data_key, string_value, number_value, date_value, data_type, created_at, distinct_id
             ) VALUES ($1, $2, $3, $4, $5, $6::double precision::numeric, $7, $8, $9, $10)
             ON CONFLICT (session_id, data_key) DO UPDATE SET
                string_value = EXCLUDED.string_value,
                number_value = EXCLUDED.number_value,
                date_value = EXCLUDED.date_value,
                data_type = EXCLUDED.data_type,
                created_at = EXCLUDED.created_at,
                distinct_id = COALESCE(EXCLUDED.distinct_id, session_data.distinct_id)",
        )
        .bind(Uuid::new_v4())
        .bind(website_id)
        .bind(session_id)
        .bind(&field.key)
        .bind(&field.string_value)
        .bind(field.number_value)
        .bind(field.date_value)
        .bind(field.data_type)
        .bind(created_at)
        .bind(distinct_id)
        .execute(&state.db)
        .await?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordPayload {
    website: Uuid,
    #[serde(default)]
    session_id: Option<Uuid>,
    #[serde(default)]
    visit_id: Option<Uuid>,
    #[serde(default)]
    chunk_index: Option<i32>,
    #[serde(default)]
    events: Option<Vec<Value>>,
    #[serde(default)]
    started_at: Option<i64>,
    #[serde(default)]
    ended_at: Option<i64>,
    #[serde(default)]
    heatmap_events: Option<Vec<HeatmapEventInput>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeatmapEventInput {
    url_path: String,
    event_type: i32,
    #[serde(default)]
    x: Option<i32>,
    #[serde(default)]
    y: Option<i32>,
    #[serde(default)]
    page_x: Option<i32>,
    #[serde(default)]
    page_y: Option<i32>,
    #[serde(default)]
    page_w: Option<i32>,
    #[serde(default)]
    viewport_w: Option<i32>,
    #[serde(default)]
    viewport_h: Option<i32>,
    #[serde(default)]
    page_h: Option<i32>,
    #[serde(default)]
    scroll_pct: Option<i32>,
}

/// Count rrweb events matching Umami's `getReplayEventCount` (fragment index > 0 ignored).
pub fn get_replay_event_count(events: &[Value]) -> i32 {
    let count = events
        .iter()
        .filter(|event| {
            let is_fragment = event.get("type").and_then(Value::as_str) == Some(REPLAY_FRAGMENT_TYPE);
            if is_fragment {
                event.get("data").and_then(|d| d.get("index")).and_then(Value::as_i64) == Some(0)
            } else {
                true
            }
        })
        .count();
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// Gzip-compress replay JSON events for `session_replay.events`.
pub fn gzip_json(value: &Value) -> anyhow::Result<Vec<u8>> {
    let serialized = serde_json::to_vec(value)?;
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&serialized)?;
    Ok(encoder.finish()?)
}

/// Decompress gzip-compressed replay JSON bytes.
pub fn gunzip_json(bytes: &[u8]) -> anyhow::Result<Value> {
    let mut decoder = GzDecoder::new(bytes);
    let mut raw = Vec::new();
    decoder.read_to_end(&mut raw)?;
    Ok(serde_json::from_slice(&raw)?)
}

async fn collect_record(
    State(state): State<AppState>,
    PeerIp(peer): PeerIp,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    if body.len() > MAX_RECORD_BODY_BYTES {
        return Err(ApiError::payload_too_large("Recording payload exceeds 1MB limit"));
    }

    let payload: RecordPayload =
        serde_json::from_slice(&body).map_err(|err| ApiError::bad_request(format!("Invalid record payload: {err}")))?;

    let ip = get_ip_address(&headers, peer, &state.config);
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !state.config.disable_bot_check && is_bot(ua) {
        return Ok(Json(json!({ "beep": "boop" })));
    }

    ensure_website_exists(&state, payload.website).await?;
    let now = Utc::now();
    let client = get_client_info(&headers, &ip, None, &state.config, &state.geoip).await;

    let (session_id, visit_id) = match (payload.session_id, payload.visit_id) {
        (Some(sid), Some(vid)) => {
            upsert_session(&state.db, sid, payload.website, &client, None, None, None, now).await?;
            (sid, vid)
        }
        _ => {
            let (sid, vid, _) =
                resolve_and_upsert_session(&state, payload.website, &ip, &client, None, None, None, now, &headers)
                    .await?;
            (sid, vid)
        }
    };

    if let Some(events) = payload.events
        && !events.is_empty()
    {
        let event_count = get_replay_event_count(&events);
        let compressed =
            gzip_json(&Value::Array(events)).map_err(|err| ApiError::server_error(format!("gzip error: {err}")))?;
        let started_at = payload
            .started_at
            .and_then(DateTime::<Utc>::from_timestamp_millis)
            .unwrap_or(now);
        let ended_at = payload
            .ended_at
            .and_then(DateTime::<Utc>::from_timestamp_millis)
            .unwrap_or(now);

        sqlx::query(
            "INSERT INTO session_replay (
                replay_id, website_id, session_id, visit_id, chunk_index, events, event_count, started_at, ended_at, created_at
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(Uuid::new_v4())
        .bind(payload.website)
        .bind(session_id)
        .bind(visit_id)
        .bind(payload.chunk_index.unwrap_or(0))
        .bind(compressed)
        .bind(event_count)
        .bind(started_at)
        .bind(ended_at)
        .bind(now)
        .execute(&state.db)
        .await?;
    }

    if let Some(heatmap_events) = payload.heatmap_events {
        for item in heatmap_events {
            sqlx::query(
                "INSERT INTO heatmap_event (
                    heatmap_event_id, website_id, session_id, visit_id, url_path, event_type,
                    x, y, page_x, page_y, page_w, viewport_w, viewport_h, page_h, scroll_pct, created_at
                 ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
            )
            .bind(Uuid::new_v4())
            .bind(payload.website)
            .bind(session_id)
            .bind(visit_id)
            .bind(truncate_chars(&item.url_path, 500))
            .bind(item.event_type)
            .bind(item.x)
            .bind(item.y)
            .bind(item.page_x)
            .bind(item.page_y)
            .bind(item.page_w)
            .bind(item.viewport_w)
            .bind(item.viewport_h)
            .bind(item.page_h)
            .bind(item.scroll_pct)
            .bind(now)
            .execute(&state.db)
            .await?;
        }
    }

    Ok(Json(json!({
        "ok": true,
        "sessionId": session_id,
        "visitId": visit_id,
    })))
}

async fn collect_link(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    PeerIp(peer): PeerIp,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let row: Option<(Uuid, String)> =
        sqlx::query_as("SELECT link_id, url FROM link WHERE slug = $1 AND deleted_at IS NULL")
            .bind(&slug)
            .fetch_optional(&state.db)
            .await?;

    let Some((link_id, target_url)) = row else {
        return Err(ApiError::not_found("Link not found."));
    };

    record_lightweight_collect(
        &state,
        link_id,
        EVENT_TYPE_LINK_EVENT,
        &slug,
        &target_url,
        &query,
        peer,
        &headers,
    )
    .await?;

    Ok(Redirect::temporary(&target_url).into_response())
}

async fn collect_pixel(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    PeerIp(peer): PeerIp,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let pixel_id: Option<Uuid> =
        sqlx::query_scalar("SELECT pixel_id FROM pixel WHERE slug = $1 AND deleted_at IS NULL")
            .bind(&slug)
            .fetch_optional(&state.db)
            .await?;

    let Some(pixel_id) = pixel_id else {
        return Err(ApiError::not_found("Pixel not found."));
    };

    record_lightweight_collect(
        &state,
        pixel_id,
        EVENT_TYPE_PIXEL_EVENT,
        &slug,
        &format!("/p/{slug}"),
        &query,
        peer,
        &headers,
    )
    .await?;

    let mut resp = TRANSPARENT_GIF.into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("image/gif"));
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, max-age=0"));
    Ok(resp)
}

#[allow(clippy::too_many_arguments)]
async fn record_lightweight_collect(
    state: &AppState,
    source_id: Uuid,
    event_type: i32,
    slug: &str,
    url_raw: &str,
    query: &HashMap<String, String>,
    peer: Option<SocketAddr>,
    headers: &HeaderMap,
) -> Result<(), ApiError> {
    let ip = get_ip_address(headers, peer, &state.config);
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();

    if (!state.config.disable_bot_check && is_bot(ua))
        || has_blocked_ip(&ip, &state.config.ignore_ips)
        || is_ignored_asn(&ip, &state.geoip, &state.config.ignore_asns).await
    {
        return Ok(());
    }

    let now = Utc::now();
    let client = get_client_info(headers, &ip, None, &state.config, &state.geoip).await;
    let salt = get_salt(&state.config.salt_rotation, now);
    let session_id = uuid_v5(
        &[&source_id.to_string(), &ip, &client.user_agent, &salt, ""],
        &state.config.derived_secret,
    );
    let visit_id = uuid_v5(
        &[
            &session_id.to_string(),
            &(now.timestamp() / VISIT_TTL_SECONDS).to_string(),
        ],
        &state.config.derived_secret,
    );

    upsert_session(&state.db, session_id, source_id, &client, None, None, None, now).await?;

    let query_str = encode_sorted_query(query);
    let ref_header = headers
        .get("referer")
        .and_then(|v| v.to_str().ok())
        .map(|r| parse_url_parts(r, 500));
    let url_parts = parse_url_parts(url_raw, 500);

    sqlx::query(
        "INSERT INTO website_event (
            event_id, website_id, session_id, visit_id, created_at,
            url_path, url_query, referrer_path, referrer_query, referrer_domain,
            event_type, event_name, hostname
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(Uuid::new_v4())
    .bind(source_id)
    .bind(session_id)
    .bind(visit_id)
    .bind(now)
    .bind(&url_parts.path)
    .bind(clean_opt_str(Some(&query_str), 500).or(url_parts.query))
    .bind(ref_header.as_ref().map(|r| r.path.clone()))
    .bind(ref_header.as_ref().and_then(|r| r.query.clone()))
    .bind(ref_header.as_ref().and_then(|r| r.host.clone()))
    .bind(event_type)
    .bind(truncate_chars(slug, 50))
    .bind(url_parts.host.as_deref().map(|h| truncate_chars(h, 100)))
    .execute(&state.db)
    .await?;

    Ok(())
}

fn encode_sorted_query(query: &HashMap<String, String>) -> String {
    let mut ser = form_urlencoded::Serializer::new(String::new());
    let mut keys: Vec<&String> = query.keys().collect();
    keys.sort();
    for k in keys {
        if let Some(v) = query.get(k) {
            ser.append_pair(k, v);
        }
    }
    ser.finish()
}

#[derive(Debug, Clone, Serialize)]
struct ErrorFrame {
    filename: String,
    function: String,
    line: i64,
    column: i64,
}

struct NormalizedError {
    issue_id: Uuid,
    fingerprint: String,
    name: String,
    message: String,
    stack: String,
    frames: Vec<ErrorFrame>,
    tags: BTreeMap<String, String>,
    url_path: String,
    release: String,
    environment: String,
}

fn scrub_error_text(value: &str, limit: usize) -> String {
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    static LOC_RE: OnceLock<Regex> = OnceLock::new();
    static EMAIL_RE: OnceLock<Regex> = OnceLock::new();
    static JWT_RE: OnceLock<Regex> = OnceLock::new();
    static SECRET_RE: OnceLock<Regex> = OnceLock::new();

    let url_re = URL_RE.get_or_init(|| Regex::new(r"https?://[^\s)]+").expect("url re"));
    let loc_re = LOC_RE.get_or_init(|| Regex::new(r":\d+:\d+$").expect("loc re"));
    let email_re = EMAIL_RE.get_or_init(|| Regex::new(r"(?i)[\w.+-]+@[\w.-]+\.[a-z]{2,}").expect("email re"));
    let jwt_re = JWT_RE.get_or_init(|| Regex::new(r"\beyJ[\w-]+\.[\w-]+\.[\w-]+\b").expect("jwt re"));
    let secret_re = SECRET_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(password|secret|token|authorization|api[_-]?key)\s*[:=]\s*[^\s,;]+").expect("secret re")
    });

    let sliced = truncate_chars(value, limit);
    let urls_scrubbed = url_re.replace_all(&sliced, |caps: &regex::Captures<'_>| {
        let raw = &caps[0];
        let loc = loc_re.find(raw).map(|m| m.as_str()).unwrap_or("");
        let without_loc = &raw[..raw.len() - loc.len()];
        match Url::parse(without_loc) {
            Ok(parsed) => {
                let origin = parsed.origin().unicode_serialization();
                format!("{origin}{}{loc}", parsed.path())
            }
            Err(_) => "[url]".to_string(),
        }
    });
    let emails_scrubbed = email_re.replace_all(&urls_scrubbed, "[email]");
    let tokens_scrubbed = jwt_re.replace_all(&emails_scrubbed, "[token]");
    let secrets_scrubbed = secret_re.replace_all(&tokens_scrubbed, "$1=[redacted]");
    truncate_chars(&secrets_scrubbed, limit)
}

fn scrub_error_tags(tags: &HashMap<String, String>) -> BTreeMap<String, String> {
    static SENSITIVE_KEY_RE: OnceLock<Regex> = OnceLock::new();
    let re = SENSITIVE_KEY_RE.get_or_init(|| {
        Regex::new(r"(?i)password|secret|token|authorization|cookie|email|api.?key").expect("sensitive key re")
    });
    let mut sorted: Vec<(&String, &String)> = tags.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    sorted
        .into_iter()
        .take(20)
        .filter(|(k, _)| !re.is_match(k))
        .map(|(k, v)| (scrub_error_text(k, 50), scrub_error_text(v, 200)))
        .collect()
}

fn normalize_error(payload: &ErrorPayload) -> NormalizedError {
    static FRAME_RE: OnceLock<Regex> = OnceLock::new();
    static HASH_CHUNK_RE: OnceLock<Regex> = OnceLock::new();
    static UUID_RE: OnceLock<Regex> = OnceLock::new();
    static NUM_RE: OnceLock<Regex> = OnceLock::new();

    let frame_re = FRAME_RE.get_or_init(|| {
        Regex::new(r"^(?:at\s+)?(?:(.*?)\s*[@(])?((?:https?://|/|webpack:|file:)[^\s]*?):(\d+):(\d+)\)?$")
            .expect("frame re")
    });
    let hash_chunk_re = HASH_CHUNK_RE.get_or_init(|| Regex::new(r"(?i)[.-][a-f\d]{8,}(?:\.)").expect("chunk re"));
    let uuid_re = UUID_RE.get_or_init(|| Regex::new(r"(?i)\b[0-9a-f]{8}-[0-9a-f-]{27,}\b").expect("uuid re"));
    let num_re = NUM_RE.get_or_init(|| Regex::new(r"\b\d+\b").expect("num re"));

    let stack = scrub_error_text(&payload.stack, 16000);
    let mut frames = Vec::new();
    for line in stack.lines().take(51) {
        if let Some(caps) = frame_re.captures(line.trim())
            && let (Ok(line_no), Ok(col_no)) = (caps[3].parse::<i64>(), caps[4].parse::<i64>())
        {
            frames.push(ErrorFrame {
                filename: caps[2].to_string(),
                function: caps.get(1).map(|m| m.as_str().trim()).unwrap_or("").to_string(),
                line: line_no,
                column: col_no,
            });
            if frames.len() == 50 {
                break;
            }
        }
    }

    let name = scrub_error_text(&payload.name, 200);
    let message = scrub_error_text(&payload.message, 2000);
    let components: Vec<Value> = if let Some(custom) = payload.fingerprint.as_ref() {
        let mut out = vec![json!("custom")];
        for v in custom {
            out.push(json!(scrub_error_text(v, 200)));
        }
        out
    } else if !frames.is_empty() {
        let mut out = vec![json!(name)];
        for frame in frames.iter().take(10) {
            let cleaned_file = hash_chunk_re.replace_all(&frame.filename, ".");
            out.push(json!([cleaned_file, frame.function, frame.line, frame.column]));
        }
        out
    } else {
        let m1 = uuid_re.replace_all(&message, "<id>");
        let m2 = num_re.replace_all(&m1, "<n>");
        vec![json!(name), json!(m2)]
    };

    let fingerprint_input = json!([1, components]).to_string();
    let fingerprint = hex::encode(Sha256::digest(fingerprint_input.as_bytes()));
    let issue_id = Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("{}:1:{fingerprint}", payload.website).as_bytes(),
    );
    let url_path = scrub_error_text(&parse_url_parts(&payload.url, 500).path, 500);

    NormalizedError {
        issue_id,
        fingerprint,
        name,
        message,
        stack,
        frames,
        tags: scrub_error_tags(&payload.tags),
        url_path,
        release: scrub_error_text(&payload.release, 100),
        environment: scrub_error_text(&payload.environment, 50),
    }
}

async fn check_error_quota(db: &sqlx::PgPool, website_id: Uuid, limit: i32) -> Result<bool, ApiError> {
    let count: i32 = sqlx::query_scalar(
        "INSERT INTO error_rate_limit (website_id, bucket, count)
         VALUES ($1, date_trunc('minute', now()), 1)
         ON CONFLICT (website_id) DO UPDATE SET
            count = CASE
                WHEN error_rate_limit.bucket = date_trunc('minute', now()) THEN error_rate_limit.count + 1
                ELSE 1
            END,
            bucket = date_trunc('minute', now())
         RETURNING count",
    )
    .bind(website_id)
    .fetch_one(db)
    .await?;

    Ok(count <= limit)
}

async fn save_error_issue_and_event(
    state: &AppState,
    payload: &ErrorPayload,
    norm: &NormalizedError,
    session_id: Uuid,
    visit_id: Uuid,
    client: &ClientInfo,
    created_at: DateTime<Utc>,
) -> Result<(), ApiError> {
    let title = if norm.message.is_empty() {
        truncate_chars(&norm.name, 2200)
    } else {
        truncate_chars(&format!("{}: {}", norm.name, norm.message), 2200)
    };

    let issue_id: Uuid = sqlx::query_scalar(
        "INSERT INTO error_issue (issue_id, website_id, fingerprint, grouping_version, title, status, created_at)
         VALUES ($1, $2, $3, 1, $4, 'unresolved', $5)
         ON CONFLICT (website_id, grouping_version, fingerprint) DO UPDATE
         SET title = error_issue.title
         RETURNING issue_id",
    )
    .bind(norm.issue_id)
    .bind(payload.website)
    .bind(&norm.fingerprint)
    .bind(title)
    .bind(created_at)
    .fetch_one(&state.db)
    .await?;

    sqlx::query(
        "INSERT INTO error_event (
            website_id, event_id, issue_id, session_id, visit_id, created_at, received_at,
            name, message, stack, frames, tags, handled, url_path, release, environment, browser, os, device
         ) VALUES ($1, $2, $3, $4, $5, $6, now(), $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)
         ON CONFLICT (website_id, event_id) DO NOTHING",
    )
    .bind(payload.website)
    .bind(payload.event_id)
    .bind(issue_id)
    .bind(session_id)
    .bind(visit_id)
    .bind(created_at)
    .bind(&norm.name)
    .bind(&norm.message)
    .bind(&norm.stack)
    .bind(json!(norm.frames))
    .bind(json!(norm.tags))
    .bind(payload.handled)
    .bind(&norm.url_path)
    .bind(&norm.release)
    .bind(&norm.environment)
    .bind(truncate_chars(client.browser.as_deref().unwrap_or(""), 50))
    .bind(truncate_chars(client.os.as_deref().unwrap_or(""), 50))
    .bind(truncate_chars(client.device.as_deref().unwrap_or(""), 50))
    .execute(&state.db)
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn salt_rotates_deterministically_per_period() {
        let dt1 = Utc.with_ymd_and_hms(2026, 5, 14, 10, 0, 0).unwrap();
        let dt2 = Utc.with_ymd_and_hms(2026, 5, 29, 23, 0, 0).unwrap();
        let dt3 = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        assert_eq!(get_salt("month", dt1), get_salt("monthly", dt2));
        assert_ne!(get_salt("month", dt1), get_salt("month", dt3));
        assert_ne!(get_salt("day", dt1), get_salt("day", dt2));
    }

    #[test]
    fn flattens_nested_json_into_typed_fields() {
        let fields = flatten_json(&json!({
            "plan": "pro",
            "seats": 5,
            "active": true,
            "meta": { "source": "stripe" },
            "when": "2026-05-01T12:00:00Z"
        }));
        assert_eq!(fields.len(), 5);
        assert!(
            fields
                .iter()
                .any(|f| f.key == "plan" && f.data_type == DATA_TYPE_STRING)
        );
        assert!(
            fields
                .iter()
                .any(|f| f.key == "seats" && f.data_type == DATA_TYPE_NUMBER && f.number_value == Some(5.0))
        );
        assert!(
            fields
                .iter()
                .any(|f| f.key == "active" && f.data_type == DATA_TYPE_BOOLEAN)
        );
        assert!(
            fields
                .iter()
                .any(|f| f.key == "meta.source" && f.data_type == DATA_TYPE_STRING)
        );
        assert!(fields.iter().any(|f| f.key == "when" && f.data_type == DATA_TYPE_DATE));
    }

    #[test]
    fn parses_url_query_and_utm_params() {
        let parts = parse_url_parts("https://example.com/pricing?utm_source=hn&gclid=abc123&tab=pro", 500);
        assert_eq!(parts.path, "/pricing");
        assert_eq!(parts.host.as_deref(), Some("example.com"));
        assert_eq!(parts.params.get("utm_source").map(String::as_str), Some("hn"));
        assert_eq!(parts.params.get("gclid").map(String::as_str), Some("abc123"));
    }

    #[test]
    fn counts_replay_events_excluding_secondary_fragments() {
        let events = vec![
            json!({ "type": 4, "data": { "width": 1440 } }),
            json!({ "type": REPLAY_FRAGMENT_TYPE, "data": { "id": "a", "index": 0, "total": 2, "value": "x" } }),
            json!({ "type": REPLAY_FRAGMENT_TYPE, "data": { "id": "a", "index": 1, "total": 2, "value": "y" } }),
        ];
        assert_eq!(get_replay_event_count(&events), 2);
        let compressed = gzip_json(&Value::Array(events.clone())).unwrap();
        assert_eq!(gunzip_json(&compressed).unwrap(), Value::Array(events));
    }

    #[test]
    fn scrubs_and_fingerprints_error_payloads() {
        let payload = ErrorPayload {
            version: 1,
            website: Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap(),
            event_id: Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap(),
            timestamp: 1700000000,
            name: "TypeError".to_string(),
            message: "token=secret123 user alice@example.com failed".to_string(),
            stack: "TypeError: boom\n    at render (https://app.example.com/assets/app.deadbeef12.js?token=abc:10:4)"
                .to_string(),
            handled: false,
            url: "https://app.example.com/checkout?token=abc".to_string(),
            release: "1.0.0".to_string(),
            environment: "production".to_string(),
            tags: HashMap::from([
                ("password".to_string(), "12345".to_string()),
                ("route".to_string(), "/checkout".to_string()),
            ]),
            fingerprint: None,
            id: None,
            language: None,
            screen: None,
        };
        let norm = normalize_error(&payload);
        assert!(!norm.message.contains("alice@example.com"));
        assert!(!norm.message.contains("secret123"));
        assert!(!norm.tags.contains_key("password"));
        assert_eq!(norm.tags.get("route").map(String::as_str), Some("/checkout"));
        assert_eq!(norm.url_path, "/checkout");
        assert_eq!(norm.frames.len(), 1);
    }
}
