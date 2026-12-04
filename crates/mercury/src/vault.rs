use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit},
};
use anyhow::{Context, bail};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use rand::RngCore;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;

#[derive(Clone, Debug, Serialize)]
pub struct AccountRow {
    pub id: i64,
    pub email: String,
    pub display_name: String,
    pub jmap_username: String,
    pub is_default: bool,
}

#[derive(Clone, Debug)]
pub struct StoredAccount {
    pub id: i64,
    pub email: String,
    pub display_name: String,
    pub jmap_username: String,
    pub encrypted_password: String,
    pub is_default: bool,
}

impl From<StoredAccount> for AccountRow {
    fn from(a: StoredAccount) -> Self {
        Self {
            id: a.id,
            email: a.email,
            display_name: a.display_name,
            jmap_username: a.jmap_username,
            is_default: a.is_default,
        }
    }
}

fn derive_key(secret: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"orbit-mercury-vault-v1:");
    hasher.update(secret.as_bytes());
    hasher.finalize().into()
}

pub fn encrypt_secret(vault_key: &str, plaintext: &str) -> anyhow::Result<String> {
    let key = derive_key(vault_key);
    let cipher = Aes256Gcm::new_from_slice(&key).context("invalid AES-256 key length")?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| anyhow::anyhow!("vault encryption failed: {e}"))?;
    let mut combined = Vec::with_capacity(12 + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);
    Ok(format!("v1:{}", B64.encode(combined)))
}

pub fn decrypt_secret(vault_key: &str, encoded: &str) -> anyhow::Result<String> {
    let payload = encoded
        .strip_prefix("v1:")
        .context("unsupported vault secret encoding")?;
    let raw = B64.decode(payload).context("invalid base64 vault payload")?;
    if raw.len() < 13 {
        bail!("vault payload too short");
    }
    let (nonce_bytes, ciphertext) = raw.split_at(12);
    let key = derive_key(vault_key);
    let cipher = Aes256Gcm::new_from_slice(&key).context("invalid AES-256 key length")?;
    let plaintext = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
        .map_err(|_| anyhow::anyhow!("vault decryption failed"))?;
    String::from_utf8(plaintext).context("vault plaintext is not valid UTF-8")
}

pub async fn ensure_schema(pool: &PgPool) -> anyhow::Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS orbit_mercury_accounts (
            id BIGSERIAL PRIMARY KEY,
            email TEXT NOT NULL UNIQUE,
            display_name TEXT NOT NULL DEFAULT '',
            jmap_username TEXT NOT NULL,
            encrypted_password TEXT NOT NULL,
            is_default BOOLEAN NOT NULL DEFAULT FALSE,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_accounts(pool: &PgPool) -> Result<Vec<StoredAccount>, sqlx::Error> {
    let rows: Vec<(i64, String, String, String, String, bool)> = sqlx::query_as(
        "SELECT id, email, display_name, jmap_username, encrypted_password, is_default
         FROM orbit_mercury_accounts
         ORDER BY is_default DESC, id ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, email, display_name, jmap_username, encrypted_password, is_default)| StoredAccount {
                id,
                email,
                display_name,
                jmap_username,
                encrypted_password,
                is_default,
            },
        )
        .collect())
}

pub async fn get_account(pool: &PgPool, id: i64) -> Result<Option<StoredAccount>, sqlx::Error> {
    let row: Option<(i64, String, String, String, String, bool)> = sqlx::query_as(
        "SELECT id, email, display_name, jmap_username, encrypted_password, is_default
         FROM orbit_mercury_accounts
         WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(
        |(id, email, display_name, jmap_username, encrypted_password, is_default)| StoredAccount {
            id,
            email,
            display_name,
            jmap_username,
            encrypted_password,
            is_default,
        },
    ))
}

pub async fn upsert_account(
    pool: &PgPool,
    vault_key: &str,
    email: &str,
    display_name: &str,
    jmap_username: &str,
    password: &str,
    is_default: bool,
) -> anyhow::Result<AccountRow> {
    let encrypted = encrypt_secret(vault_key, password)?;
    let mut tx = pool.begin().await?;
    let existing_default: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM orbit_mercury_accounts WHERE is_default = TRUE AND lower(email) <> lower($1))",
    )
    .bind(email)
    .fetch_one(&mut *tx)
    .await?;
    let effective_default = is_default || !existing_default;
    if effective_default {
        sqlx::query("UPDATE orbit_mercury_accounts SET is_default = FALSE WHERE is_default = TRUE")
            .execute(&mut *tx)
            .await?;
    }
    let row: (i64, String, String, String, bool) = sqlx::query_as(
        "INSERT INTO orbit_mercury_accounts (email, display_name, jmap_username, encrypted_password, is_default, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, now(), now())
         ON CONFLICT (email) DO UPDATE SET
           display_name = EXCLUDED.display_name,
           jmap_username = EXCLUDED.jmap_username,
           encrypted_password = EXCLUDED.encrypted_password,
           is_default = EXCLUDED.is_default,
           updated_at = now()
         RETURNING id, email, display_name, jmap_username, is_default",
    )
    .bind(email)
    .bind(display_name)
    .bind(jmap_username)
    .bind(&encrypted)
    .bind(effective_default)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(AccountRow {
        id: row.0,
        email: row.1,
        display_name: row.2,
        jmap_username: row.3,
        is_default: row.4,
    })
}

pub async fn delete_account(pool: &PgPool, id: i64) -> Result<bool, sqlx::Error> {
    let res = sqlx::query("DELETE FROM orbit_mercury_accounts WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_roundtrip_and_tamper_detection() {
        let key = "test-orbit-secret-key";
        let secret = "ddzeOVhT/Po=";
        let enc1 = encrypt_secret(key, secret).expect("encrypt 1");
        let enc2 = encrypt_secret(key, secret).expect("encrypt 2");
        assert!(enc1.starts_with("v1:"));
        assert_ne!(enc1, enc2, "each encryption must use a fresh random nonce");
        assert_eq!(decrypt_secret(key, &enc1).expect("decrypt 1"), secret);
        assert_eq!(decrypt_secret(key, &enc2).expect("decrypt 2"), secret);

        assert!(decrypt_secret("wrong-key", &enc1).is_err());

        let mut raw = B64.decode(enc1.strip_prefix("v1:").unwrap()).unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0xff;
        let tampered = format!("v1:{}", B64.encode(raw));
        assert!(decrypt_secret(key, &tampered).is_err());
    }
}
