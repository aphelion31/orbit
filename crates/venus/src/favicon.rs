use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv4Addr},
    sync::{OnceLock, RwLock},
    time::{Duration, Instant},
};

use axum::{
    Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderValue, Response, StatusCode, header},
    routing::get,
};
use regex::Regex;
use reqwest::Client;
use url::Url;
use uuid::Uuid;

use crate::common::{ApiError, AppState};

const MAX_HTML_BYTES: usize = 128 * 1024;
const MAX_ICON_BYTES: usize = 256 * 1024;
const MIN_ICON_BYTES: usize = 32;
const MAX_REDIRECTS: usize = 3;
const MAX_CANDIDATES: usize = 6;
const MAX_CACHE_ENTRIES: usize = 256;
const CACHE_HIT_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const CACHE_MISS_TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Clone)]
enum CachedFavicon {
    Hit {
        bytes: Vec<u8>,
        content_type: &'static str,
        expires_at: Instant,
    },
    Miss {
        expires_at: Instant,
    },
}

fn cache() -> &'static RwLock<HashMap<String, CachedFavicon>> {
    static CACHE: OnceLock<RwLock<HashMap<String, CachedFavicon>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn http_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(4))
            .user_agent("VenusFavicon/1.0")
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/websites/{websiteId}/favicon", get(get_website_favicon))
}

async fn get_website_favicon(
    State(state): State<AppState>,
    Path(website_id): Path<Uuid>,
) -> Result<Response<Body>, ApiError> {
    let domain: Option<String> =
        sqlx::query_scalar("SELECT domain FROM website WHERE website_id = $1 AND deleted_at IS NULL")
            .bind(website_id)
            .fetch_optional(&state.db)
            .await?
            .flatten();

    let host = domain
        .as_deref()
        .and_then(normalize_host)
        .ok_or_else(|| ApiError::not_found("Website favicon not found"))?;

    if let Some(entry) = read_cache(&host) {
        return match entry {
            CachedFavicon::Hit {
                bytes, content_type, ..
            } => build_icon_response(bytes, content_type),
            CachedFavicon::Miss { .. } => Err(ApiError::not_found("Website favicon not found")),
        };
    }

    match discover_favicon(&host).await {
        Some((bytes, content_type)) => {
            write_cache(
                &host,
                CachedFavicon::Hit {
                    bytes: bytes.clone(),
                    content_type,
                    expires_at: Instant::now() + CACHE_HIT_TTL,
                },
            );
            build_icon_response(bytes, content_type)
        }
        None => {
            write_cache(
                &host,
                CachedFavicon::Miss {
                    expires_at: Instant::now() + CACHE_MISS_TTL,
                },
            );
            Err(ApiError::not_found("Website favicon not found"))
        }
    }
}

fn build_icon_response(bytes: Vec<u8>, content_type: &'static str) -> Result<Response<Body>, ApiError> {
    let mut res = Response::new(Body::from(bytes));
    *res.status_mut() = StatusCode::OK;
    let headers = res.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    Ok(res)
}

fn read_cache(host: &str) -> Option<CachedFavicon> {
    let now = Instant::now();
    let guard = cache().read().ok()?;
    match guard.get(host)? {
        entry @ CachedFavicon::Hit { expires_at, .. } if *expires_at > now => Some(entry.clone()),
        entry @ CachedFavicon::Miss { expires_at } if *expires_at > now => Some(entry.clone()),
        _ => None,
    }
}

fn write_cache(host: &str, entry: CachedFavicon) {
    if let Ok(mut guard) = cache().write() {
        let now = Instant::now();
        guard.retain(|_, v| match v {
            CachedFavicon::Hit { expires_at, .. } | CachedFavicon::Miss { expires_at } => *expires_at > now,
        });
        if guard.len() >= MAX_CACHE_ENTRIES
            && let Some(oldest_key) = guard.keys().next().cloned()
        {
            guard.remove(&oldest_key);
        }
        guard.insert(host.to_string(), entry);
    }
}

pub(crate) fn normalize_host(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(idx) = s.find("://") {
        let scheme = &s[..idx];
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return None;
        }
        s = &s[idx + 3..];
    }
    s = s.split(&['/', '?', '#'][..]).next().unwrap_or("");
    if let Some((_, right)) = s.rsplit_once('@') {
        s = right;
    }
    if s.starts_with('[') || s.contains(':') {
        // Strip port on domain hosts; reject bracketed IPv6 literals.
        if s.starts_with('[') {
            return None;
        }
        if let Some((host_part, _port)) = s.split_once(':') {
            s = host_part;
        }
    }
    let host = s.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty()
        || host.len() > 253
        || !host.contains('.')
        || host.parse::<IpAddr>().is_ok()
        || host.split('.').any(|lbl| {
            lbl.is_empty()
                || lbl.len() > 63
                || lbl.starts_with('-')
                || lbl.ends_with('-')
                || !lbl.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    Some(host)
}

pub(crate) fn is_global_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_global_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_global_v4(mapped);
            }
            let seg0 = v6.segments()[0];
            let is_ula = (seg0 & 0xfe00) == 0xfc00;
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            let is_doc = seg0 == 0x2001 && v6.segments()[1] == 0x0db8;
            !v6.is_loopback() && !v6.is_unspecified() && !v6.is_multicast() && !is_ula && !is_link_local && !is_doc
        }
    }
}

fn is_global_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    let is_cgnat = o[0] == 100 && (64..=127).contains(&o[1]);
    let is_benchmark = o[0] == 198 && (o[1] == 18 || o[1] == 19);
    let is_reserved = o[0] >= 240;
    let is_this_net = o[0] == 0;
    !(v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_multicast()
        || v4.is_unspecified()
        || is_cgnat
        || is_benchmark
        || is_reserved
        || is_this_net)
}

async fn validate_url_target(url: &Url) -> Option<()> {
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    let host = url.host_str()?;
    if let Ok(ip) = host.trim_matches(&['[', ']'][..]).parse::<IpAddr>() {
        if !is_global_ip(ip) {
            return None;
        }
        return Some(());
    }
    let port = url.port_or_known_default()?;
    let addrs = tokio::net::lookup_host((host, port)).await.ok()?;
    let mut saw_any = false;
    for addr in addrs {
        saw_any = true;
        if !is_global_ip(addr.ip()) {
            return None;
        }
    }
    saw_any.then_some(())
}

async fn safe_fetch_bytes(start_url: &str, max_bytes: usize) -> Option<(Url, Option<String>, Vec<u8>)> {
    let mut current = Url::parse(start_url).ok()?;
    for _ in 0..=MAX_REDIRECTS {
        validate_url_target(&current).await?;
        let res = http_client().get(current.clone()).send().await.ok()?;
        let status = res.status();
        if status.is_redirection() {
            let loc = res.headers().get(header::LOCATION)?.to_str().ok()?;
            current = current.join(loc).ok()?;
            continue;
        }
        if !status.is_success() {
            return None;
        }
        let ct = res
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);
        if let Some(len) = res.content_length()
            && len as usize > max_bytes
        {
            return None;
        }
        let mut buf = Vec::with_capacity(max_bytes.min(16 * 1024));
        let mut res = res;
        while let Some(chunk) = res.chunk().await.ok()? {
            if buf.len().saturating_add(chunk.len()) > max_bytes {
                if max_bytes == MAX_HTML_BYTES {
                    let take = max_bytes - buf.len();
                    buf.extend_from_slice(&chunk[..take]);
                    break;
                }
                return None;
            }
            buf.extend_from_slice(&chunk);
        }
        return Some((current, ct, buf));
    }
    None
}

async fn discover_favicon(host: &str) -> Option<(Vec<u8>, &'static str)> {
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    let home = format!("https://{host}/");

    if let Some((final_url, _ct, html_bytes)) = safe_fetch_bytes(&home, MAX_HTML_BYTES).await {
        let html = String::from_utf8_lossy(&html_bytes);
        for url in extract_icon_links(&html, &final_url) {
            if seen.insert(url.clone()) {
                candidates.push(url);
            }
        }
    }

    for suffix in ["/favicon.ico", "/favicon.svg", "/favicon.png", "/apple-touch-icon.png"] {
        let url = format!("https://{host}{suffix}");
        if seen.insert(url.clone()) {
            candidates.push(url);
        }
    }

    for url in candidates.into_iter().take(MAX_CANDIDATES) {
        if let Some((_final_url, ct, bytes)) = safe_fetch_bytes(&url, MAX_ICON_BYTES).await
            && let Some(mime) = detect_image_mime(ct.as_deref(), &bytes)
        {
            return Some((bytes, mime));
        }
    }
    None
}

pub(crate) fn extract_icon_links(html: &str, base_url: &Url) -> Vec<String> {
    fn link_re() -> &'static Regex {
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new(r"(?is)<link\b[^>]*>").expect("valid link regex"))
    }
    fn attr_re() -> &'static Regex {
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| {
            Regex::new(r#"(?is)([a-z0-9:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+))"#).expect("valid attr regex")
        })
    }

    let mut standard = Vec::new();
    let mut touch = Vec::new();
    let mut seen = HashSet::new();

    for m in link_re().find_iter(html) {
        let mut rel = None;
        let mut href = None;
        for cap in attr_re().captures_iter(m.as_str()) {
            let name = cap[1].to_ascii_lowercase();
            let val = cap
                .get(2)
                .or_else(|| cap.get(3))
                .or_else(|| cap.get(4))
                .map(|g| g.as_str().trim())
                .unwrap_or("");
            match name.as_str() {
                "rel" => rel = Some(val.to_ascii_lowercase()),
                "href" => href = Some(val.to_string()),
                _ => {}
            }
        }
        let (Some(rel_val), Some(href_val)) = (rel, href) else {
            continue;
        };
        if href_val.is_empty() || href_val.starts_with("data:") {
            continue;
        }
        let tokens: Vec<&str> = rel_val.split_whitespace().collect();
        let is_icon = tokens.contains(&"icon");
        let is_touch = tokens.contains(&"apple-touch-icon") || tokens.contains(&"apple-touch-icon-precomposed");
        if !is_icon && !is_touch {
            continue;
        }
        let Ok(resolved) = base_url.join(&href_val) else {
            continue;
        };
        if resolved.scheme() != "http" && resolved.scheme() != "https" {
            continue;
        }
        let url_str = resolved.to_string();
        if !seen.insert(url_str.clone()) {
            continue;
        }
        if is_icon {
            standard.push(url_str);
        } else {
            touch.push(url_str);
        }
    }

    standard.extend(touch);
    standard
}

pub(crate) fn detect_image_mime(content_type: Option<&str>, bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < MIN_ICON_BYTES || bytes.len() > MAX_ICON_BYTES {
        return None;
    }
    if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) || bytes.starts_with(&[0x00, 0x00, 0x02, 0x00]) {
        return Some("image/x-icon");
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some("image/png");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("image/jpeg");
    }

    let head = std::str::from_utf8(&bytes[..bytes.len().min(512)]).unwrap_or("");
    let head_lower = head.trim_start().to_ascii_lowercase();
    if head_lower.starts_with("<!doctype html") || head_lower.starts_with("<html") || head_lower.starts_with("{") {
        return None;
    }
    if head_lower.contains("<svg") {
        return Some("image/svg+xml");
    }

    match content_type
        .map(|s| s.split(';').next().unwrap_or("").trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("image/x-icon" | "image/vnd.microsoft.icon") => Some("image/x-icon"),
        Some("image/png") => Some("image/png"),
        Some("image/webp") => Some("image/webp"),
        Some("image/svg+xml") => Some("image/svg+xml"),
        Some("image/jpeg" | "image/jpg") => Some("image/jpeg"),
        Some("image/gif") => Some("image/gif"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_valid_domains_and_rejects_literals() {
        assert_eq!(normalize_host("secondluxury.my.id"), Some("secondluxury.my.id".into()));
        assert_eq!(
            normalize_host("https://Admin.Ysmumma.com:8443/login?x=1"),
            Some("admin.ysmumma.com".into())
        );
        assert_eq!(normalize_host("127.0.0.1"), None);
        assert_eq!(normalize_host("localhost"), None);
        assert_eq!(normalize_host("javascript:alert(1)"), None);
        assert_eq!(normalize_host(""), None);
    }

    #[test]
    fn blocks_non_global_ips() {
        assert!(!is_global_ip("127.0.0.1".parse().unwrap()));
        assert!(!is_global_ip("10.0.0.1".parse().unwrap()));
        assert!(!is_global_ip("172.16.0.1".parse().unwrap()));
        assert!(!is_global_ip("192.168.1.1".parse().unwrap()));
        assert!(!is_global_ip("169.254.169.254".parse().unwrap()));
        assert!(!is_global_ip("100.64.0.1".parse().unwrap()));
        assert!(!is_global_ip("::1".parse().unwrap()));
        assert!(!is_global_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(is_global_ip("1.1.1.1".parse().unwrap()));
        assert!(is_global_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[test]
    fn extracts_and_prioritizes_icon_links() {
        let base = Url::parse("https://secondluxury.my.id/").unwrap();
        let html = r#"
            <html><head>
              <link rel="apple-touch-icon" href="/apple-touch-icon.png">
              <link rel="stylesheet" href="/app.css">
              <link rel="icon" href="https://secondluxury.my.id/images/favicon.webp" />
              <link rel="shortcut icon" href="/favicon.ico">
            </head></html>
        "#;
        let links = extract_icon_links(html, &base);
        assert_eq!(
            links,
            vec![
                "https://secondluxury.my.id/images/favicon.webp",
                "https://secondluxury.my.id/favicon.ico",
                "https://secondluxury.my.id/apple-touch-icon.png",
            ]
        );
    }

    #[test]
    fn detects_magic_bytes_and_rejects_html() {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        png.extend_from_slice(&[0u8; 32]);
        assert_eq!(detect_image_mime(None, &png), Some("image/png"));

        let mut webp = b"RIFF1234WEBP".to_vec();
        webp.extend_from_slice(&[0u8; 32]);
        assert_eq!(detect_image_mime(None, &webp), Some("image/webp"));

        let html = b"<!doctype html><html><body>not found</body></html>";
        assert_eq!(detect_image_mime(Some("image/x-icon"), html), None);
    }
}
