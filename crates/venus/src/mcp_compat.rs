use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    analytics::query_metric_pairs,
    auth::{RequireAuth, require_user},
    common::{ApiError, AppState, PageParams, PageResult},
    errors_realtime::{compute_realtime_data, query_error_issues_page},
    filters::AnalyticsQuery,
    websites::require_website_view,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/mcp", post(mcp_rpc))
        .route(
            "/compat/api/reports",
            get(list_compat_reports).post(create_compat_report),
        )
        .route(
            "/compat/api/reports/{id}",
            get(get_compat_report)
                .post(post_compat_report_or_kind)
                .delete(delete_compat_report),
        )
        .route(
            "/compat/api/websites/{websiteId}/reports",
            get(list_website_compat_reports),
        )
}

// --- MCP JSON-RPC 2.0 ---

#[derive(Debug, Deserialize)]
struct McpRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    #[serde(default)]
    id: Value,
    method: String,
    #[serde(default)]
    params: Value,
}

fn mcp_tools_catalog() -> Vec<Value> {
    vec![
        json!({
            "name": "list_websites",
            "description": "List accessible analytics websites in Venus",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "get_website_stats",
            "description": "Get pageviews, visitors, visits, bounces, and totaltime for a website",
            "inputSchema": {
                "type": "object",
                "required": ["websiteId"],
                "properties": {
                    "websiteId": { "type": "string" },
                    "startAt": { "type": "number" },
                    "endAt": { "type": "number" }
                }
            }
        }),
        json!({
            "name": "get_website_metrics",
            "description": "Get top dimension metrics (path, referrer, browser, os, device, country, channel)",
            "inputSchema": {
                "type": "object",
                "required": ["websiteId", "type"],
                "properties": {
                    "websiteId": { "type": "string" },
                    "type": { "type": "string" },
                    "startAt": { "type": "number" },
                    "endAt": { "type": "number" },
                    "limit": { "type": "number" }
                }
            }
        }),
        json!({
            "name": "get_realtime",
            "description": "Get last 30 minutes realtime visitors, URLs, countries, and recent activity",
            "inputSchema": {
                "type": "object",
                "required": ["websiteId"],
                "properties": { "websiteId": { "type": "string" } }
            }
        }),
        json!({
            "name": "list_error_issues",
            "description": "List grouped error tracking issues for a website",
            "inputSchema": {
                "type": "object",
                "required": ["websiteId"],
                "properties": {
                    "websiteId": { "type": "string" },
                    "status": { "type": "string" }
                }
            }
        }),
    ]
}

fn mcp_ok(id: Value, result: Value) -> Json<Value> {
    Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    }))
}

fn mcp_err(id: Value, code: i32, message: &str) -> Json<Value> {
    Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    }))
}

async fn mcp_rpc(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(req): Json<McpRequest>,
) -> Result<Json<Value>, ApiError> {
    if !state.config.mcp_enabled {
        return Err(ApiError::not_found("Not found"));
    }
    let user = require_user(&auth)?;

    match req.method.as_str() {
        "initialize" => Ok(mcp_ok(
            req.id,
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "venus", "version": env!("CARGO_PKG_VERSION") }
            }),
        )),
        "notifications/initialized" | "ping" => Ok(mcp_ok(req.id, json!({}))),
        "tools/list" => Ok(mcp_ok(req.id, json!({ "tools": mcp_tools_catalog() }))),
        "tools/call" => {
            let name = req.params.get("name").and_then(Value::as_str).unwrap_or_default();
            let args = req
                .params
                .get("arguments")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();

            let text_result = match name {
                "list_websites" => {
                    let rows: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
                        "SELECT website_id, name, domain
                         FROM website
                         WHERE deleted_at IS NULL
                           AND ($1 OR user_id = $2 OR team_id IN (SELECT team_id FROM team_user WHERE user_id = $2))
                         ORDER BY name ASC LIMIT 100",
                    )
                    .bind(user.is_admin)
                    .bind(user.id)
                    .fetch_all(&state.db)
                    .await?;
                    json!(
                        rows.into_iter()
                            .map(|(id, name, domain)| json!({ "id": id, "name": name, "domain": domain }))
                            .collect::<Vec<_>>()
                    )
                }
                "get_website_stats" | "get_website_metrics" | "get_realtime" | "list_error_issues" => {
                    let wid_str = args
                        .get("websiteId")
                        .and_then(Value::as_str)
                        .ok_or_else(|| ApiError::bad_request("websiteId is required"))?;
                    let website_id =
                        Uuid::parse_str(wid_str).map_err(|_| ApiError::bad_request("Invalid websiteId UUID"))?;
                    require_website_view(&state.db, &auth, website_id).await?;

                    let mut map = HashMap::new();
                    for (k, v) in &args {
                        if let Some(s) = v.as_str() {
                            map.insert(k.clone(), s.to_string());
                        } else if let Some(n) = v.as_i64() {
                            map.insert(k.clone(), n.to_string());
                        }
                    }
                    let q = AnalyticsQuery::from_map(&map)?;

                    match name {
                        "get_website_stats" => {
                            let row: (i64, i64, i64) = sqlx::query_as(
                                "SELECT
                                    count(*) FILTER (WHERE event_type NOT IN (2, 5))::bigint,
                                    count(DISTINCT session_id)::bigint,
                                    count(DISTINCT visit_id)::bigint
                                 FROM website_event
                                 WHERE website_id = $1 AND created_at BETWEEN $2 AND $3 AND event_type != 5",
                            )
                            .bind(website_id)
                            .bind(q.start_date)
                            .bind(q.end_date)
                            .fetch_one(&state.db)
                            .await?;
                            json!({ "pageviews": row.0, "visitors": row.1, "visits": row.2 })
                        }
                        "get_website_metrics" => {
                            let metric_type = map.get("type").map(String::as_str).unwrap_or("path");
                            let rows = query_metric_pairs(&state.db, website_id, metric_type, &q).await?;
                            json!(rows)
                        }
                        "get_realtime" => compute_realtime_data(&state.db, website_id, &map).await?,
                        "list_error_issues" => {
                            let res = query_error_issues_page(&state.db, website_id, &q, &map).await?;
                            json!(res)
                        }
                        _ => json!({}),
                    }
                }
                _ => return Ok(mcp_err(req.id, -32601, "Unknown tool")),
            };

            Ok(mcp_ok(
                req.id,
                json!({
                    "content": [{ "type": "text", "text": text_result.to_string() }]
                }),
            ))
        }
        _ => Ok(mcp_err(req.id, -32601, "Method not found")),
    }
}

// --- Legacy Compat Reports (/compat/api/reports*) ---

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct CompatReportRow {
    id: Uuid,
    user_id: Uuid,
    website_id: Uuid,
    #[serde(rename = "type")]
    kind: String,
    name: String,
    description: String,
    parameters: Value,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompatReportRequest {
    website_id: Uuid,
    #[serde(rename = "type", default = "default_report_type")]
    kind: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    parameters: Value,
}

fn default_report_type() -> String {
    "insights".to_string()
}

async fn list_compat_reports(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<CompatReportRow>>, ApiError> {
    let user = require_user(&auth)?;
    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM report r
         INNER JOIN website w ON w.website_id = r.website_id AND w.deleted_at IS NULL
         WHERE (r.user_id = $1 OR w.user_id = $1 OR w.team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           AND ($2::text IS NULL OR r.name ILIKE $2)",
    )
    .bind(user.id)
    .bind(&search)
    .fetch_one(&state.db)
    .await?;

    let data: Vec<CompatReportRow> = sqlx::query_as(
        "SELECT r.report_id AS id, r.user_id, r.website_id, r.type AS kind, r.name, r.description, r.parameters, r.created_at, r.updated_at
         FROM report r
         INNER JOIN website w ON w.website_id = r.website_id AND w.deleted_at IS NULL
         WHERE (r.user_id = $1 OR w.user_id = $1 OR w.team_id IN (SELECT team_id FROM team_user WHERE user_id = $1))
           AND ($2::text IS NULL OR r.name ILIKE $2)
         ORDER BY r.created_at DESC
         LIMIT $3 OFFSET $4",
    )
    .bind(user.id)
    .bind(&search)
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(data, count, &params, None)))
}

async fn list_website_compat_reports(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(website_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<CompatReportRow>>, ApiError> {
    require_website_view(&state.db, &auth, website_id).await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM report WHERE website_id = $1")
        .bind(website_id)
        .fetch_one(&state.db)
        .await?;

    let data: Vec<CompatReportRow> = sqlx::query_as(
        "SELECT report_id AS id, user_id, website_id, type AS kind, name, description, parameters, created_at, updated_at
         FROM report WHERE website_id = $1 ORDER BY created_at DESC LIMIT $2 OFFSET $3",
    )
    .bind(website_id)
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(data, count, &params, None)))
}

async fn create_compat_report(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<CompatReportRequest>,
) -> Result<Json<CompatReportRow>, ApiError> {
    let user = require_user(&auth)?;
    require_website_view(&state.db, &auth, body.website_id).await?;
    let params = if body.parameters.is_null() {
        json!({})
    } else {
        body.parameters
    };

    let row: CompatReportRow = sqlx::query_as(
        "INSERT INTO report (report_id, user_id, website_id, type, name, description, parameters, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())
         RETURNING report_id AS id, user_id, website_id, type AS kind, name, description, parameters, created_at, updated_at",
    )
    .bind(Uuid::new_v4())
    .bind(user.id)
    .bind(body.website_id)
    .bind(body.kind.trim())
    .bind(body.name.trim())
    .bind(body.description.trim())
    .bind(params)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(row))
}

async fn get_compat_report(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(report_id): Path<Uuid>,
) -> Result<Json<CompatReportRow>, ApiError> {
    let row: CompatReportRow = sqlx::query_as(
        "SELECT report_id AS id, user_id, website_id, type AS kind, name, description, parameters, created_at, updated_at
         FROM report WHERE report_id = $1",
    )
    .bind(report_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Report not found"))?;
    require_website_view(&state.db, &auth, row.website_id).await?;
    Ok(Json(row))
}

async fn post_compat_report_or_kind(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(id_or_kind): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    if matches!(
        id_or_kind.as_str(),
        "funnel"
            | "goal"
            | "retention"
            | "attribution"
            | "journey"
            | "revenue"
            | "utm"
            | "performance"
            | "breakdown"
            | "heatmap"
    ) {
        let wid_str = body
            .get("websiteId")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError::bad_request("websiteId is required"))?;
        let website_id = Uuid::parse_str(wid_str).map_err(|_| ApiError::bad_request("Invalid websiteId UUID"))?;
        require_website_view(&state.db, &auth, website_id).await?;
        return Ok(Json(json!({ "type": id_or_kind, "websiteId": website_id, "data": [] })));
    }

    let report_id = Uuid::parse_str(&id_or_kind).map_err(|_| ApiError::bad_request("Invalid reportId UUID"))?;
    let parsed: CompatReportRequest =
        serde_json::from_value(body).map_err(|err| ApiError::bad_request(format!("Invalid report body: {err}")))?;
    require_website_view(&state.db, &auth, parsed.website_id).await?;
    let row: CompatReportRow = sqlx::query_as(
        "UPDATE report SET name = $2, description = $3, parameters = $4, updated_at = now()
         WHERE report_id = $1
         RETURNING report_id AS id, user_id, website_id, type AS kind, name, description, parameters, created_at, updated_at",
    )
    .bind(report_id)
    .bind(parsed.name.trim())
    .bind(parsed.description.trim())
    .bind(parsed.parameters)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Report not found"))?;
    serde_json::to_value(row)
        .map(Json)
        .map_err(|e| ApiError::server_error(e.to_string()))
}

async fn delete_compat_report(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(report_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let website_id: Option<Uuid> = sqlx::query_scalar("SELECT website_id FROM report WHERE report_id = $1")
        .bind(report_id)
        .fetch_optional(&state.db)
        .await?;
    let wid = website_id.ok_or_else(|| ApiError::not_found("Report not found"))?;
    require_website_view(&state.db, &auth, wid).await?;
    sqlx::query("DELETE FROM report WHERE report_id = $1")
        .bind(report_id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_five_mcp_tools() {
        let tools = mcp_tools_catalog();
        assert_eq!(tools.len(), 5);
        assert_eq!(tools[0]["name"], "list_websites");
    }
}
