use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    sync::LazyLock,
};
use url::Url;

pub const UTM_TAGS: [&str; 6] = [
    "utm_source",
    "utm_medium",
    "utm_campaign",
    "utm_term",
    "utm_content",
    "ref",
];

const NANOID_ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

// Matches Dub's `validKeyRegex`: allows ASCII alnum, `-`, `_`, `/`, `.`, and non-ASCII Unicode letters/emojis; forbids whitespace and control/special URL syntax chars.
static VALID_KEY_CHARS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\w\-.\/\x{0080}-\x{10FFFF}]+$").expect("valid klyro key regex"));

const RESERVED_KEYS: &[&str] = &[
    "favicon.ico",
    "sitemap.xml",
    "robots.txt",
    "manifest.webmanifest",
    "manifest.json",
    "apple-app-site-association",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TestVariant {
    pub url: String,
    pub percentage: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UtmParams {
    pub utm_source: Option<String>,
    pub utm_medium: Option<String>,
    pub utm_campaign: Option<String>,
    pub utm_term: Option<String>,
    pub utm_content: Option<String>,
    pub utm_ref: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedUserAgent {
    pub device: &'static str,
    pub os: &'static str,
    pub browser: &'static str,
    pub is_bot: bool,
}

pub fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn is_valid_url(raw: &str) -> bool {
    Url::parse(raw.trim()).is_ok()
}

pub fn is_safe_redirect_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    match Url::parse(trimmed) {
        Ok(u) => matches!(u.scheme(), "http" | "https") && u.host_str().is_some(),
        Err(_) => false,
    }
}

pub fn is_safe_link_href(raw: Option<&str>) -> bool {
    let Some(s) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return false;
    };
    match Url::parse(s) {
        Ok(u) => matches!(u.scheme(), "http" | "https" | "mailto"),
        Err(_) => false,
    }
}

pub fn normalize_destination_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if is_safe_redirect_url(trimmed) {
        return Url::parse(trimmed).ok().map(String::from);
    }
    // Like Dub `getUrlFromString`: bare host strings containing '.' without spaces become https://...
    if !trimmed.contains("://") && !trimmed.contains(':') && trimmed.contains('.') && !trimmed.contains(' ') {
        let candidate = format!("https://{trimmed}");
        if is_safe_redirect_url(&candidate) {
            return Url::parse(&candidate).ok().map(String::from);
        }
    }
    None
}

pub fn is_valid_key(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 190
        && !trimmed.starts_with('/')
        && !trimmed.ends_with('/')
        && !trimmed.contains("//")
        && VALID_KEY_CHARS.is_match(trimmed)
        && !trimmed.chars().any(char::is_whitespace)
}

pub fn is_unsupported_key(key: &str) -> bool {
    if key == "_root" {
        return false;
    }
    let lower = key.to_ascii_lowercase();
    lower.starts_with(".well-known") || lower.ends_with(".php") || lower.ends_with(".php7")
}

pub fn is_reserved_key_global(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    RESERVED_KEYS.iter().any(|r| *r == lower)
}

pub fn normalize_lookup_key(raw_path: &str, case_sensitive: bool) -> (String, bool) {
    let trimmed = raw_path.trim().trim_start_matches('/');
    let inspect = trimmed.ends_with('+');
    let without_plus = if inspect {
        &trimmed[..trimmed.len() - 1]
    } else {
        trimmed
    };
    let mut key = if without_plus.is_empty() {
        "_root".to_string()
    } else {
        without_plus.to_string()
    };
    if !case_sensitive && key != "_root" {
        key = key.to_lowercase();
    }
    (key, inspect)
}

pub fn generate_nanoid(len: usize) -> String {
    let count = len.clamp(4, 32);
    let mut out = String::with_capacity(count);
    for _ in 0..count {
        let idx = rand::random::<usize>() % NANOID_ALPHABET.len();
        out.push(NANOID_ALPHABET[idx] as char);
    }
    out
}

pub fn construct_url_with_utm(base: &str, utm: &UtmParams) -> String {
    let Ok(mut parsed) = Url::parse(base) else {
        return base.to_string();
    };
    let pairs: [(&str, Option<&str>); 6] = [
        ("utm_source", utm.utm_source.as_deref()),
        ("utm_medium", utm.utm_medium.as_deref()),
        ("utm_campaign", utm.utm_campaign.as_deref()),
        ("utm_term", utm.utm_term.as_deref()),
        ("utm_content", utm.utm_content.as_deref()),
        ("ref", utm.utm_ref.as_deref()),
    ];

    let mut existing: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    for (tag, opt_val) in pairs {
        if let Some(val) = opt_val.map(str::trim).filter(|v| !v.is_empty()) {
            let cleaned = val.replace('+', " ");
            if let Some(slot) = existing.iter_mut().find(|(k, _)| k == tag) {
                slot.1 = cleaned;
            } else {
                existing.push((tag.to_string(), cleaned));
            }
        }
    }

    if existing.is_empty() {
        parsed.set_query(None);
    } else {
        let mut ser = parsed.query_pairs_mut();
        ser.clear();
        for (k, v) in existing {
            ser.append_pair(&k, &v);
        }
    }
    parsed.to_string()
}

pub fn merge_incoming_query_params(target_url: &str, incoming_query: Option<&str>) -> String {
    let Some(q) = incoming_query.map(str::trim).filter(|v| !v.is_empty()) else {
        return target_url.to_string();
    };
    let Ok(mut parsed) = Url::parse(target_url) else {
        return target_url.to_string();
    };

    let mut merged: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
        let key = k.into_owned();
        let val = v.into_owned();
        if matches!(
            key.as_str(),
            "dub-no-track" | "klyro-no-track" | "redir_url" | "skip_deeplink_preview"
        ) || (key == "qr" && val == "1")
        {
            continue;
        }
        if let Some(slot) = merged.iter_mut().find(|(ek, _)| ek == &key) {
            slot.1 = val;
        } else {
            merged.push((key, val));
        }
    }

    if merged.is_empty() {
        parsed.set_query(None);
    } else {
        let mut ser = parsed.query_pairs_mut();
        ser.clear();
        for (k, v) in merged {
            ser.append_pair(&k, &v);
        }
    }
    parsed.to_string()
}

pub fn resolve_ab_test_url(variants: &[TestVariant], completed: bool, roll: f64) -> Option<String> {
    if completed || variants.len() < 2 || variants.len() > 4 {
        return None;
    }
    let total: f64 = variants.iter().map(|v| v.percentage.max(0.0)).sum();
    if total <= 0.0 {
        return None;
    }
    let clamped_roll = roll.clamp(0.0, 0.999_999) * total;
    let mut acc = 0.0;
    for v in variants {
        acc += v.percentage.max(0.0);
        if acc > clamped_roll && is_safe_redirect_url(&v.url) {
            return Some(v.url.clone());
        }
    }
    variants
        .iter()
        .find(|v| is_safe_redirect_url(&v.url))
        .map(|v| v.url.clone())
}

pub fn parse_user_agent(ua: &str, is_head: bool) -> ParsedUserAgent {
    let lower = ua.to_ascii_lowercase();

    // Matches Dub's false-positive guard for Instagram on Pixel appending `Google/google`
    let sanitized_for_bot = lower.replace("google/google", "");

    const BOT_TOKENS: &[&str] = &[
        "bot",
        "crawler",
        "spider",
        "http",
        "scraper",
        "fetch",
        "curl",
        "wget",
        "python",
        "node",
        "ruby",
        "chatgpt",
        "bluesky",
        "facebookexternalhit",
        "meta-externalagent",
        "whatsapp",
        "google",
        "baidu",
        "bing",
        "msn",
        "duckduckbot",
        "slurp",
        "yandex",
        "metainspector",
        "iframely",
        "headlesschrome",
        "ia_archiver",
        "slackbot",
        "discordbot",
        "telegrambot",
        "twitterbot",
        "linkedinbot",
        "skypeuripreview",
        "anthropic-ai",
        "claude-web",
        "applebot",
        "perplexity",
        "scrapy",
        "axios",
        "postman",
        "insomnia",
    ];
    let is_bot =
        is_head || sanitized_for_bot.trim().is_empty() || BOT_TOKENS.iter().any(|t| sanitized_for_bot.contains(t));

    let os = if lower.contains("iphone") || lower.contains("ipad") || lower.contains("ios") {
        "iOS"
    } else if lower.contains("android") {
        "Android"
    } else if lower.contains("mac os x") || lower.contains("macintosh") {
        "macOS"
    } else if lower.contains("windows") {
        "Windows"
    } else if lower.contains("cros") {
        "ChromeOS"
    } else if lower.contains("linux") {
        "Linux"
    } else {
        "Unknown"
    };

    let device = if is_bot {
        "Bot"
    } else if lower.contains("ipad") || lower.contains("tablet") {
        "Tablet"
    } else if os == "iOS" || os == "Android" || lower.contains("mobile") {
        "Mobile"
    } else if os != "Unknown" {
        "Desktop"
    } else {
        "Unknown"
    };

    let browser = if lower.contains("edg/") || lower.contains("edge/") {
        "Edge"
    } else if lower.contains("opr/") || lower.contains("opera") {
        "Opera"
    } else if lower.contains("samsungbrowser") {
        "Samsung Internet"
    } else if lower.contains("firefox") || lower.contains("fxios") {
        "Firefox"
    } else if lower.contains("chrome") || lower.contains("crios") {
        "Chrome"
    } else if lower.contains("safari") {
        "Safari"
    } else if lower.contains("curl") {
        "curl"
    } else {
        "Other"
    };

    ParsedUserAgent {
        device,
        os,
        browser,
        is_bot,
    }
}

pub fn pick_geo_target(geo_map: Option<&HashMap<String, String>>, country_code: Option<&str>) -> Option<String> {
    let map = geo_map?;
    let cc = country_code?.trim().to_ascii_uppercase();
    if cc.is_empty() {
        return None;
    }
    if let Some(u) = map.get(&cc).filter(|u| is_safe_redirect_url(u)) {
        return Some(u.clone());
    }
    map.iter()
        .find(|(k, u)| k.eq_ignore_ascii_case(&cc) && is_safe_redirect_url(u))
        .map(|(_, u)| u.clone())
}

pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_blocked_ipv4(mapped);
            }
            is_blocked_ipv6(v6)
        }
    }
}

fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_unspecified()
        || v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_documentation()
        || o[0] == 0
        // CGNAT 100.64.0.0/10
        || (o[0] == 100 && (64..=127).contains(&o[1]))
        // Benchmarking 198.18.0.0/15
        || (o[0] == 198 && (18..=19).contains(&o[1]))
        // Reserved 240.0.0.0/4
        || o[0] >= 240
}

fn is_blocked_ipv6(v6: Ipv6Addr) -> bool {
    let seg = v6.segments();
    v6.is_unspecified()
        || v6.is_loopback()
        || v6.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00 // ULA fc00::/7
        || (seg[0] & 0xffc0) == 0xfe80 // Link-local fe80::/10
        || (seg[0] == 0x2001 && seg[1] == 0x0db8) // Documentation
}

pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| format!("failed to hash link password: {e}"))
}

pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(stored_hash) else {
        return false;
    };
    Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok()
}

pub fn extract_referer_domain(referer: Option<&str>) -> Option<String> {
    let raw = referer?.trim();
    if raw.is_empty() {
        return None;
    }
    let host = Url::parse(raw)
        .ok()
        .and_then(|u| u.host_str().map(|s| s.trim_start_matches("www.").to_ascii_lowercase()))?;
    (!host.is_empty()).then_some(host)
}

pub fn sanitize_utm_fields(
    source: Option<String>,
    medium: Option<String>,
    campaign: Option<String>,
    term: Option<String>,
    content: Option<String>,
    utm_ref: Option<String>,
) -> UtmParams {
    let clean = |s: Option<String>| s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    UtmParams {
        utm_source: clean(source),
        utm_medium: clean(medium),
        utm_campaign: clean(campaign),
        utm_term: clean(term),
        utm_content: clean(content),
        utm_ref: clean(utm_ref),
    }
}

pub fn extract_query_map(query: Option<&str>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(q) = query else {
        return map;
    };
    for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
        if !v.is_empty() {
            map.insert(k.into_owned(), v.into_owned());
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dub_link_url_validation_and_safety_parity() {
        assert!(is_valid_url("https://circleit.dev/path?a=1"));
        assert!(is_safe_redirect_url("https://circleit.dev/path?a=1"));
        assert_eq!(
            normalize_destination_url("circleit.dev/promo").as_deref(),
            Some("https://circleit.dev/promo")
        );

        // Dangerous schemes must never redirect
        assert!(!is_safe_redirect_url("javascript:alert(1)"));
        assert!(normalize_destination_url("javascript:alert(1)").is_none());
        assert!(!is_safe_redirect_url("data:text/html,hi"));
        assert!(normalize_destination_url("data:text/html,hi").is_none());
        assert!(is_safe_link_href(Some("mailto:hi@circleit.dev")));
        assert!(!is_safe_redirect_url("mailto:hi@circleit.dev"));
        assert!(normalize_destination_url("not a url").is_none());
    }

    #[test]
    fn dub_link_utm_merge_parity() {
        let out = construct_url_with_utm(
            "https://example.com/a?utm_source=old&keep=1",
            &UtmParams {
                utm_source: Some("twitter".into()),
                utm_medium: Some("social".into()),
                utm_campaign: Some("launch+day".into()),
                utm_term: None,
                utm_content: None,
                utm_ref: Some("orbit".into()),
            },
        );
        let parsed = Url::parse(&out).unwrap();
        let params: HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(params.get("utm_source").map(String::as_str), Some("twitter"));
        assert_eq!(params.get("keep").map(String::as_str), Some("1"));
        assert_eq!(params.get("utm_medium").map(String::as_str), Some("social"));
        assert_eq!(params.get("utm_campaign").map(String::as_str), Some("launch day"));
        assert_eq!(params.get("ref").map(String::as_str), Some("orbit"));

        let merged = merge_incoming_query_params(
            "https://example.com/a?keep=1&utm_source=base",
            Some("utm_source=override&qr=1&dub-no-track=1&promo=50"),
        );
        let m_parsed = Url::parse(&merged).unwrap();
        let m_params: HashMap<_, _> = m_parsed.query_pairs().into_owned().collect();
        assert_eq!(m_params.get("keep").map(String::as_str), Some("1"));
        assert_eq!(m_params.get("utm_source").map(String::as_str), Some("override"));
        assert_eq!(m_params.get("promo").map(String::as_str), Some("50"));
        assert!(!m_params.contains_key("qr"));
        assert!(!m_params.contains_key("dub-no-track"));
    }

    #[test]
    fn dub_link_keys_and_normalization_parity() {
        assert!(is_valid_key("_root"));
        assert!(is_valid_key("promo"));
        assert!(is_valid_key("docs/v2"));
        assert!(!is_valid_key("hello world"));
        assert!(!is_valid_key("/leading"));
        assert!(!is_valid_key("trailing/"));
        assert!(!is_valid_key("double//slash"));

        assert!(!is_unsupported_key("_root"));
        assert!(is_unsupported_key("wp-login.php"));
        assert!(is_unsupported_key(".well-known/acme-challenge/abc"));
        assert!(is_reserved_key_global("favicon.ico"));
        assert!(is_reserved_key_global("robots.txt"));
        assert!(!is_reserved_key_global("promo"));

        assert_eq!(normalize_lookup_key("/Promo+", false), ("promo".to_string(), true));
        assert_eq!(normalize_lookup_key("/Promo+", true), ("Promo".to_string(), true));
        assert_eq!(normalize_lookup_key("/", false), ("_root".to_string(), false));
    }

    #[test]
    fn ssrf_ip_blocks_private_and_metadata() {
        assert!(is_blocked_ip("127.0.0.1".parse().unwrap()));
        assert!(is_blocked_ip("10.0.0.5".parse().unwrap()));
        assert!(is_blocked_ip("172.16.4.1".parse().unwrap()));
        assert!(is_blocked_ip("192.168.1.1".parse().unwrap()));
        assert!(is_blocked_ip("169.254.169.254".parse().unwrap()));
        assert!(is_blocked_ip("100.64.0.1".parse().unwrap()));
        assert!(is_blocked_ip("::1".parse().unwrap()));
        assert!(is_blocked_ip("fe80::1".parse().unwrap()));
        assert!(!is_blocked_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_blocked_ip("1.1.1.1".parse().unwrap()));
    }

    #[test]
    fn ua_bot_and_device_classification() {
        let ios = parse_user_agent(
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148 Safari/604.1",
            false,
        );
        assert_eq!(ios.os, "iOS");
        assert_eq!(ios.device, "Mobile");
        assert!(!ios.is_bot);

        let pixel_ig = parse_user_agent(
            "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Instagram 310 Google/google",
            false,
        );
        assert_eq!(pixel_ig.os, "Android");
        assert!(!pixel_ig.is_bot);

        let fb = parse_user_agent(
            "facebookexternalhit/1.1 (+http://www.facebook.com/externalhit_uatext.php)",
            false,
        );
        assert!(fb.is_bot);
        assert_eq!(fb.device, "Bot");
    }

    #[test]
    fn password_hash_and_ab_test_resolution() {
        let hash = hash_password("klyro-secret-123").unwrap();
        assert!(verify_password("klyro-secret-123", &hash));
        assert!(!verify_password("wrong", &hash));

        let variants = vec![
            TestVariant {
                url: "https://a.example.com".into(),
                percentage: 30.0,
            },
            TestVariant {
                url: "https://b.example.com".into(),
                percentage: 70.0,
            },
        ];
        assert_eq!(
            resolve_ab_test_url(&variants, false, 0.1).as_deref(),
            Some("https://a.example.com")
        );
        assert_eq!(
            resolve_ab_test_url(&variants, false, 0.5).as_deref(),
            Some("https://b.example.com")
        );
        assert_eq!(resolve_ab_test_url(&variants, true, 0.5), None);
    }
}
