use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, TimeZone, Utc};
use sqlx::{Postgres, QueryBuilder};

use crate::common::ApiError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterOp {
    Eq,
    Neq,
    Contains,
    NotContains,
    Regex,
    NotRegex,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterRule {
    pub field: String,
    pub table: &'static str,
    pub column: &'static str,
    pub op: FilterOp,
    pub values: Vec<String>,
}

/// Parsed Umami analytics query string across `stats`, `pageviews`, `metrics`, `breakdown`, `sessions`, `events`.
#[derive(Debug, Clone)]
pub struct AnalyticsQuery {
    pub start_date: DateTime<Utc>,
    pub end_date: DateTime<Utc>,
    pub unit: &'static str,
    pub timezone: String,
    pub compare: Option<String>,
    pub metric_type: Option<String>,
    pub search: Option<String>,
    pub limit: i64,
    pub offset: i64,
    pub page: i64,
    pub page_size: i64,
    pub exclude_bounce: bool,
    pub fields: Vec<String>,
    pub event_type_filter: Option<i32>,
    pub filters: Vec<FilterRule>,
}

impl AnalyticsQuery {
    pub fn from_map(params: &HashMap<String, String>) -> Result<Self, ApiError> {
        let now = Utc::now();
        let default_start = now - Duration::hours(24);
        let start_date = parse_epoch_ms(params.get("startAt").map(String::as_str))?.unwrap_or(default_start);
        let end_date = parse_epoch_ms(params.get("endAt").map(String::as_str))?.unwrap_or(now);
        if end_date < start_date {
            return Err(ApiError::bad_request("endAt must be >= startAt"));
        }

        let unit = sanitize_unit(params.get("unit").map(String::as_str));
        let timezone = sanitize_timezone(params.get("timezone").map(String::as_str));
        let compare = params
            .get("compare")
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| matches!(s.as_str(), "prev" | "yoy"));
        let metric_type = params
            .get("type")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let search = params
            .get("search")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let limit = params
            .get("limit")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(500)
            .clamp(1, 10_000);
        let offset = params
            .get("offset")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0)
            .max(0);
        let page = params
            .get("page")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(1)
            .max(1);
        let page_size = params
            .get("pageSize")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(20)
            .clamp(1, 500);
        let exclude_bounce = params.get("excludeBounce").is_some_and(|v| v == "true" || v == "1");

        let fields = params
            .get("fields")
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default();

        let event_type_filter = params
            .get("eventType")
            .and_then(|v| v.strip_prefix("eq.").unwrap_or(v).parse::<i32>().ok());

        let mut filters = Vec::new();
        for (key, raw_val) in params {
            if raw_val.trim().is_empty() {
                continue;
            }
            if let Some(rule) = parse_filter_rule(key, raw_val) {
                filters.push(rule);
            }
        }
        filters.sort_by(|a, b| a.field.cmp(&b.field));

        Ok(Self {
            start_date,
            end_date,
            unit,
            timezone,
            compare,
            metric_type,
            search,
            limit,
            offset,
            page,
            page_size,
            exclude_bounce,
            fields,
            event_type_filter,
            filters,
        })
    }

    pub fn needs_session_join(&self) -> bool {
        self.filters.iter().any(|f| f.table == "session")
            || self
                .metric_type
                .as_deref()
                .is_some_and(|t| map_column(t).is_some_and(|(tbl, _)| tbl == "session"))
            || self
                .fields
                .iter()
                .any(|f| map_column(f).is_some_and(|(tbl, _)| tbl == "session"))
    }
}

fn parse_epoch_ms(raw: Option<&str>) -> Result<Option<DateTime<Utc>>, ApiError> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let ms = s
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request(format!("Invalid epoch timestamp '{s}'")))?;
    let dt =
        DateTime::<Utc>::from_timestamp_millis(ms).ok_or_else(|| ApiError::bad_request("Timestamp out of range"))?;
    Ok(Some(dt))
}

/// Map Umami public field names to `(table_alias, column_name)` on Postgres.
pub fn map_column(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "browser" => Some(("session", "browser")),
        "os" => Some(("session", "os")),
        "device" => Some(("session", "device")),
        "country" => Some(("session", "country")),
        "region" => Some(("session", "region")),
        "city" => Some(("session", "city")),
        "language" => Some(("session", "language")),
        "screen" => Some(("session", "screen")),
        "distinctId" => Some(("session", "distinct_id")),

        "path" | "url" | "entry" | "exit" => Some(("website_event", "url_path")),
        "query" => Some(("website_event", "url_query")),
        "referrer" => Some(("website_event", "referrer_domain")),
        "referrerPath" => Some(("website_event", "referrer_path")),
        "referrerQuery" => Some(("website_event", "referrer_query")),
        "domain" | "hostname" => Some(("website_event", "hostname")),
        "title" => Some(("website_event", "page_title")),
        "event" | "eventName" => Some(("website_event", "event_name")),
        "tag" => Some(("website_event", "tag")),
        "utmSource" => Some(("website_event", "utm_source")),
        "utmMedium" => Some(("website_event", "utm_medium")),
        "utmCampaign" => Some(("website_event", "utm_campaign")),
        "utmContent" => Some(("website_event", "utm_content")),
        "utmTerm" => Some(("website_event", "utm_term")),
        "gclid" => Some(("website_event", "gclid")),
        "fbclid" => Some(("website_event", "fbclid")),
        "msclkid" => Some(("website_event", "msclkid")),
        "ttclid" => Some(("website_event", "ttclid")),
        "liFatId" => Some(("website_event", "li_fat_id")),
        "twclid" => Some(("website_event", "twclid")),
        _ => None,
    }
}

pub fn parse_filter_rule(key: &str, raw: &str) -> Option<FilterRule> {
    let (table, column) = map_column(key)?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (op, rest) = if let Some(r) = trimmed.strip_prefix("eq.") {
        (FilterOp::Eq, r)
    } else if let Some(r) = trimmed.strip_prefix("neq.") {
        (FilterOp::Neq, r)
    } else if let Some(r) = trimmed.strip_prefix("c.") {
        (FilterOp::Contains, r)
    } else if let Some(r) = trimmed.strip_prefix("dnc.") {
        (FilterOp::NotContains, r)
    } else if let Some(r) = trimmed.strip_prefix("re.") {
        (FilterOp::Regex, r)
    } else if let Some(r) = trimmed.strip_prefix("nre.") {
        (FilterOp::NotRegex, r)
    } else {
        (FilterOp::Eq, trimmed)
    };

    let values = match op {
        FilterOp::Eq | FilterOp::Neq => rest
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect(),
        _ => vec![rest.to_string()],
    };
    if values.is_empty() {
        return None;
    }

    Some(FilterRule {
        field: key.to_string(),
        table,
        column,
        op,
        values,
    })
}

pub fn sanitize_unit(raw: Option<&str>) -> &'static str {
    match raw.map(str::trim).unwrap_or("day") {
        "minute" => "minute",
        "hour" => "hour",
        "day" => "day",
        "month" => "month",
        "year" => "year",
        _ => "day",
    }
}

pub fn sanitize_timezone(raw: Option<&str>) -> String {
    let candidate = raw.map(str::trim).unwrap_or("UTC");
    if !candidate.is_empty()
        && candidate.len() <= 64
        && candidate
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'/' | b'+' | b'-'))
    {
        candidate.to_string()
    } else {
        "UTC".to_string()
    }
}

/// Match Umami `getCompareDate` (`prev` | `yoy`).
pub fn compare_range(compare: &str, start: DateTime<Utc>, end: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    if compare.eq_ignore_ascii_case("yoy") {
        let prev_start = shift_year_back(start);
        let prev_end = shift_year_back(end);
        return (prev_start, prev_end);
    }
    let span = end.signed_duration_since(start);
    (start - span, start)
}

fn shift_year_back(dt: DateTime<Utc>) -> DateTime<Utc> {
    dt.with_year(dt.year() - 1).unwrap_or_else(|| {
        Utc.with_ymd_and_hms(dt.year() - 1, 2, 28, dt.hour(), dt.minute(), dt.second())
            .single()
            .unwrap_or_else(|| dt - Duration::days(365))
    })
}

use chrono::Timelike;

/// Generate Postgres `to_char(date_trunc(...), ...)` SQL matching Umami `DATE_FORMATS`.
pub fn date_trunc_sql(column: &str, unit: &str, timezone: &str) -> String {
    let format = match unit {
        "minute" => r#"YYYY-MM-DD"T"HH24:MI:00"Z""#,
        "hour" => r#"YYYY-MM-DD"T"HH24:00:00"Z""#,
        "month" => r#"YYYY-MM-01"T"HH24:00:00"Z""#,
        "year" => r#"YYYY-01-01"T"HH24:00:00"Z""#,
        _ => r#"YYYY-MM-DD"T"HH24:00:00"Z""#,
    };
    let tz = sanitize_timezone(Some(timezone));
    format!("to_char(date_trunc('{unit}', {column} AT TIME ZONE '{tz}'), '{format}')")
}

/// Push parameterized filter clauses onto a `QueryBuilder` using whitelisted `table.column` names.
pub fn push_event_filters<'a>(qb: &mut QueryBuilder<'a, Postgres>, q: &'a AnalyticsQuery) {
    if let Some(et) = q.event_type_filter {
        qb.push(" AND website_event.event_type = ");
        qb.push_bind(et);
    }

    for rule in &q.filters {
        let qual = format!("{}.{}", rule.table, rule.column);
        match rule.op {
            FilterOp::Eq => {
                qb.push(format!(" AND {qual} = ANY("));
                qb.push_bind(rule.values.clone());
                qb.push(")");
            }
            FilterOp::Neq => {
                qb.push(format!(" AND coalesce({qual}, '') != ALL("));
                qb.push_bind(rule.values.clone());
                qb.push(")");
            }
            FilterOp::Contains => {
                let pat = format!("%{}%", rule.values[0]);
                qb.push(format!(" AND {qual} ILIKE "));
                qb.push_bind(pat);
            }
            FilterOp::NotContains => {
                let pat = format!("%{}%", rule.values[0]);
                qb.push(format!(" AND coalesce({qual}, '') NOT ILIKE "));
                qb.push_bind(pat);
            }
            FilterOp::Regex => {
                qb.push(format!(" AND {qual} ~* "));
                qb.push_bind(rule.values[0].clone());
            }
            FilterOp::NotRegex => {
                qb.push(format!(" AND coalesce({qual}, '') !~* "));
                qb.push_bind(rule.values[0].clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_filter_operators_and_whitelists_columns() {
        let r1 = parse_filter_rule("path", "eq./,/pricing").expect("path rule");
        assert_eq!(r1.table, "website_event");
        assert_eq!(r1.column, "url_path");
        assert_eq!(r1.op, FilterOp::Eq);
        assert_eq!(r1.values, vec!["/", "/pricing"]);

        let r2 = parse_filter_rule("country", "neq.US,CA").expect("country rule");
        assert_eq!(r2.table, "session");
        assert_eq!(r2.op, FilterOp::Neq);

        let r3 = parse_filter_rule("browser", "c.chrome").expect("browser rule");
        assert_eq!(r3.op, FilterOp::Contains);
        assert_eq!(r3.values, vec!["chrome"]);

        assert!(parse_filter_rule("drop_table_evil", "eq.1").is_none());
    }

    #[test]
    fn sanitizes_units_timezones_and_compare_ranges() {
        assert_eq!(sanitize_unit(Some("hour")), "hour");
        assert_eq!(sanitize_unit(Some("'; DROP TABLE")), "day");
        assert_eq!(sanitize_timezone(Some("Asia/Jakarta")), "Asia/Jakarta");
        assert_eq!(sanitize_timezone(Some("UTC'; --")), "UTC");

        let start = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 6, 8, 0, 0, 0).unwrap();
        let (ps, pe) = compare_range("prev", start, end);
        assert_eq!(pe, start);
        assert_eq!(end - start, pe - ps);

        let (ys, ye) = compare_range("yoy", start, end);
        assert_eq!(ys.year(), 2025);
        assert_eq!(ye.year(), 2025);
    }
}
