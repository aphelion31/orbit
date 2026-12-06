pub mod analytics;
pub mod api;
pub mod cache;
pub mod config;
pub mod core;
pub mod geo;
pub mod meta;
pub mod qr;
pub mod redirect;
pub mod webhooks;

use axum::{Router, extract::Request, http::HeaderMap, response::Response};
use orbit_tool_veyra::VeyraConfig;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

pub use cache::KlyroCache;
pub use config::{KlyroConfig, normalize_domain_host};
pub use redirect::handle_short_domain_request;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct KlyroActor {
    pub email: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct ApiKeyAuth {
    pub id: Uuid,
    pub name: String,
    pub owner_email: String,
    pub scopes: Vec<String>,
}

#[derive(Clone)]
pub struct KlyroState {
    pub db: PgPool,
    pub cfg: Arc<KlyroConfig>,
    pub veyra: Arc<VeyraConfig>,
    pub cache: Arc<KlyroCache>,
    pub http: reqwest::Client,
}

impl KlyroState {
    pub fn new(db: PgPool, cfg: KlyroConfig, veyra: Arc<VeyraConfig>) -> Self {
        let cache = Arc::new(KlyroCache::with_configured_domains(
            cfg.short_domains.clone(),
        ));
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .expect("valid klyro reqwest client");
        Self {
            db,
            cfg: Arc::new(cfg),
            veyra,
            cache,
            http,
        }
    }

    pub fn default_domain(&self) -> &str {
        &self.cfg.default_domain
    }

    pub fn is_short_domain(&self, host: &str) -> bool {
        self.cache.is_short_domain(host)
    }
}

pub async fn migrate(pool: &PgPool) -> anyhow::Result<()> {
    sqlx::migrate!("./migrations").run(pool).await?;
    Ok(())
}

pub async fn seed_default_domains(st: &KlyroState) -> anyhow::Result<()> {
    for (idx, slug) in st.cfg.short_domains.iter().enumerate() {
        let norm = normalize_domain_host(slug);
        if norm.is_empty() {
            continue;
        }
        sqlx::query(
            "INSERT INTO klyro_domains (id, slug, is_primary, verified, owner_email)
             VALUES ($1, $2, $3, TRUE, 'system')
             ON CONFLICT (slug) DO NOTHING",
        )
        .bind(Uuid::new_v4())
        .bind(&norm)
        .bind(idx == 0)
        .execute(&st.db)
        .await?;
    }
    refresh_domain_cache(st).await?;
    Ok(())
}

pub async fn refresh_domain_cache(st: &KlyroState) -> anyhow::Result<()> {
    let rows = sqlx::query_as::<
        _,
        (
            Uuid,
            String,
            bool,
            bool,
            Option<String>,
            Option<String>,
            Option<String>,
            bool,
        ),
    >(
        "SELECT id, slug, is_primary, verified, placeholder_url, expired_url, not_found_url, case_sensitive
         FROM klyro_domains
         ORDER BY is_primary DESC, created_at ASC",
    )
    .fetch_all(&st.db)
    .await?;

    let list = rows
        .into_iter()
        .map(
            |(
                id,
                slug,
                is_primary,
                verified,
                placeholder_url,
                expired_url,
                not_found_url,
                case_sensitive,
            )| cache::CachedDomain {
                id,
                slug,
                is_primary,
                verified,
                placeholder_url,
                expired_url,
                not_found_url,
                case_sensitive,
            },
        )
        .collect();
    st.cache.replace_domains(list);
    Ok(())
}

pub fn has_api_key_header(headers: &HeaderMap) -> bool {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
        .map(str::trim)
        .is_some_and(|t| t.starts_with("klyro_"))
}

pub fn is_public_klyro_path(path: &str) -> bool {
    path == "/tools/klyro/health"
        || path.starts_with("/tools/klyro/assets/")
        || path == "/tools/klyro/s"
        || path.starts_with("/tools/klyro/s/")
        || path.starts_with("/tools/klyro/public/stats/")
        || path == "/tools/klyro/klyro-mark.svg"
        || path == "/tools/klyro/favicon.ico"
}

pub async fn verify_api_key(st: &KlyroState, headers: &HeaderMap) -> Option<ApiKeyAuth> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
        .map(str::trim)
        .filter(|t| t.starts_with("klyro_") && t.len() >= 16)?;

    let hash = hash_api_token(token);
    let row = sqlx::query_as::<_, (Uuid, String, String, Vec<String>)>(
        "SELECT id, name, owner_email, scopes
         FROM klyro_api_keys
         WHERE key_hash = $1
           AND revoked_at IS NULL
           AND (expires_at IS NULL OR expires_at > now())
         LIMIT 1",
    )
    .bind(&hash)
    .fetch_optional(&st.db)
    .await
    .ok()
    .flatten()?;

    let key_id = row.0;
    let db = st.db.clone();
    tokio::spawn(async move {
        let _ = sqlx::query("UPDATE klyro_api_keys SET last_used_at = now() WHERE id = $1")
            .bind(key_id)
            .execute(&db)
            .await;
    });

    Some(ApiKeyAuth {
        id: row.0,
        name: row.1,
        owner_email: row.2,
        scopes: row.3,
    })
}

pub fn hash_api_token(raw: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn router(st: KlyroState) -> Router {
    api::router(st)
}

pub async fn dispatch_short_domain(st: KlyroState, req: Request) -> Response {
    redirect::handle_short_domain_request(st, req).await
}
