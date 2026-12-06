use chrono::Utc;
use hmac::{Hmac, Mac};
use reqwest::Client;
use serde_json::{Value, json};
use sha2::Sha256;
use sqlx::PgPool;
use std::time::Duration;
use url::Url;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

#[derive(sqlx::FromRow)]
struct WebhookRow {
    id: Uuid,
    url: String,
    secret: String,
    events: Vec<String>,
}

pub fn sign_payload(secret: &str, body: &[u8]) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts arbitrary key length");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

pub fn spawn_dispatch(db: PgPool, http: Client, event: &'static str, payload: Value) {
    tokio::spawn(async move {
        let rows: Vec<WebhookRow> = match sqlx::query_as(
            "SELECT id, url, secret, events
             FROM klyro_webhooks
             WHERE enabled = TRUE AND $1 = ANY(events)",
        )
        .bind(event)
        .fetch_all(&db)
        .await
        {
            Ok(r) => r,
            Err(err) => {
                tracing::debug!(error = %err, event, "klyro webhook lookup failed");
                return;
            }
        };

        for hook in rows {
            if !hook.events.iter().any(|e| e == event) {
                continue;
            }
            let _ = deliver_one(&db, &http, hook.id, &hook.url, &hook.secret, event, &payload).await;
        }
    });
}

pub async fn deliver_one(
    db: &PgPool,
    http: &Client,
    webhook_id: Uuid,
    url: &str,
    secret: &str,
    event: &str,
    payload: &Value,
) -> (Option<i32>, Option<String>) {
    if let Err(reason) = verify_webhook_target(url).await {
        let _ = sqlx::query(
            "UPDATE klyro_webhooks
             SET last_status = NULL, last_error = $2, last_triggered_at = now()
             WHERE id = $1",
        )
        .bind(webhook_id)
        .bind(&reason)
        .execute(db)
        .await;
        return (None, Some(reason));
    }

    let envelope = json!({
        "id": Uuid::new_v4(),
        "event": event,
        "created_at": Utc::now().to_rfc3339(),
        "data": payload,
    });
    let body = serde_json::to_vec(&envelope).unwrap_or_default();
    let sig = sign_payload(secret, &body);

    let res = tokio::time::timeout(
        Duration::from_secs(5),
        http.post(url)
            .header("content-type", "application/json")
            .header("user-agent", "Klyro-Webhook/1.0")
            .header("x-klyro-event", event)
            .header("x-klyro-signature", sig)
            .body(body)
            .send(),
    )
    .await;

    let (status_code, err_msg) = match res {
        Ok(Ok(resp)) => {
            let code = i32::from(resp.status().as_u16());
            let err = if resp.status().is_success() {
                None
            } else {
                Some(format!("HTTP {}", resp.status()))
            };
            (Some(code), err)
        }
        Ok(Err(e)) => (None, Some(e.to_string())),
        Err(_) => (None, Some("request timed out (5s)".to_string())),
    };

    let _ = sqlx::query(
        "UPDATE klyro_webhooks
         SET last_status = $2, last_error = $3, last_triggered_at = now()
         WHERE id = $1",
    )
    .bind(webhook_id)
    .bind(status_code)
    .bind(err_msg.as_deref())
    .execute(db)
    .await;

    (status_code, err_msg)
}

pub async fn verify_webhook_target(raw_url: &str) -> Result<(), String> {
    let parsed = Url::parse(raw_url.trim()).map_err(|_| "Invalid webhook URL".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Webhook URL must use http or https".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "Webhook URL is missing host".to_string())?;
    let port = parsed.port_or_known_default().unwrap_or(443);

    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        if crate::core::is_blocked_ip(ip) {
            return Err("Webhook target IP is private or restricted".to_string());
        }
        return Ok(());
    }

    let addrs = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| "Unable to resolve webhook host".to_string())?;
    let mut count = 0usize;
    for addr in addrs {
        count += 1;
        if crate::core::is_blocked_ip(addr.ip()) {
            return Err("Webhook host resolves to a private or restricted IP".to_string());
        }
    }
    if count == 0 {
        return Err("Webhook host resolved to zero addresses".to_string());
    }
    Ok(())
}
