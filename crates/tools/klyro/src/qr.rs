use axum::{
    extract::Query,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use qrcode::{QrCode, render::svg};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct QrQuery {
    pub url: String,
    pub size: Option<u32>,
    pub fg: Option<String>,
    pub bg: Option<String>,
    pub margin: Option<u32>,
    pub hide_bg: Option<bool>,
}

fn clean_hex_color(raw: Option<&str>, fallback: &'static str) -> String {
    let Some(s) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return fallback.to_string();
    };
    let hex_part = s.strip_prefix('#').unwrap_or(s);
    if (hex_part.len() == 6 || hex_part.len() == 3)
        && hex_part.chars().all(|c| c.is_ascii_hexdigit())
    {
        format!("#{hex_part}")
    } else {
        fallback.to_string()
    }
}

pub fn render_qr_svg(
    url: &str,
    size: u32,
    fg: &str,
    bg: &str,
    quiet_zone: bool,
) -> Result<String, String> {
    let qr = QrCode::new(url.as_bytes()).map_err(|e| format!("QR encode error: {e}"))?;
    let px = size.clamp(128, 1024);
    let out = qr
        .render::<svg::Color>()
        .min_dimensions(px, px)
        .quiet_zone(quiet_zone)
        .dark_color(svg::Color(fg))
        .light_color(svg::Color(bg))
        .build();
    Ok(out)
}

pub async fn get_qr(Query(q): Query<QrQuery>) -> Response {
    let target = q.url.trim();
    if target.is_empty() || target.len() > 2048 || !crate::core::is_safe_redirect_url(target) {
        return (
            StatusCode::BAD_REQUEST,
            [(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"))],
            "Invalid url query parameter",
        )
            .into_response();
    }

    let size = q.size.unwrap_or(320).clamp(128, 1024);
    let fg = clean_hex_color(q.fg.as_deref(), "#0F172A");
    let bg = if q.hide_bg.unwrap_or(false) {
        "transparent".to_string()
    } else {
        clean_hex_color(q.bg.as_deref(), "#FFFFFF")
    };
    let quiet_zone = q.margin.unwrap_or(2) > 0;

    match render_qr_svg(target, size, &fg, &bg, quiet_zone) {
        Ok(svg_doc) => (
            StatusCode::OK,
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("image/svg+xml; charset=utf-8"),
                ),
                (
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("public, max-age=86400"),
                ),
            ],
            svg_doc,
        )
            .into_response(),
        Err(msg) => (StatusCode::BAD_REQUEST, msg).into_response(),
    }
}
