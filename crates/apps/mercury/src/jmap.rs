use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct JmapSession {
    pub mail_account_id: String,
    pub submission_account_id: String,
    pub api_path: String,
    pub download_path: String,
    pub upload_path: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct MailboxItem {
    pub id: String,
    pub name: String,
    pub role: Option<String>,
    pub parent_id: Option<String>,
    pub total_emails: u64,
    pub unread_emails: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct AddressItem {
    pub name: String,
    pub email: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct MessageSummary {
    pub id: String,
    pub thread_id: String,
    pub subject: String,
    pub from: Vec<AddressItem>,
    pub to: Vec<AddressItem>,
    pub received_at: String,
    pub preview: String,
    pub size: u64,
    pub unread: bool,
    pub flagged: bool,
    pub pinned: bool,
    pub is_draft: bool,
    pub categories: Vec<String>,
    pub thread_count: u64,
    pub has_attachment: bool,
    pub mailbox_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AttachmentItem {
    pub blob_id: String,
    pub name: String,
    pub mime_type: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineCidPart {
    pub cid: String,
    pub blob_id: String,
    pub mime_type: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct MessageDetail {
    pub id: String,
    pub thread_id: String,
    pub subject: String,
    pub from: Vec<AddressItem>,
    pub to: Vec<AddressItem>,
    pub cc: Vec<AddressItem>,
    pub bcc: Vec<AddressItem>,
    pub reply_to: Vec<AddressItem>,
    pub received_at: String,
    pub message_id: Vec<String>,
    pub in_reply_to: Vec<String>,
    pub references: Vec<String>,
    pub unread: bool,
    pub flagged: bool,
    pub pinned: bool,
    pub is_draft: bool,
    pub categories: Vec<String>,
    pub mailbox_ids: Vec<String>,
    pub html_body: Option<String>,
    pub text_body: Option<String>,
    pub attachments: Vec<AttachmentItem>,
    #[serde(skip_serializing)]
    pub inline_cids: Vec<InlineCidPart>,
    pub headers: Vec<(String, String)>,
}

#[derive(Clone, Debug, Serialize)]
pub struct UploadedBlob {
    pub blob_id: String,
    pub mime_type: String,
    pub size: u64,
    pub name: String,
}

#[derive(Debug)]
pub struct JmapError {
    pub status: StatusCode,
    pub message: String,
}

impl JmapError {
    pub fn err(status: StatusCode, msg: impl Into<String>) -> Self {
        Self {
            status,
            message: msg.into(),
        }
    }
}

pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn normalize_html_comments(html: &str) -> String {
    if !html.contains("--!>") {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0usize;
    while let Some(rel_start) = html[cursor..].find("<!--") {
        let start = cursor + rel_start;
        out.push_str(&html[cursor..start]);
        let after_open = start + 4;
        let rest = &html[after_open..];
        let next_std = rest.find("-->");
        let next_bang = rest.find("--!>");
        match (next_std, next_bang) {
            (Some(s), Some(b)) if b < s => {
                out.push_str("<!--");
                out.push_str(&rest[..b]);
                out.push_str("-->");
                cursor = after_open + b + 4;
            }
            (None, Some(b)) => {
                out.push_str("<!--");
                out.push_str(&rest[..b]);
                out.push_str("-->");
                cursor = after_open + b + 4;
            }
            (Some(s), _) => {
                out.push_str("<!--");
                out.push_str(&rest[..s + 3]);
                cursor = after_open + s + 3;
            }
            (None, None) => {
                out.push_str(&html[start..]);
                return out;
            }
        }
    }
    out.push_str(&html[cursor..]);
    out
}

pub fn clean_preview(raw: &str) -> String {
    let normalized = normalize_html_comments(raw);
    let cleaned: String = normalized
        .chars()
        .map(|c| {
            if matches!(
                c,
                '\u{00ad}' | '\u{034f}' | '\u{2007}' | '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}'
            ) {
                ' '
            } else {
                c
            }
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn mailbox_sort_rank(role: Option<&str>) -> u8 {
    match role {
        Some("inbox") => 0,
        Some("drafts") => 1,
        Some("sent") => 2,
        Some("archive") => 3,
        Some("junk") => 4,
        Some("trash") => 5,
        _ => 10,
    }
}

fn extract_path(url_or_path: &str, default_path: &str) -> String {
    if url_or_path.starts_with('/') {
        return url_or_path.to_string();
    }
    if let Some(pos) = url_or_path.find("://")
        && let Some(slash) = url_or_path[pos + 3..].find('/')
    {
        return url_or_path[pos + 3 + slash..].to_string();
    }
    default_path.to_string()
}

pub async fn fetch_session(
    http: &reqwest::Client,
    upstream_base: &str,
    username: &str,
    password: &str,
) -> Result<JmapSession, JmapError> {
    let url = format!("{upstream_base}/jmap/session");
    let res = http
        .get(&url)
        .basic_auth(username, Some(password))
        .send()
        .await
        .map_err(|e| JmapError::err(StatusCode::BAD_GATEWAY, format!("JMAP upstream unreachable: {e}")))?;

    if res.status() == StatusCode::UNAUTHORIZED || res.status() == StatusCode::FORBIDDEN {
        return Err(JmapError::err(
            StatusCode::UNAUTHORIZED,
            "Invalid email address or password for mail server",
        ));
    }
    if !res.status().is_success() {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP session failed with status {}", res.status()),
        ));
    }
    let bytes = res
        .bytes()
        .await
        .map_err(|e| JmapError::err(StatusCode::BAD_GATEWAY, format!("Failed reading JMAP session: {e}")))?;
    let val: Value = serde_json::from_slice(&bytes)
        .map_err(|e| JmapError::err(StatusCode::BAD_GATEWAY, format!("Invalid JMAP session JSON: {e}")))?;

    let mail_account_id = val
        .get("primaryAccounts")
        .and_then(|p| p.get("urn:ietf:params:jmap:mail"))
        .and_then(Value::as_str)
        .ok_or_else(|| JmapError::err(StatusCode::BAD_GATEWAY, "JMAP session missing primary mail account"))?
        .to_string();
    let submission_account_id = val
        .get("primaryAccounts")
        .and_then(|p| p.get("urn:ietf:params:jmap:submission"))
        .and_then(Value::as_str)
        .unwrap_or(&mail_account_id)
        .to_string();
    let api_path = extract_path(val.get("apiUrl").and_then(Value::as_str).unwrap_or("/jmap/"), "/jmap/");
    let download_path = extract_path(
        val.get("downloadUrl")
            .and_then(Value::as_str)
            .unwrap_or("/jmap/download/{accountId}/{blobId}/{name}?accept={type}"),
        "/jmap/download/{accountId}/{blobId}/{name}?accept={type}",
    );
    let upload_path = extract_path(
        val.get("uploadUrl")
            .and_then(Value::as_str)
            .unwrap_or("/jmap/upload/{accountId}/"),
        "/jmap/upload/{accountId}/",
    );

    Ok(JmapSession {
        mail_account_id,
        submission_account_id,
        api_path,
        download_path,
        upload_path,
    })
}

pub async fn call_jmap(
    http: &reqwest::Client,
    upstream_base: &str,
    api_path: &str,
    username: &str,
    password: &str,
    method_calls: Value,
) -> Result<Value, JmapError> {
    let url = format!("{upstream_base}{api_path}");
    let payload = json!({
        "using": [
            "urn:ietf:params:jmap:core",
            "urn:ietf:params:jmap:mail",
            "urn:ietf:params:jmap:submission"
        ],
        "methodCalls": method_calls
    });
    let body =
        serde_json::to_vec(&payload).map_err(|e| JmapError::err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let res = http
        .post(&url)
        .basic_auth(username, Some(password))
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| JmapError::err(StatusCode::BAD_GATEWAY, format!("JMAP call failed: {e}")))?;

    if res.status() == StatusCode::UNAUTHORIZED {
        return Err(JmapError::err(
            StatusCode::UNAUTHORIZED,
            "Mail server rejected stored credentials",
        ));
    }
    if !res.status().is_success() {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP call returned {}", res.status()),
        ));
    }
    let bytes = res
        .bytes()
        .await
        .map_err(|e| JmapError::err(StatusCode::BAD_GATEWAY, format!("Failed reading JMAP response: {e}")))?;
    serde_json::from_slice(&bytes)
        .map_err(|e| JmapError::err(StatusCode::BAD_GATEWAY, format!("Invalid JMAP JSON: {e}")))
}

fn find_response<'a>(resp: &'a Value, call_id: &str) -> Result<(&'a str, &'a Value), JmapError> {
    let arr = resp
        .get("methodResponses")
        .and_then(Value::as_array)
        .ok_or_else(|| JmapError::err(StatusCode::BAD_GATEWAY, "Missing methodResponses"))?;
    for entry in arr {
        if let Some(tuple) = entry.as_array()
            && tuple.len() >= 3
            && tuple[2].as_str() == Some(call_id)
        {
            let name = tuple[0].as_str().unwrap_or("");
            return Ok((name, &tuple[1]));
        }
    }
    Err(JmapError::err(
        StatusCode::BAD_GATEWAY,
        format!("Missing JMAP response for call {call_id}"),
    ))
}

fn parse_addresses(val: Option<&Value>) -> Vec<AddressItem> {
    val.and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let email = item.get("email").and_then(Value::as_str)?.trim().to_string();
                    if email.is_empty() {
                        return None;
                    }
                    let name = item
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .unwrap_or("")
                        .to_string();
                    Some(AddressItem { name, email })
                })
                .collect()
        })
        .unwrap_or_default()
}

struct ParsedKeywords {
    unread: bool,
    flagged: bool,
    pinned: bool,
    is_draft: bool,
    categories: Vec<String>,
}

fn parse_keywords(val: Option<&Value>) -> ParsedKeywords {
    let kw = val.and_then(Value::as_object);
    let has = |name: &str| kw.and_then(|k| k.get(name)).and_then(Value::as_bool).unwrap_or(false);
    let mut categories: Vec<String> = kw
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| {
                    (v.as_bool() == Some(true))
                        .then(|| k.strip_prefix("$cat:").map(str::to_string))
                        .flatten()
                })
                .collect()
        })
        .unwrap_or_default();
    categories.sort();
    ParsedKeywords {
        unread: !has("$seen"),
        flagged: has("$flagged"),
        pinned: has("$pinned"),
        is_draft: has("$draft"),
        categories,
    }
}

fn parse_string_array(val: Option<&Value>) -> Vec<String> {
    val.and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

fn parse_mailbox_ids(val: Option<&Value>) -> Vec<String> {
    val.and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default()
}

pub async fn get_mailboxes(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
) -> Result<Vec<MailboxItem>, JmapError> {
    let resp = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([[
            "Mailbox/get",
            {
                "accountId": session.mail_account_id,
                "properties": ["id", "name", "role", "parentId", "totalEmails", "unreadEmails"]
            },
            "m0"
        ]]),
    )
    .await?;
    let (method, body) = find_response(&resp, "m0")?;
    if method == "error" {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP Mailbox/get error: {body}"),
        ));
    }
    let mut items: Vec<MailboxItem> = body
        .get("list")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    Some(MailboxItem {
                        id: m.get("id")?.as_str()?.to_string(),
                        name: m.get("name").and_then(Value::as_str).unwrap_or("Folder").to_string(),
                        role: m.get("role").and_then(Value::as_str).map(str::to_string),
                        parent_id: m.get("parentId").and_then(Value::as_str).map(str::to_string),
                        total_emails: m.get("totalEmails").and_then(Value::as_u64).unwrap_or(0),
                        unread_emails: m.get("unreadEmails").and_then(Value::as_u64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    items.sort_by(|a, b| {
        mailbox_sort_rank(a.role.as_deref())
            .cmp(&mailbox_sort_rank(b.role.as_deref()))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(items)
}

pub async fn create_mailbox(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    name: &str,
    parent_id: Option<&str>,
) -> Result<MailboxItem, JmapError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(JmapError::err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Nama folder harus 1–64 karakter",
        ));
    }
    let mut create_obj = Map::new();
    create_obj.insert("name".to_string(), Value::String(trimmed.to_string()));
    if let Some(pid) = parent_id.map(str::trim).filter(|s| !s.is_empty()) {
        create_obj.insert("parentId".to_string(), Value::String(pid.to_string()));
    }
    let resp = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([[
            "Mailbox/set",
            {
                "accountId": session.mail_account_id,
                "create": { "f0": Value::Object(create_obj) }
            },
            "m0"
        ]]),
    )
    .await?;
    let (method, body) = find_response(&resp, "m0")?;
    if method == "error" || body.get("notCreated").and_then(|n| n.get("f0")).is_some() {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("Gagal membuat folder: {body}"),
        ));
    }
    let id = body
        .get("created")
        .and_then(|c| c.get("f0"))
        .and_then(|f| f.get("id"))
        .and_then(Value::as_str)
        .ok_or_else(|| JmapError::err(StatusCode::BAD_GATEWAY, "Mailbox/set tidak mengembalikan id"))?
        .to_string();
    Ok(MailboxItem {
        id,
        name: trimmed.to_string(),
        role: None,
        parent_id: parent_id.map(str::to_string),
        total_emails: 0,
        unread_emails: 0,
    })
}

pub async fn rename_mailbox(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    mailbox_id: &str,
    name: &str,
) -> Result<(), JmapError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(JmapError::err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Nama folder harus 1–64 karakter",
        ));
    }
    let resp = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([[
            "Mailbox/set",
            {
                "accountId": session.mail_account_id,
                "update": { (mailbox_id): { "name": trimmed } }
            },
            "m0"
        ]]),
    )
    .await?;
    let (method, body) = find_response(&resp, "m0")?;
    if method == "error" || body.get("notUpdated").and_then(|n| n.get(mailbox_id)).is_some() {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("Gagal mengubah nama folder: {body}"),
        ));
    }
    Ok(())
}

pub async fn delete_mailbox(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    mailbox_id: &str,
) -> Result<(), JmapError> {
    let mailboxes = get_mailboxes(http, upstream_base, session, username, password).await?;
    let target = mailboxes
        .iter()
        .find(|m| m.id == mailbox_id)
        .ok_or_else(|| JmapError::err(StatusCode::NOT_FOUND, "Folder tidak ditemukan"))?;
    if target.role.is_some() {
        return Err(JmapError::err(
            StatusCode::BAD_REQUEST,
            "Folder sistem tidak dapat dihapus",
        ));
    }
    let resp = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([[
            "Mailbox/set",
            {
                "accountId": session.mail_account_id,
                "destroy": [mailbox_id],
                "onDestroyRemoveEmails": false
            },
            "m0"
        ]]),
    )
    .await?;
    let (method, body) = find_response(&resp, "m0")?;
    if method == "error" || body.get("notDestroyed").and_then(|n| n.get(mailbox_id)).is_some() {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("Gagal menghapus folder: {body}"),
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub struct ListMessagesOpts<'a> {
    pub mailbox_id: Option<&'a str>,
    pub query_text: Option<&'a str>,
    pub quick_filter: Option<&'a str>,
    pub sort: Option<&'a str>,
    pub position: u64,
    pub limit: u64,
    pub collapse_threads: bool,
}

pub fn jmap_sort_clause(sort: Option<&str>) -> Value {
    match sort.unwrap_or("received_desc") {
        "received_asc" => json!([{ "property": "receivedAt", "isAscending": true }]),
        "from" | "from_asc" => {
            json!([{ "property": "from", "isAscending": true }, { "property": "receivedAt", "isAscending": false }])
        }
        "from_desc" => {
            json!([{ "property": "from", "isAscending": false }, { "property": "receivedAt", "isAscending": false }])
        }
        "subject" | "subject_asc" => {
            json!([{ "property": "subject", "isAscending": true }, { "property": "receivedAt", "isAscending": false }])
        }
        "subject_desc" => {
            json!([{ "property": "subject", "isAscending": false }, { "property": "receivedAt", "isAscending": false }])
        }
        "size" | "size_desc" => {
            json!([{ "property": "size", "isAscending": false }, { "property": "receivedAt", "isAscending": false }])
        }
        "size_asc" => {
            json!([{ "property": "size", "isAscending": true }, { "property": "receivedAt", "isAscending": false }])
        }
        _ => json!([{ "property": "receivedAt", "isAscending": false }]),
    }
}

fn parse_message_summary(item: &Value, thread_counts: &HashMap<String, u64>) -> Option<MessageSummary> {
    let id = item.get("id")?.as_str()?.to_string();
    let thread_id = item.get("threadId").and_then(Value::as_str).unwrap_or("").to_string();
    let kw = parse_keywords(item.get("keywords"));
    let raw_preview = item.get("preview").and_then(Value::as_str).unwrap_or("");
    let thread_count = thread_counts.get(&thread_id).copied().unwrap_or(1).max(1);
    Some(MessageSummary {
        id,
        thread_id,
        subject: item
            .get("subject")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("(Tanpa subjek)")
            .to_string(),
        from: parse_addresses(item.get("from")),
        to: parse_addresses(item.get("to")),
        received_at: item.get("receivedAt").and_then(Value::as_str).unwrap_or("").to_string(),
        preview: clean_preview(raw_preview),
        size: item.get("size").and_then(Value::as_u64).unwrap_or(0),
        unread: kw.unread,
        flagged: kw.flagged,
        pinned: kw.pinned,
        is_draft: kw.is_draft,
        categories: kw.categories,
        thread_count,
        has_attachment: item.get("hasAttachment").and_then(Value::as_bool).unwrap_or(false),
        mailbox_ids: parse_mailbox_ids(item.get("mailboxIds")),
    })
}

async fn run_email_query_batch(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    filter: Value,
    sort_clause: Value,
    position: u64,
    limit: u64,
    collapse_threads: bool,
) -> Result<(u64, Vec<MessageSummary>), JmapError> {
    let resp = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([
            [
                "Email/query",
                {
                    "accountId": session.mail_account_id,
                    "filter": filter,
                    "sort": sort_clause,
                    "position": position,
                    "limit": limit,
                    "collapseThreads": collapse_threads,
                    "calculateTotal": true
                },
                "q0"
            ],
            [
                "Email/get",
                {
                    "accountId": session.mail_account_id,
                    "#ids": { "resultOf": "q0", "name": "Email/query", "path": "/ids" },
                    "properties": [
                        "id", "threadId", "mailboxIds", "keywords",
                        "subject", "from", "to", "receivedAt", "size", "preview", "hasAttachment"
                    ]
                },
                "g0"
            ],
            [
                "Thread/get",
                {
                    "accountId": session.mail_account_id,
                    "#ids": { "resultOf": "g0", "name": "Email/get", "path": "/list/*/threadId" }
                },
                "t0"
            ]
        ]),
    )
    .await?;

    let (q_method, q_body) = find_response(&resp, "q0")?;
    if q_method == "error" {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP Email/query error: {q_body}"),
        ));
    }
    let total = q_body.get("total").and_then(Value::as_u64).unwrap_or(0);
    let ids = parse_string_array(q_body.get("ids"));

    let (g_method, g_body) = find_response(&resp, "g0")?;
    if g_method == "error" {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP Email/get error: {g_body}"),
        ));
    }

    let mut thread_counts: HashMap<String, u64> = HashMap::new();
    if let Ok((t_method, t_body)) = find_response(&resp, "t0")
        && t_method != "error"
        && let Some(tlist) = t_body.get("list").and_then(Value::as_array)
    {
        for t in tlist {
            if let Some(tid) = t.get("id").and_then(Value::as_str)
                && let Some(eids) = t.get("emailIds").and_then(Value::as_array)
            {
                thread_counts.insert(tid.to_string(), eids.len() as u64);
            }
        }
    }

    let mut by_id: HashMap<String, MessageSummary> = HashMap::new();
    if let Some(list) = g_body.get("list").and_then(Value::as_array) {
        for item in list {
            if let Some(summary) = parse_message_summary(item, &thread_counts) {
                by_id.insert(summary.id.clone(), summary);
            }
        }
    }

    let mut ordered: Vec<MessageSummary> = ids.into_iter().filter_map(|id| by_id.remove(&id)).collect();
    ordered.sort_by_key(|m| !m.pinned);
    Ok((total, ordered))
}

pub async fn list_messages(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    opts: ListMessagesOpts<'_>,
) -> Result<(u64, u64, Vec<MessageSummary>), JmapError> {
    let parsed = crate::search::parse_query(opts.query_text.unwrap_or(""), opts.quick_filter);
    let capped_limit = opts.limit.clamp(1, 100);
    let sort_clause = jmap_sort_clause(opts.sort);
    let filter = crate::search::to_jmap_filter(&parsed, opts.mailbox_id, true);

    let (total, ordered) = run_email_query_batch(
        http,
        upstream_base,
        session,
        username,
        password,
        filter,
        sort_clause.clone(),
        opts.position,
        capped_limit,
        opts.collapse_threads,
    )
    .await?;

    // ponytail: Stalwart full-text `s_email` table can have 0 indexed rows; scan up to 200 recent matching headers/previews as fallback on page 0.
    if ordered.is_empty()
        && opts.position == 0
        && let Some(needle) = parsed.text.as_deref()
    {
        let fallback_filter = crate::search::to_jmap_filter(&parsed, opts.mailbox_id, false);
        let (_, candidates) = run_email_query_batch(
            http,
            upstream_base,
            session,
            username,
            password,
            fallback_filter,
            sort_clause,
            0,
            200,
            opts.collapse_threads,
        )
        .await?;
        let mut filtered: Vec<MessageSummary> = candidates
            .into_iter()
            .filter(|m| crate::search::matches_text_fallback(m, needle))
            .collect();
        filtered.sort_by_key(|m| !m.pinned);
        let fb_total = filtered.len() as u64;
        let page: Vec<MessageSummary> = filtered.into_iter().take(capped_limit as usize).collect();
        return Ok((fb_total, 0, page));
    }

    Ok((total, opts.position, ordered))
}

const DETAIL_PROPERTIES: [&str; 20] = [
    "id",
    "threadId",
    "mailboxIds",
    "keywords",
    "subject",
    "from",
    "to",
    "cc",
    "bcc",
    "replyTo",
    "receivedAt",
    "messageId",
    "inReplyTo",
    "references",
    "textBody",
    "htmlBody",
    "bodyValues",
    "bodyStructure",
    "attachments",
    "headers",
];

fn clean_cid(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim()
        .to_string()
}

pub fn collect_inline_cids(node: &Value, out: &mut Vec<InlineCidPart>) {
    if let Some(cid_raw) = node.get("cid").and_then(Value::as_str)
        && let Some(blob_id) = node.get("blobId").and_then(Value::as_str).filter(|s| !s.is_empty())
    {
        let cid = clean_cid(cid_raw);
        if !cid.is_empty() && !out.iter().any(|p| p.cid.eq_ignore_ascii_case(&cid)) {
            let mime_type = node
                .get("type")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("application/octet-stream")
                .to_string();
            let name = node
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("inline")
                .to_string();
            out.push(InlineCidPart {
                cid,
                blob_id: blob_id.to_string(),
                mime_type,
                name,
            });
        }
    }
    if let Some(subs) = node.get("subParts").and_then(Value::as_array) {
        for sub in subs {
            collect_inline_cids(sub, out);
        }
    }
}

pub fn rewrite_cid_urls(html: &str, account_id: i64, cids: &[InlineCidPart]) -> String {
    if cids.is_empty() || html.is_empty() {
        return html.to_string();
    }
    let lower = html.to_ascii_lowercase();
    if !lower.contains("cid:") {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len() + 64);
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find("cid:") {
        let start = cursor + rel;
        out.push_str(&html[cursor..start]);
        let after_scheme = start + 4;
        let rest = &html[after_scheme..];
        let end_rel = rest
            .find(|c: char| matches!(c, '"' | '\'' | ')' | '>' | ' ' | '\t' | '\r' | '\n'))
            .unwrap_or(rest.len());
        let raw_token = &rest[..end_rel];
        let lookup = clean_cid(raw_token);
        if let Some(part) = cids.iter().find(|p| p.cid.eq_ignore_ascii_case(&lookup)) {
            out.push_str(&format!(
                "/api/v1/mercury/accounts/{account_id}/blobs/{}?inline=1&name={}&type={}",
                percent_encode(&part.blob_id),
                percent_encode(&part.name),
                percent_encode(&part.mime_type)
            ));
        } else {
            out.push_str(&html[start..after_scheme + end_rel]);
        }
        cursor = after_scheme + end_rel;
    }
    out.push_str(&html[cursor..]);
    out
}

fn extract_raw_headers(item: &Value) -> Vec<(String, String)> {
    const KEEP: [&str; 11] = [
        "from",
        "to",
        "cc",
        "date",
        "subject",
        "message-id",
        "in-reply-to",
        "return-path",
        "authentication-results",
        "dkim-signature",
        "received",
    ];
    let Some(arr) = item.get("headers").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|h| {
            let name = h.get("name").and_then(Value::as_str)?;
            let val = h.get("value").and_then(Value::as_str)?;
            let lower = name.to_ascii_lowercase();
            KEEP.contains(&lower.as_str())
                .then(|| (name.to_string(), val.trim().to_string()))
        })
        .collect()
}

fn parse_message_detail(item: &Value) -> MessageDetail {
    let body_values = item.get("bodyValues").and_then(Value::as_object);
    let extract_parts = |key: &str| -> Option<String> {
        let parts = item.get(key)?.as_array()?;
        let mut combined = String::new();
        for p in parts {
            let Some(pid) = p.get("partId").and_then(Value::as_str) else {
                continue;
            };
            if let Some(val) = body_values
                .and_then(|bv| bv.get(pid))
                .and_then(|v| v.get("value"))
                .and_then(Value::as_str)
            {
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(val);
            }
        }
        (!combined.is_empty()).then_some(combined)
    };

    let kw = parse_keywords(item.get("keywords"));
    let attachments = item
        .get("attachments")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|att| {
                    let blob_id = att.get("blobId")?.as_str()?.to_string();
                    let name = att
                        .get("name")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("attachment")
                        .to_string();
                    let mime_type = att
                        .get("type")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("application/octet-stream")
                        .to_string();
                    let size = att.get("size").and_then(Value::as_u64).unwrap_or(0);
                    Some(AttachmentItem {
                        blob_id,
                        name,
                        mime_type,
                        size,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut inline_cids = Vec::new();
    if let Some(bs) = item.get("bodyStructure") {
        collect_inline_cids(bs, &mut inline_cids);
    }

    MessageDetail {
        id: item.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        thread_id: item.get("threadId").and_then(Value::as_str).unwrap_or("").to_string(),
        subject: item
            .get("subject")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("(Tanpa subjek)")
            .to_string(),
        from: parse_addresses(item.get("from")),
        to: parse_addresses(item.get("to")),
        cc: parse_addresses(item.get("cc")),
        bcc: parse_addresses(item.get("bcc")),
        reply_to: parse_addresses(item.get("replyTo")),
        received_at: item.get("receivedAt").and_then(Value::as_str).unwrap_or("").to_string(),
        message_id: parse_string_array(item.get("messageId")),
        in_reply_to: parse_string_array(item.get("inReplyTo")),
        references: parse_string_array(item.get("references")),
        unread: kw.unread,
        flagged: kw.flagged,
        pinned: kw.pinned,
        is_draft: kw.is_draft,
        categories: kw.categories,
        mailbox_ids: parse_mailbox_ids(item.get("mailboxIds")),
        html_body: extract_parts("htmlBody").map(|h| normalize_html_comments(&h)),
        text_body: extract_parts("textBody"),
        attachments,
        inline_cids,
        headers: extract_raw_headers(item),
    }
}

pub async fn get_message_detail(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    email_id: &str,
) -> Result<MessageDetail, JmapError> {
    let resp = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([[
            "Email/get",
            {
                "accountId": session.mail_account_id,
                "ids": [email_id],
                "properties": DETAIL_PROPERTIES,
                "fetchTextBodyValues": true,
                "fetchHTMLBodyValues": true,
                "maxBodyValueBytes": 2_097_152
            },
            "e0"
        ]]),
    )
    .await?;
    let (method, body) = find_response(&resp, "e0")?;
    if method == "error" {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP Email/get error: {body}"),
        ));
    }
    let item = body
        .get("list")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .ok_or_else(|| JmapError::err(StatusCode::NOT_FOUND, "Email not found"))?;
    Ok(parse_message_detail(item))
}

pub async fn get_thread(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    thread_id: &str,
) -> Result<Vec<MessageDetail>, JmapError> {
    let resp = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([
            [
                "Thread/get",
                {
                    "accountId": session.mail_account_id,
                    "ids": [thread_id]
                },
                "t0"
            ],
            [
                "Email/get",
                {
                    "accountId": session.mail_account_id,
                    "#ids": { "resultOf": "t0", "name": "Thread/get", "path": "/list/*/emailIds" },
                    "properties": DETAIL_PROPERTIES,
                    "fetchTextBodyValues": true,
                    "fetchHTMLBodyValues": true,
                    "maxBodyValueBytes": 2_097_152
                },
                "e0"
            ]
        ]),
    )
    .await?;

    let (t_method, t_body) = find_response(&resp, "t0")?;
    if t_method == "error" {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP Thread/get error: {t_body}"),
        ));
    }
    let found = t_body
        .get("list")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    if !found {
        return Err(JmapError::err(StatusCode::NOT_FOUND, "Thread not found"));
    }

    let (e_method, e_body) = find_response(&resp, "e0")?;
    if e_method == "error" {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP Email/get error: {e_body}"),
        ));
    }

    let mut messages: Vec<MessageDetail> = e_body
        .get("list")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().map(parse_message_detail).collect())
        .unwrap_or_default();
    messages.sort_by(|a, b| a.received_at.cmp(&b.received_at));
    Ok(messages)
}

#[derive(Clone, Debug, Deserialize)]
pub struct BulkActionRequest {
    pub ids: Vec<String>,
    pub action: String,
    #[serde(default)]
    pub mailbox_id: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub restore_map: Option<HashMap<String, Vec<String>>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BulkActionResult {
    pub affected: usize,
    pub previous_mailboxes: HashMap<String, Vec<String>>,
}

fn dedup_clean_ids(ids: &[String], max_count: usize) -> Result<Vec<String>, JmapError> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in ids {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    if out.is_empty() {
        return Err(JmapError::err(StatusCode::BAD_REQUEST, "Minimal 1 email id diperlukan"));
    }
    if out.len() > max_count {
        return Err(JmapError::err(
            StatusCode::BAD_REQUEST,
            format!("Maksimal {max_count} email per aksi massal"),
        ));
    }
    Ok(out)
}

async fn resolve_target_mailbox_for_action(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    action: &str,
    explicit_mailbox_id: Option<&str>,
) -> Result<String, JmapError> {
    if matches!(action, "move" | "copy") {
        return explicit_mailbox_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or_else(|| JmapError::err(StatusCode::BAD_REQUEST, "mailbox_id wajib untuk aksi pindah/salin"));
    }
    let mailboxes = get_mailboxes(http, upstream_base, session, username, password).await?;
    let role = match action {
        "archive" => "archive",
        "junk" => "junk",
        "trash" => "trash",
        _ => return Err(JmapError::err(StatusCode::BAD_REQUEST, "Aksi folder tidak dikenal")),
    };
    let found = mailboxes
        .iter()
        .find(|m| m.role.as_deref() == Some(role))
        .or_else(|| {
            if role == "junk" {
                mailboxes.iter().find(|m| {
                    let n = m.name.to_ascii_lowercase();
                    n == "junk" || n == "spam"
                })
            } else {
                None
            }
        })
        .ok_or_else(|| {
            JmapError::err(
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("Folder '{role}' tidak tersedia di server mail"),
            )
        })?;
    Ok(found.id.clone())
}

pub fn build_copy_mailbox_patch(existing: &[String], target_id: &str) -> Value {
    let mut mb_obj = Map::new();
    for mb in existing {
        if !mb.trim().is_empty() {
            mb_obj.insert(mb.clone(), Value::Bool(true));
        }
    }
    mb_obj.insert(target_id.to_string(), Value::Bool(true));
    json!({ "mailboxIds": Value::Object(mb_obj) })
}

pub fn build_static_keyword_patch(action: &str, category: Option<&str>) -> Result<Value, JmapError> {
    match action {
        "read" => Ok(json!({ "keywords/$seen": true })),
        "unread" => Ok(json!({ "keywords/$seen": null })),
        "star" => Ok(json!({ "keywords/$flagged": true })),
        "unstar" => Ok(json!({ "keywords/$flagged": null })),
        "pin" => Ok(json!({ "keywords/$pinned": true })),
        "unpin" => Ok(json!({ "keywords/$pinned": null })),
        "categorize" | "uncategorize" => {
            let raw_cat = category.ok_or_else(|| JmapError::err(StatusCode::BAD_REQUEST, "category wajib diisi"))?;
            let slug = crate::search::sanitize_category_slug(raw_cat)
                .ok_or_else(|| JmapError::err(StatusCode::BAD_REQUEST, "Format kategori tidak valid"))?;
            let val = if action == "categorize" {
                Value::Bool(true)
            } else {
                Value::Null
            };
            let mut m = Map::new();
            m.insert(format!("keywords/$cat:{slug}"), val);
            Ok(Value::Object(m))
        }
        _ => Err(JmapError::err(StatusCode::BAD_REQUEST, "Unsupported message action")),
    }
}

pub async fn bulk_message_action(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    req: BulkActionRequest,
) -> Result<BulkActionResult, JmapError> {
    let ids = dedup_clean_ids(&req.ids, 250)?;
    let action = req.action.trim();
    let mut previous_mailboxes: HashMap<String, Vec<String>> = HashMap::new();

    if action == "delete" {
        let mut destroyed = 0usize;
        for chunk in ids.chunks(100) {
            let resp = call_jmap(
                http,
                upstream_base,
                &session.api_path,
                username,
                password,
                json!([[
                    "Email/set",
                    {
                        "accountId": session.mail_account_id,
                        "destroy": chunk
                    },
                    "a0"
                ]]),
            )
            .await?;
            let (method, body) = find_response(&resp, "a0")?;
            if method == "error" {
                return Err(JmapError::err(
                    StatusCode::BAD_GATEWAY,
                    format!("Gagal menghapus email: {body}"),
                ));
            }
            destroyed += body
                .get("destroyed")
                .and_then(Value::as_array)
                .map_or(chunk.len(), Vec::len);
        }
        return Ok(BulkActionResult {
            affected: destroyed,
            previous_mailboxes,
        });
    }

    let is_folder_move = matches!(action, "archive" | "junk" | "trash" | "move" | "copy");
    if is_folder_move {
        for chunk in ids.chunks(100) {
            let snap = call_jmap(
                http,
                upstream_base,
                &session.api_path,
                username,
                password,
                json!([[
                    "Email/get",
                    {
                        "accountId": session.mail_account_id,
                        "ids": chunk,
                        "properties": ["id", "mailboxIds"]
                    },
                    "s0"
                ]]),
            )
            .await?;
            if let Ok(("Email/get", s_body)) = find_response(&snap, "s0")
                && let Some(list) = s_body.get("list").and_then(Value::as_array)
            {
                for item in list {
                    if let Some(eid) = item.get("id").and_then(Value::as_str) {
                        previous_mailboxes.insert(eid.to_string(), parse_mailbox_ids(item.get("mailboxIds")));
                    }
                }
            }
        }
    }

    let copy_target_id = if action == "copy" {
        Some(
            resolve_target_mailbox_for_action(
                http,
                upstream_base,
                session,
                username,
                password,
                action,
                req.mailbox_id.as_deref(),
            )
            .await?,
        )
    } else {
        None
    };

    let uniform_patch = if matches!(action, "restore_mailboxes" | "copy") {
        None
    } else if is_folder_move {
        let target_id = resolve_target_mailbox_for_action(
            http,
            upstream_base,
            session,
            username,
            password,
            action,
            req.mailbox_id.as_deref(),
        )
        .await?;
        Some(json!({ "mailboxIds": { target_id: true } }))
    } else {
        Some(build_static_keyword_patch(action, req.category.as_deref())?)
    };

    let mut updated = 0usize;
    for chunk in ids.chunks(100) {
        let mut update_map = Map::new();
        for eid in chunk {
            let patch = if let Some(p) = &uniform_patch {
                p.clone()
            } else if let Some(target_id) = &copy_target_id {
                let existing = previous_mailboxes.get(eid).map(Vec::as_slice).unwrap_or(&[]);
                build_copy_mailbox_patch(existing, target_id)
            } else {
                let mbs = req
                    .restore_map
                    .as_ref()
                    .and_then(|m| m.get(eid))
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| {
                        JmapError::err(
                            StatusCode::BAD_REQUEST,
                            "restore_map missing original mailboxIds for undo",
                        )
                    })?;
                let mut mb_obj = Map::new();
                for mb in mbs {
                    mb_obj.insert(mb.clone(), Value::Bool(true));
                }
                json!({ "mailboxIds": Value::Object(mb_obj) })
            };
            update_map.insert(eid.clone(), patch);
        }
        let resp = call_jmap(
            http,
            upstream_base,
            &session.api_path,
            username,
            password,
            json!([[
                "Email/set",
                {
                    "accountId": session.mail_account_id,
                    "update": Value::Object(update_map)
                },
                "a0"
            ]]),
        )
        .await?;
        let (method, body) = find_response(&resp, "a0")?;
        if method == "error" {
            return Err(JmapError::err(
                StatusCode::BAD_GATEWAY,
                format!("JMAP Email/set action failed: {body}"),
            ));
        }
        let not_updated = body.get("notUpdated").and_then(Value::as_object).map_or(0, Map::len);
        if not_updated == chunk.len() {
            return Err(JmapError::err(
                StatusCode::BAD_GATEWAY,
                format!("JMAP Email/set rejected updates: {body}"),
            ));
        }
        updated += chunk.len().saturating_sub(not_updated);
    }

    Ok(BulkActionResult {
        affected: updated,
        previous_mailboxes,
    })
}

pub async fn apply_message_action(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    email_id: &str,
    action: &str,
    target_mailbox_id: Option<&str>,
) -> Result<(), JmapError> {
    bulk_message_action(
        http,
        upstream_base,
        session,
        username,
        password,
        BulkActionRequest {
            ids: vec![email_id.to_string()],
            action: action.to_string(),
            mailbox_id: target_mailbox_id.map(str::to_string),
            category: None,
            restore_map: None,
        },
    )
    .await
    .map(|_| ())
}

pub async fn mark_mailbox_read(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    mailbox_id: &str,
) -> Result<usize, JmapError> {
    let mut total_marked = 0usize;
    for _ in 0..5 {
        let q_resp = call_jmap(
            http,
            upstream_base,
            &session.api_path,
            username,
            password,
            json!([[
                "Email/query",
                {
                    "accountId": session.mail_account_id,
                    "filter": { "inMailbox": mailbox_id, "notKeyword": "$seen" },
                    "limit": 200
                },
                "q0"
            ]]),
        )
        .await?;
        let (method, body) = find_response(&q_resp, "q0")?;
        if method == "error" {
            return Err(JmapError::err(
                StatusCode::BAD_GATEWAY,
                format!("JMAP Email/query failed: {body}"),
            ));
        }
        let ids = parse_string_array(body.get("ids"));
        if ids.is_empty() {
            break;
        }
        let res = bulk_message_action(
            http,
            upstream_base,
            session,
            username,
            password,
            BulkActionRequest {
                ids,
                action: "read".to_string(),
                mailbox_id: None,
                category: None,
                restore_map: None,
            },
        )
        .await?;
        total_marked += res.affected;
        if res.affected < 200 {
            break;
        }
    }
    Ok(total_marked)
}

pub async fn empty_mailbox(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    mailbox_id: &str,
) -> Result<usize, JmapError> {
    let mailboxes = get_mailboxes(http, upstream_base, session, username, password).await?;
    let target = mailboxes
        .iter()
        .find(|m| m.id == mailbox_id)
        .ok_or_else(|| JmapError::err(StatusCode::NOT_FOUND, "Folder tidak ditemukan"))?;
    if !matches!(target.role.as_deref(), Some("trash" | "junk")) {
        return Err(JmapError::err(
            StatusCode::BAD_REQUEST,
            "Hanya folder Sampah atau Spam yang dapat dikosongkan sekaligus",
        ));
    }

    let mut total_deleted = 0usize;
    for _ in 0..10 {
        let q_resp = call_jmap(
            http,
            upstream_base,
            &session.api_path,
            username,
            password,
            json!([[
                "Email/query",
                {
                    "accountId": session.mail_account_id,
                    "filter": { "inMailbox": mailbox_id },
                    "limit": 100
                },
                "q0"
            ]]),
        )
        .await?;
        let (_, q_body) = find_response(&q_resp, "q0")?;
        let ids = parse_string_array(q_body.get("ids"));
        if ids.is_empty() {
            break;
        }
        let res = bulk_message_action(
            http,
            upstream_base,
            session,
            username,
            password,
            BulkActionRequest {
                ids: ids.clone(),
                action: "delete".to_string(),
                mailbox_id: None,
                category: None,
                restore_map: None,
            },
        )
        .await?;
        total_deleted += res.affected;
        if ids.len() < 100 {
            break;
        }
    }
    Ok(total_deleted)
}

pub async fn upload_blob(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    name: &str,
    mime_type: &str,
    bytes: Vec<u8>,
) -> Result<UploadedBlob, JmapError> {
    if bytes.is_empty() {
        return Err(JmapError::err(StatusCode::BAD_REQUEST, "Lampiran kosong"));
    }
    let upload_path = session
        .upload_path
        .replace("{accountId}", &percent_encode(&session.mail_account_id));
    let url = format!("{upstream_base}{upload_path}");
    let res = http
        .post(&url)
        .basic_auth(username, Some(password))
        .header("content-type", mime_type)
        .body(bytes)
        .send()
        .await
        .map_err(|e| JmapError::err(StatusCode::BAD_GATEWAY, format!("Upload lampiran gagal: {e}")))?;

    if !res.status().is_success() {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("Upload lampiran ditolak ({})", res.status()),
        ));
    }
    let raw = res
        .bytes()
        .await
        .map_err(|e| JmapError::err(StatusCode::BAD_GATEWAY, format!("Respons upload tidak valid: {e}")))?;
    let val: Value = serde_json::from_slice(&raw)
        .map_err(|e| JmapError::err(StatusCode::BAD_GATEWAY, format!("Respons upload tidak valid: {e}")))?;
    let blob_id = val
        .get("blobId")
        .and_then(Value::as_str)
        .ok_or_else(|| JmapError::err(StatusCode::BAD_GATEWAY, "JMAP upload tidak mengembalikan blobId"))?
        .to_string();
    let size = val.get("size").and_then(Value::as_u64).unwrap_or(0);
    let actual_type = val.get("type").and_then(Value::as_str).unwrap_or(mime_type).to_string();
    Ok(UploadedBlob {
        blob_id,
        mime_type: actual_type,
        size,
        name: name.to_string(),
    })
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AttachmentUploadRef {
    pub blob_id: String,
    pub name: String,
    #[serde(default = "default_octet_mime")]
    pub mime_type: String,
}

fn default_octet_mime() -> String {
    "application/octet-stream".to_string()
}

#[derive(Clone, Debug, Deserialize)]
pub struct SendRequest {
    #[serde(default)]
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    #[serde(default)]
    pub bcc: Vec<String>,
    #[serde(default)]
    pub reply_to: Vec<String>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub text_body: String,
    #[serde(default)]
    pub html_body: Option<String>,
    #[serde(default)]
    pub in_reply_to: Option<Vec<String>>,
    #[serde(default)]
    pub references: Option<Vec<String>>,
    #[serde(default)]
    pub attachments: Vec<AttachmentUploadRef>,
    #[serde(default)]
    pub draft_id: Option<String>,
}

fn clean_address_values(list: &[String]) -> Vec<Value> {
    list.iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.contains('@'))
        .map(|email| json!({ "email": email }))
        .collect()
}

pub fn build_jmap_email_object(mailbox_id: &str, from_email: &str, from_name: &str, req: &SendRequest) -> Value {
    let mut email_obj = Map::new();
    let mut initial_mbs = Map::new();
    initial_mbs.insert(mailbox_id.to_string(), Value::Bool(true));
    email_obj.insert("mailboxIds".to_string(), Value::Object(initial_mbs));
    email_obj.insert("keywords".to_string(), json!({ "$seen": true, "$draft": true }));

    let sender_name = (!from_name.trim().is_empty()).then_some(from_name.trim());
    email_obj.insert(
        "from".to_string(),
        json!([{ "name": sender_name, "email": from_email }]),
    );

    let to_addrs = clean_address_values(&req.to);
    if !to_addrs.is_empty() {
        email_obj.insert("to".to_string(), Value::Array(to_addrs));
    }
    let cc_addrs = clean_address_values(&req.cc);
    if !cc_addrs.is_empty() {
        email_obj.insert("cc".to_string(), Value::Array(cc_addrs));
    }
    let bcc_addrs = clean_address_values(&req.bcc);
    if !bcc_addrs.is_empty() {
        email_obj.insert("bcc".to_string(), Value::Array(bcc_addrs));
    }
    let reply_to_addrs = clean_address_values(&req.reply_to);
    if !reply_to_addrs.is_empty() {
        email_obj.insert("replyTo".to_string(), Value::Array(reply_to_addrs));
    }

    email_obj.insert("subject".to_string(), Value::String(req.subject.clone()));
    if let Some(reply_ids) = req.in_reply_to.as_ref().filter(|v| !v.is_empty()) {
        email_obj.insert("inReplyTo".to_string(), json!(reply_ids));
    }
    if let Some(ref_ids) = req.references.as_ref().filter(|v| !v.is_empty()) {
        email_obj.insert("references".to_string(), json!(ref_ids));
    }

    let mut body_values = Map::new();
    body_values.insert(
        "text".to_string(),
        json!({ "value": req.text_body, "charset": "utf-8" }),
    );
    email_obj.insert(
        "textBody".to_string(),
        json!([{ "partId": "text", "type": "text/plain" }]),
    );

    if let Some(html) = req.html_body.as_ref().filter(|h| !h.trim().is_empty()) {
        body_values.insert("html".to_string(), json!({ "value": html, "charset": "utf-8" }));
        email_obj.insert(
            "htmlBody".to_string(),
            json!([{ "partId": "html", "type": "text/html" }]),
        );
    }
    email_obj.insert("bodyValues".to_string(), Value::Object(body_values));

    if !req.attachments.is_empty() {
        let atts: Vec<Value> = req
            .attachments
            .iter()
            .filter(|a| !a.blob_id.trim().is_empty())
            .map(|a| {
                json!({
                    "blobId": a.blob_id,
                    "type": if a.mime_type.trim().is_empty() { "application/octet-stream" } else { a.mime_type.as_str() },
                    "name": if a.name.trim().is_empty() { "attachment" } else { a.name.as_str() },
                    "disposition": "attachment"
                })
            })
            .collect();
        if !atts.is_empty() {
            email_obj.insert("attachments".to_string(), Value::Array(atts));
        }
    }

    Value::Object(email_obj)
}

async fn resolve_draft_and_sent_mailboxes(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
) -> Result<(String, Option<String>, Option<String>), JmapError> {
    let meta = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([
            [
                "Mailbox/get",
                { "accountId": session.mail_account_id, "properties": ["id", "role"] },
                "mb0"
            ],
            [
                "Identity/get",
                { "accountId": session.submission_account_id },
                "id0"
            ]
        ]),
    )
    .await?;

    let (_, mb_body) = find_response(&meta, "mb0")?;
    let mailboxes = mb_body.get("list").and_then(Value::as_array);
    let find_mb = |role: &str| -> Option<String> {
        mailboxes?.iter().find_map(|m| {
            (m.get("role").and_then(Value::as_str) == Some(role))
                .then(|| m.get("id").and_then(Value::as_str).map(str::to_string))
                .flatten()
        })
    };
    let drafts_id = find_mb("drafts")
        .or_else(|| find_mb("sent"))
        .or_else(|| find_mb("inbox"))
        .ok_or_else(|| JmapError::err(StatusCode::BAD_GATEWAY, "No writable mailbox found"))?;
    let sent_id = find_mb("sent");
    let (_, id_body) = find_response(&meta, "id0")?;
    let identity_id = id_body
        .get("list")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|i| i.get("id").and_then(Value::as_str))
        .map(str::to_string);

    Ok((drafts_id, sent_id, identity_id))
}

pub async fn save_draft(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    from_email: &str,
    from_name: &str,
    username: &str,
    password: &str,
    req: SendRequest,
) -> Result<String, JmapError> {
    let (drafts_id, _, _) = resolve_draft_and_sent_mailboxes(http, upstream_base, session, username, password).await?;
    let email_obj = build_jmap_email_object(&drafts_id, from_email, from_name, &req);

    let mut set_args = json!({
        "accountId": session.mail_account_id,
        "create": { "draft1": email_obj }
    });
    if let Some(old_id) = req.draft_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        set_args["destroy"] = json!([old_id]);
    }

    let resp = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([["Email/set", set_args, "c0"]]),
    )
    .await?;
    let (c_method, c_body) = find_response(&resp, "c0")?;
    if c_method == "error" || c_body.get("notCreated").and_then(|n| n.get("draft1")).is_some() {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("Gagal menyimpan draf: {c_body}"),
        ));
    }
    Ok(c_body
        .get("created")
        .and_then(|c| c.get("draft1"))
        .and_then(|d| d.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("draft")
        .to_string())
}

pub async fn send_email(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    from_email: &str,
    from_name: &str,
    username: &str,
    password: &str,
    req: SendRequest,
) -> Result<String, JmapError> {
    if clean_address_values(&req.to).is_empty()
        && clean_address_values(&req.cc).is_empty()
        && clean_address_values(&req.bcc).is_empty()
    {
        return Err(JmapError::err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Minimal satu alamat penerima yang valid wajib diisi",
        ));
    }

    let meta = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([
            [
                "Mailbox/get",
                { "accountId": session.mail_account_id, "properties": ["id", "role"] },
                "mb0"
            ],
            [
                "Identity/get",
                { "accountId": session.submission_account_id },
                "id0"
            ]
        ]),
    )
    .await?;

    let (_, mb_body) = find_response(&meta, "mb0")?;
    let mailboxes = mb_body.get("list").and_then(Value::as_array);
    let find_mb = |role: &str| -> Option<String> {
        mailboxes?.iter().find_map(|m| {
            (m.get("role").and_then(Value::as_str) == Some(role))
                .then(|| m.get("id").and_then(Value::as_str).map(str::to_string))
                .flatten()
        })
    };
    let drafts_id = find_mb("drafts")
        .or_else(|| find_mb("sent"))
        .or_else(|| find_mb("inbox"))
        .ok_or_else(|| JmapError::err(StatusCode::BAD_GATEWAY, "No writable mailbox found for submission"))?;
    let sent_id = find_mb("sent");

    let (_, id_body) = find_response(&meta, "id0")?;
    let identities = id_body.get("list").and_then(Value::as_array);
    let matched_identity = identities.and_then(|arr| {
        arr.iter()
            .find(|i| {
                i.get("email")
                    .and_then(Value::as_str)
                    .is_some_and(|e| e.eq_ignore_ascii_case(from_email))
            })
            .or_else(|| arr.first())
    });
    let identity_id = matched_identity
        .and_then(|i| i.get("id").and_then(Value::as_str))
        .ok_or_else(|| JmapError::err(StatusCode::UNPROCESSABLE_ENTITY, "No sending JMAP identity available"))?
        .to_string();

    let email_obj = build_jmap_email_object(&drafts_id, from_email, from_name, &req);

    let mut on_success_patch = Map::new();
    on_success_patch.insert("keywords/$draft".to_string(), Value::Null);
    if let Some(sid) = sent_id
        && sid != drafts_id
    {
        on_success_patch.insert(format!("mailboxIds/{drafts_id}"), Value::Null);
        on_success_patch.insert(format!("mailboxIds/{sid}"), Value::Bool(true));
    }

    let mut email_set = json!({
        "accountId": session.mail_account_id,
        "create": { "draft1": email_obj }
    });
    if let Some(old_draft) = req.draft_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        email_set["destroy"] = json!([old_draft]);
    }

    let send_resp = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([
            ["Email/set", email_set, "c0"],
            [
                "EmailSubmission/set",
                {
                    "accountId": session.submission_account_id,
                    "create": {
                        "sub1": {
                            "identityId": identity_id,
                            "emailId": "#draft1"
                        }
                    },
                    "onSuccessUpdateEmail": {
                        "#sub1": Value::Object(on_success_patch)
                    }
                },
                "s0"
            ]
        ]),
    )
    .await?;

    let (c_method, c_body) = find_response(&send_resp, "c0")?;
    if c_method == "error" || c_body.get("notCreated").and_then(|n| n.get("draft1")).is_some() {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP draft create failed: {c_body}"),
        ));
    }
    let (s_method, s_body) = find_response(&send_resp, "s0")?;
    if s_method == "error" || s_body.get("notCreated").and_then(|n| n.get("sub1")).is_some() {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP email submission failed: {s_body}"),
        ));
    }

    Ok(c_body
        .get("created")
        .and_then(|c| c.get("draft1"))
        .and_then(|d| d.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("sent")
        .to_string())
}

pub async fn download_blob(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    blob_id: &str,
    name: &str,
    mime_type: &str,
) -> Result<(Vec<u8>, String), JmapError> {
    if blob_id.is_empty() || blob_id.contains('/') || blob_id.contains('\\') || blob_id.contains("..") {
        return Err(JmapError::err(StatusCode::BAD_REQUEST, "Invalid blob_id"));
    }
    let path = session
        .download_path
        .replace("{accountId}", &percent_encode(&session.mail_account_id))
        .replace("{blobId}", &percent_encode(blob_id))
        .replace("{name}", &percent_encode(name))
        .replace("{type}", &percent_encode(mime_type));
    let url = format!("{upstream_base}{path}");
    let res = http
        .get(&url)
        .basic_auth(username, Some(password))
        .send()
        .await
        .map_err(|e| JmapError::err(StatusCode::BAD_GATEWAY, format!("Attachment download failed: {e}")))?;
    if !res.status().is_success() {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("Attachment download returned {}", res.status()),
        ));
    }
    let ct = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or(mime_type)
        .to_string();
    let bytes = res
        .bytes()
        .await
        .map_err(|e| JmapError::err(StatusCode::BAD_GATEWAY, format!("Attachment read failed: {e}")))?;
    Ok((bytes.to_vec(), ct))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_unicode_preheader_padding_and_encodes_download_parts() {
        let noisy = "Hello\u{2007}\u{034f}\u{00ad}  World\u{feff}!";
        assert_eq!(clean_preview(noisy), "Hello World !");
        assert_eq!(percent_encode("report 2026+final.pdf"), "report%202026%2Bfinal.pdf");
        assert!(mailbox_sort_rank(Some("inbox")) < mailbox_sort_rank(Some("sent")));
        assert!(mailbox_sort_rank(Some("trash")) < mailbox_sort_rank(None));
    }

    #[test]
    fn builds_rich_email_object_and_validates_bulk_ids() {
        let req = SendRequest {
            to: vec!["alice@circleit.dev".into()],
            cc: vec![],
            bcc: vec!["audit@circleit.dev".into()],
            reply_to: vec!["support@circleit.dev".into()],
            subject: "Invoice".into(),
            text_body: "Plain body".into(),
            html_body: Some("<p>Rich body</p>".into()),
            in_reply_to: Some(vec!["<id1@circleit.dev>".into()]),
            references: None,
            attachments: vec![AttachmentUploadRef {
                blob_id: "b1".into(),
                name: "inv.pdf".into(),
                mime_type: "application/pdf".into(),
            }],
            draft_id: None,
        };
        let built = build_jmap_email_object("drafts", "billing@circleit.dev", "Billing", &req);
        assert_eq!(built["bcc"][0]["email"], "audit@circleit.dev");
        assert_eq!(built["replyTo"][0]["email"], "support@circleit.dev");
        assert_eq!(built["htmlBody"][0]["partId"], "html");
        assert_eq!(built["attachments"][0]["blobId"], "b1");

        let deduped = dedup_clean_ids(&["a".into(), "a".into(), " b ".into()], 250).unwrap();
        assert_eq!(deduped, vec!["a", "b"]);
        assert!(dedup_clean_ids(&[], 250).is_err());

        let pin_patch = build_static_keyword_patch("pin", None).unwrap();
        assert_eq!(pin_patch["keywords/$pinned"], true);
        let cat_patch = build_static_keyword_patch("categorize", Some("Keuangan")).unwrap();
        assert_eq!(cat_patch["keywords/$cat:keuangan"], true);
    }

    #[test]
    fn extracts_inline_cids_and_rewrites_html_and_sort_clauses() {
        let detail_json = json!({
            "id": "m1",
            "threadId": "t1",
            "subject": "Logo",
            "bodyStructure": {
                "type": "multipart/related",
                "subParts": [
                    { "type": "text/html", "partId": "p1" },
                    { "type": "image/png", "blobId": "blob+1", "cid": "<logo@circleit.dev>", "name": "logo.png" }
                ]
            }
        });
        let detail = parse_message_detail(&detail_json);
        assert_eq!(detail.inline_cids.len(), 1);
        assert_eq!(detail.inline_cids[0].cid, "logo@circleit.dev");

        let rewritten = rewrite_cid_urls(r#"<img src="CID:logo@circleit.dev" alt="x">"#, 7, &detail.inline_cids);
        assert_eq!(
            rewritten,
            r#"<img src="/api/v1/mercury/accounts/7/blobs/blob%2B1?inline=1&name=logo.png&type=image%2Fpng" alt="x">"#
        );

        assert_eq!(jmap_sort_clause(Some("size_asc"))[0]["isAscending"], true);
        assert_eq!(jmap_sort_clause(Some("subject_desc"))[0]["isAscending"], false);
        assert_eq!(jmap_sort_clause(Some("from_desc"))[0]["isAscending"], false);
    }

    #[test]
    fn normalizes_html5_bang_closed_comments_and_builds_copy_patch() {
        let raw = "<div>A<!-- hidden --!><p>Visible</p>--!>B<!-- ok -->C</div>";
        let norm = normalize_html_comments(raw);
        assert_eq!(norm, "<div>A<!-- hidden --><p>Visible</p>--!>B<!-- ok -->C</div>");

        let detail = parse_message_detail(&json!({
            "id": "m2",
            "threadId": "t2",
            "htmlBody": [{ "partId": "p1" }],
            "bodyValues": { "p1": { "value": "<!-- note --!><p>Hi</p>" } }
        }));
        assert_eq!(detail.html_body.as_deref(), Some("<!-- note --><p>Hi</p>"));

        let copy_patch = build_copy_mailbox_patch(&["inbox/1".into()], "archive/2");
        assert_eq!(copy_patch["mailboxIds"]["inbox/1"], true);
        assert_eq!(copy_patch["mailboxIds"]["archive/2"], true);
    }
}
