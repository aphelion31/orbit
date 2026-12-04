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
    auth::{
        PERM_TEAM_CREATE, ROLE_TEAM_MEMBER, ROLE_TEAM_OWNER, RequireAuth, can_delete_team, can_delete_team_user,
        can_update_team, can_view_team, get_team_user_role, has_permission, is_valid_team_role, require_user,
        team_role_rank,
    },
    common::{ApiError, AppState, PageParams, PageResult},
    crypto,
    users::fetch_user_teams_paged,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/teams", get(list_teams).post(create_team))
        .route("/api/teams/join", post(join_team))
        .route(
            "/api/teams/{teamId}",
            get(get_team).post(update_team).delete(delete_team),
        )
        .route("/api/teams/{teamId}/users", get(list_team_users).post(add_team_user))
        .route(
            "/api/teams/{teamId}/users/{userId}",
            get(get_team_user).post(update_team_user).delete(remove_team_user),
        )
        .route("/api/teams/{teamId}/websites", get(list_team_websites))
        .route("/api/teams/{teamId}/links", get(list_team_links))
        .route("/api/teams/{teamId}/pixels", get(list_team_pixels))
        .route("/api/teams/{teamId}/boards", get(list_team_boards))
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct TeamRow {
    id: Uuid,
    name: String,
    access_code: Option<String>,
    logo_url: Option<String>,
    two_factor_required: bool,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct TeamUserRow {
    id: Uuid,
    team_id: Uuid,
    user_id: Uuid,
    role: String,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

async fn list_teams(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<Value>>, ApiError> {
    let user = require_user(&auth)?;
    fetch_user_teams_paged(&state.db, user.id, &params).await.map(Json)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateTeamBody {
    name: String,
    owner_id: Option<Uuid>,
}

async fn create_team(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<CreateTeamBody>,
) -> Result<Json<Value>, ApiError> {
    let actor = require_user(&auth)?;
    if !actor.is_admin && !has_permission(&actor.role, PERM_TEAM_CREATE) {
        return Err(ApiError::unauthorized("Unauthorized"));
    }

    let name = body.name.trim();
    if name.is_empty() || name.len() > 50 {
        return Err(ApiError::bad_request("Team name must be 1..50 characters"));
    }

    let team_id = Uuid::new_v4();
    let owner_id = match body.owner_id {
        Some(id) if actor.is_admin => id,
        _ => actor.id,
    };
    let access_code = format!("team_{}", crypto::random_chars(16));
    let team_user_id = Uuid::new_v4();

    let mut tx = state.db.begin().await?;
    let team = sqlx::query_as::<_, TeamRow>(
        r#"
        INSERT INTO team (team_id, name, access_code, created_at)
        VALUES ($1, $2, $3, now())
        RETURNING team_id AS id, name, access_code, logo_url, two_factor_required, created_at, updated_at, deleted_at
        "#,
    )
    .bind(team_id)
    .bind(name)
    .bind(&access_code)
    .fetch_one(&mut *tx)
    .await?;

    let team_user = sqlx::query_as::<_, TeamUserRow>(
        r#"
        INSERT INTO team_user (team_user_id, team_id, user_id, role, created_at)
        VALUES ($1, $2, $3, $4, now())
        RETURNING team_user_id AS id, team_id, user_id, role, created_at, updated_at
        "#,
    )
    .bind(team_user_id)
    .bind(team_id)
    .bind(owner_id)
    .bind(ROLE_TEAM_OWNER)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Json(json!([team, team_user])))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JoinTeamBody {
    access_code: String,
}

async fn join_team(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<JoinTeamBody>,
) -> Result<Json<TeamUserRow>, ApiError> {
    let user = require_user(&auth)?;
    let code = body.access_code.trim();
    if code.is_empty() || code.len() > 50 {
        return Err(ApiError::bad_request("Invalid accessCode"));
    }

    let team_id: Option<Uuid> =
        sqlx::query_scalar("SELECT team_id FROM team WHERE access_code = $1 AND deleted_at IS NULL")
            .bind(code)
            .fetch_optional(&state.db)
            .await?;

    let Some(team_id) = team_id else {
        return Err(ApiError::with_code(
            axum::http::StatusCode::NOT_FOUND,
            "team-not-found",
            "Team not found.",
        ));
    };

    if get_team_user_role(&state.db, team_id, user.id).await?.is_some() {
        return Err(ApiError::bad_request("User is already a team member."));
    }

    let team_user = sqlx::query_as::<_, TeamUserRow>(
        r#"
        INSERT INTO team_user (team_user_id, team_id, user_id, role, created_at)
        VALUES ($1, $2, $3, $4, now())
        RETURNING team_user_id AS id, team_id, user_id, role, created_at, updated_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(team_id)
    .bind(user.id)
    .bind(ROLE_TEAM_MEMBER)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(team_user))
}

async fn get_team(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(team_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    if !can_view_team(&state.db, &auth, team_id).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }

    let team = sqlx::query_as::<_, TeamRow>(
        r#"
        SELECT team_id AS id, name, access_code, logo_url, two_factor_required, created_at, updated_at, deleted_at
        FROM team
        WHERE team_id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(team_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Team not found."))?;

    let members = sqlx::query_as::<_, TeamUserRow>(
        r#"
        SELECT team_user_id AS id, team_id, user_id, role, created_at, updated_at
        FROM team_user
        WHERE team_id = $1
        ORDER BY created_at ASC NULLS LAST
        "#,
    )
    .bind(team_id)
    .fetch_all(&state.db)
    .await?;

    let can_edit = can_update_team(&state.db, &auth, team_id).await?;
    let mut obj = serde_json::to_value(&team).map_err(|e| ApiError::server_error(e.to_string()))?;
    if let Some(map) = obj.as_object_mut() {
        if !can_edit {
            map.remove("accessCode");
        }
        map.insert("members".to_string(), json!(members));
    }

    Ok(Json(obj))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateTeamBody {
    name: Option<String>,
    access_code: Option<String>,
}

async fn update_team(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(team_id): Path<Uuid>,
    Json(body): Json<UpdateTeamBody>,
) -> Result<Json<TeamRow>, ApiError> {
    if !can_update_team(&state.db, &auth, team_id).await? {
        return Err(ApiError::unauthorized("You must be the owner/manager of this team."));
    }

    let current = sqlx::query_as::<_, TeamRow>(
        r#"
        SELECT team_id AS id, name, access_code, logo_url, two_factor_required, created_at, updated_at, deleted_at
        FROM team
        WHERE team_id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(team_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("Team not found."))?;

    let next_name = match body.name.as_deref() {
        Some(n) => {
            let trimmed = n.trim();
            if trimmed.is_empty() || trimmed.len() > 50 {
                return Err(ApiError::bad_request("Team name must be 1..50 characters"));
            }
            trimmed.to_string()
        }
        None => current.name,
    };

    let next_code = match body.access_code.as_deref() {
        Some(c) => {
            let trimmed = c.trim();
            if trimmed.len() > 50 {
                return Err(ApiError::bad_request("accessCode max length is 50"));
            }
            Some(trimmed.to_string())
        }
        None => current.access_code,
    };

    let updated = sqlx::query_as::<_, TeamRow>(
        r#"
        UPDATE team
        SET name = $1, access_code = $2, updated_at = now()
        WHERE team_id = $3
        RETURNING team_id AS id, name, access_code, logo_url, two_factor_required, created_at, updated_at, deleted_at
        "#,
    )
    .bind(&next_name)
    .bind(&next_code)
    .bind(team_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(updated))
}

async fn delete_team(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(team_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    if !can_delete_team(&state.db, &auth, team_id).await? {
        return Err(ApiError::unauthorized("You must be the owner/manager of this team."));
    }

    let mut tx = state.db.begin().await?;
    let website_ids: Vec<Uuid> = sqlx::query_scalar("SELECT website_id FROM website WHERE team_id = $1")
        .bind(team_id)
        .fetch_all(&mut *tx)
        .await?;

    if !website_ids.is_empty() {
        sqlx::query("DELETE FROM event_data WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM session_data WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM session_link WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM heatmap_event WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM session_replay_saved WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM session_replay WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM revenue WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM error_event WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM error_issue WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM error_rate_limit WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM website_event WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM session WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM report WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM segment WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM annotation WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM share WHERE entity_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM website WHERE website_id = ANY($1)")
            .bind(&website_ids)
            .execute(&mut *tx)
            .await?;
    }

    sqlx::query(
        r#"
        DELETE FROM share WHERE entity_id IN (
            SELECT link_id FROM link WHERE team_id = $1
            UNION ALL
            SELECT pixel_id FROM pixel WHERE team_id = $1
            UNION ALL
            SELECT board_id FROM board WHERE team_id = $1
        )
        "#,
    )
    .bind(team_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query("DELETE FROM team_user WHERE team_id = $1")
        .bind(team_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM link WHERE team_id = $1")
        .bind(team_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM pixel WHERE team_id = $1")
        .bind(team_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM board WHERE team_id = $1")
        .bind(team_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM team WHERE team_id = $1")
        .bind(team_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(FromRow)]
struct TeamUserWithUserRow {
    id: Uuid,
    team_id: Uuid,
    user_id: Uuid,
    role: String,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    username: String,
}

async fn list_team_users(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(team_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<Value>>, ApiError> {
    if !can_view_team(&state.db, &auth, team_id).await? {
        return Err(ApiError::unauthorized("You must be a member of this team."));
    }

    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM team_user tu
        INNER JOIN "user" u ON u.user_id = tu.user_id
        WHERE tu.team_id = $1
          AND u.deleted_at IS NULL
          AND ($2::text IS NULL OR u.username ILIKE $2)
        "#,
    )
    .bind(team_id)
    .bind(search.as_deref())
    .fetch_one(&state.db)
    .await?;

    let rows = sqlx::query_as::<_, TeamUserWithUserRow>(
        r#"
        SELECT tu.team_user_id AS id, tu.team_id, tu.user_id, tu.role, tu.created_at, tu.updated_at, u.username
        FROM team_user tu
        INNER JOIN "user" u ON u.user_id = tu.user_id
        WHERE tu.team_id = $1
          AND u.deleted_at IS NULL
          AND ($2::text IS NULL OR u.username ILIKE $2)
        ORDER BY tu.created_at ASC NULLS LAST
        LIMIT $3 OFFSET $4
        "#,
    )
    .bind(team_id)
    .bind(search.as_deref())
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(&state.db)
    .await?;

    let data: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                "teamId": r.team_id,
                "userId": r.user_id,
                "role": r.role,
                "createdAt": r.created_at,
                "updatedAt": r.updated_at,
                "user": { "id": r.user_id, "username": r.username },
            })
        })
        .collect();

    Ok(Json(PageResult::from_params(data, count, &params, None)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddTeamUserBody {
    user_id: Uuid,
    role: String,
}

async fn add_team_user(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(team_id): Path<Uuid>,
    Json(body): Json<AddTeamUserBody>,
) -> Result<Json<TeamUserRow>, ApiError> {
    if !can_update_team(&state.db, &auth, team_id).await? {
        return Err(ApiError::unauthorized("You must be the owner/manager of this team."));
    }
    if !is_valid_team_role(&body.role) {
        return Err(ApiError::bad_request("Invalid team role"));
    }

    if get_team_user_role(&state.db, team_id, body.user_id).await?.is_some() {
        return Err(ApiError::bad_request("User is already a member of the Team."));
    }

    let row = sqlx::query_as::<_, TeamUserRow>(
        r#"
        INSERT INTO team_user (team_user_id, team_id, user_id, role, created_at)
        VALUES ($1, $2, $3, $4, now())
        RETURNING team_user_id AS id, team_id, user_id, role, created_at, updated_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(team_id)
    .bind(body.user_id)
    .bind(&body.role)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(row))
}

async fn get_team_user(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((team_id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Option<TeamUserRow>>, ApiError> {
    if !can_update_team(&state.db, &auth, team_id).await? {
        return Err(ApiError::unauthorized("You must be the owner/manager of this team."));
    }

    let row = sqlx::query_as::<_, TeamUserRow>(
        r#"
        SELECT team_user_id AS id, team_id, user_id, role, created_at, updated_at
        FROM team_user
        WHERE team_id = $1 AND user_id = $2
        "#,
    )
    .bind(team_id)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;

    Ok(Json(row))
}

#[derive(Deserialize)]
struct UpdateTeamUserBody {
    role: String,
}

async fn update_team_user(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((team_id, user_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateTeamUserBody>,
) -> Result<Json<TeamUserRow>, ApiError> {
    let actor = require_user(&auth)?;
    if !can_update_team(&state.db, &auth, team_id).await? {
        return Err(ApiError::unauthorized("You must be the owner/manager of this team."));
    }
    if !is_valid_team_role(&body.role) {
        return Err(ApiError::bad_request("Invalid team role"));
    }

    let target = sqlx::query_as::<_, TeamUserRow>(
        r#"
        SELECT team_user_id AS id, team_id, user_id, role, created_at, updated_at
        FROM team_user
        WHERE team_id = $1 AND user_id = $2
        "#,
    )
    .bind(team_id)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::bad_request("The User does not exists on this team."))?;

    if !actor.is_admin {
        let actor_role = get_team_user_role(&state.db, team_id, actor.id).await?;
        let actor_rank = actor_role.as_deref().map_or(-1, team_role_rank);
        let target_rank = team_role_rank(&target.role);
        if actor_rank <= target_rank {
            return Err(ApiError::unauthorized(
                "You do not have permission to modify this user.",
            ));
        }
    }

    let updated = sqlx::query_as::<_, TeamUserRow>(
        r#"
        UPDATE team_user
        SET role = $1, updated_at = now()
        WHERE team_user_id = $2
        RETURNING team_user_id AS id, team_id, user_id, role, created_at, updated_at
        "#,
    )
    .bind(&body.role)
    .bind(target.id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(updated))
}

async fn remove_team_user(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path((team_id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    let actor = require_user(&auth)?;
    if !can_delete_team_user(&state.db, &auth, team_id, user_id).await? {
        return Err(ApiError::unauthorized("You must be the owner/manager of this team."));
    }

    let target_role = get_team_user_role(&state.db, team_id, user_id)
        .await?
        .ok_or_else(|| ApiError::bad_request("The User does not exists on this team."))?;

    if !actor.is_admin && target_role == ROLE_TEAM_OWNER {
        return Err(ApiError::unauthorized(
            "You do not have permission to remove this user.",
        ));
    }

    if !actor.is_admin && user_id != actor.id {
        let actor_role = get_team_user_role(&state.db, team_id, actor.id).await?;
        let actor_rank = actor_role.as_deref().map_or(-1, team_role_rank);
        let target_rank = team_role_rank(&target_role);
        if actor_rank <= target_rank {
            return Err(ApiError::unauthorized(
                "You do not have permission to remove this user.",
            ));
        }
    }

    sqlx::query("DELETE FROM team_user WHERE team_id = $1 AND user_id = $2")
        .bind(team_id)
        .bind(user_id)
        .execute(&state.db)
        .await?;

    Ok(Json(json!({ "ok": true })))
}

#[derive(FromRow)]
struct TeamWebsiteRow {
    id: Uuid,
    name: String,
    domain: Option<String>,
    share_id: Option<String>,
    reset_at: Option<DateTime<Utc>>,
    user_id: Option<Uuid>,
    team_id: Option<Uuid>,
    created_by: Option<Uuid>,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    recorder_enabled: bool,
    creator_username: Option<String>,
}

async fn list_team_websites(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(team_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<Value>>, ApiError> {
    if !can_view_team(&state.db, &auth, team_id).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }

    let search = params.search_pattern();
    let order_col = match params.order_by.as_deref() {
        Some("domain") => "w.domain",
        Some("createdAt") => "w.created_at",
        _ => "w.name",
    };
    let dir = if params.sort_desc(false) { "DESC" } else { "ASC" };
    let order_label = params.order_by.clone();

    let count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM website w
        WHERE w.team_id = $1
          AND w.deleted_at IS NULL
          AND ($2::text IS NULL OR w.name ILIKE $2 OR w.domain ILIKE $2)
        "#,
    )
    .bind(team_id)
    .bind(search.as_deref())
    .fetch_one(&state.db)
    .await?;

    let sql = format!(
        r#"
        SELECT
            w.website_id AS id,
            w.name,
            w.domain,
            (SELECT s.slug FROM share s WHERE s.entity_id = w.website_id LIMIT 1) AS share_id,
            w.reset_at,
            w.user_id,
            w.team_id,
            w.created_by,
            w.created_at,
            w.updated_at,
            w.recorder_enabled,
            u.username AS creator_username
        FROM website w
        LEFT JOIN "user" u ON u.user_id = w.created_by
        WHERE w.team_id = $1
          AND w.deleted_at IS NULL
          AND ($2::text IS NULL OR w.name ILIKE $2 OR w.domain ILIKE $2)
        ORDER BY {order_col} {dir} NULLS LAST
        LIMIT $3 OFFSET $4
        "#
    );

    let rows = sqlx::query_as::<_, TeamWebsiteRow>(&sql)
        .bind(team_id)
        .bind(search.as_deref())
        .bind(params.page_size())
        .bind(params.offset())
        .fetch_all(&state.db)
        .await?;

    let data = rows
        .into_iter()
        .map(|w| {
            let create_user = w
                .creator_username
                .as_ref()
                .zip(w.created_by)
                .map(|(uname, uid)| json!({ "id": uid, "username": uname }));
            json!({
                "id": w.id,
                "name": w.name,
                "domain": w.domain,
                "shareId": w.share_id,
                "resetAt": w.reset_at,
                "userId": w.user_id,
                "teamId": w.team_id,
                "createdBy": w.created_by,
                "createdAt": w.created_at,
                "updatedAt": w.updated_at,
                "recorderEnabled": w.recorder_enabled,
                "createUser": create_user,
            })
        })
        .collect();

    Ok(Json(PageResult::from_params(data, count, &params, order_label)))
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct TeamLinkRow {
    id: Uuid,
    name: String,
    url: String,
    slug: String,
    user_id: Option<Uuid>,
    team_id: Option<Uuid>,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

async fn list_team_links(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(team_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<TeamLinkRow>>, ApiError> {
    if !can_view_team(&state.db, &auth, team_id).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }

    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM link WHERE team_id = $1 AND deleted_at IS NULL AND ($2::text IS NULL OR name ILIKE $2 OR url ILIKE $2)",
    )
    .bind(team_id)
    .bind(search.as_deref())
    .fetch_one(&state.db)
    .await?;

    let rows = sqlx::query_as::<_, TeamLinkRow>(
        r#"
        SELECT link_id AS id, name, url, slug, user_id, team_id, created_at, updated_at
        FROM link
        WHERE team_id = $1 AND deleted_at IS NULL AND ($2::text IS NULL OR name ILIKE $2 OR url ILIKE $2)
        ORDER BY created_at DESC NULLS LAST
        LIMIT $3 OFFSET $4
        "#,
    )
    .bind(team_id)
    .bind(search.as_deref())
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(
        rows,
        count,
        &params,
        params.order_by.clone(),
    )))
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct TeamPixelRow {
    id: Uuid,
    name: String,
    slug: String,
    user_id: Option<Uuid>,
    team_id: Option<Uuid>,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

async fn list_team_pixels(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(team_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<TeamPixelRow>>, ApiError> {
    if !can_view_team(&state.db, &auth, team_id).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }

    let search = params.search_pattern();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pixel WHERE team_id = $1 AND deleted_at IS NULL AND ($2::text IS NULL OR name ILIKE $2)",
    )
    .bind(team_id)
    .bind(search.as_deref())
    .fetch_one(&state.db)
    .await?;

    let rows = sqlx::query_as::<_, TeamPixelRow>(
        r#"
        SELECT pixel_id AS id, name, slug, user_id, team_id, created_at, updated_at
        FROM pixel
        WHERE team_id = $1 AND deleted_at IS NULL AND ($2::text IS NULL OR name ILIKE $2)
        ORDER BY created_at DESC NULLS LAST
        LIMIT $3 OFFSET $4
        "#,
    )
    .bind(team_id)
    .bind(search.as_deref())
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(
        rows,
        count,
        &params,
        params.order_by.clone(),
    )))
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct TeamBoardRow {
    id: Uuid,
    #[serde(rename = "type")]
    board_type: String,
    name: String,
    description: String,
    parameters: Value,
    user_id: Option<Uuid>,
    team_id: Option<Uuid>,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

async fn list_team_boards(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Path(team_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Json<PageResult<TeamBoardRow>>, ApiError> {
    if !can_view_team(&state.db, &auth, team_id).await? {
        return Err(ApiError::unauthorized("Unauthorized"));
    }

    let search = params.search_pattern();
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM board WHERE team_id = $1 AND ($2::text IS NULL OR name ILIKE $2)")
            .bind(team_id)
            .bind(search.as_deref())
            .fetch_one(&state.db)
            .await?;

    let rows = sqlx::query_as::<_, TeamBoardRow>(
        r#"
        SELECT board_id AS id, type AS board_type, name, description, parameters, user_id, team_id, created_at, updated_at
        FROM board
        WHERE team_id = $1 AND ($2::text IS NULL OR name ILIKE $2)
        ORDER BY created_at DESC NULLS LAST
        LIMIT $3 OFFSET $4
        "#,
    )
    .bind(team_id)
    .bind(search.as_deref())
    .bind(params.page_size())
    .bind(params.offset())
    .fetch_all(&state.db)
    .await?;

    Ok(Json(PageResult::from_params(
        rows,
        count,
        &params,
        params.order_by.clone(),
    )))
}
