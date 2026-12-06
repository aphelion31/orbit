use axum::{
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
};
use chrono::{DateTime, Utc};
use orbit_tool_veyra::VeyraIpIntel;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::HashMap;
use url::Url;

use crate::{
    KlyroState,
    cache::{CachedDomain, CachedLink},
    config::normalize_domain_host,
    core::{
        TestVariant, construct_url_with_utm, extract_query_map, extract_referer_domain,
        html_escape, is_reserved_key_global, is_safe_redirect_url, is_unsupported_key,
        merge_incoming_query_params, normalize_lookup_key, parse_user_agent, pick_geo_target,
        resolve_ab_test_url, sanitize_utm_fields, verify_password,
    },
    geo::{connect_ip_from_extensions, extract_client_ip, hash_visitor_ip, lookup_geo},
    webhooks,
};

#[derive(Deserialize)]
struct UnlockForm {
    password: String,
}

pub async fn handle_short_domain_request(st: KlyroState, req: Request) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(normalize_domain_host)
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| st.cfg.default_domain.clone());

    let raw_path = req.uri().path().to_string();
    let method = req.method().clone();
    if method == Method::GET && raw_path == "/health" {
        return axum::Json(json!({ "status": "ok", "service": "klyro", "version": crate::VERSION }))
            .into_response();
    }
    serve_redirect(&st, &host, &raw_path, req).await
}

pub async fn handle_fallback_redirect(
    axum::extract::State(st): axum::extract::State<KlyroState>,
    raw_path: String,
    req: Request,
) -> Response {
    let domain = st.cfg.default_domain.clone();
    serve_redirect(&st, &domain, &raw_path, req).await
}

async fn serve_redirect(st: &KlyroState, domain: &str, raw_path: &str, req: Request) -> Response {
    let decoded_path = percent_decode_path(raw_path);
    let dom_meta = load_domain_meta(st, domain).await;
    let case_sensitive = dom_meta.as_ref().is_some_and(|d| d.case_sensitive);
    let (key, inspect_mode) = normalize_lookup_key(&decoded_path, case_sensitive);

    if key == "robots.txt" {
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"))],
            "User-agent: *\nDisallow:\n",
        )
            .into_response();
    }
    if key == "favicon.ico" {
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, HeaderValue::from_static("image/svg+xml; charset=utf-8")),
                (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400")),
            ],
            include_str!("../../../../web/tools/klyro-mark.svg"),
        )
            .into_response();
    }
    if is_unsupported_key(&key) || is_reserved_key_global(&key) {
        return render_not_found(domain, dom_meta.as_ref());
    }

    let link = match lookup_link(st, domain, &key).await {
        Some(l) => l,
        None => {
            if key == "_root"
                && let Some(placeholder) = dom_meta
                    .as_ref()
                    .and_then(|d| d.placeholder_url.as_deref())
                    .filter(|u| is_safe_redirect_url(u))
            {
                return Redirect::to(placeholder).into_response();
            }
            if key == "_root" {
                return render_short_domain_home(domain);
            }
            return render_not_found(domain, dom_meta.as_ref());
        }
    };

    if link.disabled_at.is_some() {
        return render_status_page(
            StatusCode::GONE,
            "Link Disabled",
            "Link ini telah dinonaktifkan sementara oleh pemilik workspace.",
            domain,
        );
    }

    if let Some(exp) = link.expires_at
        && exp <= Utc::now()
    {
        if let Some(target) = link
            .expired_url
            .as_deref()
            .or_else(|| dom_meta.as_ref().and_then(|d| d.expired_url.as_deref()))
            .filter(|u| is_safe_redirect_url(u))
        {
            return no_cache_redirect(target, false);
        }
        return render_status_page(
            StatusCode::GONE,
            "Link Expired",
            "Masa berlaku short link ini sudah berakhir.",
            domain,
        );
    }

    if inspect_mode {
        return render_inspect_page(&link);
    }

    let (parts, body) = req.into_parts();
    let method = parts.method.clone();
    let query = parts.uri.query().map(str::to_string);
    let headers = parts.headers.clone();
    let connect_ip = connect_ip_from_extensions(&parts.extensions);

    if let Some(pw_hash) = link.password_hash.as_deref() {
        if method == Method::POST {
            let bytes = axum::body::to_bytes(body, 16 * 1024).await.unwrap_or_default();
            let ct = headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let submitted = if ct.contains("application/json") {
                serde_json::from_slice::<UnlockForm>(&bytes)
                    .ok()
                    .map(|f| f.password)
            } else {
                url::form_urlencoded::parse(&bytes)
                    .find(|(k, _)| k == "password")
                    .map(|(_, v)| v.into_owned())
            };
            let ok = submitted
                .as_deref()
                .is_some_and(|pw| verify_password(pw, pw_hash));
            if !ok {
                return render_password_prompt(&link, Some("Kata sandi tidak sesuai."));
            }
        } else {
            return render_password_prompt(&link, None);
        }
    } else {
        drop(body);
    }

    let ua_str = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let ua = parse_user_agent(ua_str, method == Method::HEAD);

    if link.proxy && ua.is_bot {
        return render_og_proxy_page(&link);
    }

    let client_ip = extract_client_ip(&headers, connect_ip, st.cfg.trust_proxy);

    let mut base_target = if ua.os == "iOS"
        && let Some(ios) = link.ios_url.as_deref().filter(|u| is_safe_redirect_url(u))
    {
        ios.to_string()
    } else if ua.os == "Android"
        && let Some(android) = link.android_url.as_deref().filter(|u| is_safe_redirect_url(u))
    {
        android.to_string()
    } else {
        link.url.clone()
    };

    let mut pre_geo: Option<VeyraIpIntel> = None;
    if base_target == link.url
        && let Some(geo_map) = link.geo_map.as_ref().filter(|m| !m.is_empty())
    {
        pre_geo = lookup_geo(&st.veyra, client_ip.as_deref(), 150).await;
        if let Some(geo_target) = pick_geo_target(
            Some(geo_map),
            pre_geo.as_ref().and_then(|g| g.country_code.as_deref()),
        ) {
            base_target = geo_target;
        }
    }

    if base_target == link.url
        && !link.test_variants.is_empty()
        && let Some(ab_target) = resolve_ab_test_url(
            &link.test_variants,
            link.test_completed,
            rand::random::<f64>(),
        )
    {
        base_target = ab_target;
    }

    let with_utm = construct_url_with_utm(&base_target, &link.utm);
    let final_url = merge_incoming_query_params(&with_utm, query.as_deref());
    if !is_safe_redirect_url(&final_url) {
        return render_status_page(
            StatusCode::BAD_REQUEST,
            "Unsafe Redirect Blocked",
            "URL tujuan tidak menggunakan skema http/https yang valid.",
            domain,
        );
    }

    let query_map = extract_query_map(query.as_deref());
    let skip_track = query_map.contains_key("klyro-no-track")
        || query_map.contains_key("dub-no-track")
        || method == Method::HEAD;

    if !skip_track {
        spawn_record_click(
            st.clone(),
            link.clone(),
            client_ip,
            pre_geo,
            ua,
            headers,
            query_map,
            final_url.clone(),
        );
    }

    no_cache_redirect(&final_url, link.do_index)
}

#[allow(clippy::too_many_arguments)]
fn spawn_record_click(
    st: KlyroState,
    link: CachedLink,
    client_ip: Option<String>,
    pre_geo: Option<VeyraIpIntel>,
    ua: crate::core::ParsedUserAgent,
    headers: HeaderMap,
    query_map: std::collections::BTreeMap<String, String>,
    target_url: String,
) {
    tokio::spawn(async move {
        let geo = match pre_geo {
            Some(g) => Some(g),
            None => lookup_geo(&st.veyra, client_ip.as_deref(), 800).await,
        };
        let ip_hash = hash_visitor_ip(&st.cfg.secret_key, client_ip.as_deref());
        let referer = headers
            .get(header::REFERER)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(1024).collect::<String>());
        let referer_domain = extract_referer_domain(referer.as_deref());
        let is_qr = query_map.get("qr").map(String::as_str) == Some("1");

        let utm_source = query_map
            .get("utm_source")
            .cloned()
            .or_else(|| link.utm.utm_source.clone());
        let utm_medium = query_map
            .get("utm_medium")
            .cloned()
            .or_else(|| link.utm.utm_medium.clone());
        let utm_campaign = query_map
            .get("utm_campaign")
            .cloned()
            .or_else(|| link.utm.utm_campaign.clone());

        let country = geo
            .as_ref()
            .and_then(|g| g.country_code.clone().or_else(|| g.country.clone()));
        let region = geo.as_ref().and_then(|g| g.subdivision.clone());
        let city = geo.as_ref().and_then(|g| g.city.clone());
        let asn = geo.as_ref().and_then(|g| g.asn.clone());
        let isp = geo.as_ref().and_then(|g| g.asn_org.clone());

        let ins = sqlx::query(
            "INSERT INTO klyro_clicks
             (link_id, domain, key, ip_hash, country, region, city, asn, isp,
              device, os, browser, referer, referer_domain, utm_source, utm_medium, utm_campaign,
              is_qr, is_bot, target_url)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20)",
        )
        .bind(link.id)
        .bind(&link.domain)
        .bind(&link.key)
        .bind(&ip_hash)
        .bind(&country)
        .bind(&region)
        .bind(&city)
        .bind(&asn)
        .bind(&isp)
        .bind(ua.device)
        .bind(ua.os)
        .bind(ua.browser)
        .bind(&referer)
        .bind(&referer_domain)
        .bind(&utm_source)
        .bind(&utm_medium)
        .bind(&utm_campaign)
        .bind(is_qr)
        .bind(ua.is_bot)
        .bind(&target_url)
        .execute(&st.db)
        .await;

        if let Err(err) = ins {
            tracing::warn!(error = %err, link_id = %link.id, "failed to record klyro click");
            return;
        }

        let _ = sqlx::query(
            "UPDATE klyro_links
             SET clicks = clicks + 1, last_clicked_at = now()
             WHERE id = $1",
        )
        .bind(link.id)
        .execute(&st.db)
        .await;

        webhooks::spawn_dispatch(
            st.db.clone(),
            st.http.clone(),
            "link.clicked",
            json!({
                "link_id": link.id,
                "domain": link.domain,
                "key": link.key,
                "target_url": target_url,
                "country": country,
                "city": city,
                "device": ua.device,
                "os": ua.os,
                "browser": ua.browser,
                "is_qr": is_qr,
            }),
        );
    });
}

async fn load_domain_meta(st: &KlyroState, domain: &str) -> Option<CachedDomain> {
    if let Some(d) = st.cache.get_domain(domain) {
        return Some(d);
    }
    let row = sqlx::query(
        "SELECT id, slug, is_primary, verified, placeholder_url, expired_url, not_found_url, case_sensitive
         FROM klyro_domains
         WHERE lower(slug) = lower($1)
         LIMIT 1",
    )
    .bind(domain)
    .fetch_optional(&st.db)
    .await
    .ok()
    .flatten()?;

    let d = CachedDomain {
        id: row.get("id"),
        slug: row.get("slug"),
        is_primary: row.get("is_primary"),
        verified: row.get("verified"),
        placeholder_url: row.get("placeholder_url"),
        expired_url: row.get("expired_url"),
        not_found_url: row.get("not_found_url"),
        case_sensitive: row.get("case_sensitive"),
    };
    st.cache.upsert_domain(d.clone());
    Some(d)
}

async fn lookup_link(st: &KlyroState, domain: &str, key: &str) -> Option<CachedLink> {
    if let Some(cached) = st.cache.get_link(domain, key) {
        return Some(cached);
    }
    let row = sqlx::query(
        "SELECT id, domain, key, url, title, description, image, proxy, do_index,
                disabled_at, expires_at, expired_url, password_hash, ios_url, android_url,
                geo_json, test_variants, test_completed_at,
                utm_source, utm_medium, utm_campaign, utm_term, utm_content, utm_ref,
                public_stats, clicks
         FROM klyro_links
         WHERE lower(domain) = lower($1) AND key = $2 AND archived = FALSE
         LIMIT 1",
    )
    .bind(domain)
    .bind(key)
    .fetch_optional(&st.db)
    .await
    .ok()
    .flatten()?;

    let geo_map: Option<HashMap<String, String>> = row
        .get::<Option<Value>, _>("geo_json")
        .and_then(|v| serde_json::from_value(v).ok());
    let test_variants: Vec<TestVariant> = row
        .get::<Option<Value>, _>("test_variants")
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let test_completed = row
        .get::<Option<DateTime<Utc>>, _>("test_completed_at")
        .is_some_and(|t| t <= Utc::now());

    let link = CachedLink {
        id: row.get("id"),
        domain: row.get("domain"),
        key: row.get("key"),
        url: row.get("url"),
        title: row.get("title"),
        description: row.get("description"),
        image: row.get("image"),
        proxy: row.get("proxy"),
        do_index: row.get("do_index"),
        disabled_at: row.get("disabled_at"),
        expires_at: row.get("expires_at"),
        expired_url: row.get("expired_url"),
        password_hash: row.get("password_hash"),
        ios_url: row.get("ios_url"),
        android_url: row.get("android_url"),
        geo_map,
        test_variants,
        test_completed,
        utm: sanitize_utm_fields(
            row.get("utm_source"),
            row.get("utm_medium"),
            row.get("utm_campaign"),
            row.get("utm_term"),
            row.get("utm_content"),
            row.get("utm_ref"),
        ),
        public_stats: row.get("public_stats"),
        clicks: row.get("clicks"),
    };
    st.cache.put_link(link.clone());
    Some(link)
}

fn no_cache_redirect(target: &str, do_index: bool) -> Response {
    let mut res = match HeaderValue::try_from(target) {
        Ok(loc) => (StatusCode::FOUND, [(header::LOCATION, loc)]).into_response(),
        Err(_) => Redirect::to(target).into_response(),
    };
    let h = res.headers_mut();
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache, no-store"),
    );
    if !do_index {
        h.insert("x-robots-tag", HeaderValue::from_static("noindex, nofollow"));
    }
    res
}

fn percent_decode_path(raw: &str) -> String {
    let mut bytes = Vec::with_capacity(raw.len());
    let src = raw.as_bytes();
    let mut i = 0;
    while i < src.len() {
        if src[i] == b'%'
            && i + 2 < src.len()
            && let (Some(h), Some(l)) = (hex_val(src[i + 1]), hex_val(src[i + 2]))
        {
            bytes.push((h << 4) | l);
            i += 3;
            continue;
        }
        bytes.push(src[i]);
        i += 1;
    }
    String::from_utf8(bytes).unwrap_or_else(|_| raw.to_string())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn render_not_found(domain: &str, dom_meta: Option<&CachedDomain>) -> Response {
    if let Some(target) = dom_meta
        .and_then(|d| d.not_found_url.as_deref())
        .filter(|u| is_safe_redirect_url(u))
    {
        return no_cache_redirect(target, false);
    }
    render_status_page(
        StatusCode::NOT_FOUND,
        "Short Link Tidak Ditemukan",
        "Periksa kembali slug atau hubungi pemilik link yang membagikan tautan ini.",
        domain,
    )
}

fn render_short_domain_home(domain: &str) -> Response {
    let safe_dom = html_escape(domain);
    let html = format!(
        r#"<!doctype html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Klyro · {safe_dom}</title>
  <style>
    :root {{ color-scheme: light dark; --bg: #F6F5F0; --surface: #FFFFFF; --ink: #131312; --muted: #5F5E58; --line: #E2DFD5; --accent: #D93860; }}
    @media (prefers-color-scheme: dark) {{ :root {{ --bg: #101211; --surface: #181B19; --ink: #F2F0E8; --muted: #A2A096; --line: #2B2F2C; --accent: #F46B8B; }} }}
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; min-height: 100vh; display: grid; place-items: center; padding: 24px; background: var(--bg); color: var(--ink); font-family: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }}
    .card {{ width: min(440px, 100%); background: var(--surface); border: 1px solid var(--line); border-radius: 14px; padding: 28px; text-align: center; box-shadow: 0 18px 40px rgba(0,0,0,0.08); }}
    .tag {{ display: inline-flex; padding: 4px 10px; border-radius: 999px; border: 1px solid color-mix(in srgb, var(--accent) 35%, transparent); color: var(--accent); font-size: 12px; font-weight: 600; }}
    h1 {{ margin: 14px 0 6px; font-size: 22px; }}
    p {{ margin: 0 0 18px; color: var(--muted); font-size: 14px; line-height: 1.55; }}
    a.btn {{ display: inline-flex; align-items: center; justify-content: center; height: 38px; padding: 0 18px; border-radius: 8px; background: var(--accent); color: #fff; font-size: 13px; font-weight: 600; text-decoration: none; }}
  </style>
</head>
<body>
  <main class="card">
    <span class="tag">Klyro · {safe_dom}</span>
    <h1>One link. Anywhere.</h1>
    <p>Domain short link resmi Orbit aktif. Tambahkan slug setelah garis miring untuk menuju tujuan, atau kelola tautan dari dashboard Orbit.</p>
    <a class="btn" href="https://orbit.circleit.dev/tools/klyro/">Buka Klyro Dashboard</a>
  </main>
</body>
</html>"#
    );
    (StatusCode::OK, Html(html)).into_response()
}

fn render_status_page(status: StatusCode, title: &str, detail: &str, domain: &str) -> Response {
    let safe_title = html_escape(title);
    let safe_detail = html_escape(detail);
    let safe_dom = html_escape(domain);
    let html = format!(
        r#"<!doctype html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{safe_title} · Klyro</title>
  <style>
    :root {{ color-scheme: light dark; --bg: #F6F5F0; --surface: #FFFFFF; --ink: #131312; --muted: #5F5E58; --line: #E2DFD5; --accent: #D93860; }}
    @media (prefers-color-scheme: dark) {{ :root {{ --bg: #101211; --surface: #181B19; --ink: #F2F0E8; --muted: #A2A096; --line: #2B2F2C; --accent: #F46B8B; }} }}
    body {{ margin: 0; min-height: 100vh; display: grid; place-items: center; padding: 24px; background: var(--bg); color: var(--ink); font-family: system-ui, -apple-system, sans-serif; }}
    .card {{ width: min(440px, 100%); background: var(--surface); border: 1px solid var(--line); border-radius: 14px; padding: 28px; }}
    .code {{ color: var(--accent); font-size: 12px; font-weight: 700; letter-spacing: 0.04em; text-transform: uppercase; }}
    h1 {{ margin: 10px 0 8px; font-size: 20px; }}
    p {{ margin: 0; color: var(--muted); font-size: 14px; line-height: 1.55; }}
  </style>
</head>
<body>
  <main class="card">
    <div class="code">{safe_dom} · HTTP {status_code}</div>
    <h1>{safe_title}</h1>
    <p>{safe_detail}</p>
  </main>
</body>
</html>"#,
        status_code = status.as_u16()
    );
    (status, Html(html)).into_response()
}

fn render_password_prompt(link: &CachedLink, error: Option<&str>) -> Response {
    let safe_short = html_escape(&format!("{}/{}", link.domain, link.key));
    let err_html = error
        .map(|e| format!(r#"<p class="err">{}</p>"#, html_escape(e)))
        .unwrap_or_default();
    let status = if error.is_some() {
        StatusCode::UNAUTHORIZED
    } else {
        StatusCode::OK
    };
    let html = format!(
        r#"<!doctype html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Link Terlindungi · Klyro</title>
  <style>
    :root {{ color-scheme: light dark; --bg: #F6F5F0; --surface: #FFFFFF; --ink: #131312; --muted: #5F5E58; --line: #E2DFD5; --accent: #D93860; --err: #C93A3A; }}
    @media (prefers-color-scheme: dark) {{ :root {{ --bg: #101211; --surface: #181B19; --ink: #F2F0E8; --muted: #A2A096; --line: #2B2F2C; --accent: #F46B8B; --err: #E46868; }} }}
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; min-height: 100vh; display: grid; place-items: center; padding: 24px; background: var(--bg); color: var(--ink); font-family: system-ui, -apple-system, sans-serif; }}
    .card {{ width: min(420px, 100%); background: var(--surface); border: 1px solid var(--line); border-radius: 14px; padding: 28px; }}
    .pill {{ font-size: 12px; color: var(--accent); font-weight: 600; }}
    h1 {{ margin: 10px 0 8px; font-size: 20px; }}
    p {{ margin: 0 0 16px; font-size: 13.5px; color: var(--muted); }}
    .err {{ color: var(--err); font-weight: 600; margin-bottom: 12px; }}
    input {{ width: 100%; height: 40px; padding: 0 12px; border-radius: 8px; border: 1px solid var(--line); background: transparent; color: var(--ink); font-size: 14px; margin-bottom: 12px; }}
    button {{ width: 100%; height: 40px; border: 0; border-radius: 8px; background: var(--accent); color: #fff; font-size: 14px; font-weight: 600; cursor: pointer; }}
  </style>
</head>
<body>
  <main class="card">
    <div class="pill">{safe_short}</div>
    <h1>Masukkan kata sandi</h1>
    <p>Tautan ini dilindungi kata sandi sebelum membuka tujuan akhir.</p>
    {err_html}
    <form method="post">
      <input type="password" name="password" placeholder="Kata sandi..." autofocus required />
      <button type="submit">Buka Tautan</button>
    </form>
  </main>
</body>
</html>"#
    );
    (status, Html(html)).into_response()
}

fn render_inspect_page(link: &CachedLink) -> Response {
    let safe_short = html_escape(&format!("{}/{}", link.domain, link.key));
    let safe_dest = html_escape(&link.url);
    let dest_host = Url::parse(&link.url)
        .ok()
        .and_then(|u| u.host_str().map(html_escape))
        .unwrap_or_else(|| safe_dest.clone());
    let title = link
        .title
        .as_deref()
        .map(html_escape)
        .unwrap_or_else(|| dest_host.clone());
    let desc = link
        .description
        .as_deref()
        .map(html_escape)
        .unwrap_or_else(|| "Pratinjau tujuan aman sebelum dialihkan oleh Klyro.".to_string());
    let stats_line = if link.public_stats {
        format!(r#"<div class="stat">Total klik tercatat: <strong>{}</strong></div>"#, link.clicks)
    } else {
        String::new()
    };
    let open_href = html_escape(&format!("https://{}/{}", link.domain, link.key));

    let html = format!(
        r#"<!doctype html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Inspect {safe_short} · Klyro</title>
  <style>
    :root {{ color-scheme: light dark; --bg: #F6F5F0; --surface: #FFFFFF; --ink: #131312; --muted: #5F5E58; --line: #E2DFD5; --accent: #D93860; }}
    @media (prefers-color-scheme: dark) {{ :root {{ --bg: #101211; --surface: #181B19; --ink: #F2F0E8; --muted: #A2A096; --line: #2B2F2C; --accent: #F46B8B; }} }}
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; min-height: 100vh; display: grid; place-items: center; padding: 24px; background: var(--bg); color: var(--ink); font-family: system-ui, -apple-system, sans-serif; }}
    .card {{ width: min(540px, 100%); background: var(--surface); border: 1px solid var(--line); border-radius: 14px; padding: 28px; }}
    .badge {{ display: inline-flex; padding: 4px 10px; border-radius: 999px; border: 1px solid color-mix(in srgb, var(--accent) 35%, transparent); color: var(--accent); font-size: 12px; font-weight: 600; }}
    h1 {{ margin: 12px 0 6px; font-size: 20px; }}
    p {{ margin: 0 0 14px; color: var(--muted); font-size: 13.5px; line-height: 1.5; }}
    .dest {{ padding: 12px; border-radius: 8px; border: 1px solid var(--line); font-family: ui-monospace, SFMono-Regular, monospace; font-size: 12.5px; word-break: break-all; margin-bottom: 14px; }}
    .stat {{ font-size: 12.5px; color: var(--muted); margin-bottom: 16px; }}
    a.btn {{ display: inline-flex; align-items: center; justify-content: center; height: 38px; padding: 0 16px; border-radius: 8px; background: var(--accent); color: #fff; font-size: 13px; font-weight: 600; text-decoration: none; }}
  </style>
</head>
<body>
  <main class="card">
    <span class="badge">Inspect · {safe_short}</span>
    <h1>{title}</h1>
    <p>{desc}</p>
    <div class="dest">{safe_dest}</div>
    {stats_line}
    <a class="btn" href="{open_href}" rel="noopener noreferrer">Lanjutkan ke Tujuan</a>
  </main>
</body>
</html>"#
    );
    (StatusCode::OK, Html(html)).into_response()
}

fn render_og_proxy_page(link: &CachedLink) -> Response {
    let safe_title = html_escape(link.title.as_deref().unwrap_or(&link.domain));
    let safe_desc = html_escape(link.description.as_deref().unwrap_or("One link. Anywhere."));
    let safe_url = html_escape(&link.url);
    let image_meta = link
        .image
        .as_deref()
        .filter(|u| is_safe_redirect_url(u))
        .map(|u| {
            let esc = html_escape(u);
            format!(
                r#"<meta property="og:image" content="{esc}" /><meta name="twitter:image" content="{esc}" />"#
            )
        })
        .unwrap_or_default();

    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <title>{safe_title}</title>
  <meta name="description" content="{safe_desc}" />
  <meta property="og:type" content="website" />
  <meta property="og:title" content="{safe_title}" />
  <meta property="og:description" content="{safe_desc}" />
  <meta property="og:url" content="{safe_url}" />
  <meta name="twitter:card" content="summary_large_image" />
  <meta name="twitter:title" content="{safe_title}" />
  <meta name="twitter:description" content="{safe_desc}" />
  {image_meta}
  <meta http-equiv="refresh" content="0;url={safe_url}" />
</head>
<body>
  <p>Redirecting to <a href="{safe_url}">{safe_url}</a>…</p>
</body>
</html>"#
    );
    let mut res = (StatusCode::OK, Html(html)).into_response();
    if !link.do_index {
        res.headers_mut()
            .insert("x-robots-tag", HeaderValue::from_static("noindex, nofollow"));
    }
    res
}
