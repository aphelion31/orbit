use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, patch, post},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::HashMap;
use tower_http::services::{ServeDir, ServeFile};
use uuid::Uuid;

use crate::{
    KlyroActor, KlyroState, analytics,
    config::normalize_domain_host,
    core::{
        TestVariant, generate_nanoid, hash_password, is_reserved_key_global, is_safe_redirect_url, is_unsupported_key,
        is_valid_key, normalize_destination_url,
    },
    hash_api_token, meta, qr, redirect, refresh_domain_cache, verify_api_key, webhooks,
};

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
}

impl ApiError {
    pub fn bad(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: msg.into(),
        }
    }
    pub fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: "Unauthorized".to_string(),
        }
    }
    pub fn conflict(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message: msg.into(),
        }
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: msg.into(),
        }
    }
    pub fn db(err: sqlx::Error) -> Self {
        tracing::error!(error = %err, "klyro database error");
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: "Database operation failed".to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

#[derive(Clone, Debug)]
pub struct ResolvedActor {
    pub email: String,
    pub auth_via: &'static str,
}

pub async fn resolve_actor(
    st: &KlyroState,
    headers: &HeaderMap,
    ext: &axum::http::Extensions,
) -> Result<ResolvedActor, ApiError> {
    if let Some(actor) = ext.get::<KlyroActor>() {
        return Ok(ResolvedActor {
            email: actor.email.clone(),
            auth_via: "orbit_sso",
        });
    }
    if let Some(api_key) = verify_api_key(st, headers).await {
        return Ok(ResolvedActor {
            email: api_key.owner_email,
            auth_via: "api_key",
        });
    }
    Err(ApiError::unauthorized())
}

pub fn router(st: KlyroState) -> Router {
    let web_dir = st.cfg.web_dir.clone();
    let index_html = web_dir.join("index.html");
    let spa = ServeDir::new(&web_dir).fallback(ServeFile::new(&index_html));

    let api_routes = Router::new()
        .route("/me", get(get_me))
        .route("/links", get(list_links).post(create_link))
        .route("/links/bulk", post(bulk_create_links))
        .route("/links/bulk-action", post(bulk_link_action))
        .route("/links/export", get(export_links_csv))
        .route("/links/exists", get(check_link_exists))
        .route("/links/{id}", get(get_link).patch(update_link).delete(delete_link))
        .route("/analytics/summary", get(analytics::get_summary))
        .route("/analytics/timeseries", get(analytics::get_timeseries))
        .route("/analytics/breakdown", get(analytics::get_breakdown))
        .route("/analytics/events", get(analytics::get_events))
        .route("/domains", get(list_domains).post(create_domain))
        .route("/domains/{id}", patch(update_domain).delete(delete_domain))
        .route("/domains/{id}/verify", post(verify_domain))
        .route("/folders", get(list_folders).post(create_folder))
        .route("/folders/{id}", patch(update_folder).delete(delete_folder))
        .route("/tags", get(list_tags).post(create_tag))
        .route("/tags/{id}", patch(update_tag).delete(delete_tag))
        .route("/utm-templates", get(list_utm_templates).post(create_utm_template))
        .route(
            "/utm-templates/{id}",
            patch(update_utm_template).delete(delete_utm_template),
        )
        .route("/api-keys", get(list_api_keys).post(create_api_key))
        .route("/api-keys/{id}", patch(revoke_api_key).delete(delete_api_key))
        .route("/webhooks", get(list_webhooks).post(create_webhook))
        .route("/webhooks/{id}", patch(update_webhook).delete(delete_webhook))
        .route("/webhooks/{id}/test", post(test_webhook))
        .route("/qr", get(qr::get_qr))
        .route("/metatags", get(meta::get_metatags));

    let klyro_router = Router::new()
        .route("/health", get(health))
        .route("/klyro-mark.svg", get(klyro_mark_svg))
        .route("/public/stats/{domain}/{key}", get(analytics::get_public_stats))
        .route(
            "/s",
            axum::routing::any(|State(st): State<KlyroState>, req| async move {
                redirect::handle_fallback_redirect(State(st), "/".to_string(), req).await
            }),
        )
        .route(
            "/s/{*key}",
            axum::routing::any(
                |State(st): State<KlyroState>, Path(key): Path<String>, req| async move {
                    redirect::handle_fallback_redirect(State(st), key, req).await
                },
            ),
        )
        .nest("/api/v1", api_routes)
        .route_service("/", ServeFile::new(&index_html))
        .nest_service("/assets", ServeDir::new(web_dir.join("assets")))
        .fallback_service(spa)
        .with_state(st);

    Router::new()
        .route("/tools/klyro", get(|| async { Redirect::to("/tools/klyro/") }))
        .nest("/tools/klyro/", klyro_router)
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "service": "klyro",
        "version": crate::VERSION,
    }))
}

async fn klyro_mark_svg() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=2592000"),
        ],
        include_str!("../../../../web/tools/klyro-mark.svg"),
    )
}

async fn get_me(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
) -> Result<Response, ApiError> {
    let actor = resolve_actor(&st, &headers, &ext).await?;
    Ok(Json(json!({
        "email": actor.email,
        "auth_via": actor.auth_via,
        "version": crate::VERSION,
        "default_domain": st.cfg.default_domain,
        "short_domains": st.cfg.short_domains,
        "veyra_configured": st.veyra.is_configured(),
    }))
    .into_response())
}

#[derive(Deserialize)]
struct LinksQuery {
    search: Option<String>,
    domain: Option<String>,
    folder_id: Option<Uuid>,
    tag_id: Option<Uuid>,
    archived: Option<bool>,
    sort: Option<String>,
    page: Option<i64>,
    per_page: Option<i64>,
}

fn deserialize_some<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
struct UpsertLinkBody {
    url: Option<String>,
    domain: Option<String>,
    key: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some")]
    title: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    description: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    image: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    video: Option<Option<String>>,
    proxy: Option<bool>,
    rewrite: Option<bool>,
    do_index: Option<bool>,
    archived: Option<bool>,
    disabled: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_some")]
    expires_at: Option<Option<DateTime<Utc>>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    expired_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    password: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    ios_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    android_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    geo_json: Option<Option<HashMap<String, String>>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    test_variants: Option<Option<Vec<TestVariant>>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    test_completed_at: Option<Option<DateTime<Utc>>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    utm_source: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    utm_medium: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    utm_campaign: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    utm_term: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    utm_content: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    utm_ref: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    comments: Option<Option<String>>,
    public_stats: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_some")]
    external_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    folder_id: Option<Option<Uuid>>,
    tag_ids: Option<Vec<Uuid>>,
}

#[derive(Deserialize)]
struct BulkCreateBody {
    links: Vec<UpsertLinkBody>,
}

#[derive(Deserialize)]
struct BulkActionBody {
    ids: Vec<Uuid>,
    action: String,
    folder_id: Option<Uuid>,
    tag_id: Option<Uuid>,
}

async fn list_links(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Query(q): Query<LinksQuery>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let page = q.page.unwrap_or(1).max(1);
    let per_page = q.per_page.unwrap_or(25).clamp(1, 100);
    let offset = (page - 1) * per_page;

    let search = q
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{s}%"));
    let domain = q.domain.as_deref().map(normalize_domain_host).filter(|d| !d.is_empty());
    let archived = q.archived.unwrap_or(false);
    let sort_mode = match q.sort.as_deref() {
        Some("clicks") => "clicks",
        Some("last_clicked") => "last_clicked",
        _ => "created_at",
    };

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint
         FROM klyro_links l
         WHERE l.archived = $1
           AND ($2::text IS NULL OR lower(l.domain) = lower($2))
           AND ($3::uuid IS NULL OR l.folder_id = $3)
           AND ($4::uuid IS NULL OR EXISTS (SELECT 1 FROM klyro_link_tags lt WHERE lt.link_id = l.id AND lt.tag_id = $4))
           AND ($5::text IS NULL OR l.key ILIKE $5 OR l.url ILIKE $5 OR COALESCE(l.title, '') ILIKE $5 OR COALESCE(l.comments, '') ILIKE $5)",
    )
    .bind(archived)
    .bind(domain.as_deref())
    .bind(q.folder_id)
    .bind(q.tag_id)
    .bind(search.as_deref())
    .fetch_one(&st.db)
    .await
    .map_err(ApiError::db)?;

    let order_clause = match sort_mode {
        "clicks" => "l.clicks DESC, l.created_at DESC",
        "last_clicked" => "l.last_clicked_at DESC NULLS LAST, l.created_at DESC",
        _ => "l.created_at DESC",
    };

    let sql = format!(
        "SELECT l.*
         FROM klyro_links l
         WHERE l.archived = $1
           AND ($2::text IS NULL OR lower(l.domain) = lower($2))
           AND ($3::uuid IS NULL OR l.folder_id = $3)
           AND ($4::uuid IS NULL OR EXISTS (SELECT 1 FROM klyro_link_tags lt WHERE lt.link_id = l.id AND lt.tag_id = $4))
           AND ($5::text IS NULL OR l.key ILIKE $5 OR l.url ILIKE $5 OR COALESCE(l.title, '') ILIKE $5 OR COALESCE(l.comments, '') ILIKE $5)
         ORDER BY {order_clause}
         LIMIT $6 OFFSET $7"
    );

    let rows = sqlx::query(&sql)
        .bind(archived)
        .bind(domain.as_deref())
        .bind(q.folder_id)
        .bind(q.tag_id)
        .bind(search.as_deref())
        .bind(per_page)
        .bind(offset)
        .fetch_all(&st.db)
        .await
        .map_err(ApiError::db)?;

    let link_ids: Vec<Uuid> = rows.iter().map(|r| r.get("id")).collect();
    let tags_map = fetch_tags_for_links(&st, &link_ids).await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let id: Uuid = r.get("id");
            row_to_link_json(&r, tags_map.get(&id).cloned().unwrap_or_default())
        })
        .collect();

    Ok(Json(json!({
        "items": items,
        "total": total,
        "page": page,
        "per_page": per_page,
    }))
    .into_response())
}

async fn get_link(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let row = sqlx::query("SELECT * FROM klyro_links WHERE id = $1 LIMIT 1")
        .bind(id)
        .fetch_optional(&st.db)
        .await
        .map_err(ApiError::db)?
        .ok_or_else(|| ApiError::not_found("Link not found"))?;
    let tags = fetch_tags_for_links(&st, &[id]).await?;
    Ok(Json(row_to_link_json(&row, tags.get(&id).cloned().unwrap_or_default())).into_response())
}

#[derive(Deserialize)]
struct ExistsQuery {
    domain: Option<String>,
    key: String,
}

async fn check_link_exists(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Query(q): Query<ExistsQuery>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let domain = q
        .domain
        .as_deref()
        .map(normalize_domain_host)
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| st.cfg.default_domain.clone());
    let key = normalize_new_key(&st, &domain, q.key.trim()).await?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM klyro_links WHERE lower(domain) = lower($1) AND key = $2)")
            .bind(&domain)
            .bind(&key)
            .fetch_one(&st.db)
            .await
            .map_err(ApiError::db)?;
    Ok(Json(json!({ "exists": exists, "domain": domain, "key": key })).into_response())
}

async fn create_link(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Json(body): Json<UpsertLinkBody>,
) -> Result<Response, ApiError> {
    let actor = resolve_actor(&st, &headers, &ext).await?;
    let created = insert_one_link(&st, &actor.email, body).await?;
    webhooks::spawn_dispatch(st.db.clone(), st.http.clone(), "link.created", created.clone());
    Ok((StatusCode::CREATED, Json(created)).into_response())
}

async fn bulk_create_links(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Json(body): Json<BulkCreateBody>,
) -> Result<Response, ApiError> {
    let actor = resolve_actor(&st, &headers, &ext).await?;
    if body.links.is_empty() || body.links.len() > 250 {
        return Err(ApiError::bad("Provide between 1 and 250 links per batch"));
    }
    let mut created = Vec::new();
    let mut errors = Vec::new();
    for (idx, item) in body.links.into_iter().enumerate() {
        match insert_one_link(&st, &actor.email, item).await {
            Ok(v) => created.push(v),
            Err(e) => errors.push(json!({ "index": idx, "error": e.message })),
        }
    }
    Ok(Json(json!({
        "created": created,
        "errors": errors,
    }))
    .into_response())
}

async fn insert_one_link(st: &KlyroState, owner_email: &str, body: UpsertLinkBody) -> Result<Value, ApiError> {
    let raw_url = body
        .url
        .as_deref()
        .ok_or_else(|| ApiError::bad("Destination url is required"))?;
    let url = normalize_destination_url(raw_url)
        .ok_or_else(|| ApiError::bad("Invalid or unsafe destination URL (must be http/https)"))?;

    let domain = body
        .domain
        .as_deref()
        .map(normalize_domain_host)
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| st.cfg.default_domain.clone());

    let domain_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM klyro_domains WHERE lower(slug) = lower($1) LIMIT 1")
            .bind(&domain)
            .fetch_optional(&st.db)
            .await
            .map_err(ApiError::db)?;

    let key = match body.key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        Some(custom) => normalize_new_key(st, &domain, custom).await?,
        None => next_available_nanoid(st, &domain).await?,
    };

    let expired_url = validate_optional_url(body.expired_url.flatten())?;
    let ios_url = validate_optional_url(body.ios_url.flatten())?;
    let android_url = validate_optional_url(body.android_url.flatten())?;
    let image = validate_optional_url(body.image.flatten())?;
    let video = validate_optional_url(body.video.flatten())?;
    let geo_json = validate_geo_map(body.geo_json.flatten())?;
    let test_variants = validate_test_variants(body.test_variants.flatten())?;

    let password_hash = match body.password.flatten() {
        Some(pw) if !pw.trim().is_empty() => Some(hash_password(pw.trim()).map_err(ApiError::bad)?),
        _ => None,
    };

    let id = Uuid::new_v4();
    let disabled_at = if body.disabled.unwrap_or(false) {
        Some(Utc::now())
    } else {
        None
    };

    let row = sqlx::query(
        "INSERT INTO klyro_links (
            id, domain_id, domain, key, url, title, description, image, video,
            proxy, rewrite, do_index, archived, disabled_at, expires_at, expired_url,
            password_hash, ios_url, android_url, geo_json, test_variants, test_completed_at,
            utm_source, utm_medium, utm_campaign, utm_term, utm_content, utm_ref,
            comments, public_stats, external_id, folder_id, owner_email
         ) VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9,
            $10, $11, $12, $13, $14, $15, $16,
            $17, $18, $19, $20, $21, $22,
            $23, $24, $25, $26, $27, $28,
            $29, $30, $31, $32, $33
         ) RETURNING *",
    )
    .bind(id)
    .bind(domain_id)
    .bind(&domain)
    .bind(&key)
    .bind(&url)
    .bind(clean_opt(body.title.flatten()))
    .bind(clean_opt(body.description.flatten()))
    .bind(image)
    .bind(video)
    .bind(body.proxy.unwrap_or(false))
    .bind(body.rewrite.unwrap_or(false))
    .bind(body.do_index.unwrap_or(false))
    .bind(body.archived.unwrap_or(false))
    .bind(disabled_at)
    .bind(body.expires_at.flatten())
    .bind(expired_url)
    .bind(password_hash)
    .bind(ios_url)
    .bind(android_url)
    .bind(geo_json)
    .bind(test_variants)
    .bind(body.test_completed_at.flatten())
    .bind(clean_opt(body.utm_source.flatten()))
    .bind(clean_opt(body.utm_medium.flatten()))
    .bind(clean_opt(body.utm_campaign.flatten()))
    .bind(clean_opt(body.utm_term.flatten()))
    .bind(clean_opt(body.utm_content.flatten()))
    .bind(clean_opt(body.utm_ref.flatten()))
    .bind(clean_opt(body.comments.flatten()))
    .bind(body.public_stats.unwrap_or(false))
    .bind(clean_opt(body.external_id.flatten()))
    .bind(body.folder_id.flatten())
    .bind(owner_email)
    .fetch_one(&st.db)
    .await
    .map_err(|e| {
        if let Some(db_err) = e.as_database_error()
            && db_err.code().as_deref() == Some("23505")
        {
            return ApiError::conflict(format!("Short key `{domain}/{key}` already exists"));
        }
        ApiError::db(e)
    })?;

    if let Some(tag_ids) = body.tag_ids {
        sync_link_tags(&st.db, id, &tag_ids).await?;
    }
    st.cache.invalidate_link(&domain, &key);
    let tags = fetch_tags_for_links(st, &[id]).await?;
    Ok(row_to_link_json(&row, tags.get(&id).cloned().unwrap_or_default()))
}

async fn update_link(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
    Json(body): Json<UpsertLinkBody>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let existing = sqlx::query("SELECT * FROM klyro_links WHERE id = $1 LIMIT 1")
        .bind(id)
        .fetch_optional(&st.db)
        .await
        .map_err(ApiError::db)?
        .ok_or_else(|| ApiError::not_found("Link not found"))?;

    let old_domain: String = existing.get("domain");
    let old_key: String = existing.get("key");

    let url = match body.url.as_deref() {
        Some(u) => normalize_destination_url(u).ok_or_else(|| ApiError::bad("Invalid or unsafe destination URL"))?,
        None => existing.get("url"),
    };
    let domain = match body.domain.as_deref() {
        Some(d) => {
            let norm = normalize_domain_host(d);
            if norm.is_empty() { old_domain.clone() } else { norm }
        }
        None => old_domain.clone(),
    };
    let key = match body.key.as_deref().map(str::trim) {
        Some(k) if !k.is_empty() => normalize_new_key(&st, &domain, k).await?,
        _ => old_key.clone(),
    };
    let domain_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM klyro_domains WHERE lower(slug) = lower($1) LIMIT 1")
            .bind(&domain)
            .fetch_optional(&st.db)
            .await
            .map_err(ApiError::db)?;

    let password_hash: Option<String> = match body.password {
        Some(Some(pw)) if !pw.trim().is_empty() => Some(hash_password(pw.trim()).map_err(ApiError::bad)?),
        Some(Some(_)) | Some(None) => None,
        None => existing.get("password_hash"),
    };
    let disabled_at: Option<DateTime<Utc>> = match body.disabled {
        Some(true) => existing
            .get::<Option<DateTime<Utc>>, _>("disabled_at")
            .or_else(|| Some(Utc::now())),
        Some(false) => None,
        None => existing.get("disabled_at"),
    };

    let expired_url = match body.expired_url {
        Some(v) => validate_optional_url(v)?,
        None => existing.get("expired_url"),
    };
    let ios_url = match body.ios_url {
        Some(v) => validate_optional_url(v)?,
        None => existing.get("ios_url"),
    };
    let android_url = match body.android_url {
        Some(v) => validate_optional_url(v)?,
        None => existing.get("android_url"),
    };
    let geo_json = match body.geo_json {
        Some(v) => validate_geo_map(v)?,
        None => existing.get("geo_json"),
    };
    let test_variants = match body.test_variants {
        Some(v) => validate_test_variants(v)?,
        None => existing.get("test_variants"),
    };

    let row = sqlx::query(
        "UPDATE klyro_links SET
            domain_id = $2, domain = $3, key = $4, url = $5,
            title = $6, description = $7, image = $8, video = $9,
            proxy = $10, rewrite = $11, do_index = $12, archived = $13,
            disabled_at = $14, expires_at = $15, expired_url = $16, password_hash = $17,
            ios_url = $18, android_url = $19, geo_json = $20, test_variants = $21,
            test_completed_at = $22, utm_source = $23, utm_medium = $24, utm_campaign = $25,
            utm_term = $26, utm_content = $27, utm_ref = $28, comments = $29,
            public_stats = $30, external_id = $31, folder_id = $32, updated_at = now()
         WHERE id = $1
         RETURNING *",
    )
    .bind(id)
    .bind(domain_id)
    .bind(&domain)
    .bind(&key)
    .bind(&url)
    .bind(match body.title {
        Some(v) => clean_opt(v),
        None => existing.get("title"),
    })
    .bind(match body.description {
        Some(v) => clean_opt(v),
        None => existing.get("description"),
    })
    .bind(match body.image {
        Some(u) => validate_optional_url(u)?,
        None => existing.get("image"),
    })
    .bind(match body.video {
        Some(u) => validate_optional_url(u)?,
        None => existing.get("video"),
    })
    .bind(body.proxy.unwrap_or_else(|| existing.get("proxy")))
    .bind(body.rewrite.unwrap_or_else(|| existing.get("rewrite")))
    .bind(body.do_index.unwrap_or_else(|| existing.get("do_index")))
    .bind(body.archived.unwrap_or_else(|| existing.get("archived")))
    .bind(disabled_at)
    .bind(match body.expires_at {
        Some(v) => v,
        None => existing.get("expires_at"),
    })
    .bind(expired_url)
    .bind(password_hash)
    .bind(ios_url)
    .bind(android_url)
    .bind(geo_json)
    .bind(test_variants)
    .bind(match body.test_completed_at {
        Some(v) => v,
        None => existing.get("test_completed_at"),
    })
    .bind(match body.utm_source {
        Some(v) => clean_opt(v),
        None => existing.get("utm_source"),
    })
    .bind(match body.utm_medium {
        Some(v) => clean_opt(v),
        None => existing.get("utm_medium"),
    })
    .bind(match body.utm_campaign {
        Some(v) => clean_opt(v),
        None => existing.get("utm_campaign"),
    })
    .bind(match body.utm_term {
        Some(v) => clean_opt(v),
        None => existing.get("utm_term"),
    })
    .bind(match body.utm_content {
        Some(v) => clean_opt(v),
        None => existing.get("utm_content"),
    })
    .bind(match body.utm_ref {
        Some(v) => clean_opt(v),
        None => existing.get("utm_ref"),
    })
    .bind(match body.comments {
        Some(v) => clean_opt(v),
        None => existing.get("comments"),
    })
    .bind(body.public_stats.unwrap_or_else(|| existing.get("public_stats")))
    .bind(match body.external_id {
        Some(v) => clean_opt(v),
        None => existing.get("external_id"),
    })
    .bind(match body.folder_id {
        Some(v) => v,
        None => existing.get("folder_id"),
    })
    .fetch_one(&st.db)
    .await
    .map_err(|e| {
        if let Some(db_err) = e.as_database_error()
            && db_err.code().as_deref() == Some("23505")
        {
            return ApiError::conflict(format!("Short key `{domain}/{key}` already exists"));
        }
        ApiError::db(e)
    })?;

    if let Some(tag_ids) = body.tag_ids {
        sync_link_tags(&st.db, id, &tag_ids).await?;
    }
    st.cache.invalidate_link(&old_domain, &old_key);
    st.cache.invalidate_link(&domain, &key);
    let tags = fetch_tags_for_links(&st, &[id]).await?;
    let payload = row_to_link_json(&row, tags.get(&id).cloned().unwrap_or_default());
    webhooks::spawn_dispatch(st.db.clone(), st.http.clone(), "link.updated", payload.clone());
    Ok(Json(payload).into_response())
}

async fn delete_link(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let row = sqlx::query("DELETE FROM klyro_links WHERE id = $1 RETURNING id, domain, key")
        .bind(id)
        .fetch_optional(&st.db)
        .await
        .map_err(ApiError::db)?
        .ok_or_else(|| ApiError::not_found("Link not found"))?;
    let domain: String = row.get("domain");
    let key: String = row.get("key");
    st.cache.invalidate_link(&domain, &key);
    webhooks::spawn_dispatch(
        st.db.clone(),
        st.http.clone(),
        "link.deleted",
        json!({ "id": id, "domain": domain, "key": key }),
    );
    Ok(Json(json!({ "deleted": true, "id": id })).into_response())
}

async fn bulk_link_action(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Json(body): Json<BulkActionBody>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    if body.ids.is_empty() {
        return Err(ApiError::bad("No link ids provided"));
    }
    let affected = match body.action.as_str() {
        "archive" => sqlx::query("UPDATE klyro_links SET archived = TRUE, updated_at = now() WHERE id = ANY($1)")
            .bind(&body.ids)
            .execute(&st.db)
            .await
            .map_err(ApiError::db)?
            .rows_affected(),
        "unarchive" => sqlx::query("UPDATE klyro_links SET archived = FALSE, updated_at = now() WHERE id = ANY($1)")
            .bind(&body.ids)
            .execute(&st.db)
            .await
            .map_err(ApiError::db)?
            .rows_affected(),
        "delete" => sqlx::query("DELETE FROM klyro_links WHERE id = ANY($1)")
            .bind(&body.ids)
            .execute(&st.db)
            .await
            .map_err(ApiError::db)?
            .rows_affected(),
        "move_folder" => sqlx::query("UPDATE klyro_links SET folder_id = $2, updated_at = now() WHERE id = ANY($1)")
            .bind(&body.ids)
            .bind(body.folder_id)
            .execute(&st.db)
            .await
            .map_err(ApiError::db)?
            .rows_affected(),
        "add_tag" => {
            let tag_id = body
                .tag_id
                .ok_or_else(|| ApiError::bad("tag_id required for add_tag"))?;
            sqlx::query(
                "INSERT INTO klyro_link_tags (link_id, tag_id)
                 SELECT x, $2 FROM UNNEST($1::uuid[]) AS x
                 ON CONFLICT DO NOTHING",
            )
            .bind(&body.ids)
            .bind(tag_id)
            .execute(&st.db)
            .await
            .map_err(ApiError::db)?
            .rows_affected()
        }
        _ => return Err(ApiError::bad("Unsupported bulk action")),
    };
    let domains: Vec<String> = sqlx::query_scalar("SELECT DISTINCT domain FROM klyro_links WHERE id = ANY($1)")
        .bind(&body.ids)
        .fetch_all(&st.db)
        .await
        .unwrap_or_default();
    for d in domains {
        st.cache.invalidate_domain_links(&d);
    }
    if body.action == "delete" {
        st.cache.invalidate_domain_links(&st.cfg.default_domain);
    }
    Ok(Json(json!({ "affected": affected })).into_response())
}

async fn export_links_csv(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let rows = sqlx::query(
        "SELECT domain, key, url, title, clicks, archived, utm_source, utm_medium, utm_campaign, created_at
         FROM klyro_links ORDER BY created_at DESC LIMIT 5000",
    )
    .fetch_all(&st.db)
    .await
    .map_err(ApiError::db)?;

    let mut csv =
        String::from("short_link,domain,key,url,title,clicks,archived,utm_source,utm_medium,utm_campaign,created_at\n");
    for r in rows {
        let domain: String = r.get("domain");
        let key: String = r.get("key");
        let url: String = r.get("url");
        let title: Option<String> = r.get("title");
        let clicks: i64 = r.get("clicks");
        let archived: bool = r.get("archived");
        let utm_s: Option<String> = r.get("utm_source");
        let utm_m: Option<String> = r.get("utm_medium");
        let utm_c: Option<String> = r.get("utm_campaign");
        let created_at: DateTime<Utc> = r.get("created_at");
        let short = format!("https://{domain}/{key}");
        let line = [
            csv_cell(&short),
            csv_cell(&domain),
            csv_cell(&key),
            csv_cell(&url),
            csv_cell(title.as_deref().unwrap_or("")),
            clicks.to_string(),
            archived.to_string(),
            csv_cell(utm_s.as_deref().unwrap_or("")),
            csv_cell(utm_m.as_deref().unwrap_or("")),
            csv_cell(utm_c.as_deref().unwrap_or("")),
            csv_cell(&created_at.to_rfc3339()),
        ]
        .join(",");
        csv.push_str(&line);
        csv.push('\n');
    }

    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=\"klyro-links.csv\""),
            ),
        ],
        csv,
    )
        .into_response())
}

fn csv_cell(raw: &str) -> String {
    let needs_prefix = raw.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let neutralized = if needs_prefix {
        format!("'{raw}")
    } else {
        raw.to_string()
    };
    let escaped = neutralized.replace('"', "\"\"");
    format!("\"{escaped}\"")
}

// --- Domains ---

#[derive(Deserialize)]
struct DomainBody {
    slug: Option<String>,
    is_primary: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_some")]
    placeholder_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    expired_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    not_found_url: Option<Option<String>>,
    case_sensitive: Option<bool>,
}

async fn list_domains(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let rows = sqlx::query(
        "SELECT d.*,
                (SELECT COUNT(*)::bigint FROM klyro_links l WHERE lower(l.domain) = lower(d.slug)) AS link_count
         FROM klyro_domains d
         ORDER BY d.is_primary DESC, d.created_at ASC",
    )
    .fetch_all(&st.db)
    .await
    .map_err(ApiError::db)?;

    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<Uuid, _>("id"),
                "slug": r.get::<String, _>("slug"),
                "is_primary": r.get::<bool, _>("is_primary"),
                "verified": r.get::<bool, _>("verified"),
                "placeholder_url": r.get::<Option<String>, _>("placeholder_url"),
                "expired_url": r.get::<Option<String>, _>("expired_url"),
                "not_found_url": r.get::<Option<String>, _>("not_found_url"),
                "case_sensitive": r.get::<bool, _>("case_sensitive"),
                "link_count": r.get::<i64, _>("link_count"),
                "created_at": r.get::<DateTime<Utc>, _>("created_at").to_rfc3339(),
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })).into_response())
}

async fn create_domain(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Json(body): Json<DomainBody>,
) -> Result<Response, ApiError> {
    let actor = resolve_actor(&st, &headers, &ext).await?;
    let slug = body
        .slug
        .as_deref()
        .map(normalize_domain_host)
        .filter(|s| s.contains('.') && !s.contains(' '))
        .ok_or_else(|| ApiError::bad("Valid domain hostname is required (e.g. go.circleit.dev)"))?;
    let placeholder_url = validate_optional_url(body.placeholder_url.flatten())?;
    let expired_url = validate_optional_url(body.expired_url.flatten())?;
    let not_found_url = validate_optional_url(body.not_found_url.flatten())?;

    let is_primary = body.is_primary.unwrap_or(false);
    if is_primary {
        sqlx::query("UPDATE klyro_domains SET is_primary = FALSE")
            .execute(&st.db)
            .await
            .map_err(ApiError::db)?;
    }

    let id = Uuid::new_v4();
    let row = sqlx::query(
        "INSERT INTO klyro_domains (id, slug, is_primary, verified, placeholder_url, expired_url, not_found_url, case_sensitive, owner_email)
         VALUES ($1, $2, $3, FALSE, $4, $5, $6, $7, $8)
         RETURNING *",
    )
    .bind(id)
    .bind(&slug)
    .bind(is_primary)
    .bind(placeholder_url)
    .bind(expired_url)
    .bind(not_found_url)
    .bind(body.case_sensitive.unwrap_or(false))
    .bind(&actor.email)
    .fetch_one(&st.db)
    .await
    .map_err(|e| {
        if let Some(db_err) = e.as_database_error()
            && db_err.code().as_deref() == Some("23505")
        {
            return ApiError::conflict("Domain already exists");
        }
        ApiError::db(e)
    })?;

    let _ = refresh_domain_cache(&st).await;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": row.get::<Uuid, _>("id"),
            "slug": row.get::<String, _>("slug"),
            "is_primary": row.get::<bool, _>("is_primary"),
            "verified": row.get::<bool, _>("verified"),
            "placeholder_url": row.get::<Option<String>, _>("placeholder_url"),
            "expired_url": row.get::<Option<String>, _>("expired_url"),
            "not_found_url": row.get::<Option<String>, _>("not_found_url"),
            "case_sensitive": row.get::<bool, _>("case_sensitive"),
        })),
    )
        .into_response())
}

async fn update_domain(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
    Json(body): Json<DomainBody>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let existing = sqlx::query("SELECT * FROM klyro_domains WHERE id = $1 LIMIT 1")
        .bind(id)
        .fetch_optional(&st.db)
        .await
        .map_err(ApiError::db)?
        .ok_or_else(|| ApiError::not_found("Domain not found"))?;

    let is_primary = body.is_primary.unwrap_or_else(|| existing.get("is_primary"));
    if is_primary {
        sqlx::query("UPDATE klyro_domains SET is_primary = FALSE WHERE id <> $1")
            .bind(id)
            .execute(&st.db)
            .await
            .map_err(ApiError::db)?;
    }

    let placeholder_url = match body.placeholder_url {
        Some(v) => validate_optional_url(v)?,
        None => existing.get("placeholder_url"),
    };
    let expired_url = match body.expired_url {
        Some(v) => validate_optional_url(v)?,
        None => existing.get("expired_url"),
    };
    let not_found_url = match body.not_found_url {
        Some(v) => validate_optional_url(v)?,
        None => existing.get("not_found_url"),
    };

    let row = sqlx::query(
        "UPDATE klyro_domains SET
            is_primary = $2, placeholder_url = $3, expired_url = $4,
            not_found_url = $5, case_sensitive = $6, updated_at = now()
         WHERE id = $1 RETURNING *",
    )
    .bind(id)
    .bind(is_primary)
    .bind(placeholder_url)
    .bind(expired_url)
    .bind(not_found_url)
    .bind(body.case_sensitive.unwrap_or_else(|| existing.get("case_sensitive")))
    .fetch_one(&st.db)
    .await
    .map_err(ApiError::db)?;

    let slug: String = row.get("slug");
    st.cache.invalidate_domain_links(&slug);
    let _ = refresh_domain_cache(&st).await;
    Ok(Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "slug": slug,
        "is_primary": row.get::<bool, _>("is_primary"),
        "verified": row.get::<bool, _>("verified"),
        "placeholder_url": row.get::<Option<String>, _>("placeholder_url"),
        "expired_url": row.get::<Option<String>, _>("expired_url"),
        "not_found_url": row.get::<Option<String>, _>("not_found_url"),
        "case_sensitive": row.get::<bool, _>("case_sensitive"),
    }))
    .into_response())
}

async fn delete_domain(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let slug: Option<String> = sqlx::query_scalar("SELECT slug FROM klyro_domains WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.db)
        .await
        .map_err(ApiError::db)?;
    let Some(slug) = slug else {
        return Err(ApiError::not_found("Domain not found"));
    };
    if slug == st.cfg.default_domain {
        return Err(ApiError::bad("Cannot delete default system short domain"));
    }
    sqlx::query("DELETE FROM klyro_domains WHERE id = $1")
        .bind(id)
        .execute(&st.db)
        .await
        .map_err(ApiError::db)?;
    st.cache.remove_domain(&slug);
    Ok(Json(json!({ "deleted": true })).into_response())
}

async fn verify_domain(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let slug: String = sqlx::query_scalar("SELECT slug FROM klyro_domains WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.db)
        .await
        .map_err(ApiError::db)?
        .ok_or_else(|| ApiError::not_found("Domain not found"))?;

    let resolved_ips: Vec<String> = match tokio::net::lookup_host((slug.as_str(), 443)).await {
        Ok(addrs) => addrs.map(|a| a.ip().to_string()).collect(),
        Err(_) => Vec::new(),
    };
    let verified = !resolved_ips.is_empty();
    sqlx::query("UPDATE klyro_domains SET verified = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(verified)
        .execute(&st.db)
        .await
        .map_err(ApiError::db)?;
    let _ = refresh_domain_cache(&st).await;

    Ok(Json(json!({
        "id": id,
        "slug": slug,
        "verified": verified,
        "resolved_ips": resolved_ips,
    }))
    .into_response())
}

// --- Folders, Tags, UTM Templates ---

#[derive(Deserialize)]
struct FolderBody {
    name: String,
    description: Option<String>,
}

async fn list_folders(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let rows = sqlx::query(
        "SELECT f.*, (SELECT COUNT(*)::bigint FROM klyro_links l WHERE l.folder_id = f.id) AS link_count
         FROM klyro_folders f ORDER BY lower(f.name) ASC",
    )
    .fetch_all(&st.db)
    .await
    .map_err(ApiError::db)?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<Uuid, _>("id"),
                "name": r.get::<String, _>("name"),
                "description": r.get::<String, _>("description"),
                "link_count": r.get::<i64, _>("link_count"),
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })).into_response())
}

async fn create_folder(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Json(body): Json<FolderBody>,
) -> Result<Response, ApiError> {
    let actor = resolve_actor(&st, &headers, &ext).await?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::bad("Folder name is required"));
    }
    let id = Uuid::new_v4();
    let row = sqlx::query(
        "INSERT INTO klyro_folders (id, name, description, owner_email) VALUES ($1, $2, $3, $4) RETURNING *",
    )
    .bind(id)
    .bind(name)
    .bind(body.description.unwrap_or_default().trim())
    .bind(&actor.email)
    .fetch_one(&st.db)
    .await
    .map_err(ApiError::db)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": row.get::<Uuid, _>("id"),
            "name": row.get::<String, _>("name"),
            "description": row.get::<String, _>("description"),
            "link_count": 0,
        })),
    )
        .into_response())
}

async fn update_folder(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
    Json(body): Json<FolderBody>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::bad("Folder name is required"));
    }
    let row = sqlx::query(
        "UPDATE klyro_folders SET name = $2, description = COALESCE($3, description), updated_at = now()
         WHERE id = $1 RETURNING *",
    )
    .bind(id)
    .bind(name)
    .bind(body.description.as_deref().map(str::trim))
    .fetch_optional(&st.db)
    .await
    .map_err(ApiError::db)?
    .ok_or_else(|| ApiError::not_found("Folder not found"))?;
    Ok(Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "name": row.get::<String, _>("name"),
        "description": row.get::<String, _>("description"),
    }))
    .into_response())
}

async fn delete_folder(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    sqlx::query("DELETE FROM klyro_folders WHERE id = $1")
        .bind(id)
        .execute(&st.db)
        .await
        .map_err(ApiError::db)?;
    Ok(Json(json!({ "deleted": true })).into_response())
}

#[derive(Deserialize)]
struct TagBody {
    name: String,
    color: Option<String>,
}

async fn list_tags(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let rows = sqlx::query(
        "SELECT t.*, (SELECT COUNT(*)::bigint FROM klyro_link_tags lt WHERE lt.tag_id = t.id) AS link_count
         FROM klyro_tags t ORDER BY lower(t.name) ASC",
    )
    .fetch_all(&st.db)
    .await
    .map_err(ApiError::db)?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<Uuid, _>("id"),
                "name": r.get::<String, _>("name"),
                "color": r.get::<String, _>("color"),
                "link_count": r.get::<i64, _>("link_count"),
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })).into_response())
}

async fn create_tag(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Json(body): Json<TagBody>,
) -> Result<Response, ApiError> {
    let actor = resolve_actor(&st, &headers, &ext).await?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::bad("Tag name is required"));
    }
    let color = sanitize_tag_color(body.color.as_deref());
    let row = sqlx::query("INSERT INTO klyro_tags (id, name, color, owner_email) VALUES ($1, $2, $3, $4) RETURNING *")
        .bind(Uuid::new_v4())
        .bind(name)
        .bind(color)
        .bind(&actor.email)
        .fetch_one(&st.db)
        .await
        .map_err(|e| {
            if let Some(db_err) = e.as_database_error()
                && db_err.code().as_deref() == Some("23505")
            {
                return ApiError::conflict("Tag with that name already exists");
            }
            ApiError::db(e)
        })?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": row.get::<Uuid, _>("id"),
            "name": row.get::<String, _>("name"),
            "color": row.get::<String, _>("color"),
            "link_count": 0,
        })),
    )
        .into_response())
}

async fn update_tag(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
    Json(body): Json<TagBody>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::bad("Tag name is required"));
    }
    let color = sanitize_tag_color(body.color.as_deref());
    let row = sqlx::query("UPDATE klyro_tags SET name = $2, color = $3, updated_at = now() WHERE id = $1 RETURNING *")
        .bind(id)
        .bind(name)
        .bind(color)
        .fetch_optional(&st.db)
        .await
        .map_err(ApiError::db)?
        .ok_or_else(|| ApiError::not_found("Tag not found"))?;
    Ok(Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "name": row.get::<String, _>("name"),
        "color": row.get::<String, _>("color"),
    }))
    .into_response())
}

async fn delete_tag(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    sqlx::query("DELETE FROM klyro_tags WHERE id = $1")
        .bind(id)
        .execute(&st.db)
        .await
        .map_err(ApiError::db)?;
    Ok(Json(json!({ "deleted": true })).into_response())
}

#[derive(Deserialize)]
struct UtmTemplateBody {
    name: String,
    utm_source: Option<String>,
    utm_medium: Option<String>,
    utm_campaign: Option<String>,
    utm_term: Option<String>,
    utm_content: Option<String>,
    utm_ref: Option<String>,
}

async fn list_utm_templates(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let rows = sqlx::query("SELECT * FROM klyro_utm_templates ORDER BY created_at DESC")
        .fetch_all(&st.db)
        .await
        .map_err(ApiError::db)?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<Uuid, _>("id"),
                "name": r.get::<String, _>("name"),
                "utm_source": r.get::<Option<String>, _>("utm_source"),
                "utm_medium": r.get::<Option<String>, _>("utm_medium"),
                "utm_campaign": r.get::<Option<String>, _>("utm_campaign"),
                "utm_term": r.get::<Option<String>, _>("utm_term"),
                "utm_content": r.get::<Option<String>, _>("utm_content"),
                "utm_ref": r.get::<Option<String>, _>("utm_ref"),
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })).into_response())
}

async fn create_utm_template(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Json(body): Json<UtmTemplateBody>,
) -> Result<Response, ApiError> {
    let actor = resolve_actor(&st, &headers, &ext).await?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::bad("Template name is required"));
    }
    let row = sqlx::query(
        "INSERT INTO klyro_utm_templates (id, name, utm_source, utm_medium, utm_campaign, utm_term, utm_content, utm_ref, owner_email)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING *",
    )
    .bind(Uuid::new_v4())
    .bind(name)
    .bind(clean_opt(body.utm_source))
    .bind(clean_opt(body.utm_medium))
    .bind(clean_opt(body.utm_campaign))
    .bind(clean_opt(body.utm_term))
    .bind(clean_opt(body.utm_content))
    .bind(clean_opt(body.utm_ref))
    .bind(&actor.email)
    .fetch_one(&st.db)
    .await
    .map_err(ApiError::db)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": row.get::<Uuid, _>("id"),
            "name": row.get::<String, _>("name"),
            "utm_source": row.get::<Option<String>, _>("utm_source"),
            "utm_medium": row.get::<Option<String>, _>("utm_medium"),
            "utm_campaign": row.get::<Option<String>, _>("utm_campaign"),
            "utm_term": row.get::<Option<String>, _>("utm_term"),
            "utm_content": row.get::<Option<String>, _>("utm_content"),
            "utm_ref": row.get::<Option<String>, _>("utm_ref"),
        })),
    )
        .into_response())
}

async fn update_utm_template(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
    Json(body): Json<UtmTemplateBody>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::bad("Template name is required"));
    }
    let row = sqlx::query(
        "UPDATE klyro_utm_templates SET
            name = $2, utm_source = $3, utm_medium = $4, utm_campaign = $5,
            utm_term = $6, utm_content = $7, utm_ref = $8
         WHERE id = $1 RETURNING *",
    )
    .bind(id)
    .bind(name)
    .bind(clean_opt(body.utm_source))
    .bind(clean_opt(body.utm_medium))
    .bind(clean_opt(body.utm_campaign))
    .bind(clean_opt(body.utm_term))
    .bind(clean_opt(body.utm_content))
    .bind(clean_opt(body.utm_ref))
    .fetch_optional(&st.db)
    .await
    .map_err(ApiError::db)?
    .ok_or_else(|| ApiError::not_found("UTM template not found"))?;
    Ok(Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "name": row.get::<String, _>("name"),
        "utm_source": row.get::<Option<String>, _>("utm_source"),
        "utm_medium": row.get::<Option<String>, _>("utm_medium"),
        "utm_campaign": row.get::<Option<String>, _>("utm_campaign"),
        "utm_term": row.get::<Option<String>, _>("utm_term"),
        "utm_content": row.get::<Option<String>, _>("utm_content"),
        "utm_ref": row.get::<Option<String>, _>("utm_ref"),
    }))
    .into_response())
}

async fn delete_utm_template(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    sqlx::query("DELETE FROM klyro_utm_templates WHERE id = $1")
        .bind(id)
        .execute(&st.db)
        .await
        .map_err(ApiError::db)?;
    Ok(Json(json!({ "deleted": true })).into_response())
}

// --- API Keys & Webhooks ---

#[derive(Deserialize)]
struct CreateApiKeyBody {
    name: String,
    scopes: Option<Vec<String>>,
    expires_at: Option<DateTime<Utc>>,
}

async fn list_api_keys(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let rows = sqlx::query(
        "SELECT id, name, key_prefix, scopes, owner_email, last_used_at, expires_at, revoked_at, created_at
         FROM klyro_api_keys ORDER BY created_at DESC",
    )
    .fetch_all(&st.db)
    .await
    .map_err(ApiError::db)?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<Uuid, _>("id"),
                "name": r.get::<String, _>("name"),
                "key_prefix": r.get::<String, _>("key_prefix"),
                "scopes": r.get::<Vec<String>, _>("scopes"),
                "owner_email": r.get::<String, _>("owner_email"),
                "last_used_at": r.get::<Option<DateTime<Utc>>, _>("last_used_at").map(|t| t.to_rfc3339()),
                "expires_at": r.get::<Option<DateTime<Utc>>, _>("expires_at").map(|t| t.to_rfc3339()),
                "revoked_at": r.get::<Option<DateTime<Utc>>, _>("revoked_at").map(|t| t.to_rfc3339()),
                "created_at": r.get::<DateTime<Utc>, _>("created_at").to_rfc3339(),
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })).into_response())
}

async fn create_api_key(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Json(body): Json<CreateApiKeyBody>,
) -> Result<Response, ApiError> {
    let actor = resolve_actor(&st, &headers, &ext).await?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::bad("API key name is required"));
    }
    let random_bytes: [u8; 20] = rand::random();
    let raw_token = format!("klyro_{}", hex::encode(random_bytes));
    let prefix = raw_token.chars().take(14).collect::<String>();
    let hash = hash_api_token(&raw_token);
    let scopes = body.scopes.unwrap_or_else(|| {
        vec![
            "links:read".to_string(),
            "links:write".to_string(),
            "analytics:read".to_string(),
        ]
    });

    let id = Uuid::new_v4();
    let row = sqlx::query(
        "INSERT INTO klyro_api_keys (id, name, key_prefix, key_hash, scopes, owner_email, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id, name, key_prefix, scopes, created_at",
    )
    .bind(id)
    .bind(name)
    .bind(&prefix)
    .bind(&hash)
    .bind(&scopes)
    .bind(&actor.email)
    .bind(body.expires_at)
    .fetch_one(&st.db)
    .await
    .map_err(ApiError::db)?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": row.get::<Uuid, _>("id"),
            "name": row.get::<String, _>("name"),
            "key_prefix": row.get::<String, _>("key_prefix"),
            "scopes": row.get::<Vec<String>, _>("scopes"),
            "token": raw_token,
            "created_at": row.get::<DateTime<Utc>, _>("created_at").to_rfc3339(),
        })),
    )
        .into_response())
}

async fn revoke_api_key(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    sqlx::query("UPDATE klyro_api_keys SET revoked_at = COALESCE(revoked_at, now()) WHERE id = $1")
        .bind(id)
        .execute(&st.db)
        .await
        .map_err(ApiError::db)?;
    Ok(Json(json!({ "revoked": true })).into_response())
}

async fn delete_api_key(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    sqlx::query("DELETE FROM klyro_api_keys WHERE id = $1")
        .bind(id)
        .execute(&st.db)
        .await
        .map_err(ApiError::db)?;
    Ok(Json(json!({ "deleted": true })).into_response())
}

#[derive(Deserialize)]
struct WebhookBody {
    name: Option<String>,
    url: Option<String>,
    events: Option<Vec<String>>,
    enabled: Option<bool>,
}

async fn list_webhooks(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let rows = sqlx::query("SELECT * FROM klyro_webhooks ORDER BY created_at DESC")
        .fetch_all(&st.db)
        .await
        .map_err(ApiError::db)?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<Uuid, _>("id"),
                "name": r.get::<String, _>("name"),
                "url": r.get::<String, _>("url"),
                "events": r.get::<Vec<String>, _>("events"),
                "enabled": r.get::<bool, _>("enabled"),
                "secret_preview": mask_secret(&r.get::<String, _>("secret")),
                "last_status": r.get::<Option<i32>, _>("last_status"),
                "last_error": r.get::<Option<String>, _>("last_error"),
                "last_triggered_at": r.get::<Option<DateTime<Utc>>, _>("last_triggered_at").map(|t| t.to_rfc3339()),
                "created_at": r.get::<DateTime<Utc>, _>("created_at").to_rfc3339(),
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })).into_response())
}

async fn create_webhook(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Json(body): Json<WebhookBody>,
) -> Result<Response, ApiError> {
    let actor = resolve_actor(&st, &headers, &ext).await?;
    let name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::bad("Webhook name is required"))?;
    let url = body
        .url
        .as_deref()
        .map(str::trim)
        .filter(|u| is_safe_redirect_url(u))
        .ok_or_else(|| ApiError::bad("Valid http/https webhook URL is required"))?;
    webhooks::verify_webhook_target(url).await.map_err(ApiError::bad)?;
    let secret = format!("whsec_{}", hex::encode(rand::random::<[u8; 16]>()));
    let events = body.events.unwrap_or_else(|| {
        vec![
            "link.created".to_string(),
            "link.updated".to_string(),
            "link.deleted".to_string(),
        ]
    });

    let row = sqlx::query(
        "INSERT INTO klyro_webhooks (id, name, url, secret, events, enabled, owner_email)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING *",
    )
    .bind(Uuid::new_v4())
    .bind(name)
    .bind(url)
    .bind(&secret)
    .bind(&events)
    .bind(body.enabled.unwrap_or(true))
    .bind(&actor.email)
    .fetch_one(&st.db)
    .await
    .map_err(ApiError::db)?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": row.get::<Uuid, _>("id"),
            "name": row.get::<String, _>("name"),
            "url": row.get::<String, _>("url"),
            "events": row.get::<Vec<String>, _>("events"),
            "enabled": row.get::<bool, _>("enabled"),
            "secret": secret,
        })),
    )
        .into_response())
}

async fn update_webhook(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
    Json(body): Json<WebhookBody>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let existing = sqlx::query("SELECT * FROM klyro_webhooks WHERE id = $1 LIMIT 1")
        .bind(id)
        .fetch_optional(&st.db)
        .await
        .map_err(ApiError::db)?
        .ok_or_else(|| ApiError::not_found("Webhook not found"))?;
    let url = match body.url.as_deref() {
        Some(u) => {
            let trimmed = u.trim();
            webhooks::verify_webhook_target(trimmed).await.map_err(ApiError::bad)?;
            trimmed.to_string()
        }
        None => existing.get("url"),
    };
    let row = sqlx::query(
        "UPDATE klyro_webhooks SET name = $2, url = $3, events = $4, enabled = $5 WHERE id = $1 RETURNING *",
    )
    .bind(id)
    .bind(
        body.name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&existing.get::<String, _>("name")),
    )
    .bind(url)
    .bind(body.events.unwrap_or_else(|| existing.get("events")))
    .bind(body.enabled.unwrap_or_else(|| existing.get("enabled")))
    .fetch_one(&st.db)
    .await
    .map_err(ApiError::db)?;
    Ok(Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "name": row.get::<String, _>("name"),
        "url": row.get::<String, _>("url"),
        "events": row.get::<Vec<String>, _>("events"),
        "enabled": row.get::<bool, _>("enabled"),
    }))
    .into_response())
}

async fn delete_webhook(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    sqlx::query("DELETE FROM klyro_webhooks WHERE id = $1")
        .bind(id)
        .execute(&st.db)
        .await
        .map_err(ApiError::db)?;
    Ok(Json(json!({ "deleted": true })).into_response())
}

async fn test_webhook(
    State(st): State<KlyroState>,
    headers: HeaderMap,
    ext: axum::http::Extensions,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let _actor = resolve_actor(&st, &headers, &ext).await?;
    let row = sqlx::query("SELECT id, url, secret FROM klyro_webhooks WHERE id = $1 LIMIT 1")
        .bind(id)
        .fetch_optional(&st.db)
        .await
        .map_err(ApiError::db)?
        .ok_or_else(|| ApiError::not_found("Webhook not found"))?;
    let url: String = row.get("url");
    let secret: String = row.get("secret");
    let (status, err) = webhooks::deliver_one(
        &st.db,
        &st.http,
        id,
        &url,
        &secret,
        "klyro.test",
        &json!({ "ping": true, "domain": st.cfg.default_domain }),
    )
    .await;
    Ok(Json(json!({ "status": status, "error": err })).into_response())
}

// --- Shared helpers ---

async fn normalize_new_key(st: &KlyroState, domain: &str, raw_key: &str) -> Result<String, ApiError> {
    let case_sensitive: bool = sqlx::query_scalar(
        "SELECT COALESCE((SELECT case_sensitive FROM klyro_domains WHERE lower(slug) = lower($1) LIMIT 1), FALSE)",
    )
    .bind(domain)
    .fetch_one(&st.db)
    .await
    .map_err(ApiError::db)?;

    let trimmed = raw_key.trim().trim_start_matches('/');
    if !is_valid_key(trimmed) || is_unsupported_key(trimmed) || is_reserved_key_global(trimmed) {
        return Err(ApiError::bad("Invalid or reserved short link key"));
    }
    if case_sensitive || trimmed == "_root" {
        Ok(trimmed.to_string())
    } else {
        Ok(trimmed.to_lowercase())
    }
}

async fn next_available_nanoid(st: &KlyroState, domain: &str) -> Result<String, ApiError> {
    for _ in 0..8 {
        let candidate = generate_nanoid(7);
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM klyro_links WHERE lower(domain) = lower($1) AND key = $2)")
                .bind(domain)
                .bind(&candidate)
                .fetch_one(&st.db)
                .await
                .map_err(ApiError::db)?;
        if !exists {
            return Ok(candidate);
        }
    }
    Ok(generate_nanoid(10))
}

async fn fetch_tags_for_links(st: &KlyroState, link_ids: &[Uuid]) -> Result<HashMap<Uuid, Vec<Value>>, ApiError> {
    let mut map: HashMap<Uuid, Vec<Value>> = HashMap::new();
    if link_ids.is_empty() {
        return Ok(map);
    }
    let rows = sqlx::query(
        "SELECT lt.link_id, t.id, t.name, t.color
         FROM klyro_link_tags lt
         JOIN klyro_tags t ON t.id = lt.tag_id
         WHERE lt.link_id = ANY($1)
         ORDER BY lower(t.name) ASC",
    )
    .bind(link_ids)
    .fetch_all(&st.db)
    .await
    .map_err(ApiError::db)?;
    for r in rows {
        let lid: Uuid = r.get("link_id");
        map.entry(lid).or_default().push(json!({
            "id": r.get::<Uuid, _>("id"),
            "name": r.get::<String, _>("name"),
            "color": r.get::<String, _>("color"),
        }));
    }
    Ok(map)
}

async fn sync_link_tags(db: &sqlx::PgPool, link_id: Uuid, tag_ids: &[Uuid]) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM klyro_link_tags WHERE link_id = $1")
        .bind(link_id)
        .execute(db)
        .await
        .map_err(ApiError::db)?;
    if !tag_ids.is_empty() {
        sqlx::query(
            "INSERT INTO klyro_link_tags (link_id, tag_id)
             SELECT $1, x FROM UNNEST($2::uuid[]) AS x
             ON CONFLICT DO NOTHING",
        )
        .bind(link_id)
        .bind(tag_ids)
        .execute(db)
        .await
        .map_err(ApiError::db)?;
    }
    Ok(())
}

fn validate_optional_url(raw: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(s) = raw.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    normalize_destination_url(&s)
        .map(Some)
        .ok_or_else(|| ApiError::bad(format!("Invalid URL: {s}")))
}

fn validate_geo_map(raw: Option<HashMap<String, String>>) -> Result<Option<Value>, ApiError> {
    let Some(map) = raw else {
        return Ok(None);
    };
    let mut cleaned = HashMap::new();
    for (k, v) in map {
        let cc = k.trim().to_ascii_uppercase();
        if cc.len() != 2 || !cc.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(ApiError::bad(format!("Invalid ISO country code: {k}")));
        }
        let target =
            normalize_destination_url(&v).ok_or_else(|| ApiError::bad(format!("Invalid geo redirect URL for {cc}")))?;
        cleaned.insert(cc, target);
    }
    if cleaned.is_empty() {
        Ok(None)
    } else {
        Ok(Some(serde_json::to_value(cleaned).unwrap_or(Value::Null)))
    }
}

fn validate_test_variants(raw: Option<Vec<TestVariant>>) -> Result<Option<Value>, ApiError> {
    let Some(mut list) = raw else {
        return Ok(None);
    };
    list.retain(|v| !v.url.trim().is_empty());
    if list.is_empty() {
        return Ok(None);
    }
    if list.len() < 2 || list.len() > 4 {
        return Err(ApiError::bad("A/B test requires 2 to 4 variants"));
    }
    for v in &mut list {
        v.url = normalize_destination_url(&v.url).ok_or_else(|| ApiError::bad("Invalid A/B variant URL"))?;
        v.percentage = v.percentage.clamp(1.0, 100.0);
    }
    Ok(Some(serde_json::to_value(list).unwrap_or(Value::Null)))
}

fn clean_opt(raw: Option<String>) -> Option<String> {
    raw.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn sanitize_tag_color(raw: Option<&str>) -> String {
    match raw.unwrap_or("rose").trim().to_ascii_lowercase().as_str() {
        "rose" | "red" | "amber" | "emerald" | "teal" | "blue" | "indigo" | "purple" | "stone" => {
            raw.unwrap_or("rose").trim().to_ascii_lowercase()
        }
        _ => "rose".to_string(),
    }
}

fn mask_secret(s: &str) -> String {
    let prefix: String = s.chars().take(10).collect();
    format!("{prefix}••••")
}

fn row_to_link_json(r: &sqlx::postgres::PgRow, tags: Vec<Value>) -> Value {
    let domain: String = r.get("domain");
    let key: String = r.get("key");
    let short_link = if key == "_root" {
        format!("https://{domain}")
    } else {
        format!("https://{domain}/{key}")
    };
    let password_hash: Option<String> = r.get("password_hash");
    json!({
        "id": r.get::<Uuid, _>("id"),
        "domain_id": r.get::<Option<Uuid>, _>("domain_id"),
        "domain": domain,
        "key": key,
        "short_link": short_link,
        "url": r.get::<String, _>("url"),
        "title": r.get::<Option<String>, _>("title"),
        "description": r.get::<Option<String>, _>("description"),
        "image": r.get::<Option<String>, _>("image"),
        "video": r.get::<Option<String>, _>("video"),
        "proxy": r.get::<bool, _>("proxy"),
        "rewrite": r.get::<bool, _>("rewrite"),
        "do_index": r.get::<bool, _>("do_index"),
        "archived": r.get::<bool, _>("archived"),
        "disabled": r.get::<Option<DateTime<Utc>>, _>("disabled_at").is_some(),
        "disabled_at": r.get::<Option<DateTime<Utc>>, _>("disabled_at").map(|t| t.to_rfc3339()),
        "expires_at": r.get::<Option<DateTime<Utc>>, _>("expires_at").map(|t| t.to_rfc3339()),
        "expired_url": r.get::<Option<String>, _>("expired_url"),
        "has_password": password_hash.is_some(),
        "ios_url": r.get::<Option<String>, _>("ios_url"),
        "android_url": r.get::<Option<String>, _>("android_url"),
        "geo_json": r.get::<Option<Value>, _>("geo_json"),
        "test_variants": r.get::<Option<Value>, _>("test_variants"),
        "test_completed_at": r.get::<Option<DateTime<Utc>>, _>("test_completed_at").map(|t| t.to_rfc3339()),
        "utm_source": r.get::<Option<String>, _>("utm_source"),
        "utm_medium": r.get::<Option<String>, _>("utm_medium"),
        "utm_campaign": r.get::<Option<String>, _>("utm_campaign"),
        "utm_term": r.get::<Option<String>, _>("utm_term"),
        "utm_content": r.get::<Option<String>, _>("utm_content"),
        "utm_ref": r.get::<Option<String>, _>("utm_ref"),
        "comments": r.get::<Option<String>, _>("comments"),
        "public_stats": r.get::<bool, _>("public_stats"),
        "external_id": r.get::<Option<String>, _>("external_id"),
        "folder_id": r.get::<Option<Uuid>, _>("folder_id"),
        "owner_email": r.get::<String, _>("owner_email"),
        "clicks": r.get::<i64, _>("clicks"),
        "last_clicked_at": r.get::<Option<DateTime<Utc>>, _>("last_clicked_at").map(|t| t.to_rfc3339()),
        "created_at": r.get::<DateTime<Utc>, _>("created_at").to_rfc3339(),
        "updated_at": r.get::<DateTime<Utc>, _>("updated_at").to_rfc3339(),
        "tags": tags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_link_body_distinguishes_omitted_vs_explicit_null() {
        let omitted: UpsertLinkBody = serde_json::from_str(r#"{"url":"https://circleit.dev"}"#).unwrap();
        assert!(omitted.password.is_none());
        assert!(omitted.expires_at.is_none());
        assert!(omitted.title.is_none());
        assert!(omitted.folder_id.is_none());

        let cleared: UpsertLinkBody =
            serde_json::from_str(r#"{"password":null,"expires_at":null,"title":null,"folder_id":null}"#).unwrap();
        assert_eq!(cleared.password, Some(None));
        assert_eq!(cleared.expires_at, Some(None));
        assert_eq!(cleared.title, Some(None));
        assert_eq!(cleared.folder_id, Some(None));

        let set: UpsertLinkBody = serde_json::from_str(r#"{"password":"secret","title":"Hello"}"#).unwrap();
        assert_eq!(set.password, Some(Some("secret".to_string())));
        assert_eq!(set.title, Some(Some("Hello".to_string())));
    }
}
