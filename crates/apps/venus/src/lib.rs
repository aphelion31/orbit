pub const VERSION: &str = env!("CARGO_PKG_VERSION");

mod admin;
mod analytics;
pub mod auth;
pub mod common;
pub mod crypto;
mod detect;
mod entities;
mod errors_realtime;
mod favicon;
mod filters;
mod funnels_goals;
pub mod ingest;
mod mcp_compat;
mod replays_heatmaps;
mod retention_journeys;
mod revenue_utm_perf;
mod sessions_events;
mod teams;
mod two_factor;
mod users;
mod websites;

use std::path::PathBuf;

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderName, Method, header},
    routing::{any, get},
};
use common::{ApiError, AppState, Config};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower_http::{
    cors::{Any, CorsLayer},
    services::{ServeDir, ServeFile},
};
use uuid::Uuid;

const MIGRATIONS: &[(&str, &str)] = &[
    ("0001_schema", include_str!("../migrations/0001_schema.sql")),
    ("0002_venus_compat", include_str!("../migrations/0002_venus_compat.sql")),
];

pub fn cors_layer() -> CorsLayer {
    let methods = [
        Method::GET,
        Method::DELETE,
        Method::POST,
        Method::PUT,
        Method::PATCH,
        Method::OPTIONS,
    ];
    let headers = [
        header::ACCEPT,
        header::ACCEPT_ENCODING,
        header::AUTHORIZATION,
        header::CONTENT_TYPE,
        header::ORIGIN,
        header::USER_AGENT,
        HeaderName::from_static("x-umami-share-token"),
        HeaderName::from_static("x-umami-share-context"),
        HeaderName::from_static("x-umami-cache"),
        HeaderName::from_static("x-umami-website-id"),
        HeaderName::from_static("x-umami-hostname"),
    ];
    CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(methods)
        .allow_headers(headers)
}

/// Build the Axum router with Venus API routes, ingestion, MCP, and static SPA fallback (for nesting at `/venus`).
pub fn router(state: AppState) -> Router {
    let config = &state.config;
    let web_dir = PathBuf::from(&config.web_dir);
    let index_html = web_dir.join("index.html");
    let spa = ServeDir::new(&web_dir).fallback(ServeFile::new(&index_html));
    Router::new()
        .route_service("/", ServeFile::new(&index_html))
        .nest_service("/assets", ServeDir::new(web_dir.join("assets")))
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route("/api/heartbeat", get(heartbeat))
        .merge(auth::routes())
        .merge(two_factor::routes())
        .merge(users::routes())
        .merge(teams::routes())
        .merge(admin::routes())
        .merge(websites::routes())
        .merge(favicon::routes())
        .merge(analytics::routes())
        .merge(sessions_events::routes())
        .merge(entities::routes())
        .merge(funnels_goals::routes())
        .merge(retention_journeys::routes())
        .merge(revenue_utm_perf::routes())
        .merge(replays_heatmaps::routes())
        .merge(errors_realtime::routes())
        .merge(mcp_compat::routes())
        .merge(ingest::routes(config))
        .route("/api/{*rest}", any(api_not_implemented))
        .fallback_service(spa)
        .with_state(state)
}

async fn health() -> Json<Value> {
    Json(json!({ "ok": true }))
}

async fn ready(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    sqlx::query("SELECT 1")
        .execute(&state.db)
        .await
        .map_err(|e| ApiError::service_unavailable(format!("database unavailable: {e}")))?;
    Ok(Json(json!({ "ok": true })))
}

async fn heartbeat() -> Json<Value> {
    Json(json!({ "ok": true }))
}

async fn api_not_implemented() -> ApiError {
    ApiError::not_implemented("Not implemented in Venus yet")
}

pub async fn migrate(db: &PgPool) -> anyhow::Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS venus_migrations (name text PRIMARY KEY, applied_at timestamptz NOT NULL DEFAULT now())",
    )
    .execute(db)
    .await?;

    let existing_umami: (bool,) = sqlx::query_as(
        r#"SELECT to_regclass('public."user"') IS NOT NULL AND to_regclass('public.website_event') IS NOT NULL"#,
    )
    .fetch_one(db)
    .await?;

    if existing_umami.0 {
        sqlx::query("INSERT INTO venus_migrations (name) VALUES ('0001_schema') ON CONFLICT DO NOTHING")
            .execute(db)
            .await?;
    }

    for (name, sql) in MIGRATIONS {
        let done: (bool,) = sqlx::query_as("SELECT EXISTS (SELECT 1 FROM venus_migrations WHERE name = $1)")
            .bind(name)
            .fetch_one(db)
            .await?;
        if done.0 {
            continue;
        }
        tracing::info!("applying venus migration {name}");
        let mut tx = db.begin().await?;
        sqlx::raw_sql(sql).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO venus_migrations (name) VALUES ($1)")
            .bind(name)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }

    Ok(())
}

pub async fn seed_admin(db: &PgPool, username: &str, password: &str) -> anyhow::Result<()> {
    let normalized = username.trim().to_lowercase();
    if normalized.is_empty() {
        anyhow::bail!("username cannot be empty");
    }
    if password.is_empty() {
        anyhow::bail!("password cannot be empty");
    }

    let hash = crypto::hash_password(password)?;
    let user_id = Uuid::new_v4();

    sqlx::query(
        r#"
        INSERT INTO "user" ("user_id", "username", "password", "role")
        VALUES ($1, $2, $3, 'admin')
        ON CONFLICT ("username") DO UPDATE
        SET "password" = EXCLUDED."password",
            "role" = 'admin',
            "deleted_at" = NULL,
            "updated_at" = now()
        "#,
    )
    .bind(user_id)
    .bind(&normalized)
    .bind(&hash)
    .execute(db)
    .await?;

    Ok(())
}

pub fn build_config_from_env(
    database_url: String,
    app_secret: String,
    web_url: String,
    web_dir: String,
) -> anyhow::Result<Config> {
    let env_flag = |name: &str| {
        std::env::var(name)
            .ok()
            .is_some_and(|v| !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("false"))
    };
    let env_csv = |name: &str| -> Vec<String> {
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
    };
    let env_first = |names: &[&str]| -> Option<String> {
        names.iter().find_map(|name| {
            std::env::var(name)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        })
    };

    common::validate_app_secret(&app_secret)?;
    let derived_secret = crypto::derive_secret(&app_secret);

    Ok(Config {
        database_url,
        bind: "0.0.0.0:3000".to_string(),
        app_secret,
        derived_secret,
        web_url,
        db_pool: env_first(&["VENUS_DB_POOL", "DB_POOL"])
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(20),
        two_factor_encryption_key: env_first(&["TWO_FACTOR_ENCRYPTION_KEY"]).and_then(|v| common::parse_hex_key_32(&v)),
        disable_login: env_flag("VENUS_DISABLE_LOGIN"),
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
        collect_api_endpoint: Some(
            env_first(&["VENUS_COLLECT_API_ENDPOINT", "COLLECT_API_ENDPOINT"])
                .unwrap_or_else(|| "/apps/venus/api/send".to_string()),
        ),
        mcp_enabled: env_flag("VENUS_MCP_ENABLED"),
        web_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;

    #[tokio::test]
    async fn tracker_script_renders_endpoint_without_placeholders() {
        let db = PgPoolOptions::new()
            .connect_lazy("postgres://localhost/db_orbit_venus")
            .expect("lazy pool");
        let cfg = Config {
            database_url: String::new(),
            bind: "127.0.0.1:0".into(),
            app_secret: "orbit-venus-test-secret".into(),
            derived_secret: crypto::derive_secret("orbit-venus-test-secret"),
            web_url: "https://orbit.circleit.dev".into(),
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
            num_proxies: Some(1),
            trusted_proxies: vec![],
            veyra_base_url: None,
            veyra_api_key: None,
            salt_rotation: "month".into(),
            tracker_script_names: vec![],
            collect_api_endpoint: Some("/venus/api/send".into()),
            mcp_enabled: false,
            web_dir: "web/apps/venus/build/client".into(),
        };
        let state = AppState {
            db,
            config: std::sync::Arc::new(cfg),
            geoip: Default::default(),
        };
        let rendered = ingest::render_tracker_script(&state.config);
        assert!(!rendered.contains("__COLLECT_API_HOST__"));
        assert!(!rendered.contains("__COLLECT_API_ENDPOINT__"));
        assert!(rendered.contains("https://orbit.circleit.dev"));
        assert!(rendered.contains("/venus/api/send"));
        assert!(rendered.contains("performance\")!==L"));
        assert!(rendered.contains("errors\")!==L"));
        assert!(rendered.contains("/api/record"));
    }
}
