use axum::{
    Json,
    extract::Query,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{net::IpAddr, sync::LazyLock, time::Duration};
use url::Url;

const MAX_META_BYTES: usize = 512 * 1024;

static TITLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<title[^>]*>(.*?)</title>").expect("valid title regex")
});
static META_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<meta\s+[^>]*>").expect("valid meta tag regex")
});
static ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"([a-zA-Z0-9:_-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#)
        .expect("valid attr regex")
});

#[derive(Deserialize)]
pub struct MetaQuery {
    pub url: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct PageMeta {
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
    pub favicon: Option<String>,
}

pub async fn get_metatags(Query(q): Query<MetaQuery>) -> Response {
    let Some(normalized) = crate::core::normalize_destination_url(&q.url) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid or unsupported URL" })),
        )
            .into_response();
    };

    match fetch_metatags(&normalized).await {
        Ok(meta) => (StatusCode::OK, Json(meta)).into_response(),
        Err(err) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": err })),
        )
            .into_response(),
    }
}

pub async fn fetch_metatags(raw_url: &str) -> Result<PageMeta, String> {
    let parsed = Url::parse(raw_url).map_err(|_| "Invalid URL".to_string())?;
    verify_safe_remote_host(&parsed).await?;

    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .user_agent("KlyroBot/1.0 (+https://orbit.circleit.dev)")
        .build()
        .map_err(|e| e.to_string())?;

    let mut current_url = parsed;
    let mut final_resp = None;
    for _hop in 0..4 {
        verify_safe_remote_host(&current_url).await?;
        let resp = client
            .get(current_url.clone())
            .header("accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1")
            .send()
            .await
            .map_err(|e| format!("Failed to fetch metadata: {e}"))?;

        if resp.status().is_redirection()
            && let Some(loc) = resp.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok())
            && let Ok(next_url) = current_url.join(loc)
        {
            if !matches!(next_url.scheme(), "http" | "https") {
                return Err("Redirect to unsupported URL scheme".to_string());
            }
            current_url = next_url;
            continue;
        }
        final_resp = Some(resp);
        break;
    }

    let mut resp = final_resp.ok_or_else(|| "Too many redirects".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Remote server returned HTTP {}", resp.status().as_u16()));
    }

    let mut buf = Vec::with_capacity(32 * 1024);
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        let remaining = MAX_META_BYTES.saturating_sub(buf.len());
        if remaining == 0 {
            break;
        }
        let take = chunk.len().min(remaining);
        buf.extend_from_slice(&chunk[..take]);
        if take < chunk.len() {
            break;
        }
    }

    let html = String::from_utf8_lossy(&buf);
    let mut meta = parse_html_meta(&html, &current_url);
    if meta.favicon.is_none()
        && let Ok(ico) = current_url.join("/favicon.ico")
    {
        meta.favicon = Some(ico.to_string());
    }
    Ok(meta)
}

async fn verify_safe_remote_host(url: &Url) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http and https URLs are supported".to_string());
    }
    let host = url
        .host_str()
        .ok_or_else(|| "URL has no host".to_string())?;
    let port = url.port_or_known_default().unwrap_or(443);

    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        if crate::core::is_blocked_ip(ip) {
            return Err("Blocked private or internal IP".to_string());
        }
        return Ok(());
    }

    let addrs = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| "Could not resolve host".to_string())?;
    let mut found = false;
    for addr in addrs {
        found = true;
        if crate::core::is_blocked_ip(addr.ip()) {
            return Err("Target host resolves to a private or restricted network".to_string());
        }
    }
    if !found {
        return Err("Target host returned no DNS records".to_string());
    }
    Ok(())
}

pub fn parse_html_meta(html: &str, base_url: &Url) -> PageMeta {
    let mut og_title = None;
    let mut tw_title = None;
    let mut og_desc = None;
    let mut std_desc = None;
    let mut og_image = None;
    let mut tw_image = None;

    for cap in META_TAG_RE.find_iter(html) {
        let tag = cap.as_str();
        let mut key = String::new();
        let mut content = String::new();
        for attr in ATTR_RE.captures_iter(tag) {
            let name = attr[1].to_ascii_lowercase();
            let val = attr
                .get(2)
                .or_else(|| attr.get(3))
                .or_else(|| attr.get(4))
                .map(|m| m.as_str())
                .unwrap_or("");
            if name == "property" || name == "name" {
                key = val.trim().to_ascii_lowercase();
            } else if name == "content" {
                content = decode_basic_entities(val.trim());
            }
        }
        if key.is_empty() || content.is_empty() {
            continue;
        }
        match key.as_str() {
            "og:title" => og_title = Some(content),
            "twitter:title" => tw_title = Some(content),
            "og:description" => og_desc = Some(content),
            "description" | "twitter:description" if std_desc.is_none() => std_desc = Some(content),
            "og:image" | "og:image:url" if og_image.is_none() => {
                og_image = resolve_meta_url(base_url, &content);
            }
            "twitter:image" | "twitter:image:src" if tw_image.is_none() => {
                tw_image = resolve_meta_url(base_url, &content);
            }
            _ => {}
        }
    }

    let html_title = TITLE_RE
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| decode_basic_entities(m.as_str().trim()))
        .filter(|s| !s.is_empty());

    PageMeta {
        url: base_url.to_string(),
        title: og_title.or(tw_title).or(html_title),
        description: og_desc.or(std_desc),
        image: og_image.or(tw_image),
        favicon: None,
    }
}

fn resolve_meta_url(base: &Url, candidate: &str) -> Option<String> {
    let resolved = base.join(candidate).ok()?.to_string();
    crate::core::is_safe_redirect_url(&resolved).then_some(resolved)
}

fn decode_basic_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
}
