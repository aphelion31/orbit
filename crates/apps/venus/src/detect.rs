use std::{
    net::{IpAddr, SocketAddr},
    sync::OnceLock,
};

use axum::http::HeaderMap;
use ipnet::IpNet;
use regex::Regex;
use url::form_urlencoded;

use crate::common::{Config, GeoIpState};

/// Normalized client telemetry derived from request headers, GeoIP, and UA.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientInfo {
    pub user_agent: String,
    pub browser: Option<String>,
    pub os: Option<String>,
    pub device: Option<String>,
    pub country: Option<String>,
    pub region: Option<String>,
    pub city: Option<String>,
}

/// Geographic location resolved from CDN headers or Veyra GeoIP service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeoLocation {
    pub country: Option<String>,
    pub region: Option<String>,
    pub city: Option<String>,
}

struct ProviderHeaders {
    country: &'static str,
    region: &'static str,
    city: &'static str,
}

const PROVIDER_HEADERS: &[ProviderHeaders] = &[
    ProviderHeaders {
        country: "cf-ipcountry",
        region: "cf-region-code",
        city: "cf-ipcity",
    },
    ProviderHeaders {
        country: "x-vercel-ip-country",
        region: "x-vercel-ip-country-region",
        city: "x-vercel-ip-city",
    },
    ProviderHeaders {
        country: "cloudfront-viewer-country",
        region: "cloudfront-viewer-country-region",
        city: "cloudfront-viewer-city",
    },
    ProviderHeaders {
        country: "eo-ipcountry",
        region: "eo-region-code",
        city: "eo-ipcity",
    },
];

const SINGLE_IP_HEADERS: &[&str] = &[
    "cf-connecting-ip",
    "do-connecting-ip",
    "x-client-ip",
    "x-real-ip",
    "x-cluster-client-ip",
    "x-appengine-user-ip",
    "true-client-ip",
    "cf-pseudo-ipv4",
];

const CLOUDFLARE_CIDRS: &[&str] = &[
    "173.245.48.0/20",
    "103.21.244.0/22",
    "103.22.200.0/22",
    "103.31.4.0/22",
    "141.101.64.0/18",
    "108.162.192.0/18",
    "190.93.240.0/20",
    "188.114.96.0/20",
    "197.234.240.0/22",
    "198.41.128.0/17",
    "162.158.0.0/15",
    "104.16.0.0/13",
    "104.24.0.0/14",
    "172.64.0.0/13",
    "131.0.72.0/22",
    "2400:cb00::/32",
    "2606:4700::/32",
    "2803:f800::/32",
    "2405:b500::/32",
    "2405:8100::/32",
    "2a06:98c0::/29",
    "2c0f:f248::/32",
];

const PRIVATE_CIDRS: &[&str] = &[
    "127.0.0.0/8",
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "::1/128",
    "fc00::/7",
];

/// Truncate by Unicode character count, matching Umami's JS `.slice(0, max)`.
pub fn truncate_chars(value: &str, max_len: usize) -> String {
    value.chars().take(max_len).collect()
}

/// Normalize optional string: trim, drop empty, truncate by chars.
pub fn clean_opt_str(value: Option<&str>, max_len: usize) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(truncate_chars(trimmed, max_len))
}

/// Strip surrounding quotes/brackets and optional `:port` suffix from an IP string.
pub fn strip_port(raw: &str) -> String {
    let s = raw.trim().trim_matches('"').trim();
    if s.is_empty() {
        return String::new();
    }
    if let Ok(ip) = s.parse::<IpAddr>() {
        return ip.to_string();
    }
    if let Ok(sock) = s.parse::<SocketAddr>() {
        return sock.ip().to_string();
    }
    if let Some(inner) = s.strip_prefix('[').and_then(|v| v.strip_suffix(']'))
        && let Ok(ip) = inner.parse::<IpAddr>()
    {
        return ip.to_string();
    }
    if let Some((host, port)) = s.rsplit_once(':')
        && port.bytes().all(|b| b.is_ascii_digit())
        && let Ok(ip) = host.parse::<IpAddr>()
    {
        return ip.to_string();
    }
    s.to_string()
}

fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    let val = headers.get(name)?.to_str().ok()?.trim();
    if val.is_empty() { None } else { Some(val.to_string()) }
}

fn parse_forwarded_for(header_val: &str) -> Vec<String> {
    let mut out = Vec::new();
    for entry in header_val.split(',') {
        for part in entry.split(';') {
            let trimmed = part.trim();
            if let Some(rest) = trimmed.strip_prefix("for=").or_else(|| trimmed.strip_prefix("FOR=")) {
                let ip = strip_port(rest);
                if ip.parse::<IpAddr>().is_ok() {
                    out.push(ip);
                }
            }
        }
    }
    out
}

fn parse_ip_chain(header_val: &str) -> Vec<String> {
    header_val
        .split(',')
        .map(strip_port)
        .filter(|s| s.parse::<IpAddr>().is_ok())
        .collect()
}

fn build_trusted_cidrs(config: &Config) -> Vec<IpNet> {
    let mut nets = Vec::new();
    let presets: Vec<String> = config.trusted_proxy_presets.iter().map(|s| s.to_lowercase()).collect();

    if presets.iter().any(|p| p == "cloudflare" || p == "all") {
        for cidr in CLOUDFLARE_CIDRS {
            if let Ok(net) = cidr.parse::<IpNet>() {
                nets.push(net);
            }
        }
    }
    if presets
        .iter()
        .any(|p| matches!(p.as_str(), "nginx" | "caddy" | "local" | "private" | "all"))
    {
        for cidr in PRIVATE_CIDRS {
            if let Ok(net) = cidr.parse::<IpNet>() {
                nets.push(net);
            }
        }
    }
    for raw in &config.trusted_proxies {
        if let Some(net) = parse_ip_or_net(raw) {
            nets.push(net);
        }
    }
    nets
}

fn parse_ip_or_net(raw: &str) -> Option<IpNet> {
    let trimmed = raw.trim();
    if let Ok(net) = trimmed.parse::<IpNet>() {
        return Some(net);
    }
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        return Some(IpNet::from(ip));
    }
    None
}

fn pick_from_chain(chain: &[String], num_proxies: Option<usize>, trusted: &[IpNet]) -> Option<String> {
    if chain.is_empty() {
        return None;
    }
    if let Some(hops) = num_proxies {
        let idx = chain.len().saturating_sub(hops.saturating_add(1));
        return chain.get(idx).cloned();
    }
    if !trusted.is_empty() {
        for candidate in chain.iter().rev() {
            if let Ok(ip) = candidate.parse::<IpAddr>()
                && !trusted.iter().any(|net| net.contains(&ip))
            {
                return Some(candidate.clone());
            }
        }
    }
    chain.first().cloned()
}

/// Resolve client IP address from headers and optional socket peer, respecting proxy settings.
pub fn get_ip_address(headers: &HeaderMap, peer: Option<SocketAddr>, config: &Config) -> String {
    if config.disable_ip_collection {
        return String::new();
    }

    if let Some(custom_header) = config.client_ip_header.as_deref()
        && let Some(val) = header_str(headers, custom_header)
        && let Some(first) = parse_ip_chain(&val).into_iter().next()
    {
        return first;
    }

    let trusted = build_trusted_cidrs(config);
    for name in ["x-forwarded-for", "x-forwarded", "forwarded-for"] {
        if let Some(val) = header_str(headers, name) {
            let chain = parse_ip_chain(&val);
            if let Some(chosen) = pick_from_chain(&chain, config.num_proxies, &trusted) {
                return chosen;
            }
        }
    }

    if let Some(val) = header_str(headers, "forwarded") {
        let chain = parse_forwarded_for(&val);
        if let Some(chosen) = pick_from_chain(&chain, config.num_proxies, &trusted) {
            return chosen;
        }
    }

    for name in SINGLE_IP_HEADERS {
        if let Some(val) = header_str(headers, name) {
            let ip = strip_port(&val);
            if ip.parse::<IpAddr>().is_ok() {
                return ip;
            }
        }
    }

    peer.map(|addr| addr.ip().to_string()).unwrap_or_default()
}

/// Return true if IP matches any entry (exact IP or CIDR) in `IGNORE_IP`.
pub fn has_blocked_ip(ip: &str, ignore_ips: &[String]) -> bool {
    let Ok(parsed) = ip.parse::<IpAddr>() else {
        return false;
    };
    ignore_ips
        .iter()
        .filter_map(|entry| parse_ip_or_net(entry))
        .any(|net| net.contains(&parsed))
}

/// Return true if IP's ASN matches `IGNORE_ASN`.
pub async fn is_ignored_asn(ip: &str, geoip: &GeoIpState, ignore_asns: &[String]) -> bool {
    if ignore_asns.is_empty() {
        return false;
    }
    let Some(veyra) = geoip.veyra.as_ref() else {
        return false;
    };
    let Ok(parsed) = ip.parse::<IpAddr>() else {
        return false;
    };
    if is_local_ip(parsed) {
        return false;
    }
    let Some(record) = veyra.lookup(parsed).await else {
        return false;
    };
    let Some(num) = record.asn else {
        return false;
    };
    ignore_asns.iter().any(|entry| {
        let trimmed = entry.trim().trim_start_matches("AS").trim_start_matches("as");
        trimmed.parse::<u32>().is_ok_and(|n| n == num)
    })
}

fn is_local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
                || v6.to_ipv4_mapped().is_some_and(|v4| is_local_ip(IpAddr::V4(v4)))
        }
    }
}

fn format_region_code(country: Option<&str>, region: Option<&str>) -> Option<String> {
    let c = country?;
    let r = region?;
    let formatted = if r.contains('-') {
        r.to_string()
    } else {
        format!("{c}-{r}")
    };
    Some(truncate_chars(&formatted, 20))
}

fn decode_city_value(raw: &str) -> String {
    if raw.contains('%') {
        let plus_preserved = raw.replace('+', "%2B");
        form_urlencoded::parse(plus_preserved.as_bytes())
            .next()
            .map(|(k, _)| k.into_owned())
            .unwrap_or_else(|| raw.to_string())
    } else {
        raw.to_string()
    }
}

/// Resolve country/region/city from CDN headers or Veyra GeoIP service.
pub async fn get_location(ip: &str, headers: &HeaderMap, config: &Config, geoip: &GeoIpState) -> Option<GeoLocation> {
    let clean_ip = strip_port(ip);
    let parsed = clean_ip.parse::<IpAddr>().ok()?;
    if is_local_ip(parsed) {
        return None;
    }

    if !config.skip_location_headers {
        for provider in PROVIDER_HEADERS {
            if let Some(country_raw) = header_str(headers, provider.country) {
                let country = clean_opt_str(Some(&country_raw.to_uppercase()), 2);
                let region_raw = header_str(headers, provider.region);
                let region = format_region_code(country.as_deref(), region_raw.as_deref());
                let city = header_str(headers, provider.city)
                    .map(|c| decode_city_value(&c))
                    .and_then(|c| clean_opt_str(Some(&c), 50));
                return Some(GeoLocation { country, region, city });
            }
        }
    }

    let veyra = geoip.veyra.as_ref()?;
    let record = veyra.lookup(parsed).await?;
    let country = record.country;
    let region = match (country.as_deref(), record.region) {
        (Some(cc), Some(r)) if !r.contains('-') && r.len() <= 3 => format_region_code(Some(cc), Some(&r)),
        (_, r) => r,
    };
    Some(GeoLocation {
        country,
        region,
        city: record.city,
    })
}

/// Return true if User-Agent matches common automated crawlers, headless browsers, or HTTP clients.
pub fn is_bot(user_agent: &str) -> bool {
    static BOT_RE: OnceLock<Regex> = OnceLock::new();
    if user_agent.trim().is_empty() {
        return false;
    }
    let re = BOT_RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:bot\b|spider|crawl|slurp|headlesschrome|phantomjs|lighthouse|pagespeed|\bcurl/|\bwget/|python-requests|python-urllib|httpx/|aiohttp|go-http-client|java/|okhttp|postmanruntime|insomnia|uptimerobot|pingdom|statuscake|datadog|newrelic|bingpreview|facebookexternalhit|twitterbot|linkedinbot|slackbot|discordbot|telegrambot|whatsapp|applebot|googlebot|yandex|baiduspider|duckduckbot|semrushbot|ahrefsbot|mj12bot|dotbot|petalbot|bytespider|gptbot|claudebot|anthropic-ai|perplexitybot|ccbot|amazonbot|oai-searchbot|chatgpt-user|scrapy|selenium|puppeteer|playwright)",
        )
        .expect("valid bot regex")
    });
    re.is_match(user_agent)
}

/// Detect browser identifier matching Umami's `detect-browser` slugs (`FIELD_LENGTH.browser = 20`).
pub fn detect_browser(ua: &str) -> Option<String> {
    let browser = if ua.contains("Edg/") {
        "edge-chromium"
    } else if ua.contains("Edge/") {
        "edge"
    } else if ua.contains("EdgiOS/") {
        "edge-ios"
    } else if ua.contains("SamsungBrowser/") {
        "samsung"
    } else if ua.contains("OPR/") || ua.contains("Opera/") {
        "opera"
    } else if ua.contains("DuckDuckGo/") {
        "duckduckgo"
    } else if ua.contains("YaBrowser/") {
        "yandexbrowser"
    } else if ua.contains("KAKAOTALK") {
        "kakaotalk"
    } else if ua.contains("Instagram") {
        "instagram"
    } else if ua.contains("FBAN") || ua.contains("FBAV") {
        "facebook"
    } else if ua.contains("Line/") {
        "line"
    } else if ua.contains("MicroMessenger/") {
        "wechat"
    } else if ua.contains("CriOS/") {
        "crios"
    } else if ua.contains("FxiOS/") {
        "fxios"
    } else if ua.contains("Firefox/") {
        "firefox"
    } else if ua.contains("Chrome/") || ua.contains("Chromium/") {
        "chrome"
    } else if ua.contains("Safari/") && ua.contains("Version/") {
        if ua.contains("iPhone") || ua.contains("iPad") || ua.contains("iPod") {
            "ios"
        } else {
            "safari"
        }
    } else if ua.contains("Android") && ua.contains("AppleWebKit") {
        "android"
    } else if ua.contains("curl/") {
        "curl"
    } else {
        return None;
    };
    Some(truncate_chars(browser, 20))
}

/// Detect OS identifier matching Umami's `detectOS` names (`FIELD_LENGTH.os = 20`).
pub fn detect_os(ua: &str) -> Option<String> {
    let os = if ua.contains("iPhone OS") || ua.contains("CPU OS") || ua.contains("iPad; CPU") {
        "iOS"
    } else if ua.contains("Android") {
        "Android OS"
    } else if ua.contains("Windows NT 10.0") {
        "Windows 10"
    } else if ua.contains("Windows NT 6.3") {
        "Windows 8.1"
    } else if ua.contains("Windows NT 6.2") {
        "Windows 8"
    } else if ua.contains("Windows NT 6.1") {
        "Windows 7"
    } else if ua.contains("Windows NT 6.0") {
        "Windows Vista"
    } else if ua.contains("Windows NT 5.1") || ua.contains("Windows NT 5.2") {
        "Windows XP"
    } else if ua.contains("Windows") {
        "Windows"
    } else if ua.contains("CrOS") {
        "Chrome OS"
    } else if ua.contains("Mac OS X") || ua.contains("Macintosh") {
        "Mac OS"
    } else if ua.contains("Ubuntu") {
        "Ubuntu"
    } else if ua.contains("OpenBSD") {
        "Open BSD"
    } else if ua.contains("Linux") {
        "Linux"
    } else {
        return None;
    };
    Some(truncate_chars(os, 20))
}

/// Detect device form factor (`laptop` when desktop screen width <= 1920, matching Umami).
pub fn get_device(ua: &str, screen: Option<&str>) -> Option<String> {
    if ua.trim().is_empty() {
        return None;
    }
    let lower = ua.to_lowercase();
    let device = if lower.contains("ipad")
        || lower.contains("tablet")
        || (lower.contains("android") && !lower.contains("mobile"))
    {
        "tablet"
    } else if lower.contains("iphone")
        || lower.contains("ipod")
        || lower.contains("mobile")
        || lower.contains("android")
        || lower.contains("windows phone")
    {
        "mobile"
    } else if lower.contains("smart-tv") || lower.contains("smarttv") || lower.contains("appletv") {
        "smarttv"
    } else if lower.contains("playstation") || lower.contains("xbox") || lower.contains("nintendo") {
        "console"
    } else {
        "desktop"
    };

    if device == "desktop"
        && let Some(screen_val) = screen
        && let Some(width_str) = screen_val.split('x').next()
        && let Ok(width) = width_str.trim().parse::<u32>()
        && width > 0
        && width <= 1920
    {
        return Some("laptop".to_string());
    }

    Some(device.to_string())
}

/// Resolve complete client info from headers, IP, screen resolution, and GeoIP state.
pub async fn get_client_info(
    headers: &HeaderMap,
    ip: &str,
    screen: Option<&str>,
    config: &Config,
    geoip: &GeoIpState,
) -> ClientInfo {
    let user_agent = header_str(headers, "user-agent").unwrap_or_default();
    let location = get_location(ip, headers, config, geoip).await;
    ClientInfo {
        browser: detect_browser(&user_agent),
        os: detect_os(&user_agent),
        device: get_device(&user_agent, screen),
        country: location.as_ref().and_then(|l| l.country.clone()),
        region: location.as_ref().and_then(|l| l.region.clone()),
        city: location.as_ref().and_then(|l| l.city.clone()),
        user_agent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> Config {
        Config {
            database_url: String::new(),
            bind: String::new(),
            app_secret: "secret".to_string(),
            derived_secret: "derived".to_string(),
            web_url: String::new(),
            db_pool: 5,
            two_factor_encryption_key: None,
            disable_login: false,
            disable_bot_check: false,
            disable_ip_collection: false,
            skip_location_headers: false,
            ignore_ips: vec!["192.0.2.10".to_string(), "198.51.100.0/24".to_string()],
            ignore_hostnames: Vec::new(),
            ignore_asns: Vec::new(),
            client_ip_header: None,
            trusted_proxy_presets: vec!["nginx".to_string()],
            num_proxies: None,
            trusted_proxies: Vec::new(),
            veyra_base_url: None,
            veyra_api_key: None,
            salt_rotation: "month".to_string(),
            tracker_script_names: Vec::new(),
            collect_api_endpoint: None,
            mcp_enabled: false,
            web_dir: "web/build/client".to_string(),
        }
    }

    #[test]
    fn picks_rightmost_untrusted_ip_from_xff() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "203.0.113.5, 10.0.0.2".parse().unwrap());
        let cfg = test_config();
        assert_eq!(get_ip_address(&headers, None, &cfg), "203.0.113.5");
    }

    #[tokio::test]
    async fn resolves_provider_headers_and_skips_local_ips() {
        let mut headers = HeaderMap::new();
        headers.insert("cf-ipcountry", "id".parse().unwrap());
        headers.insert("cf-region-code", "JK".parse().unwrap());
        headers.insert("cf-ipcity", "Jakarta".parse().unwrap());
        let cfg = test_config();
        let geo = GeoIpState::default();

        assert!(get_location("127.0.0.1", &headers, &cfg, &geo).await.is_none());
        let loc = get_location("203.0.113.5", &headers, &cfg, &geo)
            .await
            .expect("location");
        assert_eq!(loc.country.as_deref(), Some("ID"));
        assert_eq!(loc.region.as_deref(), Some("ID-JK"));
        assert_eq!(loc.city.as_deref(), Some("Jakarta"));
    }

    #[test]
    fn parses_veyra_lookup_and_cit_payloads() {
        let lookup_json = serde_json::json!({
            "country_code": "ID",
            "subdivision": "East Java",
            "city": "Surabaya",
            "asn": { "asn": "AS7713", "name": "PT Telekomunikasi Indonesia" }
        });
        let r1 = crate::common::parse_veyra_response(&lookup_json).expect("lookup record");
        assert_eq!(r1.country.as_deref(), Some("ID"));
        assert_eq!(r1.region.as_deref(), Some("East Java"));
        assert_eq!(r1.city.as_deref(), Some("Surabaya"));
        assert_eq!(r1.asn, Some(7713));

        let cit_json = serde_json::json!({
            "country": "us",
            "stateprov": "CA",
            "city": "Mountain View",
            "asn": 15169
        });
        let r2 = crate::common::parse_veyra_response(&cit_json).expect("cit record");
        assert_eq!(r2.country.as_deref(), Some("US"));
        assert_eq!(r2.region.as_deref(), Some("US-CA"));
        assert_eq!(r2.city.as_deref(), Some("Mountain View"));
        assert_eq!(r2.asn, Some(15169));
    }

    #[tokio::test]
    async fn veyra_http_lookup_populates_location_and_caches_requests() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let hits = Arc::new(AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits_srv = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let n = hits_srv.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let _ = stream.read(&mut buf).await;
                    n.fetch_add(1, Ordering::SeqCst);
                    let body =
                        r#"{"country_code":"ID","subdivision":"East Java","city":"Surabaya","asn":{"asn":"AS7713"}}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let mut cfg = test_config();
        cfg.veyra_base_url = Some(format!("http://{addr}"));
        cfg.veyra_api_key = Some("test-key".to_string());
        let geo = GeoIpState::from_config(&cfg);
        let headers = HeaderMap::new();

        let loc1 = get_location("36.68.10.20", &headers, &cfg, &geo)
            .await
            .expect("first lookup");
        assert_eq!(loc1.country.as_deref(), Some("ID"));
        assert_eq!(loc1.region.as_deref(), Some("East Java"));
        assert_eq!(loc1.city.as_deref(), Some("Surabaya"));
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        let loc2 = get_location("36.68.10.20", &headers, &cfg, &geo)
            .await
            .expect("cached lookup");
        assert_eq!(loc2, loc1);
        assert!(is_ignored_asn("36.68.10.20", &geo, &["AS7713".to_string()]).await);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn checks_blocked_ips_and_cidr_ranges() {
        let cfg = test_config();
        assert!(has_blocked_ip("192.0.2.10", &cfg.ignore_ips));
        assert!(has_blocked_ip("198.51.100.42", &cfg.ignore_ips));
        assert!(!has_blocked_ip("203.0.113.9", &cfg.ignore_ips));
    }

    #[test]
    fn detects_browsers_os_devices_and_bots() {
        let ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
        assert!(!is_bot(ua));
        assert_eq!(detect_browser(ua).as_deref(), Some("chrome"));
        assert_eq!(detect_os(ua).as_deref(), Some("Mac OS"));
        assert_eq!(get_device(ua, Some("1440x900")).as_deref(), Some("laptop"));
        assert_eq!(get_device(ua, Some("2560x1440")).as_deref(), Some("desktop"));

        assert!(is_bot("curl/8.7.1"));
        assert!(is_bot(
            "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)"
        ));
    }
}
