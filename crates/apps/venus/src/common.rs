use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::RwLock;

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
    pub veyra_base_url: Option<String>,
    pub veyra_api_key: Option<String>,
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
            veyra_base_url: env_first(&[
                "VENUS_VEYRA_BASE_URL",
                "VEYRA_BASE_URL",
                "IPLOCATE_BASE_URL",
                "GEOIP_URL",
            ])
            .map(|v| v.trim_end_matches('/').to_string()),
            veyra_api_key: env_first(&["VENUS_VEYRA_API_KEY", "VEYRA_API_KEY", "IPLOCATE_API_KEY"]),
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

const VEYRA_CACHE_MAX_ENTRIES: usize = 8192;
const VEYRA_HIT_TTL: Duration = Duration::from_secs(6 * 3600);
const VEYRA_MISS_TTL: Duration = Duration::from_secs(600);

/// Normalized GeoIP + ASN metadata returned by Veyra.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GeoIpRecord {
    pub country: Option<String>,
    pub region: Option<String>,
    pub city: Option<String>,
    pub asn: Option<u32>,
}

/// Asynchronous HTTP GeoIP client backed by self-hosted Veyra with in-memory TTL cache.
pub struct VeyraClient {
    base_url: String,
    api_key: Option<String>,
    http: reqwest::Client,
    cache: RwLock<HashMap<IpAddr, (Instant, Option<GeoIpRecord>)>>,
}

impl VeyraClient {
    pub fn new(base_url: impl Into<String>, api_key: Option<String>) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_millis(500))
            .timeout(Duration::from_millis(1200))
            .build()?;
        Ok(Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.and_then(|k| {
                let t = k.trim();
                (!t.is_empty()).then(|| t.to_string())
            }),
            http,
            cache: RwLock::new(HashMap::new()),
        })
    }

    /// Resolve IP via cached or live Veyra lookup (`/api/lookup/{ip}` when API key is configured, else `/{ip}`).
    pub async fn lookup(&self, ip: IpAddr) -> Option<GeoIpRecord> {
        let now = Instant::now();
        {
            let guard = self.cache.read().await;
            if let Some((expires_at, cached)) = guard.get(&ip)
                && now < *expires_at
            {
                return cached.clone();
            }
        }

        let record = self.fetch_remote(ip).await;
        let ttl = if record.is_some() {
            VEYRA_HIT_TTL
        } else {
            VEYRA_MISS_TTL
        };
        let mut guard = self.cache.write().await;
        // ponytail: clear cache map at 8192 entries; swap for moka/LRU if unique IPs/6h outgrow RAM
        if guard.len() >= VEYRA_CACHE_MAX_ENTRIES {
            guard.clear();
        }
        guard.insert(ip, (Instant::now() + ttl, record.clone()));
        record
    }

    async fn fetch_remote(&self, ip: IpAddr) -> Option<GeoIpRecord> {
        let req = match &self.api_key {
            Some(key) => self
                .http
                .get(format!("{}/api/lookup/{ip}", self.base_url))
                .header("X-API-Key", key),
            None => self.http.get(format!("{}/{ip}", self.base_url)),
        };
        let resp = req.send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body: Value = resp.json().await.ok()?;
        parse_veyra_response(&body)
    }
}

/// Parse either Veyra `/api/lookup/{ip}` or CIT `/{ip}` JSON payload into normalized fields.
pub fn parse_veyra_response(v: &Value) -> Option<GeoIpRecord> {
    let country = clean_geo_str(v.get("country_code").and_then(Value::as_str), 2).or_else(|| {
        v.get("country")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_alphabetic()))
            .map(|s| s.to_uppercase())
    });

    let region_raw = clean_geo_str(
        v.get("region_code")
            .and_then(Value::as_str)
            .or_else(|| v.get("subdivision").and_then(Value::as_str))
            .or_else(|| v.get("stateprov").and_then(Value::as_str)),
        20,
    );
    let region = match (country.as_deref(), region_raw) {
        (Some(cc), Some(r)) if r.len() <= 3 && r.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            Some(format!("{cc}-{r}").chars().take(20).collect())
        }
        (_, other) => other,
    };

    let city = clean_geo_str(v.get("city").and_then(Value::as_str), 50);

    let asn = v.get("asn").and_then(|raw| {
        raw.as_u64().and_then(|n| u32::try_from(n).ok()).or_else(|| {
            raw.get("asn").and_then(Value::as_str).and_then(|s| {
                s.trim()
                    .trim_start_matches(['A', 'a'])
                    .trim_start_matches(['S', 's'])
                    .parse()
                    .ok()
            })
        })
    });

    if country.is_none() && region.is_none() && city.is_none() && asn.is_none() {
        return None;
    }

    Some(GeoIpRecord {
        country,
        region,
        city,
        asn,
    })
}

fn clean_geo_str(raw: Option<&str>, max_len: usize) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(max_len).collect())
}

/// Optional HTTP Veyra GeoIP client shared across handlers.
#[derive(Clone, Default)]
pub struct GeoIpState {
    pub veyra: Option<Arc<VeyraClient>>,
}

impl GeoIpState {
    pub fn from_config(config: &Config) -> Self {
        let Some(base_url) = config.veyra_base_url.as_deref() else {
            return Self { veyra: None };
        };
        match VeyraClient::new(base_url, config.veyra_api_key.clone()) {
            Ok(client) => {
                tracing::info!("configured Veyra GeoIP provider at {base_url}");
                Self {
                    veyra: Some(Arc::new(client)),
                }
            }
            Err(err) => {
                tracing::warn!("failed to initialize Veyra GeoIP client: {err}");
                Self { veyra: None }
            }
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
