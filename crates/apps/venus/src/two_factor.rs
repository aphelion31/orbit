use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Nonce},
};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use totp_rs::{Algorithm, Secret, TOTP};
use uuid::Uuid;

use crate::{
    auth::{
        PARTIAL_AUTH_TOKEN_TYPE, PartialJwtClaims, ROLE_ADMIN, RequireAuth, RequireAuthAllow2faSetup, SessionJwtClaims,
        get_all_user_teams, get_bearer_token, require_user,
    },
    common::{ApiError, AppState},
    crypto,
};

const MAX_ATTEMPTS: i32 = 5;
const LOCKOUT_MINUTES: i64 = 15;
const BACKUP_CODE_COUNT: usize = 10;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/2fa/status", get(status))
        .route("/api/2fa/setup/initiate", post(setup_initiate))
        .route("/api/2fa/setup/confirm", post(setup_confirm))
        .route("/api/2fa/setup/cancel", post(setup_cancel))
        .route("/api/2fa/verify", post(verify))
        .route("/api/2fa/disable", post(disable))
}

/// Encrypt a TOTP secret using AES-256-GCM (12-byte IV), matching `umami/src/lib/two-factor/crypto.ts`:
/// `ciphertextHex:ivHex:authTagHex`.
pub fn encrypt_totp_secret(plaintext: &str, key: &[u8; 32]) -> anyhow::Result<String> {
    let mut iv = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut iv);
    encrypt_totp_secret_with_iv(plaintext, key, &iv)
}

fn encrypt_totp_secret_with_iv(plaintext: &str, key: &[u8; 32], iv: &[u8; 12]) -> anyhow::Result<String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| anyhow::anyhow!("aes key init: {e}"))?;
    let nonce = Nonce::<Aes256Gcm>::from_slice(iv);
    let mut combined = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| anyhow::anyhow!("aes encrypt: {e}"))?;
    let split_idx = combined
        .len()
        .checked_sub(16)
        .ok_or_else(|| anyhow::anyhow!("missing auth tag"))?;
    let tag = combined.split_off(split_idx);
    Ok(format!(
        "{}:{}:{}",
        hex::encode(combined),
        hex::encode(iv),
        hex::encode(tag)
    ))
}

/// Decrypt a TOTP secret stored as `ciphertextHex:ivHex:authTagHex`.
pub fn decrypt_totp_secret(stored: &str, key: &[u8; 32]) -> anyhow::Result<String> {
    let mut parts = stored.split(':');
    let ct_hex = parts.next().ok_or_else(|| anyhow::anyhow!("missing ciphertext"))?;
    let iv_hex = parts.next().ok_or_else(|| anyhow::anyhow!("missing iv"))?;
    let tag_hex = parts.next().ok_or_else(|| anyhow::anyhow!("missing tag"))?;
    if parts.next().is_some() {
        anyhow::bail!("unexpected extra segments in encrypted TOTP secret");
    }

    let ct = hex::decode(ct_hex)?;
    let iv = hex::decode(iv_hex)?;
    let tag = hex::decode(tag_hex)?;
    if iv.len() != 12 || tag.len() != 16 {
        anyhow::bail!("invalid iv or tag length");
    }

    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| anyhow::anyhow!("aes key init: {e}"))?;
    let nonce = Nonce::<Aes256Gcm>::from_slice(&iv);
    let mut payload = Vec::with_capacity(ct.len() + 16);
    payload.extend_from_slice(&ct);
    payload.extend_from_slice(&tag);
    let plaintext = cipher
        .decrypt(nonce, payload.as_ref())
        .map_err(|e| anyhow::anyhow!("aes decrypt: {e}"))?;
    Ok(String::from_utf8(plaintext)?)
}

fn build_totp(secret_base32: &str, username: &str) -> anyhow::Result<TOTP> {
    let secret = Secret::Encoded(secret_base32.to_string())
        .to_bytes()
        .map_err(|e| anyhow::anyhow!("invalid base32 secret: {e}"))?;
    TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret,
        Some("Umami".to_string()),
        username.to_string(),
    )
    .map_err(|e| anyhow::anyhow!("totp init: {e}"))
}

fn verify_totp_code(secret_base32: &str, username: &str, code: &str) -> bool {
    let Ok(totp) = build_totp(secret_base32, username) else {
        return false;
    };
    totp.check_current(code).unwrap_or(false)
}

fn generate_backup_codes() -> anyhow::Result<(Vec<String>, Vec<String>)> {
    let mut plaintext = Vec::with_capacity(BACKUP_CODE_COUNT);
    let mut hashed = Vec::with_capacity(BACKUP_CODE_COUNT);
    let mut rng = rand::thread_rng();

    for _ in 0..BACKUP_CODE_COUNT {
        let mut left = [0u8; 8];
        let mut right = [0u8; 8];
        rng.fill_bytes(&mut left);
        rng.fill_bytes(&mut right);
        let code = format!("{}-{}", hex::encode_upper(left), hex::encode_upper(right));
        let hash = bcrypt::hash(&code, 10)?;
        plaintext.push(code);
        hashed.push(hash);
    }

    Ok((plaintext, hashed))
}

pub async fn get_required_reason(db: &PgPool, user_id: Uuid) -> Result<Option<&'static str>, ApiError> {
    let global: Option<(String,)> =
        sqlx::query_as("SELECT value FROM app_setting WHERE key = 'twoFactorRequiredGlobal'")
            .fetch_optional(db)
            .await?;
    if global.is_some_and(|r| r.0 == "true") {
        return Ok(Some("global"));
    }

    let user_req: Option<(bool,)> = sqlx::query_as(r#"SELECT two_factor_required FROM "user" WHERE user_id = $1"#)
        .bind(user_id)
        .fetch_optional(db)
        .await?;
    if user_req.is_some_and(|r| r.0) {
        return Ok(Some("user"));
    }

    let team_req: (bool,) = sqlx::query_as(
        r#"
        SELECT EXISTS (
            SELECT 1
            FROM team t
            INNER JOIN team_user tu ON tu.team_id = t.team_id
            WHERE tu.user_id = $1 AND t.deleted_at IS NULL AND t.two_factor_required = true
        )
        "#,
    )
    .bind(user_id)
    .fetch_one(db)
    .await?;
    if team_req.0 {
        return Ok(Some("team"));
    }

    Ok(None)
}

async fn reserve_attempt(db: &PgPool, user_id: Uuid) -> Result<(bool, Option<DateTime<Utc>>), ApiError> {
    let mut tx = db.begin().await?;
    let existing: Option<(i32, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT attempts, locked_until FROM two_factor_rate_limit WHERE user_id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;

    let now = Utc::now();
    if let Some((attempts, locked_until)) = existing {
        if let Some(until) = locked_until
            && until > now
        {
            tx.rollback().await?;
            return Ok((false, Some(until)));
        }
        let next_attempts = attempts + 1;
        let next_locked = (next_attempts >= MAX_ATTEMPTS).then(|| now + Duration::minutes(LOCKOUT_MINUTES));
        sqlx::query(
            "UPDATE two_factor_rate_limit SET attempts = $1, locked_until = $2, updated_at = now() WHERE user_id = $3",
        )
        .bind(next_attempts)
        .bind(next_locked)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok((true, next_locked));
    }

    sqlx::query("INSERT INTO two_factor_rate_limit (id, user_id, attempts, updated_at) VALUES ($1, $2, 1, now())")
        .bind(Uuid::new_v4().to_string())
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((true, None))
}

async fn reset_rate_limit(db: &PgPool, user_id: Uuid) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM two_factor_rate_limit WHERE user_id = $1")
        .bind(user_id)
        .execute(db)
        .await?;
    Ok(())
}

async fn claim_otp(db: &PgPool, user_id: Uuid, otp: &str) -> Result<bool, ApiError> {
    sqlx::query("DELETE FROM two_factor_otp_used WHERE user_id = $1 AND expires_at < now()")
        .bind(user_id)
        .execute(db)
        .await?;

    let res = sqlx::query(
        r#"
        INSERT INTO two_factor_otp_used (id, user_id, otp, expires_at)
        VALUES ($1, $2, $3, now() + interval '90 seconds')
        ON CONFLICT (user_id, otp) DO NOTHING
        "#,
    )
    .bind(Uuid::new_v4().to_string())
    .bind(user_id)
    .bind(otp)
    .execute(db)
    .await?;

    Ok(res.rows_affected() > 0)
}

fn require_2fa_key(state: &AppState) -> Result<[u8; 32], ApiError> {
    state.config.two_factor_encryption_key.ok_or_else(|| {
        ApiError::with_code(
            StatusCode::SERVICE_UNAVAILABLE,
            "two-factor-error-not-configured",
            "TWO_FACTOR_ENCRYPTION_KEY is missing or invalid",
        )
    })
}

fn too_many_attempts_error(locked_until: Option<DateTime<Utc>>) -> ApiError {
    let mut err = ApiError::with_code(
        StatusCode::TOO_MANY_REQUESTS,
        "two-factor-error-too-many-attempts",
        "Too many failed attempts",
    );
    if let Some(until) = locked_until {
        err = err.with_extra(json!({ "lockedUntil": until }));
    }
    err
}

async fn status(
    State(state): State<AppState>,
    RequireAuthAllow2faSetup(auth): RequireAuthAllow2faSetup,
) -> Result<Json<Value>, ApiError> {
    let user = require_user(&auth)?;
    let two_factor: Option<(bool,)> = sqlx::query_as("SELECT is_enabled FROM two_factor_auth WHERE user_id = $1")
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
    let is_enabled = two_factor.is_some_and(|r| r.0);
    let required_reason = get_required_reason(&state.db, user.id).await?;
    let global_required = required_reason == Some("global");

    if state.config.two_factor_encryption_key.is_none() {
        return Ok(Json(json!({
            "isEnabled": is_enabled,
            "isRequired": false,
            "requiredReason": null,
            "isConfigured": false,
            "globalRequired": global_required,
        })));
    }

    Ok(Json(json!({
        "isEnabled": is_enabled,
        "isRequired": required_reason.is_some(),
        "requiredReason": required_reason,
        "isConfigured": true,
        "globalRequired": global_required,
    })))
}

async fn setup_initiate(
    State(state): State<AppState>,
    RequireAuthAllow2faSetup(auth): RequireAuthAllow2faSetup,
) -> Result<Json<Value>, ApiError> {
    let user = require_user(&auth)?;
    let key = require_2fa_key(&state)?;

    let existing: Option<(bool,)> = sqlx::query_as("SELECT is_enabled FROM two_factor_auth WHERE user_id = $1")
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
    if existing.is_some_and(|r| r.0) {
        return Err(ApiError::with_code(
            StatusCode::BAD_REQUEST,
            "two-factor-error-already-enabled",
            "2FA is already enabled",
        ));
    }

    let secret = Secret::generate_secret();
    let manual_key = secret.to_encoded().to_string();
    let encrypted = encrypt_totp_secret(&manual_key, &key).map_err(|e| ApiError::server_error(e.to_string()))?;
    let totp = build_totp(&manual_key, &user.username).map_err(|e| ApiError::server_error(e.to_string()))?;
    let qr_base64 = totp
        .get_qr_base64()
        .map_err(|e| ApiError::server_error(e.to_string()))?;
    let qr_code_data_url = format!("data:image/png;base64,{qr_base64}");

    sqlx::query(
        r#"
        INSERT INTO two_factor_auth (id, user_id, secret, is_enabled, created_at, updated_at)
        VALUES ($1, $2, $3, false, now(), now())
        ON CONFLICT (user_id) DO UPDATE
        SET secret = EXCLUDED.secret, is_enabled = false, updated_at = now()
        "#,
    )
    .bind(Uuid::new_v4().to_string())
    .bind(user.id)
    .bind(&encrypted)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({
        "qrCodeDataUrl": qr_code_data_url,
        "manualKey": manual_key,
    })))
}

#[derive(Deserialize)]
struct ConfirmBody {
    token: String,
}

async fn setup_confirm(
    State(state): State<AppState>,
    RequireAuthAllow2faSetup(auth): RequireAuthAllow2faSetup,
    Json(body): Json<ConfirmBody>,
) -> Result<Json<Value>, ApiError> {
    if body.token.len() != 6 {
        return Err(ApiError::bad_request("Token must be 6 digits"));
    }
    let user = require_user(&auth)?;
    let key = require_2fa_key(&state)?;

    let row: Option<(String, bool)> =
        sqlx::query_as("SELECT secret, is_enabled FROM two_factor_auth WHERE user_id = $1")
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    let Some((encrypted_secret, is_enabled)) = row else {
        return Err(ApiError::with_code(
            StatusCode::BAD_REQUEST,
            "two-factor-error-no-pending-setup",
            "No pending 2FA setup found",
        ));
    };
    if is_enabled {
        return Err(ApiError::with_code(
            StatusCode::BAD_REQUEST,
            "two-factor-error-no-pending-setup",
            "No pending 2FA setup found",
        ));
    }

    let (allowed, locked_until) = reserve_attempt(&state.db, user.id).await?;
    if !allowed {
        return Err(too_many_attempts_error(locked_until));
    }

    let secret = decrypt_totp_secret(&encrypted_secret, &key).map_err(|e| ApiError::server_error(e.to_string()))?;
    if !verify_totp_code(&secret, &user.username, &body.token) {
        let mut err = ApiError::with_code(
            StatusCode::BAD_REQUEST,
            "two-factor-error-invalid-code",
            "Invalid verification code",
        );
        if let Some(until) = locked_until {
            err = err.with_extra(json!({ "lockedUntil": until }));
        }
        return Err(err);
    }

    if !claim_otp(&state.db, user.id, &body.token).await? {
        return Err(ApiError::with_code(
            StatusCode::BAD_REQUEST,
            "two-factor-error-code-used",
            "Code already used",
        ));
    }

    let (plaintext, hashed) = generate_backup_codes().map_err(|e| ApiError::server_error(e.to_string()))?;

    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE two_factor_auth SET is_enabled = true, updated_at = now() WHERE user_id = $1")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM two_factor_backup_code WHERE user_id = $1")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    for code_hash in &hashed {
        sqlx::query(
            "INSERT INTO two_factor_backup_code (id, user_id, code_hash, used, created_at) VALUES ($1, $2, $3, false, now())",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(user.id)
        .bind(code_hash)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    reset_rate_limit(&state.db, user.id).await?;
    Ok(Json(json!({ "backupCodes": plaintext })))
}

async fn setup_cancel(
    State(state): State<AppState>,
    RequireAuthAllow2faSetup(auth): RequireAuthAllow2faSetup,
) -> Result<Json<Value>, ApiError> {
    let user = require_user(&auth)?;
    sqlx::query("DELETE FROM two_factor_auth WHERE user_id = $1 AND is_enabled = false")
        .bind(user.id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VerifyBody {
    token: Option<String>,
    backup_code: Option<String>,
}

async fn verify(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<VerifyBody>,
) -> Result<Json<Value>, ApiError> {
    let raw_token = get_bearer_token(&headers).ok_or_else(|| {
        ApiError::with_code(
            StatusCode::UNAUTHORIZED,
            "two-factor-error-missing-token",
            "Unauthorized",
        )
    })?;

    let payload = crypto::parse_secure_token::<PartialJwtClaims>(raw_token, &state.config.derived_secret)
        .filter(|p| p.token_type == PARTIAL_AUTH_TOKEN_TYPE && p.exp >= Utc::now().timestamp())
        .ok_or_else(|| {
            ApiError::with_code(
                StatusCode::UNAUTHORIZED,
                "two-factor-error-invalid-partial-token",
                "Unauthorized",
            )
        })?;

    let key = require_2fa_key(&state)?;

    type VerifyUserRow = (Uuid, String, String, String, Option<DateTime<Utc>>);
    let user_row: Option<VerifyUserRow> = sqlx::query_as(
        r#"
        SELECT user_id, username, password, role, created_at
        FROM "user"
        WHERE user_id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(payload.user_id)
    .fetch_optional(&state.db)
    .await?;

    let Some((user_id, username, password, role, created_at)) = user_row else {
        return Err(ApiError::unauthorized("Unauthorized"));
    };

    let two_factor: Option<(String, bool)> =
        sqlx::query_as("SELECT secret, is_enabled FROM two_factor_auth WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?;

    let Some((encrypted_secret, true)) = two_factor else {
        return Err(ApiError::with_code(
            StatusCode::BAD_REQUEST,
            "two-factor-error-not-enabled",
            "2FA not enabled for this user",
        ));
    };

    let (allowed, locked_until) = reserve_attempt(&state.db, user_id).await?;
    if !allowed {
        return Err(too_many_attempts_error(locked_until));
    }

    if let Some(backup_code) = body.backup_code.as_deref().filter(|s| !s.is_empty()) {
        let unused: Vec<(String, String)> =
            sqlx::query_as("SELECT id, code_hash FROM two_factor_backup_code WHERE user_id = $1 AND used = false")
                .bind(user_id)
                .fetch_all(&state.db)
                .await?;

        let upper = backup_code.to_uppercase();
        let matched = unused
            .into_iter()
            .find(|(_, hash)| bcrypt::verify(&upper, hash).unwrap_or(false));

        let Some((code_id, _)) = matched else {
            let mut err = ApiError::with_code(
                StatusCode::BAD_REQUEST,
                "two-factor-error-invalid-backup-code",
                "Invalid backup code",
            );
            if let Some(until) = locked_until {
                err = err.with_extra(json!({ "lockedUntil": until }));
            }
            return Err(err);
        };

        let updated = sqlx::query("UPDATE two_factor_backup_code SET used = true WHERE id = $1 AND used = false")
            .bind(&code_id)
            .execute(&state.db)
            .await?;
        if updated.rows_affected() == 0 {
            return Err(ApiError::with_code(
                StatusCode::BAD_REQUEST,
                "two-factor-error-invalid-backup-code",
                "Invalid backup code",
            ));
        }
    } else if let Some(totp_code) = body.token.as_deref().filter(|t| t.len() == 6) {
        let secret = decrypt_totp_secret(&encrypted_secret, &key).map_err(|e| ApiError::server_error(e.to_string()))?;
        if !verify_totp_code(&secret, &username, totp_code) {
            let mut err = ApiError::with_code(
                StatusCode::BAD_REQUEST,
                "two-factor-error-invalid-code",
                "Invalid verification code",
            );
            if let Some(until) = locked_until {
                err = err.with_extra(json!({ "lockedUntil": until }));
            }
            return Err(err);
        }
        if !claim_otp(&state.db, user_id, totp_code).await? {
            return Err(ApiError::with_code(
                StatusCode::BAD_REQUEST,
                "two-factor-error-code-used",
                "Code already used",
            ));
        }
    } else {
        return Err(ApiError::bad_request("token or backupCode is required"));
    }

    reset_rate_limit(&state.db, user_id).await?;

    let password_change_required = crypto::has_default_password(user_id, &password);
    let pwd = crypto::hash_sha512(&[&password]);
    let session = SessionJwtClaims {
        user_id,
        role: role.clone(),
        pwd: Some(pwd),
        two_factor_setup: None,
        token_type: None,
        exp: None,
    };
    let full_token = crypto::create_secure_token(&session, &state.config.derived_secret)
        .map_err(|e| ApiError::server_error(e.to_string()))?;
    let teams = get_all_user_teams(&state.db, user_id).await?;
    let is_admin = role == ROLE_ADMIN;

    Ok(Json(json!({
        "token": full_token,
        "user": {
            "id": user_id,
            "username": username,
            "role": role,
            "createdAt": created_at,
            "isAdmin": is_admin,
            "passwordChangeRequired": password_change_required,
            "teams": teams,
        }
    })))
}

#[derive(Deserialize)]
struct DisableBody {
    password: String,
    token: Option<String>,
}

async fn disable(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(body): Json<DisableBody>,
) -> Result<Json<Value>, ApiError> {
    let user = require_user(&auth)?;
    let key = require_2fa_key(&state)?;

    if get_required_reason(&state.db, user.id).await?.is_some() {
        return Err(ApiError::with_code(
            StatusCode::FORBIDDEN,
            "two-factor-error-disable-not-allowed",
            "2FA is required and cannot be disabled",
        ));
    }

    let stored_pw: Option<(String,)> =
        sqlx::query_as(r#"SELECT password FROM "user" WHERE user_id = $1 AND deleted_at IS NULL"#)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    let Some((pw_hash,)) = stored_pw else {
        return Err(ApiError::unauthorized("Unauthorized"));
    };

    if !crypto::verify_password(&body.password, &pw_hash).valid {
        return Err(ApiError::with_code(
            StatusCode::BAD_REQUEST,
            "two-factor-error-incorrect-password",
            "Incorrect password",
        ));
    }

    let two_factor: Option<(String, bool)> =
        sqlx::query_as("SELECT secret, is_enabled FROM two_factor_auth WHERE user_id = $1")
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    let Some((encrypted_secret, true)) = two_factor else {
        return Err(ApiError::with_code(
            StatusCode::BAD_REQUEST,
            "two-factor-error-not-enabled",
            "2FA is not enabled",
        ));
    };

    let (allowed, locked_until) = reserve_attempt(&state.db, user.id).await?;
    if !allowed {
        return Err(too_many_attempts_error(locked_until));
    }

    let totp_code = body
        .token
        .as_deref()
        .filter(|t| t.len() == 6)
        .ok_or_else(|| ApiError::bad_request("token must be 6 digits"))?;

    let secret = decrypt_totp_secret(&encrypted_secret, &key).map_err(|e| ApiError::server_error(e.to_string()))?;
    if !verify_totp_code(&secret, &user.username, totp_code) {
        let mut err = ApiError::with_code(
            StatusCode::BAD_REQUEST,
            "two-factor-error-invalid-code",
            "Invalid verification code",
        );
        if let Some(until) = locked_until {
            err = err.with_extra(json!({ "lockedUntil": until }));
        }
        return Err(err);
    }

    if !claim_otp(&state.db, user.id, totp_code).await? {
        return Err(ApiError::with_code(
            StatusCode::BAD_REQUEST,
            "two-factor-error-code-used",
            "Code already used",
        ));
    }

    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM two_factor_auth WHERE user_id = $1")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM two_factor_backup_code WHERE user_id = $1")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    reset_rate_limit(&state.db, user.id).await?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypts_and_decrypts_totp_secret_in_umami_hex_format() {
        let key = [0x11u8; 32];
        let iv = [0x22u8; 12];
        let encoded = encrypt_totp_secret_with_iv("JBSWY3DPEHPK3PXP", &key, &iv).expect("encrypt");
        let parts: Vec<&str> = encoded.split(':').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[1], hex::encode(iv));
        assert_eq!(parts[2].len(), 32); // 16-byte tag in hex

        let decoded = decrypt_totp_secret(&encoded, &key).expect("decrypt");
        assert_eq!(decoded, "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn generates_and_verifies_totp_code() {
        let secret = Secret::generate_secret().to_encoded().to_string();
        let totp = build_totp(&secret, "alice").expect("build totp");
        let code = totp.generate_current().expect("generate code");
        assert_eq!(code.len(), 6);
        assert!(verify_totp_code(&secret, "alice", &code));
    }
}
