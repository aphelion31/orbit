use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit},
};
use anyhow::{Context, bail};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::collections::HashMap;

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
    pub owner_email: String,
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

pub fn normalize_owner(owner_email: &str) -> String {
    owner_email.trim().to_ascii_lowercase()
}

pub fn prefs_key_for_owner(owner_email: &str) -> String {
    format!("user:{}", normalize_owner(owner_email))
}

pub async fn ensure_schema(pool: &PgPool) -> anyhow::Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS orbit_mercury_accounts (
            id BIGSERIAL PRIMARY KEY,
            owner_email TEXT NOT NULL DEFAULT '',
            email TEXT NOT NULL,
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
    sqlx::query(
        "ALTER TABLE orbit_mercury_accounts
         ADD COLUMN IF NOT EXISTS owner_email TEXT NOT NULL DEFAULT ''",
    )
    .execute(pool)
    .await?;
    sqlx::query("ALTER TABLE orbit_mercury_accounts DROP CONSTRAINT IF EXISTS orbit_mercury_accounts_email_key")
        .execute(pool)
        .await?;
    let has_legacy: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM orbit_mercury_accounts WHERE trim(owner_email) = '')")
            .fetch_one(pool)
            .await?;
    if has_legacy {
        let has_users: bool = sqlx::query_scalar("SELECT to_regclass('public.users') IS NOT NULL")
            .fetch_one(pool)
            .await?;
        let default_owner = if has_users {
            sqlx::query_scalar::<_, Option<String>>(
                "SELECT COALESCE(
                    (SELECT lower(email) FROM users WHERE \"type\" = 'SuperAdmin' ORDER BY id ASC LIMIT 1),
                    (SELECT lower(email) FROM users ORDER BY id ASC LIMIT 1),
                    'admin@circleit.dev'
                 )",
            )
            .fetch_one(pool)
            .await?
            .unwrap_or_else(|| "admin@circleit.dev".to_string())
        } else {
            "admin@circleit.dev".to_string()
        };
        sqlx::query("UPDATE orbit_mercury_accounts SET owner_email = $1 WHERE trim(owner_email) = ''")
            .bind(normalize_owner(&default_owner))
            .execute(pool)
            .await?;
    }
    sqlx::query(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_orbit_mercury_accounts_owner_email
         ON orbit_mercury_accounts (lower(owner_email), lower(email))",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS orbit_mercury_prefs (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL DEFAULT '{}',
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SignaturePref {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub html: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CategoryPref {
    pub slug: String,
    pub label: String,
    pub color: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FavoriteFolder {
    pub account_id: i64,
    pub mailbox_id: String,
    pub name: String,
    #[serde(default)]
    pub role: Option<String>,
}

fn default_show_preview() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MercuryPrefs {
    pub signatures: HashMap<String, SignaturePref>,
    pub categories: Vec<CategoryPref>,
    pub favorites: Vec<FavoriteFolder>,
    pub conversation_view: bool,
    pub block_remote_images: bool,
    #[serde(default = "default_show_preview")]
    pub show_preview: bool,
    #[serde(default)]
    pub light_compose: bool,
    pub density: String,
}

pub fn default_categories() -> Vec<CategoryPref> {
    vec![
        CategoryPref {
            slug: "penting".to_string(),
            label: "Penting".to_string(),
            color: "#D13438".to_string(),
        },
        CategoryPref {
            slug: "kerja".to_string(),
            label: "Kerja".to_string(),
            color: "#0078D4".to_string(),
        },
        CategoryPref {
            slug: "keuangan".to_string(),
            label: "Keuangan".to_string(),
            color: "#107C10".to_string(),
        },
        CategoryPref {
            slug: "follow-up".to_string(),
            label: "Tindak Lanjut".to_string(),
            color: "#CA5010".to_string(),
        },
        CategoryPref {
            slug: "pribadi".to_string(),
            label: "Pribadi".to_string(),
            color: "#8764B8".to_string(),
        },
    ]
}

impl Default for MercuryPrefs {
    fn default() -> Self {
        Self {
            signatures: HashMap::new(),
            categories: default_categories(),
            favorites: Vec::new(),
            conversation_view: true,
            block_remote_images: true,
            show_preview: true,
            light_compose: false,
            density: "comfortable".to_string(),
        }
    }
}

fn is_valid_hex_color(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7 && b[0] == b'#' && b[1..].iter().all(|c| c.is_ascii_hexdigit())
}

pub fn sanitize_prefs(mut prefs: MercuryPrefs) -> MercuryPrefs {
    prefs
        .signatures
        .retain(|k, v| !k.trim().is_empty() && k.len() <= 32 && v.html.len() <= 524_288 && v.text.len() <= 16_384);

    let mut clean_cats = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for c in prefs.categories.into_iter().take(24) {
        if let Some(slug) = crate::search::sanitize_category_slug(&c.slug)
            && seen.insert(slug.clone())
        {
            let label = c.label.trim().chars().take(40).collect::<String>();
            let label = if label.is_empty() { slug.clone() } else { label };
            let color = if is_valid_hex_color(c.color.trim()) {
                c.color.trim().to_string()
            } else {
                "#0078D4".to_string()
            };
            clean_cats.push(CategoryPref { slug, label, color });
        }
    }
    prefs.categories = if clean_cats.is_empty() {
        default_categories()
    } else {
        clean_cats
    };
    let mut clean_favs = Vec::new();
    let mut fav_seen = std::collections::HashSet::new();
    for f in prefs.favorites.into_iter().take(64) {
        let mb = f.mailbox_id.trim().to_string();
        if mb.is_empty() || !fav_seen.insert((f.account_id, mb.clone())) {
            continue;
        }
        let name: String = f.name.trim().chars().take(64).collect();
        let name = if name.is_empty() { mb.clone() } else { name };
        let role = f.role.and_then(|r| {
            let t = r.trim().to_string();
            (!t.is_empty()).then_some(t)
        });
        clean_favs.push(FavoriteFolder {
            account_id: f.account_id,
            mailbox_id: mb,
            name,
            role,
        });
        if clean_favs.len() >= 32 {
            break;
        }
    }
    prefs.favorites = clean_favs;

    prefs.density = if prefs.density == "compact" {
        "compact".to_string()
    } else {
        "comfortable".to_string()
    };
    prefs
}

const PREFS_GLOBAL_KEY: &str = "global";

pub async fn get_prefs(
    pool: &PgPool,
    owner_email: &str,
    fallback_legacy_global: bool,
) -> Result<MercuryPrefs, sqlx::Error> {
    let key = prefs_key_for_owner(owner_email);
    let mut row: Option<String> = sqlx::query_scalar("SELECT value FROM orbit_mercury_prefs WHERE key = $1")
        .bind(&key)
        .fetch_optional(pool)
        .await?;
    if row.is_none() && fallback_legacy_global {
        row = sqlx::query_scalar("SELECT value FROM orbit_mercury_prefs WHERE key = $1")
            .bind(PREFS_GLOBAL_KEY)
            .fetch_optional(pool)
            .await?;
    }
    let parsed = row
        .and_then(|raw| serde_json::from_str::<MercuryPrefs>(&raw).ok())
        .unwrap_or_default();
    Ok(sanitize_prefs(parsed))
}

pub async fn save_prefs(pool: &PgPool, owner_email: &str, prefs: MercuryPrefs) -> anyhow::Result<MercuryPrefs> {
    let clean = sanitize_prefs(prefs);
    let encoded = serde_json::to_string(&clean)?;
    if encoded.len() > 262_144 {
        bail!("mercury preferences payload exceeds 256 KiB limit");
    }
    let key = prefs_key_for_owner(owner_email);
    sqlx::query(
        "INSERT INTO orbit_mercury_prefs (key, value, updated_at)
         VALUES ($1, $2, now())
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
    )
    .bind(&key)
    .bind(&encoded)
    .execute(pool)
    .await?;
    Ok(clean)
}

pub async fn count_accounts(pool: &PgPool, owner_email: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*)::bigint FROM orbit_mercury_accounts WHERE lower(owner_email) = $1")
        .bind(normalize_owner(owner_email))
        .fetch_one(pool)
        .await
}

pub async fn list_accounts(pool: &PgPool, owner_email: &str) -> Result<Vec<StoredAccount>, sqlx::Error> {
    let owner = normalize_owner(owner_email);
    let rows: Vec<(i64, String, String, String, String, String, bool)> = sqlx::query_as(
        "SELECT id, owner_email, email, display_name, jmap_username, encrypted_password, is_default
         FROM orbit_mercury_accounts
         WHERE lower(owner_email) = $1
         ORDER BY is_default DESC, id ASC",
    )
    .bind(&owner)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, owner_email, email, display_name, jmap_username, encrypted_password, is_default)| StoredAccount {
                id,
                owner_email,
                email,
                display_name,
                jmap_username,
                encrypted_password,
                is_default,
            },
        )
        .collect())
}

pub async fn get_account(pool: &PgPool, owner_email: &str, id: i64) -> Result<Option<StoredAccount>, sqlx::Error> {
    let owner = normalize_owner(owner_email);
    let row: Option<(i64, String, String, String, String, String, bool)> = sqlx::query_as(
        "SELECT id, owner_email, email, display_name, jmap_username, encrypted_password, is_default
         FROM orbit_mercury_accounts
         WHERE id = $1 AND lower(owner_email) = $2",
    )
    .bind(id)
    .bind(&owner)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(
        |(id, owner_email, email, display_name, jmap_username, encrypted_password, is_default)| StoredAccount {
            id,
            owner_email,
            email,
            display_name,
            jmap_username,
            encrypted_password,
            is_default,
        },
    ))
}

pub async fn get_account_by_email(pool: &PgPool, email: &str) -> Result<Option<StoredAccount>, sqlx::Error> {
    let norm = normalize_owner(email);
    if norm.is_empty() {
        return Ok(None);
    }
    let row: Option<(i64, String, String, String, String, String, bool)> = sqlx::query_as(
        "SELECT id, owner_email, email, display_name, jmap_username, encrypted_password, is_default
         FROM orbit_mercury_accounts
         WHERE lower(email) = $1
         ORDER BY is_default DESC, id ASC
         LIMIT 1",
    )
    .bind(&norm)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(
        |(id, owner_email, email, display_name, jmap_username, encrypted_password, is_default)| StoredAccount {
            id,
            owner_email,
            email,
            display_name,
            jmap_username,
            encrypted_password,
            is_default,
        },
    ))
}

#[allow(clippy::too_many_arguments)]
pub async fn upsert_account(
    pool: &PgPool,
    vault_key: &str,
    owner_email: &str,
    email: &str,
    display_name: &str,
    jmap_username: &str,
    password: &str,
    is_default: bool,
) -> anyhow::Result<AccountRow> {
    let owner = normalize_owner(owner_email);
    if owner.is_empty() {
        bail!("owner_email is required for Mercury vault");
    }
    let norm_email = email.trim().to_ascii_lowercase();
    let encrypted = encrypt_secret(vault_key, password)?;
    let mut tx = pool.begin().await?;
    let existing_default: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM orbit_mercury_accounts
            WHERE lower(owner_email) = $1 AND is_default = TRUE AND lower(email) <> lower($2)
         )",
    )
    .bind(&owner)
    .bind(&norm_email)
    .fetch_one(&mut *tx)
    .await?;
    let effective_default = is_default || !existing_default;
    if effective_default {
        sqlx::query(
            "UPDATE orbit_mercury_accounts SET is_default = FALSE WHERE lower(owner_email) = $1 AND is_default = TRUE",
        )
        .bind(&owner)
        .execute(&mut *tx)
        .await?;
    }
    let row: (i64, String, String, String, bool) = sqlx::query_as(
        "INSERT INTO orbit_mercury_accounts (owner_email, email, display_name, jmap_username, encrypted_password, is_default, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, now(), now())
         ON CONFLICT (lower(owner_email), lower(email)) DO UPDATE SET
           display_name = EXCLUDED.display_name,
           jmap_username = EXCLUDED.jmap_username,
           encrypted_password = EXCLUDED.encrypted_password,
           is_default = EXCLUDED.is_default,
           updated_at = now()
         RETURNING id, email, display_name, jmap_username, is_default",
    )
    .bind(&owner)
    .bind(&norm_email)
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

pub async fn delete_account(pool: &PgPool, owner_email: &str, id: i64) -> Result<bool, sqlx::Error> {
    let res = sqlx::query("DELETE FROM orbit_mercury_accounts WHERE id = $1 AND lower(owner_email) = $2")
        .bind(id)
        .bind(normalize_owner(owner_email))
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

    #[test]
    fn prefs_sanitize_normalizes_categories_and_density() {
        let mut prefs = MercuryPrefs {
            density: "bogus".into(),
            categories: vec![
                CategoryPref {
                    slug: "VIP Client!".into(),
                    label: "  VIP Client  ".into(),
                    color: "not-hex".into(),
                },
                CategoryPref {
                    slug: "vipclient".into(),
                    label: "Duplicate".into(),
                    color: "#112233".into(),
                },
            ],
            ..Default::default()
        };
        prefs.signatures.insert(
            "1".into(),
            SignaturePref {
                enabled: true,
                html: "<p>Best</p>".into(),
                text: "Best".into(),
            },
        );
        let clean = sanitize_prefs(prefs);
        assert_eq!(clean.density, "comfortable");
        assert_eq!(clean.categories.len(), 1);
        assert_eq!(clean.categories[0].slug, "vipclient");
        assert_eq!(clean.categories[0].color, "#0078D4");
        assert_eq!(clean.signatures.get("1").map(|s| s.enabled), Some(true));
    }

    #[test]
    fn legacy_prefs_default_preview_and_sanitize_favorites() {
        let legacy: MercuryPrefs = serde_json::from_str(r#"{"density":"compact","conversation_view":false}"#).unwrap();
        assert!(legacy.show_preview);
        assert!(legacy.favorites.is_empty());

        let dirty = MercuryPrefs {
            favorites: vec![
                FavoriteFolder {
                    account_id: 1,
                    mailbox_id: "mb-inbox".into(),
                    name: "  Inbox Utama  ".into(),
                    role: Some("inbox".into()),
                },
                FavoriteFolder {
                    account_id: 1,
                    mailbox_id: " mb-inbox ".into(),
                    name: "Duplicate".into(),
                    role: None,
                },
                FavoriteFolder {
                    account_id: 2,
                    mailbox_id: "   ".into(),
                    name: "Blank".into(),
                    role: None,
                },
            ],
            ..Default::default()
        };
        let cleaned = sanitize_prefs(dirty);
        assert_eq!(cleaned.favorites.len(), 1);
        assert_eq!(cleaned.favorites[0].name, "Inbox Utama");
        assert_eq!(cleaned.favorites[0].role.as_deref(), Some("inbox"));
    }

    #[test]
    fn prefs_key_normalizes_and_isolates_owners() {
        assert_eq!(prefs_key_for_owner(" UserA@CircleIT.DEV "), "user:usera@circleit.dev");
        assert_ne!(
            prefs_key_for_owner("usera@circleit.dev"),
            prefs_key_for_owner("admin@circleit.dev")
        );
    }

    #[test]
    fn light_compose_defaults_false_and_allows_rich_inline_signature_html() {
        let legacy: MercuryPrefs = serde_json::from_str(r#"{"density":"comfortable"}"#).unwrap();
        assert!(!legacy.light_compose);

        let large_html = format!("<img src=\"data:image/png;base64,{}\">", "A".repeat(120_000));
        let mut prefs = MercuryPrefs {
            light_compose: true,
            ..Default::default()
        };
        prefs.signatures.insert(
            "1".into(),
            SignaturePref {
                enabled: true,
                html: large_html,
                text: "Logo".into(),
            },
        );
        let cleaned = sanitize_prefs(prefs);
        assert!(cleaned.light_compose);
        assert!(cleaned.signatures.contains_key("1"));
    }
}
