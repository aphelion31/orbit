use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{
    collections::HashMap,
    str::FromStr,
    time::{Duration, Instant},
};

use crate::bridge::OrbitState;

pub const STANDARD_PREFIX: &str = "db_orbit_";
pub const DEFAULT_PULSAR_DB: &str = "db_orbit_pulsar";
pub const DEFAULT_SATURN_DB: &str = "db_orbit_saturn";
pub const DEFAULT_MERCURY_DB: &str = "db_orbit_mercury";
pub const DEFAULT_VENUS_DB: &str = "db_orbit_venus";
pub const DEFAULT_KLYRO_DB: &str = "db_orbit_klyro";
pub const DEFAULT_POLARIS_DB: &str = "db_orbit_polaris";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DbMeta {
    pub pulsar_name: String,
    pub saturn_name: String,
    pub mercury_name: String,
    pub venus_name: String,
    pub klyro_name: String,
    pub polaris_name: String,
    pub auto_create: bool,
}

impl Default for DbMeta {
    fn default() -> Self {
        Self {
            pulsar_name: DEFAULT_PULSAR_DB.to_string(),
            saturn_name: DEFAULT_SATURN_DB.to_string(),
            mercury_name: DEFAULT_MERCURY_DB.to_string(),
            venus_name: DEFAULT_VENUS_DB.to_string(),
            klyro_name: DEFAULT_KLYRO_DB.to_string(),
            polaris_name: DEFAULT_POLARIS_DB.to_string(),
            auto_create: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DbTargets {
    pub pulsar_url: String,
    pub saturn_url: String,
    pub mercury_url: String,
    pub venus_url: String,
    pub klyro_url: String,
    pub polaris_url: String,
    pub auto_create: bool,
    pub meta: DbMeta,
}

impl DbTargets {
    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup<F: Fn(&str) -> Option<String>>(lookup: F) -> Self {
        let non_empty = |k: &str| lookup(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let base = non_empty("ORBIT_DATABASE_URL");
        let pulsar_url = non_empty("PULSAR_DATABASE_URL").unwrap_or_else(|| {
            base.as_deref()
                .map(|b| replace_url_database(b, DEFAULT_PULSAR_DB))
                .unwrap_or_else(|| format!("postgres://localhost/{DEFAULT_PULSAR_DB}"))
        });
        let saturn_url = non_empty("SATURN_DATABASE_URL").unwrap_or_else(|| {
            base.as_deref()
                .map(|b| replace_url_database(b, DEFAULT_SATURN_DB))
                .unwrap_or_else(|| format!("postgres://localhost/{DEFAULT_SATURN_DB}"))
        });
        let mercury_url = non_empty("MERCURY_DATABASE_URL").unwrap_or_else(|| {
            base.as_deref()
                .map(|b| replace_url_database(b, DEFAULT_MERCURY_DB))
                .unwrap_or_else(|| derive_mercury_url(&pulsar_url))
        });
        let venus_url = non_empty("VENUS_DATABASE_URL").unwrap_or_else(|| {
            base.as_deref()
                .map(|b| replace_url_database(b, DEFAULT_VENUS_DB))
                .unwrap_or_else(|| replace_url_database(&pulsar_url, DEFAULT_VENUS_DB))
        });
        let klyro_url = non_empty("KLYRO_DATABASE_URL").unwrap_or_else(|| {
            base.as_deref()
                .map(|b| replace_url_database(b, DEFAULT_KLYRO_DB))
                .unwrap_or_else(|| replace_url_database(&pulsar_url, DEFAULT_KLYRO_DB))
        });
        let polaris_url = non_empty("POLARIS_DATABASE_URL").unwrap_or_else(|| {
            base.as_deref()
                .map(|b| replace_url_database(b, DEFAULT_POLARIS_DB))
                .unwrap_or_else(|| replace_url_database(&pulsar_url, DEFAULT_POLARIS_DB))
        });
        let auto_create = non_empty("ORBIT_AUTO_CREATE_DB")
            .map(|v| !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off"))
            .unwrap_or(true);

        let meta = DbMeta {
            pulsar_name: extract_db_name(&pulsar_url).unwrap_or_else(|| DEFAULT_PULSAR_DB.to_string()),
            saturn_name: extract_db_name(&saturn_url).unwrap_or_else(|| DEFAULT_SATURN_DB.to_string()),
            mercury_name: extract_db_name(&mercury_url).unwrap_or_else(|| DEFAULT_MERCURY_DB.to_string()),
            venus_name: extract_db_name(&venus_url).unwrap_or_else(|| DEFAULT_VENUS_DB.to_string()),
            klyro_name: extract_db_name(&klyro_url).unwrap_or_else(|| DEFAULT_KLYRO_DB.to_string()),
            polaris_name: extract_db_name(&polaris_url).unwrap_or_else(|| DEFAULT_POLARIS_DB.to_string()),
            auto_create,
        };

        Self {
            pulsar_url,
            saturn_url,
            mercury_url,
            venus_url,
            klyro_url,
            polaris_url,
            auto_create,
            meta,
        }
    }
}

pub fn routes() -> Router<OrbitState> {
    Router::new().route("/databases", get(get_databases))
}

/// Validates a PostgreSQL database identifier (`^[a-z][a-z0-9_]{0,62}$`) before DDL interpolation.
pub fn is_valid_db_ident(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 63
        && bytes[0].is_ascii_lowercase()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

pub fn extract_db_name(url: &str) -> Option<String> {
    PgConnectOptions::from_str(url)
        .ok()
        .and_then(|o| o.get_database().map(str::to_string))
        .filter(|s| !s.is_empty())
}

pub fn replace_url_database(url: &str, db_name: &str) -> String {
    let (base, suffix) = match url.find(['?', '#']) {
        Some(idx) => (&url[..idx], &url[idx..]),
        None => (url, ""),
    };
    let Some(scheme_pos) = base.find("://") else {
        return url.to_string();
    };
    let authority_start = scheme_pos + 3;
    let prefix = match base[authority_start..].find('/') {
        Some(rel) => &base[..authority_start + rel],
        None => base,
    };
    format!("{prefix}/{db_name}{suffix}")
}

pub fn derive_mercury_url(pulsar_url: &str) -> String {
    replace_url_database(pulsar_url, DEFAULT_MERCURY_DB)
}

async fn ensure_one_database(url: &str, require_pgvector: bool) -> anyhow::Result<()> {
    let opts = PgConnectOptions::from_str(url).map_err(|e| anyhow::anyhow!("Invalid PostgreSQL URL: {e}"))?;
    let db_name = opts
        .get_database()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("PostgreSQL URL is missing a database name"))?
        .to_string();

    if !is_valid_db_ident(&db_name) {
        anyhow::bail!("Refusing to auto-create database '{db_name}': name must match ^[a-z][a-z0-9_]{{0,62}}$");
    }

    let maint_opts = opts.clone().database("postgres");
    match PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(maint_opts)
        .await
    {
        Ok(maint_pool) => {
            let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM pg_database WHERE datname = $1")
                .bind(&db_name)
                .fetch_optional(&maint_pool)
                .await?;
            if exists.is_none() {
                let ddl = format!("CREATE DATABASE \"{db_name}\"");
                match sqlx::query(&ddl).execute(&maint_pool).await {
                    Ok(_) => tracing::info!(database = %db_name, "orbit auto-created database"),
                    Err(e) => tracing::warn!(
                        database = %db_name,
                        error = %e,
                        "orbit auto-create database skipped (assuming pre-provisioned or lacking CREATEDB)"
                    ),
                }
            }
            maint_pool.close().await;
        }
        Err(e) => {
            tracing::warn!(
                database = %db_name,
                error = %e,
                "could not connect to postgres maintenance DB; skipping auto-create"
            );
        }
    }

    if require_pgvector {
        if let Ok(target_pool) = PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(opts)
            .await
        {
            if let Err(e) = sqlx::query("CREATE EXTENSION IF NOT EXISTS vector")
                .execute(&target_pool)
                .await
            {
                tracing::warn!(
                    database = %db_name,
                    error = %e,
                    "could not enable pgvector extension automatically"
                );
            }
            target_pool.close().await;
        }
    }

    Ok(())
}

/// Ensures `db_orbit_pulsar` (+ pgvector), `db_orbit_saturn`, empty `db_orbit_mercury`, `db_orbit_venus`, `db_orbit_klyro`, and `db_orbit_polaris` exist.
pub async fn ensure_databases(targets: &DbTargets) -> anyhow::Result<()> {
    ensure_one_database(&targets.pulsar_url, true).await?;
    ensure_one_database(&targets.saturn_url, false).await?;
    // Leave Mercury DB completely empty (no tables/migrations) so Stalwart owns schema bootstrap/import.
    ensure_one_database(&targets.mercury_url, false).await?;
    ensure_one_database(&targets.venus_url, false).await?;
    ensure_one_database(&targets.klyro_url, false).await?;
    ensure_one_database(&targets.polaris_url, false).await?;
    Ok(())
}

struct DbProbe {
    status: &'static str,
    tables: Option<i64>,
    extensions: Vec<String>,
    latency_ms: Option<u64>,
}

async fn probe_pool(pool: Option<&PgPool>, exists_in_pg: bool) -> DbProbe {
    let Some(pool) = pool else {
        return DbProbe {
            status: if exists_in_pg { "unavailable" } else { "not_created" },
            tables: None,
            extensions: Vec::new(),
            latency_ms: None,
        };
    };

    let started = Instant::now();
    let res: Result<(i64, Vec<String>), sqlx::Error> = sqlx::query_as(
        "SELECT
            (SELECT count(*)::bigint FROM pg_stat_user_tables) AS tbls,
            COALESCE(
                (SELECT array_agg(extname::text ORDER BY extname) FROM pg_extension WHERE extname <> 'plpgsql'),
                ARRAY[]::text[]
            ) AS exts",
    )
    .fetch_one(pool)
    .await;

    match res {
        Ok((tables, extensions)) => DbProbe {
            status: "ok",
            tables: Some(tables),
            extensions,
            latency_ms: Some(started.elapsed().as_millis().min(u64::MAX as u128) as u64),
        },
        Err(_) => DbProbe {
            status: if exists_in_pg { "unavailable" } else { "not_created" },
            tables: None,
            extensions: Vec::new(),
            latency_ms: None,
        },
    }
}

fn format_bytes_pretty(bytes: i64) -> String {
    if bytes <= 0 {
        return "0 B".to_string();
    }
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut val = bytes as f64;
    let mut idx = 0usize;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else if val >= 10.0 {
        format!("{:.0} {}", val, UNITS[idx])
    } else {
        format!("{:.1} {}", val, UNITS[idx])
    }
}

pub(crate) async fn get_databases(
    State(st): State<OrbitState>,
    req: Request,
) -> Result<Response, pulsar::common::ApiError> {
    let (mut parts, _body) = req.into_parts();
    let Some(user) = crate::auth_bridge::authenticate_request(&st, &mut parts).await else {
        return Err(pulsar::common::ApiError::unauthorized());
    };
    let acc = crate::access::resolve_access(&st, &user.email).await;
    if !acc.is_superadmin {
        return Err(pulsar::common::ApiError::forbidden());
    }

    let names = vec![
        st.db_meta.pulsar_name.clone(),
        st.db_meta.saturn_name.clone(),
        st.db_meta.mercury_name.clone(),
        st.db_meta.venus_name.clone(),
        st.db_meta.klyro_name.clone(),
        st.db_meta.polaris_name.clone(),
        orbit_tool_relay::DB_NAME.to_string(),
    ];

    let rows: Vec<(String, i64, String)> = sqlx::query_as(
        "SELECT datname,
                pg_database_size(datname)::bigint AS size_bytes,
                pg_size_pretty(pg_database_size(datname)) AS size_pretty
         FROM pg_database
         WHERE datname = ANY($1)",
    )
    .bind(&names)
    .fetch_all(&st.pulsar.db)
    .await
    .unwrap_or_default();

    let size_map: HashMap<String, (i64, String)> = rows.into_iter().map(|(n, b, p)| (n, (b, p))).collect();

    let veyra_fut = async {
        if st.veyra.is_configured() {
            Some(st.veyra.probe_db_status().await)
        } else {
            None
        }
    };
    let polaris_pg_size = size_map.get(&st.db_meta.polaris_name).cloned();
    let polaris_fut = async {
        if st.polaris.is_configured() {
            Some(
                st.polaris
                    .probe_db_status(&st.db_meta.polaris_name, polaris_pg_size)
                    .await,
            )
        } else {
            None
        }
    };

    let relay_pg_size = size_map.get(orbit_tool_relay::DB_NAME).cloned();
    let relay_fut = async {
        if st.relay.is_configured() {
            Some(st.relay.probe_db_status(relay_pg_size).await)
        } else {
            None
        }
    };

    let (p_probe, s_probe, m_probe, v_probe, k_probe, veyra_db, polaris_db, relay_db) = tokio::join!(
        probe_pool(Some(&st.pulsar.db), size_map.contains_key(&st.db_meta.pulsar_name)),
        probe_pool(Some(&st.saturn.db), size_map.contains_key(&st.db_meta.saturn_name)),
        probe_pool(st.mercury.db.as_ref(), size_map.contains_key(&st.db_meta.mercury_name)),
        probe_pool(Some(&st.venus.db), size_map.contains_key(&st.db_meta.venus_name)),
        probe_pool(Some(&st.klyro.db), size_map.contains_key(&st.db_meta.klyro_name)),
        veyra_fut,
        polaris_fut,
        relay_fut,
    );

    let (klyro_bytes, klyro_pretty) = match size_map.get(&st.db_meta.klyro_name) {
        Some((b, p)) => (Some(*b), Some(p.clone())),
        None => (None, None),
    };

    let mut tool_databases = Vec::new();
    if let Some(v) = veyra_db {
        tool_databases.push(v);
    }
    if let Some(p) = polaris_db {
        tool_databases.push(p);
    }
    if let Some(r) = relay_db {
        tool_databases.push(r);
    }
    tool_databases.push(json!({
        "key": "klyro",
        "name": st.db_meta.klyro_name,
        "app": "Klyro · Short Links",
        "engine": "PostgreSQL",
        "status": k_probe.status,
        "size_bytes": klyro_bytes,
        "size_pretty": klyro_pretty,
        "tables": k_probe.tables,
        "extensions": k_probe.extensions,
        "latency_ms": k_probe.latency_ms,
    }));

    let entries = [
        ("pulsar", "Pulsar · CS Desk", &st.db_meta.pulsar_name, p_probe),
        ("saturn", "Saturn · Backlog", &st.db_meta.saturn_name, s_probe),
        ("mercury", "Mercury · Mail", &st.db_meta.mercury_name, m_probe),
        ("venus", "Venus · Analytics", &st.db_meta.venus_name, v_probe),
    ];

    let mut total_bytes: i64 = 0;
    let mut databases = Vec::with_capacity(entries.len());

    for (key, app, db_name, probe) in entries {
        let (size_bytes, size_pretty) = match size_map.get(db_name) {
            Some((b, p)) => {
                total_bytes = total_bytes.saturating_add(*b);
                (Some(*b), Some(p.clone()))
            }
            None => (None, None),
        };
        databases.push(json!({
            "key": key,
            "name": db_name,
            "app": app,
            "engine": "PostgreSQL",
            "status": probe.status,
            "size_bytes": size_bytes,
            "size_pretty": size_pretty,
            "tables": probe.tables,
            "extensions": probe.extensions,
            "latency_ms": probe.latency_ms,
        }));
    }

    let mut res = Json(json!({
        "engine": "PostgreSQL",
        "naming_standard": format!("{STANDARD_PREFIX}<app>"),
        "auto_create": st.db_meta.auto_create,
        "total_size_bytes": total_bytes,
        "total_size_pretty": format_bytes_pretty(total_bytes),
        "user": {
            "email": user.email,
            "name": user.name,
        },
        "databases": databases,
        "tool_databases": tool_databases,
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

    #[test]
    fn validates_pg_database_identifiers_strictly() {
        assert!(is_valid_db_ident("db_orbit_pulsar"));
        assert!(is_valid_db_ident("db_orbit_saturn"));
        assert!(is_valid_db_ident("db_orbit_mercury"));
        assert!(is_valid_db_ident("orbit_pulsar_smoke_1234"));

        assert!(!is_valid_db_ident(""));
        assert!(!is_valid_db_ident("1db"));
        assert!(!is_valid_db_ident("Db_Orbit"));
        assert!(!is_valid_db_ident("db-orbit"));
        assert!(!is_valid_db_ident("db_orbit; DROP TABLE users;"));
        assert!(!is_valid_db_ident(&"a".repeat(64)));
    }

    #[test]
    fn derives_mercury_url_preserving_credentials_and_query() {
        assert_eq!(
            derive_mercury_url("postgres://orbit:s%40cret@postgres:5432/db_orbit_pulsar?sslmode=require"),
            "postgres://orbit:s%40cret@postgres:5432/db_orbit_mercury?sslmode=require"
        );
        assert_eq!(
            derive_mercury_url("postgres://localhost/orbit_pulsar"),
            "postgres://localhost/db_orbit_mercury"
        );
        assert_eq!(
            replace_url_database("postgres://orbit:pass@127.0.0.1:5432", "db_orbit_saturn"),
            "postgres://orbit:pass@127.0.0.1:5432/db_orbit_saturn"
        );
        assert_eq!(
            replace_url_database("postgresql:///old?host=/var/run/postgresql", "db_orbit_mercury"),
            "postgresql:///db_orbit_mercury?host=/var/run/postgresql"
        );
    }

    #[test]
    fn db_targets_from_lookup_standardizes_names_and_auto_create() {
        let t = DbTargets::from_lookup(|_| None);
        assert_eq!(t.meta.pulsar_name, "db_orbit_pulsar");
        assert_eq!(t.meta.saturn_name, "db_orbit_saturn");
        assert_eq!(t.meta.mercury_name, "db_orbit_mercury");
        assert_eq!(t.meta.venus_name, "db_orbit_venus");
        assert_eq!(t.meta.klyro_name, "db_orbit_klyro");
        assert_eq!(t.meta.polaris_name, "db_orbit_polaris");
        assert!(t.auto_create);

        let from_base = DbTargets::from_lookup(|k| match k {
            "ORBIT_DATABASE_URL" => Some("postgres://orbit:pw@db.internal:5432".into()),
            "ORBIT_AUTO_CREATE_DB" => Some("false".into()),
            _ => None,
        });
        assert_eq!(
            from_base.pulsar_url,
            "postgres://orbit:pw@db.internal:5432/db_orbit_pulsar"
        );
        assert_eq!(
            from_base.saturn_url,
            "postgres://orbit:pw@db.internal:5432/db_orbit_saturn"
        );
        assert_eq!(
            from_base.mercury_url,
            "postgres://orbit:pw@db.internal:5432/db_orbit_mercury"
        );
        assert_eq!(
            from_base.venus_url,
            "postgres://orbit:pw@db.internal:5432/db_orbit_venus"
        );
        assert_eq!(
            from_base.polaris_url,
            "postgres://orbit:pw@db.internal:5432/db_orbit_polaris"
        );
        assert!(!from_base.auto_create);
    }
}
