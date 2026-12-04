use std::sync::Arc;

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;

const DEFAULT_PLACEHOLDER_SECRET: &str = "replace-me-with-a-random-string";

/// Runtime configuration loaded from environment variables.
#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    pub bind: String,
    #[allow(dead_code)]
    pub app_secret: String,
    pub derived_secret: String,
    pub web_url: String,
    pub db_pool: u32,
    pub two_factor_encryption_key: Option<[u8; 32]>,
    pub disable_login: bool,
    pub disable_bot_check: bool,
    pub disable_ip_collection: bool,
    pub skip_location_headers: bool,
    pub ignore_ips: Vec<String>,
    pub ignore_hostnames: Vec<String>,
    pub ignore_asns: Vec<String>,
    pub client_ip_header: Option<String>,
    pub trusted_proxy_presets: Vec<String>,
    pub num_proxies: Option<usize>,
    pub trusted_proxies: Vec<String>,
    pub geolite_db_path: Option<String>,
    pub geolite_asn_db_path: Option<String>,
    pub salt_rotation: String,
    pub tracker_script_names: Vec<String>,
    pub collect_api_endpoint: Option<String>,
    pub mcp_enabled: bool,
    pub web_dir: String,
}

fn env_flag(name: &str) -> bool {
    std::env::var(name)
        .ok()
        .is_some_and(|v| !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("false"))
}

fn env_csv(name: &str) -> Vec<String> {
    std::env::var(name)
        .ok()
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn env_first(names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        std::env::var(name)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    })
}

impl Config {
    /// Load configuration from environment, validating `APP_SECRET` using Umami's rules.
    pub fn from_env() -> anyhow::Result<Self> {
        let app_secret = std::env::var("APP_SECRET").unwrap_or_default();
        validate_app_secret(&app_secret)?;
        let derived_secret = crate::crypto::derive_secret(&app_secret);

        let database_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "postgres://localhost/venus".to_string());
        let bind = std::env::var("BIND").unwrap_or_else(|_| "0.0.0.0:3000".to_string());
        let web_url = std::env::var("WEB_URL").unwrap_or_else(|_| "http://localhost:3000".to_string());
        let db_pool = std::env::var("DB_POOL")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(20);
        let two_factor_encryption_key = std::env::var("TWO_FACTOR_ENCRYPTION_KEY")
            .ok()
            .and_then(|v| parse_hex_key_32(&v));

        Ok(Self {
            database_url,
            bind,
            app_secret,
            derived_secret,
            web_url,
            db_pool,
            two_factor_encryption_key,
            disable_login: env_flag("DISABLE_LOGIN"),
            disable_bot_check: env_flag("DISABLE_BOT_CHECK"),
            disable_ip_collection: env_flag("DISABLE_IP_COLLECTION"),
            skip_location_headers: env_flag("SKIP_LOCATION_HEADERS"),
            ignore_ips: env_csv("IGNORE_IP"),
            ignore_hostnames: env_csv("IGNORE_HOSTNAME"),
            ignore_asns: env_csv("IGNORE_ASN"),
            client_ip_header: env_first(&["CLIENT_IP_HEADER"]).map(|h| h.to_lowercase()),
            trusted_proxy_presets: env_csv("TRUSTED_PROXY_PRESETS"),
            num_proxies: env_first(&["NUM_PROXIES"]).and_then(|v| v.parse::<usize>().ok()),
            trusted_proxies: env_csv("TRUSTED_PROXIES"),
            geolite_db_path: env_first(&["GEOLITE_DB_PATH", "MAXMIND_DATABASE", "MAXMIND_CITY_DB"]),
            geolite_asn_db_path: env_first(&["GEOLITE_ASN_DB_PATH", "MAXMIND_ASN_DATABASE", "MAXMIND_ASN_DB"]),
            salt_rotation: env_first(&["SALT_ROTATION"]).unwrap_or_else(|| "month".to_string()),
            tracker_script_names: env_csv("TRACKER_SCRIPT_NAME"),
            collect_api_endpoint: env_first(&["COLLECT_API_ENDPOINT"]),
            mcp_enabled: env_flag("MCP_ENABLED"),
            web_dir: env_first(&["WEB_DIR"]).unwrap_or_else(|| "web/build/client".to_string()),
        })
    }
}

/// Parse a 64-character hex string into a 256-bit AES key.
pub fn parse_hex_key_32(raw: &str) -> Option<[u8; 32]> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let bytes = hex::decode(trimmed).ok()?;
    bytes.try_into().ok()
}

/// Reject missing, blank, or placeholder `APP_SECRET` matching `umami/src/lib/app-secret.ts`.
pub fn validate_app_secret(value: &str) -> anyhow::Result<()> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == DEFAULT_PLACEHOLDER_SECRET {
        anyhow::bail!(
            "APP_SECRET must be set to a non-empty secret and cannot use the default placeholder. \
             Generate one with \"openssl rand -hex 32\" and set APP_SECRET in your environment or .env file."
        );
    }
    Ok(())
}

/// Optional in-memory MaxMind GeoLite2 City & ASN readers.
#[derive(Clone, Default)]
pub struct GeoIpState {
    pub city: Option<Arc<maxminddb::Reader<Vec<u8>>>>,
    pub asn: Option<Arc<maxminddb::Reader<Vec<u8>>>>,
}

impl GeoIpState {
    pub fn from_config(config: &Config) -> Self {
        let city = open_mmdb(
            config.geolite_db_path.as_deref(),
            "geo/GeoLite2-City.mmdb",
            "GeoIP City",
        );
        let asn = open_mmdb(
            config.geolite_asn_db_path.as_deref(),
            "geo/GeoLite2-ASN.mmdb",
            "GeoIP ASN",
        );
        Self { city, asn }
    }
}

fn open_mmdb(configured: Option<&str>, fallback_rel: &str, label: &str) -> Option<Arc<maxminddb::Reader<Vec<u8>>>> {
    let explicit = configured.is_some();
    let candidate = configured.unwrap_or(fallback_rel);
    if !explicit && !std::path::Path::new(candidate).exists() {
        return None;
    }
    match maxminddb::Reader::open_readfile(candidate) {
        Ok(reader) => {
            tracing::info!("loaded {label} database from {candidate}");
            Some(Arc::new(reader))
        }
        Err(err) => {
            if explicit {
                tracing::warn!("failed to load {label} database at {candidate}: {err}");
            }
            None
        }
    }
}

/// Shared application state passed to Axum handlers.
#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<Config>,
    pub geoip: GeoIpState,
}

/// Common paging, search, and sorting query parameters matching Umami API routes.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageParams {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub search: Option<String>,
    pub order_by: Option<String>,
    pub sort_descending: Option<String>,
    pub include_teams: Option<String>,
}

impl PageParams {
    pub fn page(&self) -> i64 {
        self.page.unwrap_or(1).max(1)
    }

    pub fn page_size(&self) -> i64 {
        self.page_size.unwrap_or(20).clamp(1, 10_000)
    }

    pub fn offset(&self) -> i64 {
        (self.page() - 1) * self.page_size()
    }

    pub fn sort_desc(&self, default_desc: bool) -> bool {
        match self.sort_descending.as_deref() {
            Some("true") | Some("1") => true,
            Some("false") | Some("0") => false,
            _ => default_desc,
        }
    }

    pub fn search_pattern(&self) -> Option<String> {
        self.search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"))
    }
}

/// Paged response envelope matching Umami's `pagedQuery`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageResult<T> {
    pub data: Vec<T>,
    pub count: i64,
    pub page: i64,
    pub page_size: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
}

impl<T> PageResult<T> {
    pub fn from_params(data: Vec<T>, count: i64, params: &PageParams, order_by: Option<String>) -> Self {
        Self {
            data,
            count,
            page: params.page(),
            page_size: params.page_size(),
            order_by,
            search: params.search.clone().filter(|s| !s.is_empty()),
        }
    }
}

/// HTTP error formatted in Umami's `{"error": {"message", "code", "status"}}` envelope.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub extra: Option<Value>,
}

impl ApiError {
    pub fn with_code(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            extra: None,
        }
    }

    pub fn with_extra(mut self, extra: Value) -> Self {
        self.extra = Some(extra);
        self
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::with_code(StatusCode::BAD_REQUEST, "bad-request", message)
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::with_code(StatusCode::UNAUTHORIZED, "unauthorized", message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::with_code(StatusCode::FORBIDDEN, "forbidden", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::with_code(StatusCode::NOT_FOUND, "not-found", message)
    }

    pub fn payload_too_large(message: impl Into<String>) -> Self {
        Self::with_code(StatusCode::PAYLOAD_TOO_LARGE, "payload-too-large", message)
    }

    pub fn not_implemented(message: impl Into<String>) -> Self {
        Self::with_code(StatusCode::NOT_IMPLEMENTED, "not-implemented", message)
    }

    pub fn service_unavailable(message: impl Into<String>) -> Self {
        Self::with_code(StatusCode::SERVICE_UNAVAILABLE, "service-unavailable", message)
    }

    pub fn server_error(message: impl Into<String>) -> Self {
        Self::with_code(StatusCode::INTERNAL_SERVER_ERROR, "server-error", message)
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        tracing::error!("database error: {err:?}");
        Self::server_error("Server error")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut error_obj = serde_json::Map::new();
        error_obj.insert("message".to_string(), json!(self.message));
        error_obj.insert("code".to_string(), json!(self.code));
        error_obj.insert("status".to_string(), json!(self.status.as_u16()));
        if let Some(Value::Object(extra)) = self.extra {
            for (k, v) in extra {
                error_obj.insert(k, v);
            }
        }
        (self.status, Json(json!({ "error": error_obj }))).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_and_placeholder_app_secret() {
        assert!(validate_app_secret("").is_err());
        assert!(validate_app_secret("   ").is_err());
        assert!(validate_app_secret(DEFAULT_PLACEHOLDER_SECRET).is_err());
        assert!(validate_app_secret("venus-custom-secret").is_ok());
    }

    #[test]
    fn parses_hex_32_key() {
        assert!(parse_hex_key_32("short").is_none());
        assert!(parse_hex_key_32(&"z".repeat(64)).is_none());
        assert!(parse_hex_key_32(&"a".repeat(64)).is_some());
    }
}
