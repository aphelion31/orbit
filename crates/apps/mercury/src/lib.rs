pub mod jmap;
pub mod search;
pub mod vault;

use axum::{
    Json, Router,
    body::{Body, Bytes, to_bytes},
    extract::{DefaultBodyLimit, Extension, Path, Query, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    middleware,
    response::{Html, IntoResponse, Redirect, Response},
    routing::{any, delete, get, patch, post},
};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use std::{
    path::PathBuf,
    sync::LazyLock,
    time::{Duration, Instant},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const MAX_JMAP_BODY_BYTES: usize = 32 * 1024 * 1024;
const MAX_UPLOAD_BLOB_BYTES: usize = 25 * 1024 * 1024;
const MERCURY_HTML_TPL: &str = include_str!("ui/mercury.html");
const MERCURY_CSS: &str = include_str!("ui/mercury.css");
const MERCURY_JS: &str = include_str!("ui/mercury.js");
static MERCURY_HTML: LazyLock<String> = LazyLock::new(|| {
    MERCURY_HTML_TPL
        .replace("/*__MERCURY_CSS__*/", MERCURY_CSS)
        .replace("/*__MERCURY_JS__*/", MERCURY_JS)
});

#[derive(Clone, Debug)]
pub struct MercuryOwner {
    pub email: String,
    pub is_superadmin: bool,
}

fn require_owner(ext: Option<Extension<MercuryOwner>>) -> Result<MercuryOwner, (StatusCode, String)> {
    let Some(Extension(mut owner)) = ext else {
        return Err((StatusCode::UNAUTHORIZED, "Unauthorized".to_string()));
    };
    owner.email = vault::normalize_owner(&owner.email);
    if owner.email.is_empty() {
        return Err((StatusCode::UNAUTHORIZED, "Unauthorized".to_string()));
    }
    Ok(owner)
}

#[derive(Clone)]
pub struct AppState {
    pub db: Option<PgPool>,
    pub db_name: String,
    pub vault_db: Option<PgPool>,
    pub vault_key: String,
    pub web_dir: PathBuf,
    pub jmap_upstream: Option<String>,
    pub relay_api_key: Option<String>,
    pub relay_default_from: Option<String>,
    pub http: reqwest::Client,
}

impl AppState {
    pub fn new(db: Option<PgPool>, db_name: String, web_dir: PathBuf, jmap_upstream: Option<String>) -> Self {
        let jmap_upstream = jmap_upstream
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty());
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("mercury reqwest client");
        Self {
            db,
            db_name,
            vault_db: None,
            vault_key: String::new(),
            web_dir,
            jmap_upstream,
            relay_api_key: None,
            relay_default_from: None,
            http,
        }
    }

    pub fn with_vault(mut self, vault_db: PgPool, vault_key: impl Into<String>) -> Self {
        self.vault_db = Some(vault_db);
        self.vault_key = vault_key.into();
        self
    }

    pub fn with_relay(mut self, api_key: Option<String>, default_from: Option<String>) -> Self {
        self.relay_api_key = api_key.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        self.relay_default_from = default_from.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        self
    }

    fn jmap_upstream_or_503(&self) -> Result<&str, (StatusCode, String)> {
        self.jmap_upstream.as_deref().ok_or_else(|| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "Mercury JMAP upstream is not configured".to_string(),
            )
        })
    }

    fn vault_or_503(&self) -> Result<&PgPool, (StatusCode, String)> {
        self.vault_db.as_ref().ok_or_else(|| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "Mercury credential vault unavailable".to_string(),
            )
        })
    }

    async fn account_session(
        &self,
        owner_email: &str,
        account_id: i64,
    ) -> Result<(vault::StoredAccount, String, jmap::JmapSession), (StatusCode, String)> {
        let pool = self.vault_or_503()?;
        let upstream = self.jmap_upstream_or_503()?;
        let acct = vault::get_account(pool, owner_email, account_id)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
            .ok_or_else(|| (StatusCode::NOT_FOUND, "Email account not found".to_string()))?;
        let password = vault::decrypt_secret(&self.vault_key, &acct.encrypted_password)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let session = jmap::fetch_session(&self.http, upstream, &acct.jmap_username, &password)
            .await
            .map_err(|e| (e.status, e.message))?;
        Ok((acct, password, session))
    }

    /// Verifies credentials live against Stalwart JMAP, encrypts with AES-256-GCM, and saves to the owner's vault.
    pub async fn upsert_account_verified(
        &self,
        owner_email: &str,
        email: &str,
        password: &str,
        display_name: Option<&str>,
        username: Option<&str>,
        is_default: bool,
    ) -> Result<vault::AccountRow, (StatusCode, String)> {
        let owner = vault::normalize_owner(owner_email);
        if owner.is_empty() {
            return Err((StatusCode::UNAUTHORIZED, "Unauthorized".to_string()));
        }
        let email = email.trim().to_lowercase();
        if !email.contains('@') || email.len() > 254 {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                "Valid email address required".to_string(),
            ));
        }
        if password.is_empty() {
            return Err((StatusCode::UNPROCESSABLE_ENTITY, "Password is required".to_string()));
        }
        let jmap_username = username
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&email)
            .to_string();
        let display = display_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| email.split('@').next().unwrap_or(&email))
            .to_string();

        let upstream = self.jmap_upstream_or_503()?;
        let pool = self.vault_or_503()?;
        jmap::fetch_session(&self.http, upstream, &jmap_username, password)
            .await
            .map_err(|e| (e.status, e.message))?;

        vault::upsert_account(
            pool,
            &self.vault_key,
            &owner,
            &email,
            &display,
            &jmap_username,
            password,
            is_default,
        )
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
    }
}

pub async fn ensure_vault_schema(pool: &PgPool) -> anyhow::Result<()> {
    vault::ensure_schema(pool).await
}

pub async fn probe_db(db: Option<&PgPool>) -> bool {
    let Some(pool) = db else {
        return false;
    };
    sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(pool).await.is_ok()
}

pub async fn probe_jmap(state: &AppState) -> bool {
    let Some(base) = state.jmap_upstream.as_deref() else {
        return false;
    };
    let url = format!("{base}/.well-known/jmap");
    match state.http.get(&url).timeout(Duration::from_secs(2)).send().await {
        Ok(res) => res.status().as_u16() < 500,
        Err(_) => false,
    }
}

/// Spawns Mercury's Tokio background health monitor (mirrors Pulsar and Saturn workers).
pub fn spawn_background(state: AppState) {
    tokio::spawn(async move {
        let mut last_db: Option<bool> = None;
        let mut last_jmap: Option<bool> = None;
        loop {
            let db_ok = probe_db(state.db.as_ref()).await;
            if last_db != Some(db_ok) {
                if db_ok {
                    tracing::info!(database = %state.db_name, "mercury postgres connection healthy");
                } else {
                    tracing::warn!(database = %state.db_name, "mercury postgres connection unavailable");
                }
                last_db = Some(db_ok);
            }

            if state.jmap_upstream.is_some() {
                let jmap_ok = probe_jmap(&state).await;
                if last_jmap != Some(jmap_ok) {
                    if jmap_ok {
                        tracing::info!("mercury JMAP upstream healthy");
                    } else {
                        tracing::warn!("mercury JMAP upstream unavailable");
                    }
                    last_jmap = Some(jmap_ok);
                }
            }

            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

fn err_resp((status, msg): (StatusCode, String)) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

async fn coop_same_origin(req: Request, next: middleware::Next) -> Response {
    let mut res = next.run(req).await;
    res.headers_mut()
        .entry("cross-origin-opener-policy")
        .or_insert(HeaderValue::from_static("same-origin"));
    res
}

fn has_traversal_segment(path: &str) -> bool {
    path.split('/').any(|seg| {
        let lower = seg.to_ascii_lowercase();
        seg == ".." || lower.contains("%2e%2e")
    })
}

async fn mercury_ui() -> Response {
    let mut res = Html(MERCURY_HTML.as_str()).into_response();
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, private"));
    h.insert(header::VARY, HeaderValue::from_static("Cookie"));
    res
}

async fn status_handler(State(st): State<AppState>, owner: Option<Extension<MercuryOwner>>) -> Response {
    let (db_status, tables, latency_ms) = match &st.db {
        Some(pool) => {
            let started = Instant::now();
            match sqlx::query_scalar::<_, i64>("SELECT count(*)::bigint FROM pg_stat_user_tables")
                .fetch_one(pool)
                .await
            {
                Ok(cnt) => (
                    "ok",
                    Some(cnt),
                    Some(started.elapsed().as_millis().min(u64::MAX as u128) as u64),
                ),
                Err(_) => ("unavailable", None, None),
            }
        }
        None => ("unavailable", None, None),
    };

    let jmap_configured = st.jmap_upstream.is_some();
    let jmap_status = if !jmap_configured {
        "unconfigured"
    } else if probe_jmap(&st).await {
        "ok"
    } else {
        "unavailable"
    };

    let connected_accounts = match &st.vault_db {
        Some(pool) => match require_owner(owner) {
            Ok(ow) => vault::count_accounts(pool, &ow.email).await.unwrap_or(0),
            Err(e) => return err_resp(e),
        },
        None => 0,
    };

    Json(json!({
        "service": "mercury",
        "engine": "axum+tokio",
        "mail_server": "mercury",
        "database": st.db_name,
        "db_status": db_status,
        "jmap_upstream_configured": jmap_configured,
        "jmap_status": jmap_status,
        "tables": tables,
        "latency_ms": latency_ms,
        "connected_accounts": connected_accounts,
    }))
    .into_response()
}

#[derive(Serialize)]
struct AccountSummary {
    id: i64,
    email: String,
    display_name: String,
    jmap_username: String,
    is_default: bool,
    status: &'static str,
    inbox_unread: u64,
    inbox_total: u64,
    total_emails: u64,
}

async fn summarize_account(st: AppState, acct: vault::StoredAccount) -> (usize, AccountSummary) {
    let mut status = "ok";
    let mut inbox_unread = 0u64;
    let mut inbox_total = 0u64;
    let mut total_emails = 0u64;

    if let Some(upstream) = st.jmap_upstream.as_deref() {
        match vault::decrypt_secret(&st.vault_key, &acct.encrypted_password) {
            Ok(pw) => match jmap::fetch_session(&st.http, upstream, &acct.jmap_username, &pw).await {
                Ok(sess) => match jmap::get_mailboxes(&st.http, upstream, &sess, &acct.jmap_username, &pw).await {
                    Ok(mbs) => {
                        for mb in &mbs {
                            total_emails = total_emails.saturating_add(mb.total_emails);
                            if mb.role.as_deref() == Some("inbox") {
                                inbox_unread = mb.unread_emails;
                                inbox_total = mb.total_emails;
                            }
                        }
                    }
                    Err(_) => status = "unavailable",
                },
                Err(e) if e.status == StatusCode::UNAUTHORIZED => status = "auth_error",
                Err(_) => status = "unavailable",
            },
            Err(_) => status = "decrypt_error",
        }
    } else {
        status = "unconfigured";
    }

    (
        acct.id as usize,
        AccountSummary {
            id: acct.id,
            email: acct.email,
            display_name: acct.display_name,
            jmap_username: acct.jmap_username,
            is_default: acct.is_default,
            status,
            inbox_unread,
            inbox_total,
            total_emails,
        },
    )
}

async fn list_accounts_handler(State(st): State<AppState>, owner: Option<Extension<MercuryOwner>>) -> Response {
    let Some(pool) = st.vault_db.as_ref() else {
        return Json(json!({
            "jmap_configured": st.jmap_upstream.is_some(),
            "accounts": [],
        }))
        .into_response();
    };
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let rows = match vault::list_accounts(pool, &owner.email).await {
        Ok(r) => r,
        Err(e) => return err_resp((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    };

    let order: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let mut set = tokio::task::JoinSet::new();
    for acct in rows {
        let st_clone = st.clone();
        set.spawn(async move { summarize_account(st_clone, acct).await });
    }
    let mut map = std::collections::HashMap::new();
    while let Some(res) = set.join_next().await {
        if let Ok((_, summary)) = res {
            map.insert(summary.id, summary);
        }
    }
    let ordered: Vec<AccountSummary> = order.into_iter().filter_map(|id| map.remove(&id)).collect();

    Json(json!({
        "jmap_configured": st.jmap_upstream.is_some(),
        "accounts": ordered,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct CreateAccountBody {
    email: String,
    password: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    is_default: bool,
}

async fn upsert_account_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Json(body): Json<CreateAccountBody>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    match st
        .upsert_account_verified(
            &owner.email,
            &body.email,
            &body.password,
            body.display_name.as_deref(),
            body.username.as_deref(),
            body.is_default,
        )
        .await
    {
        Ok(acct) => (StatusCode::CREATED, Json(json!({ "account": acct }))).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn delete_account_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path(id): Path<i64>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let pool = match st.vault_or_503() {
        Ok(p) => p,
        Err(e) => return err_resp(e),
    };
    match vault::delete_account(pool, &owner.email, id).await {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp((StatusCode::NOT_FOUND, "Email account not found".to_string())),
        Err(e) => err_resp((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn mailboxes_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path(id): Path<i64>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::get_mailboxes(&st.http, upstream, &session, &acct.jmap_username, &password).await {
        Ok(mailboxes) => Json(json!({ "account_id": acct.id, "mailboxes": mailboxes })).into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

#[derive(Deserialize)]
struct MessagesQuery {
    #[serde(default)]
    mailbox_id: Option<String>,
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    filter: Option<String>,
    #[serde(default)]
    sort: Option<String>,
    #[serde(default)]
    threaded: Option<bool>,
    #[serde(default)]
    position: Option<u64>,
    #[serde(default)]
    limit: Option<u64>,
}

async fn messages_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path(id): Path<i64>,
    Query(query): Query<MessagesQuery>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    let opts = jmap::ListMessagesOpts {
        mailbox_id: query.mailbox_id.as_deref(),
        query_text: query.q.as_deref(),
        quick_filter: query.filter.as_deref(),
        sort: query.sort.as_deref(),
        position: query.position.unwrap_or(0),
        limit: query.limit.unwrap_or(50),
        collapse_threads: query.threaded.unwrap_or(false),
    };
    match jmap::list_messages(&st.http, upstream, &session, &acct.jmap_username, &password, opts).await {
        Ok((total, position, messages)) => Json(json!({
            "account_id": acct.id,
            "total": total,
            "position": position,
            "messages": messages,
        }))
        .into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

#[derive(Deserialize)]
struct UnifiedInboxQuery {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    filter: Option<String>,
    #[serde(default)]
    sort: Option<String>,
    #[serde(default)]
    threaded: Option<bool>,
    #[serde(default)]
    limit: Option<u64>,
}

#[derive(Serialize)]
struct UnifiedMessageItem {
    account_id: i64,
    account_email: String,
    account_name: String,
    #[serde(flatten)]
    message: jmap::MessageSummary,
}

async fn fetch_account_unified(
    st: AppState,
    acct: vault::StoredAccount,
    q: Option<String>,
    filter: Option<String>,
    sort: Option<String>,
    collapse_threads: bool,
    per_limit: u64,
) -> (u64, u64, Vec<UnifiedMessageItem>) {
    let Some(upstream) = st.jmap_upstream.as_deref() else {
        return (0, 0, Vec::new());
    };
    let Ok(password) = vault::decrypt_secret(&st.vault_key, &acct.encrypted_password) else {
        return (0, 0, Vec::new());
    };
    let Ok(session) = jmap::fetch_session(&st.http, upstream, &acct.jmap_username, &password).await else {
        return (0, 0, Vec::new());
    };
    let Ok(mailboxes) = jmap::get_mailboxes(&st.http, upstream, &session, &acct.jmap_username, &password).await else {
        return (0, 0, Vec::new());
    };
    let inbox = mailboxes.iter().find(|m| m.role.as_deref() == Some("inbox"));
    let inbox_unread = inbox.map_or(0, |m| m.unread_emails);
    let has_query = q.as_deref().is_some_and(|s| !s.trim().is_empty());
    let target_mb = (!has_query).then(|| inbox.map(|m| m.id.as_str())).flatten();
    if !has_query && target_mb.is_none() {
        return (0, inbox_unread, Vec::new());
    }
    let opts = jmap::ListMessagesOpts {
        mailbox_id: target_mb,
        query_text: q.as_deref(),
        quick_filter: filter.as_deref(),
        sort: sort.as_deref(),
        position: 0,
        limit: per_limit,
        collapse_threads,
    };
    match jmap::list_messages(&st.http, upstream, &session, &acct.jmap_username, &password, opts).await {
        Ok((total, _, msgs)) => {
            let items = msgs
                .into_iter()
                .map(|message| UnifiedMessageItem {
                    account_id: acct.id,
                    account_email: acct.email.clone(),
                    account_name: acct.display_name.clone(),
                    message,
                })
                .collect();
            (total, inbox_unread, items)
        }
        Err(_) => (0, inbox_unread, Vec::new()),
    }
}

async fn unified_inbox_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Query(query): Query<UnifiedInboxQuery>,
) -> Response {
    let Some(pool) = st.vault_db.as_ref() else {
        return Json(json!({
            "total": 0,
            "total_unread": 0,
            "messages": [],
        }))
        .into_response();
    };
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let accounts = match vault::list_accounts(pool, &owner.email).await {
        Ok(a) => a,
        Err(e) => return err_resp((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    };
    let limit = query.limit.unwrap_or(60).clamp(1, 150) as usize;
    let per_acct_limit = ((limit / accounts.len().max(1)) as u64).clamp(20, 60);

    let collapse_threads = query.threaded.unwrap_or(false);
    let mut set = tokio::task::JoinSet::new();
    for acct in accounts {
        let st_c = st.clone();
        let q_c = query.q.clone();
        let f_c = query.filter.clone();
        let s_c = query.sort.clone();
        set.spawn(
            async move { fetch_account_unified(st_c, acct, q_c, f_c, s_c, collapse_threads, per_acct_limit).await },
        );
    }

    let mut total = 0u64;
    let mut total_unread = 0u64;
    let mut merged: Vec<UnifiedMessageItem> = Vec::new();
    while let Some(res) = set.join_next().await {
        if let Ok((t, u, items)) = res {
            total = total.saturating_add(t);
            total_unread = total_unread.saturating_add(u);
            merged.extend(items);
        }
    }

    let sender_key = |item: &UnifiedMessageItem| {
        item.message
            .from
            .first()
            .map_or("", |x| x.email.as_str())
            .to_ascii_lowercase()
    };
    let sort_mode = query.sort.as_deref().unwrap_or("received_desc");
    merged.sort_by(|a, b| {
        let pin_cmp = (!a.message.pinned).cmp(&!b.message.pinned);
        if pin_cmp != std::cmp::Ordering::Equal {
            return pin_cmp;
        }
        match sort_mode {
            "received_asc" => a.message.received_at.cmp(&b.message.received_at),
            "from" | "from_asc" => sender_key(a)
                .cmp(&sender_key(b))
                .then_with(|| b.message.received_at.cmp(&a.message.received_at)),
            "from_desc" => sender_key(b)
                .cmp(&sender_key(a))
                .then_with(|| b.message.received_at.cmp(&a.message.received_at)),
            "subject" | "subject_asc" => a
                .message
                .subject
                .to_ascii_lowercase()
                .cmp(&b.message.subject.to_ascii_lowercase())
                .then_with(|| b.message.received_at.cmp(&a.message.received_at)),
            "subject_desc" => b
                .message
                .subject
                .to_ascii_lowercase()
                .cmp(&a.message.subject.to_ascii_lowercase())
                .then_with(|| b.message.received_at.cmp(&a.message.received_at)),
            "size" | "size_desc" => b
                .message
                .size
                .cmp(&a.message.size)
                .then_with(|| b.message.received_at.cmp(&a.message.received_at)),
            "size_asc" => a
                .message
                .size
                .cmp(&b.message.size)
                .then_with(|| b.message.received_at.cmp(&a.message.received_at)),
            _ => b.message.received_at.cmp(&a.message.received_at),
        }
    });
    merged.truncate(limit);

    Json(json!({
        "total": total,
        "total_unread": total_unread,
        "messages": merged,
    }))
    .into_response()
}

async fn message_detail_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path((id, email_id)): Path<(i64, String)>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::get_message_detail(&st.http, upstream, &session, &acct.jmap_username, &password, &email_id).await {
        Ok(mut detail) => {
            if let Some(html) = detail.html_body.as_deref() {
                detail.html_body = Some(jmap::rewrite_cid_urls(html, acct.id, &detail.inline_cids));
            }
            Json(json!({ "account_id": acct.id, "message": detail })).into_response()
        }
        Err(e) => err_resp((e.status, e.message)),
    }
}

async fn thread_detail_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path((id, thread_id)): Path<(i64, String)>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::get_thread(&st.http, upstream, &session, &acct.jmap_username, &password, &thread_id).await {
        Ok(mut messages) => {
            for detail in &mut messages {
                if let Some(html) = detail.html_body.as_deref() {
                    detail.html_body = Some(jmap::rewrite_cid_urls(html, acct.id, &detail.inline_cids));
                }
            }
            Json(json!({ "account_id": acct.id, "thread_id": thread_id, "messages": messages })).into_response()
        }
        Err(e) => err_resp((e.status, e.message)),
    }
}

#[derive(Deserialize)]
struct ActionBody {
    action: String,
    #[serde(default)]
    mailbox_id: Option<String>,
    #[serde(default)]
    category: Option<String>,
}

async fn message_action_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path((id, email_id)): Path<(i64, String)>,
    Json(body): Json<ActionBody>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::bulk_message_action(
        &st.http,
        upstream,
        &session,
        &acct.jmap_username,
        &password,
        jmap::BulkActionRequest {
            ids: vec![email_id],
            action: body.action.trim().to_string(),
            mailbox_id: body.mailbox_id,
            category: body.category,
            restore_map: None,
        },
    )
    .await
    {
        Ok(res) => Json(json!({
            "ok": true,
            "affected": res.affected,
            "previous_mailboxes": res.previous_mailboxes,
        }))
        .into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

async fn bulk_action_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path(id): Path<i64>,
    Json(body): Json<jmap::BulkActionRequest>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::bulk_message_action(&st.http, upstream, &session, &acct.jmap_username, &password, body).await {
        Ok(res) => Json(json!({
            "ok": true,
            "affected": res.affected,
            "previous_mailboxes": res.previous_mailboxes,
        }))
        .into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

#[derive(Deserialize)]
struct CreateMailboxBody {
    name: String,
    #[serde(default)]
    parent_id: Option<String>,
}

async fn create_mailbox_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path(id): Path<i64>,
    Json(body): Json<CreateMailboxBody>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::create_mailbox(
        &st.http,
        upstream,
        &session,
        &acct.jmap_username,
        &password,
        &body.name,
        body.parent_id.as_deref(),
    )
    .await
    {
        Ok(mb) => (StatusCode::CREATED, Json(json!({ "mailbox": mb }))).into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

#[derive(Deserialize)]
struct RenameMailboxBody {
    name: String,
}

async fn rename_mailbox_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path((id, mailbox_id)): Path<(i64, String)>,
    Json(body): Json<RenameMailboxBody>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::rename_mailbox(
        &st.http,
        upstream,
        &session,
        &acct.jmap_username,
        &password,
        &mailbox_id,
        &body.name,
    )
    .await
    {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

async fn delete_mailbox_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path((id, mailbox_id)): Path<(i64, String)>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::delete_mailbox(
        &st.http,
        upstream,
        &session,
        &acct.jmap_username,
        &password,
        &mailbox_id,
    )
    .await
    {
        Ok(()) => Json(json!({ "deleted": true })).into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

async fn mark_mailbox_read_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path((id, mailbox_id)): Path<(i64, String)>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::mark_mailbox_read(
        &st.http,
        upstream,
        &session,
        &acct.jmap_username,
        &password,
        &mailbox_id,
    )
    .await
    {
        Ok(affected) => Json(json!({ "ok": true, "affected": affected })).into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

async fn empty_mailbox_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path((id, mailbox_id)): Path<(i64, String)>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::empty_mailbox(
        &st.http,
        upstream,
        &session,
        &acct.jmap_username,
        &password,
        &mailbox_id,
    )
    .await
    {
        Ok(deleted) => Json(json!({ "ok": true, "deleted": deleted })).into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

async fn save_draft_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path(id): Path<i64>,
    Json(body): Json<jmap::SendRequest>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::save_draft(
        &st.http,
        upstream,
        &session,
        &acct.email,
        &acct.display_name,
        &acct.jmap_username,
        &password,
        body,
    )
    .await
    {
        Ok(draft_id) => (StatusCode::CREATED, Json(json!({ "saved": true, "id": draft_id }))).into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

async fn blob_upload_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path(id): Path<i64>,
    Query(q): Query<BlobQuery>,
    body: Bytes,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    let raw_name = q.name.as_deref().unwrap_or("attachment");
    let safe_name: String = raw_name
        .chars()
        .filter(|c| !matches!(c, '"' | '\r' | '\n' | '/' | '\\'))
        .collect();
    let name = if safe_name.is_empty() {
        "attachment".to_string()
    } else {
        safe_name
    };
    let mime = q.r#type.as_deref().unwrap_or("application/octet-stream");
    match jmap::upload_blob(
        &st.http,
        upstream,
        &session,
        &acct.jmap_username,
        &password,
        &name,
        mime,
        body.to_vec(),
    )
    .await
    {
        Ok(uploaded) => (StatusCode::CREATED, Json(json!({ "blob": uploaded }))).into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

async fn get_prefs_handler(State(st): State<AppState>, owner: Option<Extension<MercuryOwner>>) -> Response {
    let Some(pool) = st.vault_db.as_ref() else {
        return Json(json!({ "prefs": vault::MercuryPrefs::default() })).into_response();
    };
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    match vault::get_prefs(pool, &owner.email, owner.is_superadmin).await {
        Ok(prefs) => Json(json!({ "prefs": prefs })).into_response(),
        Err(e) => err_resp((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn save_prefs_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Json(body): Json<vault::MercuryPrefs>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let pool = match st.vault_or_503() {
        Ok(p) => p,
        Err(e) => return err_resp(e),
    };
    match vault::save_prefs(pool, &owner.email, body).await {
        Ok(prefs) => Json(json!({ "prefs": prefs })).into_response(),
        Err(e) => err_resp((StatusCode::BAD_REQUEST, e.to_string())),
    }
}

async fn send_email_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path(id): Path<i64>,
    Json(body): Json<jmap::SendRequest>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    match jmap::send_email(
        &st.http,
        upstream,
        &session,
        &acct.email,
        &acct.display_name,
        &acct.jmap_username,
        &password,
        body,
    )
    .await
    {
        Ok(created_id) => (StatusCode::CREATED, Json(json!({ "sent": true, "id": created_id }))).into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn parse_mailbox_spec(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.trim();
    if let (Some(lt), Some(gt)) = (trimmed.rfind('<'), trimmed.rfind('>'))
        && lt < gt
    {
        let name = trimmed[..lt].trim().trim_matches('"').trim();
        let email = trimmed[lt + 1..gt].trim().to_ascii_lowercase();
        let display = (!name.is_empty()).then(|| name.to_string());
        return (display, email);
    }
    (None, trimmed.to_ascii_lowercase())
}

fn sanitize_attachment_name(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| !matches!(c, '"' | '\r' | '\n' | '/' | '\\'))
        .collect();
    if clean.trim().is_empty() {
        "attachment".to_string()
    } else {
        clean
    }
}

#[derive(Deserialize)]
struct RelayAttachmentInput {
    #[serde(alias = "filename")]
    name: String,
    #[serde(default = "default_octet_mime", alias = "content_type")]
    mime_type: String,
    content_base64: String,
}

fn default_octet_mime() -> String {
    "application/octet-stream".to_string()
}

#[derive(Deserialize)]
struct RelaySendRequest {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    from_name: Option<String>,
    #[serde(default)]
    reply_to: Vec<String>,
    #[serde(default)]
    to: Vec<String>,
    #[serde(default)]
    cc: Vec<String>,
    #[serde(default)]
    bcc: Vec<String>,
    #[serde(default)]
    subject: String,
    #[serde(default, alias = "text")]
    text_body: String,
    #[serde(default, alias = "html")]
    html_body: Option<String>,
    #[serde(default)]
    attachments: Vec<RelayAttachmentInput>,
}

async fn relay_send_handler(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RelaySendRequest>,
) -> Response {
    let Some(expected_key) = st.relay_api_key.as_deref() else {
        return err_resp((
            StatusCode::SERVICE_UNAVAILABLE,
            "Mercury relay API is not configured".to_string(),
        ));
    };

    let provided_key = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
        .or_else(|| headers.get("x-api-key").and_then(|v| v.to_str().ok()))
        .map(str::trim);
    if !provided_key.is_some_and(|k| ct_eq(k.as_bytes(), expected_key.as_bytes())) {
        return err_resp((StatusCode::UNAUTHORIZED, "Unauthorized".to_string()));
    }

    let has_recipient = [&body.to, &body.cc, &body.bcc]
        .into_iter()
        .flatten()
        .any(|s| s.trim().contains('@'));
    if !has_recipient || body.subject.trim().is_empty() {
        return err_resp((
            StatusCode::UNPROCESSABLE_ENTITY,
            "At least one valid recipient and non-empty subject are required".to_string(),
        ));
    }

    let raw_from = body
        .from
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(st.relay_default_from.as_deref())
        .unwrap_or("");
    let (parsed_name, from_email) = parse_mailbox_spec(raw_from);
    if from_email.is_empty() || !from_email.contains('@') {
        return err_resp((
            StatusCode::UNPROCESSABLE_ENTITY,
            "Valid sender email address is required".to_string(),
        ));
    }

    let pool = match st.vault_or_503() {
        Ok(p) => p,
        Err(e) => return err_resp(e),
    };
    let upstream = match st.jmap_upstream_or_503() {
        Ok(u) => u,
        Err(e) => return err_resp(e),
    };
    let acct = match vault::get_account_by_email(pool, &from_email).await {
        Ok(Some(a)) => a,
        Ok(None) => {
            return err_resp((
                StatusCode::NOT_FOUND,
                "Sender mailbox not found in Mercury vault".to_string(),
            ));
        }
        Err(e) => return err_resp((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    };
    let password = match vault::decrypt_secret(&st.vault_key, &acct.encrypted_password) {
        Ok(p) => p,
        Err(e) => return err_resp((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    };
    let session = match jmap::fetch_session(&st.http, upstream, &acct.jmap_username, &password).await {
        Ok(s) => s,
        Err(e) => return err_resp((e.status, e.message)),
    };

    let mut uploaded_attachments = Vec::with_capacity(body.attachments.len());
    for att in body.attachments {
        let raw_bytes = match B64.decode(att.content_base64.trim()) {
            Ok(b) => b,
            Err(_) => {
                return err_resp((StatusCode::BAD_REQUEST, "Invalid base64 attachment payload".to_string()));
            }
        };
        let safe_name = sanitize_attachment_name(&att.name);
        let mime = if att.mime_type.trim().is_empty() {
            "application/octet-stream"
        } else {
            att.mime_type.trim()
        };
        match jmap::upload_blob(
            &st.http,
            upstream,
            &session,
            &acct.jmap_username,
            &password,
            &safe_name,
            mime,
            raw_bytes,
        )
        .await
        {
            Ok(uploaded) => uploaded_attachments.push(jmap::AttachmentUploadRef {
                blob_id: uploaded.blob_id,
                name: safe_name,
                mime_type: uploaded.mime_type,
            }),
            Err(e) => return err_resp((e.status, e.message)),
        }
    }

    let display_name = body
        .from_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(parsed_name)
        .unwrap_or_else(|| acct.display_name.clone());

    let reply_to = body
        .reply_to
        .into_iter()
        .map(|s| parse_mailbox_spec(&s).1)
        .filter(|s| s.contains('@'))
        .collect();

    let send_req = jmap::SendRequest {
        to: body.to,
        cc: body.cc,
        bcc: body.bcc,
        reply_to,
        subject: body.subject,
        text_body: body.text_body,
        html_body: body.html_body,
        in_reply_to: None,
        references: None,
        attachments: uploaded_attachments,
        draft_id: None,
    };

    match jmap::send_email(
        &st.http,
        upstream,
        &session,
        &acct.email,
        &display_name,
        &acct.jmap_username,
        &password,
        send_req,
    )
    .await
    {
        Ok(created_id) => (
            StatusCode::CREATED,
            Json(json!({ "sent": true, "id": created_id, "from": acct.email })),
        )
            .into_response(),
        Err(e) => err_resp((e.status, e.message)),
    }
}

#[derive(Deserialize)]
struct BlobQuery {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    r#type: Option<String>,
    #[serde(default)]
    inline: Option<bool>,
}

pub(crate) fn is_safe_inline_image_mime(ct: &str) -> bool {
    let base = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(
        base.as_str(),
        "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp" | "image/avif"
    )
}

async fn blob_download_handler(
    State(st): State<AppState>,
    owner: Option<Extension<MercuryOwner>>,
    Path((id, blob_id)): Path<(i64, String)>,
    Query(q): Query<BlobQuery>,
) -> Response {
    let owner = match require_owner(owner) {
        Ok(o) => o,
        Err(e) => return err_resp(e),
    };
    let (acct, password, session) = match st.account_session(&owner.email, id).await {
        Ok(v) => v,
        Err(e) => return err_resp(e),
    };
    let upstream = st.jmap_upstream.as_deref().unwrap_or("");
    let raw_name = q.name.as_deref().unwrap_or("attachment");
    let safe_name: String = raw_name
        .chars()
        .filter(|c| !matches!(c, '"' | '\r' | '\n' | '/' | '\\'))
        .collect();
    let filename = if safe_name.is_empty() {
        "attachment".to_string()
    } else {
        safe_name
    };
    let mime = q.r#type.as_deref().unwrap_or("application/octet-stream");
    match jmap::download_blob(
        &st.http,
        upstream,
        &session,
        &acct.jmap_username,
        &password,
        &blob_id,
        &filename,
        mime,
    )
    .await
    {
        Ok((bytes, content_type)) => {
            let mut res = (StatusCode::OK, Body::from(bytes)).into_response();
            let h = res.headers_mut();
            if let Ok(v) = HeaderValue::from_str(&content_type) {
                h.insert(header::CONTENT_TYPE, v);
            }
            let disp = if q.inline == Some(true) && is_safe_inline_image_mime(&content_type) {
                "inline"
            } else {
                "attachment"
            };
            if let Ok(v) = HeaderValue::from_str(&format!("{disp}; filename=\"{filename}\"")) {
                h.insert(header::CONTENT_DISPOSITION, v);
            }
            h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
            res
        }
        Err(e) => err_resp((e.status, e.message)),
    }
}

async fn jmap_proxy(State(st): State<AppState>, req: Request) -> Response {
    let Some(base) = st.jmap_upstream.as_deref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "Mercury JMAP upstream is not configured" })),
        )
            .into_response();
    };

    let path = req.uri().path().to_owned();
    if has_traversal_segment(&path) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "Invalid JMAP path" }))).into_response();
    }

    let target = match req.uri().query() {
        Some(q) => format!("{base}{path}?{q}"),
        None => format!("{base}{path}"),
    };

    let Ok(method) = reqwest::Method::from_bytes(req.method().as_str().as_bytes()) else {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    };

    let (parts, body) = req.into_parts();
    let Ok(bytes) = to_bytes(body, MAX_JMAP_BODY_BYTES).await else {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({ "error": "JMAP request body exceeds 32 MiB limit" })),
        )
            .into_response();
    };

    let mut out_req = st.http.request(method, &target);
    const FORWARD_REQ_HEADERS: [HeaderName; 6] = [
        header::AUTHORIZATION,
        header::CONTENT_TYPE,
        header::ACCEPT,
        HeaderName::from_static("last-event-id"),
        header::CACHE_CONTROL,
        header::ORIGIN,
    ];
    for name in &FORWARD_REQ_HEADERS {
        if let Some(val) = parts.headers.get(name)
            && let Ok(s) = val.to_str()
        {
            out_req = out_req.header(name.as_str(), s);
        }
    }
    if !bytes.is_empty() {
        out_req = out_req.body(bytes.to_vec());
    }

    let upstream_res = match out_req.send().await {
        Ok(res) => res,
        Err(e) => {
            tracing::warn!(error = %e, "mercury JMAP proxy request failed");
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": "Mercury JMAP upstream unavailable" })),
            )
                .into_response();
        }
    };

    let status = StatusCode::from_u16(upstream_res.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let resp_headers = upstream_res.headers().clone();
    let resp_bytes = match upstream_res.bytes().await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(error = %e, "mercury JMAP upstream response read failed");
            return StatusCode::BAD_GATEWAY.into_response();
        }
    };

    let mut res = (status, Body::from(resp_bytes)).into_response();
    const FORWARD_RESP_HEADERS: [HeaderName; 4] = [
        header::CONTENT_TYPE,
        header::CACHE_CONTROL,
        header::WWW_AUTHENTICATE,
        header::LOCATION,
    ];
    for name in &FORWARD_RESP_HEADERS {
        if let Some(val) = resp_headers.get(name.as_str())
            && let Ok(hv) = HeaderValue::from_bytes(val.as_bytes())
        {
            res.headers_mut().insert(name, hv);
        }
    }
    res
}

pub fn router(state: AppState) -> Router {
    let ui_router = Router::new()
        .route("/apps/mercury", get(|| async { Redirect::to("/apps/mercury/") }))
        .route("/apps/mercury/", get(mercury_ui))
        .route("/mercury", get(|| async { Redirect::to("/apps/mercury/") }))
        .route("/mercury/", get(|| async { Redirect::to("/apps/mercury/") }))
        .layer(middleware::from_fn(coop_same_origin));

    let blob_upload_router = Router::new()
        .route("/api/v1/mercury/accounts/{id}/blobs", post(blob_upload_handler))
        .route("/api/v1/mercury/relay/send", post(relay_send_handler))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD_BLOB_BYTES))
        .with_state(state.clone());

    let api_router = Router::new()
        .route("/api/v1/mercury/status", get(status_handler))
        .route("/api/v1/mercury/prefs", get(get_prefs_handler).put(save_prefs_handler))
        .route("/api/v1/mercury/unified/inbox", get(unified_inbox_handler))
        .route(
            "/api/v1/mercury/accounts",
            get(list_accounts_handler).post(upsert_account_handler),
        )
        .route("/api/v1/mercury/accounts/{id}", delete(delete_account_handler))
        .route(
            "/api/v1/mercury/accounts/{id}/mailboxes",
            get(mailboxes_handler).post(create_mailbox_handler),
        )
        .route(
            "/api/v1/mercury/accounts/{id}/mailboxes/{mailbox_id}",
            patch(rename_mailbox_handler).delete(delete_mailbox_handler),
        )
        .route(
            "/api/v1/mercury/accounts/{id}/mailboxes/{mailbox_id}/mark-read",
            post(mark_mailbox_read_handler),
        )
        .route(
            "/api/v1/mercury/accounts/{id}/mailboxes/{mailbox_id}/empty",
            post(empty_mailbox_handler),
        )
        .route("/api/v1/mercury/accounts/{id}/messages", get(messages_handler))
        .route("/api/v1/mercury/accounts/{id}/messages/bulk", post(bulk_action_handler))
        .route(
            "/api/v1/mercury/accounts/{id}/messages/{email_id}",
            get(message_detail_handler),
        )
        .route(
            "/api/v1/mercury/accounts/{id}/messages/{email_id}/action",
            post(message_action_handler),
        )
        .route(
            "/api/v1/mercury/accounts/{id}/threads/{thread_id}",
            get(thread_detail_handler),
        )
        .route("/api/v1/mercury/accounts/{id}/drafts", post(save_draft_handler))
        .route("/api/v1/mercury/accounts/{id}/send", post(send_email_handler))
        .route(
            "/api/v1/mercury/accounts/{id}/blobs/{blob_id}",
            get(blob_download_handler),
        )
        .route("/.well-known/jmap", any(jmap_proxy))
        .route("/jmap", any(jmap_proxy))
        .route("/jmap/", any(jmap_proxy))
        .route("/jmap/{*rest}", any(jmap_proxy))
        .with_state(state);

    api_router.merge(blob_upload_router).merge(ui_router)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[tokio::test]
    async fn router_builds_cleanly() {
        let state = AppState::new(
            None,
            "db_orbit_mercury".to_string(),
            PathBuf::from("web/apps/mercury"),
            None,
        );
        let _r = router(state);
    }

    async fn json_body(res: reqwest::Response) -> Value {
        let bytes = res.bytes().await.expect("response bytes");
        serde_json::from_slice(&bytes).expect("json body")
    }

    #[tokio::test]
    async fn status_and_ui_routes_respond_cleanly_when_offline() {
        let state = AppState::new(
            None,
            "db_orbit_mercury".to_string(),
            PathBuf::from("web/mercury"),
            Some("  ".to_string()),
        );
        assert_eq!(state.jmap_upstream, None);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, router(state)).await;
        });

        let client = reqwest::Client::new();
        let res = client
            .get(format!("http://{addr}/api/v1/mercury/status"))
            .send()
            .await
            .expect("GET status");
        assert_eq!(res.status(), 200);
        let body = json_body(res).await;
        assert_eq!(body["service"], "mercury");
        assert_eq!(body["engine"], "axum+tokio");
        assert_eq!(body["mail_server"], "mercury");
        assert_eq!(body["db_status"], "unavailable");
        assert_eq!(body["jmap_upstream_configured"], false);
        assert_eq!(body["jmap_status"], "unconfigured");

        let accts = client
            .get(format!("http://{addr}/api/v1/mercury/accounts"))
            .send()
            .await
            .expect("GET accounts");
        assert_eq!(accts.status(), 200);
        let accts_body = json_body(accts).await;
        assert_eq!(accts_body["accounts"], json!([]));

        let ui = client
            .get(format!("http://{addr}/apps/mercury/"))
            .send()
            .await
            .expect("GET /apps/mercury/");
        assert_eq!(ui.status(), 200);
        let ui_html = ui.text().await.expect("ui html");
        assert!(ui_html.contains("mercury-app"));
        assert!(ui_html.contains("orbit-master-link"));
        assert!(ui_html.contains("orbit-floating-hub"));
        assert!(ui_html.contains("orbit-boot-loader"));
        assert!(ui_html.contains("ribbon-bar"));
        assert!(ui_html.contains("bulk-bar"));
        assert!(ui_html.contains("unified-inbox-btn"));
        assert!(ui_html.contains("inline-compose"));
        assert!(ui_html.contains("favorites-list"));
        assert!(ui_html.contains("rib-more-btn"));
        assert!(ui_html.contains("rib-copy-btn"));
        assert!(ui_html.contains("rte-table-btn"));
        assert!(ui_html.contains("rte-light-compose-btn"));
        assert!(ui_html.contains("sig-editor"));
        assert!(ui_html.contains("msg-context-menu"));
        assert!(!ui_html.contains("nav-pills"));

        assert!(is_safe_inline_image_mime("image/png"));
        assert!(is_safe_inline_image_mime("IMAGE/JPEG; charset=binary"));
        assert!(!is_safe_inline_image_mime("image/svg+xml"));
        assert!(!is_safe_inline_image_mime("text/html"));

        let prefs_res = client
            .get(format!("http://{addr}/api/v1/mercury/prefs"))
            .send()
            .await
            .expect("GET prefs");
        assert_eq!(prefs_res.status(), 200);
        let prefs_body = json_body(prefs_res).await;
        assert_eq!(prefs_body["prefs"]["conversation_view"], true);

        let unified_res = client
            .get(format!("http://{addr}/api/v1/mercury/unified/inbox"))
            .send()
            .await
            .expect("GET unified inbox");
        assert_eq!(unified_res.status(), 200);
        let unified_body = json_body(unified_res).await;
        assert_eq!(unified_body["messages"], json!([]));

        let jmap_res = client
            .get(format!("http://{addr}/.well-known/jmap"))
            .send()
            .await
            .expect("GET unconfigured jmap");
        assert_eq!(jmap_res.status(), 503);

        srv.abort();
    }

    #[tokio::test]
    async fn rejects_path_traversal_segments() {
        assert!(has_traversal_segment("/jmap/../etc/passwd"));
        assert!(has_traversal_segment("/jmap/%2e%2e/secret"));
        assert!(!has_traversal_segment("/jmap/session"));

        let state = AppState::new(
            None,
            "db_orbit_mercury".to_string(),
            PathBuf::from("web/mercury"),
            Some("http://127.0.0.1:1".to_string()),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, router(state)).await;
        });

        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect loopback");
        stream
            .write_all(b"GET /jmap/%2e%2e/secret HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .expect("write raw request");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.expect("read response");
        let head = String::from_utf8_lossy(&raw);
        assert!(head.starts_with("HTTP/1.1 400 "), "unexpected response: {head}");

        srv.abort();
    }

    #[tokio::test]
    async fn relay_helpers_and_auth_guards() {
        assert!(ct_eq(b"secret-123", b"secret-123"));
        assert!(!ct_eq(b"secret-123", b"secret-124"));
        assert!(!ct_eq(b"secret", b"secret-123"));

        assert_eq!(
            parse_mailbox_spec(r#""Circle IT Billing" <Billing@CircleIT.dev>"#),
            (
                Some("Circle IT Billing".to_string()),
                "billing@circleit.dev".to_string()
            )
        );
        assert_eq!(
            parse_mailbox_spec("support@circleit.dev"),
            (None, "support@circleit.dev".to_string())
        );

        let client = reqwest::Client::new();

        // 1. Unconfigured relay returns 503
        let unconf = AppState::new(None, "db_orbit_mercury".to_string(), PathBuf::from("web/mercury"), None);
        let l1 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a1 = l1.local_addr().unwrap();
        let s1 = tokio::spawn(async move {
            let _ = axum::serve(l1, router(unconf)).await;
        });
        let r1 = client
            .post(format!("http://{a1}/api/v1/mercury/relay/send"))
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&json!({ "to": ["u@example.com"], "subject": "Hi" })).unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(r1.status(), 503);
        s1.abort();

        // 2. Configured relay rejects missing/wrong key with 401 and empty recipient with 422
        let conf = AppState::new(None, "db_orbit_mercury".to_string(), PathBuf::from("web/mercury"), None).with_relay(
            Some("top-secret-key".to_string()),
            Some("billing@circleit.dev".to_string()),
        );
        let l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a2 = l2.local_addr().unwrap();
        let s2 = tokio::spawn(async move {
            let _ = axum::serve(l2, router(conf)).await;
        });
        let r_noauth = client
            .post(format!("http://{a2}/api/v1/mercury/relay/send"))
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&json!({ "to": ["u@example.com"], "subject": "Hi" })).unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(r_noauth.status(), 401);

        let r_bad = client
            .post(format!("http://{a2}/api/v1/mercury/relay/send"))
            .bearer_auth("wrong-key")
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&json!({ "to": ["u@example.com"], "subject": "Hi" })).unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(r_bad.status(), 401);

        let r_invalid = client
            .post(format!("http://{a2}/api/v1/mercury/relay/send"))
            .bearer_auth("top-secret-key")
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&json!({ "to": [], "subject": "Hi" })).unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(r_invalid.status(), 422);
        s2.abort();
    }
}
