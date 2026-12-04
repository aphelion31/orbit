use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct JmapSession {
    pub mail_account_id: String,
    pub submission_account_id: String,
    pub api_path: String,
    pub download_path: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct MailboxItem {
    pub id: String,
    pub name: String,
    pub role: Option<String>,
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

#[derive(Clone, Debug, Serialize)]
pub struct MessageDetail {
    pub id: String,
    pub thread_id: String,
    pub subject: String,
    pub from: Vec<AddressItem>,
    pub to: Vec<AddressItem>,
    pub cc: Vec<AddressItem>,
    pub reply_to: Vec<AddressItem>,
    pub received_at: String,
    pub message_id: Vec<String>,
    pub unread: bool,
    pub flagged: bool,
    pub mailbox_ids: Vec<String>,
    pub html_body: Option<String>,
    pub text_body: Option<String>,
    pub attachments: Vec<AttachmentItem>,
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

pub fn clean_preview(raw: &str) -> String {
    let cleaned: String = raw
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

    Ok(JmapSession {
        mail_account_id,
        submission_account_id,
        api_path,
        download_path,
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
                "properties": ["id", "name", "role", "totalEmails", "unreadEmails"]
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

pub async fn list_messages(
    http: &reqwest::Client,
    upstream_base: &str,
    session: &JmapSession,
    username: &str,
    password: &str,
    mailbox_id: Option<&str>,
    query_text: Option<&str>,
    position: u64,
    limit: u64,
) -> Result<(u64, u64, Vec<MessageSummary>), JmapError> {
    let mut filter = serde_json::Map::new();
    if let Some(mb) = mailbox_id.filter(|s| !s.trim().is_empty()) {
        filter.insert("inMailbox".to_string(), Value::String(mb.to_string()));
    }
    if let Some(q) = query_text.map(str::trim).filter(|s| !s.is_empty()) {
        filter.insert("text".to_string(), Value::String(q.to_string()));
    }
    let capped_limit = limit.clamp(1, 100);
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
                    "filter": Value::Object(filter),
                    "sort": [{ "property": "receivedAt", "isAscending": false }],
                    "position": position,
                    "limit": capped_limit,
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
    let ids: Vec<String> = q_body
        .get("ids")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();

    let (g_method, g_body) = find_response(&resp, "g0")?;
    if g_method == "error" {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP Email/get error: {g_body}"),
        ));
    }

    let mut by_id: HashMap<String, MessageSummary> = HashMap::new();
    if let Some(list) = g_body.get("list").and_then(Value::as_array) {
        for item in list {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let keywords = item.get("keywords").and_then(Value::as_object);
            let seen = keywords
                .and_then(|k| k.get("$seen"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let flagged = keywords
                .and_then(|k| k.get("$flagged"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mailbox_ids = item
                .get("mailboxIds")
                .and_then(Value::as_object)
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default();
            let raw_preview = item.get("preview").and_then(Value::as_str).unwrap_or("");
            by_id.insert(
                id.to_string(),
                MessageSummary {
                    id: id.to_string(),
                    thread_id: item.get("threadId").and_then(Value::as_str).unwrap_or("").to_string(),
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
                    unread: !seen,
                    flagged,
                    has_attachment: item.get("hasAttachment").and_then(Value::as_bool).unwrap_or(false),
                    mailbox_ids,
                },
            );
        }
    }

    let ordered = ids.into_iter().filter_map(|id| by_id.remove(&id)).collect();
    Ok((total, position, ordered))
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
                "properties": [
                    "id", "threadId", "mailboxIds", "keywords",
                    "subject", "from", "to", "cc", "replyTo",
                    "receivedAt", "messageId", "textBody", "htmlBody", "bodyValues", "attachments"
                ],
                "fetchTextBodyValues": true,
                "fetchHTMLBodyValues": true,
                "maxBodyValueBytes": 524288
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

    let keywords = item.get("keywords").and_then(Value::as_object);
    let seen = keywords
        .and_then(|k| k.get("$seen"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let flagged = keywords
        .and_then(|k| k.get("$flagged"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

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

    let message_id = item
        .get("messageId")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();

    let mailbox_ids = item
        .get("mailboxIds")
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();

    Ok(MessageDetail {
        id: item.get("id").and_then(Value::as_str).unwrap_or(email_id).to_string(),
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
        reply_to: parse_addresses(item.get("replyTo")),
        received_at: item.get("receivedAt").and_then(Value::as_str).unwrap_or("").to_string(),
        message_id,
        unread: !seen,
        flagged,
        mailbox_ids,
        html_body: extract_parts("htmlBody"),
        text_body: extract_parts("textBody"),
        attachments,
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
    if action == "delete" {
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
                    "destroy": [email_id]
                },
                "a0"
            ]]),
        )
        .await?;
        let (method, body) = find_response(&resp, "a0")?;
        if method == "error" || body.get("notDestroyed").and_then(|n| n.get(email_id)).is_some() {
            return Err(JmapError::err(StatusCode::BAD_GATEWAY, "Failed to delete email"));
        }
        return Ok(());
    }

    let patch = match action {
        "read" => json!({ "keywords/$seen": true }),
        "unread" => json!({ "keywords/$seen": null }),
        "star" => json!({ "keywords/$flagged": true }),
        "unstar" => json!({ "keywords/$flagged": null }),
        "archive" | "trash" => {
            let mailboxes = get_mailboxes(http, upstream_base, session, username, password).await?;
            let role = if action == "archive" { "archive" } else { "trash" };
            let target = mailboxes
                .iter()
                .find(|m| m.role.as_deref() == Some(role))
                .ok_or_else(|| {
                    JmapError::err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        format!("No '{role}' mailbox on server"),
                    )
                })?;
            json!({ "mailboxIds": { target.id.clone(): true } })
        }
        "move" => {
            let mb = target_mailbox_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| JmapError::err(StatusCode::BAD_REQUEST, "mailbox_id is required for move"))?;
            json!({ "mailboxIds": { mb: true } })
        }
        _ => return Err(JmapError::err(StatusCode::BAD_REQUEST, "Unsupported message action")),
    };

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
                "update": { (email_id): patch }
            },
            "a0"
        ]]),
    )
    .await?;
    let (method, body) = find_response(&resp, "a0")?;
    if method == "error" || body.get("notUpdated").and_then(|n| n.get(email_id)).is_some() {
        return Err(JmapError::err(
            StatusCode::BAD_GATEWAY,
            format!("JMAP Email/set action failed: {body}"),
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct SendRequest {
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    pub subject: String,
    pub text_body: String,
    #[serde(default)]
    pub in_reply_to: Option<Vec<String>>,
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
    let clean_addrs = |list: Vec<String>| -> Vec<Value> {
        list.into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.contains('@'))
            .map(|email| json!({ "email": email }))
            .collect()
    };
    let to_addrs = clean_addrs(req.to);
    if to_addrs.is_empty() {
        return Err(JmapError::err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "At least one valid recipient email in 'to' is required",
        ));
    }
    let cc_addrs = clean_addrs(req.cc);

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

    let mut email_obj = serde_json::Map::new();
    let mut initial_mbs = serde_json::Map::new();
    initial_mbs.insert(drafts_id.clone(), Value::Bool(true));
    email_obj.insert("mailboxIds".to_string(), Value::Object(initial_mbs));
    email_obj.insert("keywords".to_string(), json!({ "$seen": true, "$draft": true }));
    let sender_name = (!from_name.trim().is_empty()).then_some(from_name.trim());
    email_obj.insert(
        "from".to_string(),
        json!([{ "name": sender_name, "email": from_email }]),
    );
    email_obj.insert("to".to_string(), Value::Array(to_addrs));
    if !cc_addrs.is_empty() {
        email_obj.insert("cc".to_string(), Value::Array(cc_addrs));
    }
    email_obj.insert("subject".to_string(), Value::String(req.subject));
    if let Some(reply_ids) = req.in_reply_to.filter(|v| !v.is_empty()) {
        email_obj.insert("inReplyTo".to_string(), json!(reply_ids));
    }
    email_obj.insert(
        "bodyValues".to_string(),
        json!({ "body": { "value": req.text_body, "charset": "utf-8" } }),
    );
    email_obj.insert(
        "textBody".to_string(),
        json!([{ "partId": "body", "type": "text/plain" }]),
    );

    let mut on_success_patch = serde_json::Map::new();
    on_success_patch.insert("keywords/$draft".to_string(), Value::Null);
    if let Some(sid) = sent_id
        && sid != drafts_id
    {
        on_success_patch.insert(format!("mailboxIds/{drafts_id}"), Value::Null);
        on_success_patch.insert(format!("mailboxIds/{sid}"), Value::Bool(true));
    }

    let send_resp = call_jmap(
        http,
        upstream_base,
        &session.api_path,
        username,
        password,
        json!([
            [
                "Email/set",
                {
                    "accountId": session.mail_account_id,
                    "create": { "draft1": Value::Object(email_obj) }
                },
                "c0"
            ],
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

    let created_id = c_body
        .get("created")
        .and_then(|c| c.get("draft1"))
        .and_then(|d| d.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("sent")
        .to_string();
    Ok(created_id)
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
}
