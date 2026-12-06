use axum::{extract::ConnectInfo, http::HeaderMap};
use chrono::Utc;
use hmac::{Hmac, Mac};
use orbit_tool_veyra::{VeyraConfig, VeyraIpIntel};
use sha2::Sha256;
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

type HmacSha256 = Hmac<Sha256>;

pub fn extract_client_ip(
    headers: &HeaderMap,
    connect_ip: Option<IpAddr>,
    trust_proxy: bool,
) -> Option<String> {
    if trust_proxy {
        if let Some(cf) = header_str(headers, "cf-connecting-ip")
            && let Ok(ip) = cf.parse::<IpAddr>()
        {
            return Some(ip.to_string());
        }
        if let Some(xff) = header_str(headers, "x-forwarded-for") {
            let mut first_valid: Option<IpAddr> = None;
            for part in xff.split(',') {
                if let Ok(ip) = part.trim().parse::<IpAddr>() {
                    if first_valid.is_none() {
                        first_valid = Some(ip);
                    }
                    if !crate::core::is_blocked_ip(ip) {
                        return Some(ip.to_string());
                    }
                }
            }
            if let Some(ip) = first_valid {
                return Some(ip.to_string());
            }
        }
        if let Some(real) = header_str(headers, "x-real-ip")
            && let Ok(ip) = real.parse::<IpAddr>()
        {
            return Some(ip.to_string());
        }
    }
    connect_ip.map(|ip| ip.to_string())
}

pub fn connect_ip_from_extensions(ext: &axum::http::Extensions) -> Option<IpAddr> {
    ext.get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip())
}

pub fn hash_visitor_ip(secret: &str, ip: Option<&str>) -> String {
    let month_bucket = Utc::now().format("%Y-%m").to_string();
    let payload = format!("{month_bucket}|{}", ip.unwrap_or("unknown"));
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts arbitrary key length");
    mac.update(payload.as_bytes());
    hex::encode(&mac.finalize().into_bytes()[..16])
}

pub async fn lookup_geo(
    veyra: &Arc<VeyraConfig>,
    ip: Option<&str>,
    timeout_ms: u64,
) -> Option<VeyraIpIntel> {
    let raw = ip?.trim();
    if raw.is_empty() || !veyra.is_configured() {
        return None;
    }
    tokio::time::timeout(Duration::from_millis(timeout_ms), veyra.lookup_ip(raw))
        .await
        .ok()
        .flatten()
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}
