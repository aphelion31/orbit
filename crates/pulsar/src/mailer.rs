use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::header::ContentType,
    transport::smtp::{
        authentication::Credentials,
        client::{Tls, TlsParameters},
    },
};
use serde_json::Value;
use sqlx::PgPool;

#[derive(Clone, Debug)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub implicit_tls: bool,
    pub starttls: bool,
    pub tls_verify: bool,
    pub sender_email: String,
    pub sender_name: String,
}

fn parse_scalar(v: &Value) -> Option<String> {
    let val = if let Some(o) = v.as_object() {
        o.get("value").cloned()
    } else if let Some(s) = v.as_str() {
        s.lines()
            .find_map(|l| l.strip_prefix("value: "))
            .map(|l| Value::String(l.trim().trim_matches('\'').trim_matches('"').to_string()))
    } else {
        None
    }?;
    match val {
        Value::Null => None,
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) if s.trim().is_empty() => None,
        Value::String(s) => Some(s.trim().to_string()),
        other => Some(other.to_string()),
    }
}

fn env_opt(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn parse_bool(raw: Option<&str>, default: bool) -> bool {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("true" | "1" | "yes" | "on") => true,
        Some("false" | "0" | "no" | "off") => false,
        _ => default,
    }
}

pub async fn load_smtp_config(db: &PgPool) -> Option<SmtpConfig> {
    let keys = [
        "SMTP_ADDRESS",
        "SMTP_PORT",
        "SMTP_USERNAME",
        "SMTP_PASSWORD",
        "SMTP_TLS",
        "SMTP_SSL",
        "SMTP_ENABLE_STARTTLS_AUTO",
        "SMTP_TLS_VERIFY",
        "MAILER_SENDER_EMAIL",
        "MAILER_SENDER_NAME",
    ];
    let rows: Vec<(String, Value)> = sqlx::query_as(
        "SELECT name, serialized_value FROM installation_configs WHERE name = ANY($1)",
    )
    .bind(&keys[..])
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let mut map = std::collections::HashMap::new();
    for (k, v) in rows {
        if let Some(s) = parse_scalar(&v) {
            map.insert(k, s);
        }
    }

    let get = |k: &str| -> Option<String> { map.get(k).cloned().or_else(|| env_opt(k)) };
    let host = get("SMTP_ADDRESS")?;
    let port = get("SMTP_PORT")
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(587);
    let username = get("SMTP_USERNAME").unwrap_or_default();
    let password = get("SMTP_PASSWORD")
        .map(|s| crate::ar_encryption::decrypt(&s))
        .unwrap_or_default();
    let implicit_tls =
        parse_bool(get("SMTP_TLS").as_deref(), false) || parse_bool(get("SMTP_SSL").as_deref(), false) || port == 465;
    let starttls = !implicit_tls && parse_bool(get("SMTP_ENABLE_STARTTLS_AUTO").as_deref(), true);
    let tls_verify = parse_bool(get("SMTP_TLS_VERIFY").as_deref(), true);
    let sender_email = get("MAILER_SENDER_EMAIL").unwrap_or_else(|| "noreply@localhost".into());
    let sender_name = get("MAILER_SENDER_NAME").unwrap_or_else(|| "Orbit".into());

    Some(SmtpConfig {
        host,
        port,
        username,
        password,
        implicit_tls,
        starttls,
        tls_verify,
        sender_email,
        sender_name,
    })
}

/// Global SMTP (SMTP_* env) is configured: ApplicationMailer#smtp_config_set_or_development?.
pub fn configured() -> bool {
    std::env::var("SMTP_ADDRESS").is_ok_and(|h| !h.trim().is_empty())
}

pub async fn configured_db(db: &PgPool) -> bool {
    load_smtp_config(db).await.is_some()
}

fn format_from(sender_name: &str, sender_email: &str) -> String {
    let clean_name = sender_name.replace(['"', '\r', '\n', '<', '>'], "").trim().to_string();
    if clean_name.is_empty() || sender_email.contains('<') {
        sender_email.to_string()
    } else {
        format!("\"{clean_name}\" <{sender_email}>")
    }
}

fn build_transport(cfg: &SmtpConfig) -> anyhow::Result<AsyncSmtpTransport<Tokio1Executor>> {
    let mut builder = if cfg.implicit_tls {
        let tls_params = if cfg.tls_verify {
            TlsParameters::new(cfg.host.clone())?
        } else {
            TlsParameters::builder(cfg.host.clone())
                .dangerous_accept_invalid_certs(true)
                .dangerous_accept_invalid_hostnames(true)
                .build_rustls()?
        };
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&cfg.host).tls(Tls::Wrapper(tls_params))
    } else if cfg.starttls {
        let tls_params = if cfg.tls_verify {
            TlsParameters::new(cfg.host.clone())?
        } else {
            TlsParameters::builder(cfg.host.clone())
                .dangerous_accept_invalid_certs(true)
                .dangerous_accept_invalid_hostnames(true)
                .build_rustls()?
        };
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&cfg.host).tls(Tls::Required(tls_params))
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&cfg.host)
    };
    builder = builder.port(cfg.port);
    if !cfg.username.is_empty() {
        builder = builder.credentials(Credentials::new(
            cfg.username.clone(),
            cfg.password.clone(),
        ));
    }
    Ok(builder.build())
}

/// Send an HTML email through the global SMTP settings. No-op with a warning when SMTP is unset.
pub async fn send_html(to: &str, subject: &str, html: String) -> anyhow::Result<()> {
    let Some(host) = std::env::var("SMTP_ADDRESS")
        .ok()
        .filter(|h| !h.trim().is_empty())
    else {
        tracing::warn!(to, subject, "SMTP_ADDRESS not set; email not sent");
        return Ok(());
    };
    let sender =
        std::env::var("MAILER_SENDER_EMAIL").unwrap_or_else(|_| "noreply@localhost".into());
    let message = Message::builder()
        .from(sender.parse()?)
        .to(to.parse()?)
        .subject(subject)
        .header(ContentType::TEXT_HTML)
        .body(html)?;
    transport(&host)?.send(message).await?;
    Ok(())
}

pub async fn send_html_db(
    db: &PgPool,
    to: &str,
    subject: &str,
    html: String,
) -> anyhow::Result<bool> {
    let Some(cfg) = load_smtp_config(db).await else {
        return Ok(false);
    };
    let from = format_from(&cfg.sender_name, &cfg.sender_email);
    let message = Message::builder()
        .from(from.parse()?)
        .to(to.parse()?)
        .subject(subject)
        .header(ContentType::TEXT_HTML)
        .body(html)?;
    build_transport(&cfg)?.send(message).await?;
    Ok(true)
}

pub async fn send_otp(
    db: &PgPool,
    to: &str,
    name: &str,
    otp_code: &str,
) -> anyhow::Result<bool> {
    let display = if name.trim().is_empty() { to } else { name.trim() };
    let subject = format!("Orbit Verification Code: {otp_code}");
    let html = format!(
        "<div style=\"font-family:system-ui,-apple-system,sans-serif;max-width:520px;margin:0 auto;padding:24px;border:1px solid #e2e8f0;border-radius:12px;\">\
         <h2 style=\"margin:0 0 12px;color:#0f172a;\">Verify your Orbit email</h2>\
         <p style=\"color:#334155;font-size:14px;line-height:1.6;\">Hi {display},</p>\
         <p style=\"color:#334155;font-size:14px;line-height:1.6;\">Use the 6-digit verification code below to confirm your email address. This code expires in <strong>15 minutes</strong>.</p>\
         <div style=\"margin:20px 0;padding:16px;background:#f0fdf4;border:1px solid #bbf7d0;border-radius:10px;text-align:center;font-size:28px;font-weight:700;letter-spacing:8px;color:#15803d;font-family:monospace;\">{otp_code}</div>\
         <p style=\"color:#64748b;font-size:12px;\">If you did not request this code, you can safely ignore this email.</p>\
         </div>"
    );
    if send_html_db(db, to, &subject, html).await? {
        return Ok(true);
    }
    if std::env::var("PULSAR_LOG_MAIL").as_deref() == Ok("1") {
        tracing::info!(to, subject, otp = otp_code, "otp email");
    } else {
        tracing::warn!(to, "SMTP not configured; OTP email not sent");
    }
    Ok(false)
}

pub async fn send_approval_notice(db: &PgPool, to: &str, name: &str, login_url: &str) {
    let display = if name.trim().is_empty() { to } else { name.trim() };
    let subject = "Your Orbit account has been approved";
    let html = format!(
        "<div style=\"font-family:system-ui,-apple-system,sans-serif;max-width:520px;margin:0 auto;padding:24px;border:1px solid #e2e8f0;border-radius:12px;\">\
         <h2 style=\"margin:0 0 12px;color:#0f172a;\">Account Approved</h2>\
         <p style=\"color:#334155;font-size:14px;line-height:1.6;\">Hi {display},</p>\
         <p style=\"color:#334155;font-size:14px;line-height:1.6;\">A SuperAdmin has approved your Orbit account. You can now sign in to Pulsar CS Desk &amp; Saturn Backlog:</p>\
         <p style=\"margin:20px 0;\"><a href=\"{login_url}\" style=\"display:inline-block;padding:10px 18px;background:#2E9B78;color:#ffffff;text-decoration:none;border-radius:8px;font-weight:600;\">Sign in to Orbit</a></p>\
         </div>"
    );
    if let Err(e) = send_html_db(db, to, subject, html).await {
        tracing::warn!(to, error = %e, "approval notification email failed");
    }
}

pub async fn send_test_otp(db: &PgPool, to: &str) -> anyhow::Result<()> {
    let Some(cfg) = load_smtp_config(db).await else {
        anyhow::bail!("SMTP_ADDRESS is not configured yet");
    };
    let from = format_from(&cfg.sender_name, &cfg.sender_email);
    let html = "<div style=\"font-family:system-ui,-apple-system,sans-serif;max-width:520px;margin:0 auto;padding:24px;border:1px solid #e2e8f0;border-radius:12px;\">\
         <h2 style=\"margin:0 0 12px;color:#0f172a;\">Orbit Email OTP Test</h2>\
         <p style=\"color:#334155;font-size:14px;line-height:1.6;\">Your Orbit Email OTP SMTP sender is working properly.</p>\
         <div style=\"margin:16px 0;padding:14px;background:#f0fdf4;border:1px solid #bbf7d0;border-radius:10px;text-align:center;font-size:24px;font-weight:700;letter-spacing:6px;color:#15803d;font-family:monospace;\">123456</div>\
         </div>".to_string();
    let message = Message::builder()
        .from(from.parse()?)
        .to(to.parse()?)
        .subject("Orbit Email OTP SMTP Test")
        .header(ContentType::TEXT_HTML)
        .body(html)?;
    build_transport(&cfg)?.send(message).await?;
    Ok(())
}

fn transport(host: &str) -> anyhow::Result<AsyncSmtpTransport<Tokio1Executor>> {
    // config/initializers/mailer.rb: SMTP_SSL/SMTP_TLS = implicit TLS; SMTP_ENABLE_STARTTLS_AUTO=false = plain
    // connection (internal relays). Otherwise STARTTLS, which lettre requires rather than attempts.
    let implicit = ["SMTP_TLS", "SMTP_SSL"]
        .iter()
        .any(|k| std::env::var(k).is_ok_and(|v| v.eq_ignore_ascii_case("true")));
    let starttls =
        !std::env::var("SMTP_ENABLE_STARTTLS_AUTO").is_ok_and(|v| v.eq_ignore_ascii_case("false"));
    let mut builder = if implicit {
        AsyncSmtpTransport::<Tokio1Executor>::relay(host)?
    } else if starttls {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)?
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
    };
    builder = builder.port(
        std::env::var("SMTP_PORT")
            .unwrap_or_else(|_| "587".into())
            .parse::<u16>()?,
    );
    if let Some(username) = std::env::var("SMTP_USERNAME")
        .ok()
        .filter(|u| !u.is_empty())
    {
        builder = builder.credentials(Credentials::new(
            username,
            std::env::var("SMTP_PASSWORD").unwrap_or_default(),
        ));
    }
    Ok(builder.build())
}

pub async fn reset(email: &str, link: &str) -> anyhow::Result<()> {
    let subject = "Reset password instructions";
    let body = format!(
        "Hello {email}!\n\nSomeone has requested a link to change your password. You can do this through the link below.\n\n{link}\n\nIf you didn't request this, please ignore this email.\nYour password won't change until you access the link above and create a new one."
    );
    send_plain(email, subject, body, "password reset").await
}

pub async fn invite(email: &str, link: &str) -> anyhow::Result<()> {
    let subject = "Invitation instructions";
    let body = format!(
        "Hello {email}!\n\nYou have been invited to Pulsar. You can set your password and activate your access through the link below.\n\n{link}"
    );
    send_plain(email, subject, body, "agent invite").await
}

async fn send_plain(email: &str, subject: &str, body: String, kind: &str) -> anyhow::Result<()> {
    let Some(host) = std::env::var("SMTP_ADDRESS")
        .ok()
        .filter(|h| !h.trim().is_empty())
    else {
        // Body can carry a live reset token: only log it when explicitly asked (local dev/tests).
        if std::env::var("PULSAR_LOG_MAIL").as_deref() == Ok("1") {
            tracing::info!(to = email, subject, body, "{kind} email");
        } else {
            tracing::warn!(to = email, "SMTP_ADDRESS not set; {kind} email not sent");
        }
        return Ok(());
    };
    let sender =
        std::env::var("MAILER_SENDER_EMAIL").unwrap_or_else(|_| "noreply@localhost".into());
    let message = Message::builder()
        .from(sender.parse()?)
        .to(email.parse()?)
        .subject(subject)
        .body(body)?;
    transport(&host)?.send(message).await?;
    Ok(())
}
