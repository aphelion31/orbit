use aes::Aes256;
use aes_gcm::{
    AesGcm, KeyInit,
    aead::{Aead, Nonce},
};
use anyhow::Context;
use argon2::{
    Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version, password_hash::SaltString,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use hmac::Hmac;
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation};
use pbkdf2::pbkdf2;
use rand::RngCore;
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha512};
use typenum::U16;
use uuid::Uuid;

const IV_LENGTH: usize = 16;
const SALT_LENGTH: usize = 64;
const TAG_LENGTH: usize = 16;
const PBKDF2_ROUNDS: u32 = 10_000;

/// Built-in Umami admin user UUID from `01_init/migration.sql`.
pub const SYSTEM_USER_ID: &str = "41e2b680-648e-4b09-bcd7-3e2b10c06264";
/// Built-in Umami default bcrypt hash (`umami`) from `01_init/migration.sql`.
pub const SYSTEM_USER_PASSWORD_HASH: &str = "$2b$10$BUli0c.muyCW1ErNJc3jL.vFRFtFJWrT8/GcR4A.sUdCznaXiqFXa";

type Aes256Gcm16 = AesGcm<Aes256, U16>;

/// Result of verifying a password against a stored Argon2id or legacy bcrypt hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasswordCheck {
    pub valid: bool,
    pub needs_upgrade: bool,
}

/// Concatenate parts and return lowercase hex SHA-512, matching `umami/src/lib/crypto.ts::hash`.
pub fn hash_sha512(parts: &[&str]) -> String {
    let mut hasher = Sha512::new();
    for part in parts {
        hasher.update(part.as_bytes());
    }
    hex::encode(hasher.finalize())
}

/// Generate `n` random alphanumeric characters matching `umami/src/lib/generate.ts::getRandomChars`.
pub fn random_chars(len: usize) -> String {
    use rand::Rng;
    const CHARS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut rng = rand::thread_rng();
    (0..len)
        .map(|_| {
            let idx = rng.gen_range(0..CHARS.len());
            CHARS[idx] as char
        })
        .collect()
}

/// Derive Umami's `secret()` from `APP_SECRET`.
pub fn derive_secret(app_secret: &str) -> String {
    hash_sha512(&[app_secret])
}

fn derive_aes_key(secret: &str, salt: &[u8]) -> anyhow::Result<[u8; 32]> {
    let mut key = [0u8; 32];
    pbkdf2::<Hmac<Sha512>>(secret.as_bytes(), salt, PBKDF2_ROUNDS, &mut key)
        .map_err(|e| anyhow::anyhow!("pbkdf2 error: {e}"))?;
    Ok(key)
}

/// Encrypt a string using Umami's AES-256-GCM wire format:
/// `base64(salt[64] || iv[16] || tag[16] || ciphertext)`.
#[allow(dead_code)]
pub fn encrypt(value: &str, secret: &str) -> anyhow::Result<String> {
    let mut salt = [0u8; SALT_LENGTH];
    let mut iv = [0u8; IV_LENGTH];
    let mut rng = rand::thread_rng();
    rng.fill_bytes(&mut salt);
    rng.fill_bytes(&mut iv);

    encrypt_with_parts(value, secret, &salt, &iv)
}

fn encrypt_with_parts(
    value: &str,
    secret: &str,
    salt: &[u8; SALT_LENGTH],
    iv: &[u8; IV_LENGTH],
) -> anyhow::Result<String> {
    let key = derive_aes_key(secret, salt)?;
    let cipher = Aes256Gcm16::new_from_slice(&key).map_err(|e| anyhow::anyhow!("aes key init failed: {e}"))?;
    let nonce = Nonce::<Aes256Gcm16>::from_slice(iv);
    let mut combined = cipher
        .encrypt(nonce, value.as_bytes())
        .map_err(|e| anyhow::anyhow!("aes-gcm encrypt failed: {e}"))?;

    let split_idx = combined
        .len()
        .checked_sub(TAG_LENGTH)
        .context("ciphertext missing tag")?;
    let tag = combined.split_off(split_idx);

    let mut out = Vec::with_capacity(SALT_LENGTH + IV_LENGTH + TAG_LENGTH + combined.len());
    out.extend_from_slice(salt);
    out.extend_from_slice(iv);
    out.extend_from_slice(&tag);
    out.extend_from_slice(&combined);

    Ok(BASE64.encode(out))
}

/// Decrypt a base64 token produced by Umami's `encrypt()` (`salt[64] || iv[16] || tag[16] || ciphertext`).
pub fn decrypt(encoded: &str, secret: &str) -> anyhow::Result<String> {
    let raw = BASE64.decode(encoded).context("invalid base64 token")?;
    let min_len = SALT_LENGTH + IV_LENGTH + TAG_LENGTH;
    if raw.len() < min_len {
        anyhow::bail!("encrypted token too short");
    }

    let salt = &raw[..SALT_LENGTH];
    let iv = &raw[SALT_LENGTH..SALT_LENGTH + IV_LENGTH];
    let tag = &raw[SALT_LENGTH + IV_LENGTH..min_len];
    let ciphertext = &raw[min_len..];

    let key = derive_aes_key(secret, salt)?;
    let cipher = Aes256Gcm16::new_from_slice(&key).map_err(|e| anyhow::anyhow!("aes key init failed: {e}"))?;
    let nonce = Nonce::<Aes256Gcm16>::from_slice(iv);

    let mut payload = Vec::with_capacity(ciphertext.len() + TAG_LENGTH);
    payload.extend_from_slice(ciphertext);
    payload.extend_from_slice(tag);

    let plaintext = cipher
        .decrypt(nonce, payload.as_ref())
        .map_err(|e| anyhow::anyhow!("aes-gcm decrypt failed: {e}"))?;
    String::from_utf8(plaintext).context("decrypted payload is not valid UTF-8")
}

/// Sign an HS256 JWT matching `umami/src/lib/jwt.ts::createToken`.
#[allow(dead_code)]
pub fn create_token<T: Serialize>(payload: &T, secret: &str) -> anyhow::Result<String> {
    jsonwebtoken::encode(
        &Header::default(),
        payload,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .context("failed to encode jwt")
}

/// Verify and decode an HS256 JWT matching `umami/src/lib/jwt.ts::parseToken`.
/// Umami session, cache, and share tokens omit `exp`; if `exp` is present it is still enforced.
pub fn parse_token<T: DeserializeOwned>(token: &str, secret: &str) -> Option<T> {
    let mut validation = Validation::default();
    validation.required_spec_claims.clear();
    validation.validate_exp = false;

    let decoded =
        jsonwebtoken::decode::<serde_json::Value>(token, &DecodingKey::from_secret(secret.as_bytes()), &validation)
            .ok()?;

    if let Some(exp) = decoded.claims.get("exp").and_then(|v| v.as_i64()) {
        let now = chrono::Utc::now().timestamp();
        if exp < now {
            return None;
        }
    }

    serde_json::from_value(decoded.claims).ok()
}

/// Create an encrypted HS256 JWT (`createSecureToken`).
#[allow(dead_code)]
pub fn create_secure_token<T: Serialize>(payload: &T, secret: &str) -> anyhow::Result<String> {
    let jwt = create_token(payload, secret)?;
    encrypt(&jwt, secret)
}

/// Decrypt and verify an encrypted HS256 JWT (`parseSecureToken`).
#[allow(dead_code)]
pub fn parse_secure_token<T: DeserializeOwned>(token: &str, secret: &str) -> Option<T> {
    let jwt = decrypt(token, secret).ok()?;
    parse_token(&jwt, secret)
}

/// Deterministic UUIDv5 matching `umami/src/lib/crypto.ts::uuid(...args)`.
#[allow(dead_code)]
pub fn uuid_v5(args: &[&str], secret: &str) -> Uuid {
    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.extend_from_slice(args);
    parts.push(secret);
    let digest = hash_sha512(&parts);
    Uuid::new_v5(&Uuid::NAMESPACE_DNS, digest.as_bytes())
}

fn argon2_instance() -> anyhow::Result<Argon2<'static>> {
    let params = Params::new(19_456, 2, 1, None).map_err(|e| anyhow::anyhow!("argon2 params: {e}"))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

/// Hash a password with Argon2id (`m=19456, t=2, p=1`).
pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut argon2::password_hash::rand_core::OsRng);
    let hash = argon2_instance()?
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("argon2 hash failed: {e}"))?;
    Ok(hash.to_string())
}

/// Verify a password against Argon2id or legacy Umami bcrypt (`$2a$`/`$2b$`/`$2y$`).
#[allow(dead_code)]
pub fn verify_password(password: &str, stored_hash: &str) -> PasswordCheck {
    if stored_hash.starts_with("$argon2") {
        let valid = PasswordHash::new(stored_hash)
            .ok()
            .and_then(|parsed| {
                argon2_instance()
                    .ok()
                    .map(|a| a.verify_password(password.as_bytes(), &parsed).is_ok())
            })
            .unwrap_or(false);
        return PasswordCheck {
            valid,
            needs_upgrade: false,
        };
    }

    if stored_hash.starts_with("$2") {
        let valid = bcrypt::verify(password, stored_hash).unwrap_or(false);
        // Preserve SYSTEM_USER_PASSWORD_HASH until admin sets a custom password so has_default_password stays true.
        let needs_upgrade = valid && stored_hash != SYSTEM_USER_PASSWORD_HASH;
        return PasswordCheck { valid, needs_upgrade };
    }

    PasswordCheck {
        valid: false,
        needs_upgrade: false,
    }
}

/// Match `umami/src/lib/password.ts::hasDefaultPassword`.
#[allow(dead_code)]
pub fn has_default_password(user_id: Uuid, password_hash: &str) -> bool {
    user_id.to_string() == SYSTEM_USER_ID && password_hash == SYSTEM_USER_PASSWORD_HASH
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    use super::*;

    #[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(rename_all = "camelCase")]
    struct SessionClaims {
        user_id: String,
        role: String,
        pwd: String,
    }

    #[test]
    fn matches_node_umami_crypto_and_jwt_vectors() {
        let app_secret = "venus-test-app-secret-0123456789";
        let sec = derive_secret(app_secret);
        assert_eq!(
            sec,
            "fedf98975ae747cf797c7f10a17d4a622766b3132aae3e4726d480932a4988ec1c11ceb2146869eea7f50e50d9170357afad56a67903079cbd199eafe9f27090"
        );

        let node_enc_plain = "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQgABAgMEBQYHCAkKCwwNDg9GsCGbZHth+PhwrjncQp/5tv9OCPRxLTd5Ifs=";
        assert_eq!(
            decrypt(node_enc_plain, &sec).expect("decrypt node cipher"),
            "hello-venus"
        );

        let salt = [0x42u8; SALT_LENGTH];
        let iv: [u8; IV_LENGTH] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        let rust_enc = encrypt_with_parts("hello-venus", &sec, &salt, &iv).expect("encrypt");
        assert_eq!(rust_enc, node_enc_plain);

        let node_jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJ1c2VySWQiOiI0MWUyYjY4MC02NDhlLTRiMDktYmNkNy0zZTJiMTBjMDYyNjQiLCJyb2xlIjoiYWRtaW4iLCJwd2QiOiJhYmMifQ.whnGvuyfMpWMNeaxM6AEhs29OZZ5g0QcOjOQXIlDE7A";
        let claims: SessionClaims = parse_token(node_jwt, &sec).expect("decode node jwt");
        assert_eq!(
            claims,
            SessionClaims {
                user_id: SYSTEM_USER_ID.to_string(),
                role: "admin".to_string(),
                pwd: "abc".to_string(),
            }
        );

        let node_sec_token = "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQgABAgMEBQYHCAkKCwwNDg/U+mWXT+gw27o0mSBxIwrBu+NoDPkbODtYPcIkZk4nBIcAV40mtaj+pYtVPoWkrNsxgkIrjOQr2Bgz7JCF6ilhkJC5lYqph/jpo+P6qYhougyLt4TTafeMTuthQqZZhXGj+KIYbTbSkTo4hV5XgKHmuVRY+/ytnYQAW2OSObJB2ks5Wjfo5qmJ1yxYpItqjH4Xo66lvfai6uj4dnP760wGwS1Cs6P5+yRj5/e7VaU5a+3+guxnZbsXZm8l/Dz9jCTrb7QFkHvl";
        let sec_claims: SessionClaims = parse_secure_token(node_sec_token, &sec).expect("decode node secure token");
        assert_eq!(sec_claims, claims);

        let roundtrip_sec = create_secure_token(&claims, &sec).expect("create secure token");
        let roundtrip_claims: SessionClaims = parse_secure_token(&roundtrip_sec, &sec).expect("parse roundtrip");
        assert_eq!(roundtrip_claims, claims);

        let derived_uuid = uuid_v5(&["website-1", "127.0.0.1", "Mozilla/5.0"], &sec);
        assert_eq!(derived_uuid.to_string(), "886cc7a9-90aa-54e7-858c-0a6a4cc29dd0");
    }

    #[test]
    fn verifies_argon2_and_legacy_umami_bcrypt() {
        let sys_uuid = Uuid::parse_str(SYSTEM_USER_ID).expect("valid uuid");
        assert!(has_default_password(sys_uuid, SYSTEM_USER_PASSWORD_HASH));
        assert_eq!(
            verify_password("umami", SYSTEM_USER_PASSWORD_HASH),
            PasswordCheck {
                valid: true,
                needs_upgrade: false
            }
        );
        assert_eq!(
            verify_password("wrong", SYSTEM_USER_PASSWORD_HASH),
            PasswordCheck {
                valid: false,
                needs_upgrade: false
            }
        );

        let custom_bcrypt = bcrypt::hash("secret-pass", 4).expect("bcrypt hash");
        assert_eq!(
            verify_password("secret-pass", &custom_bcrypt),
            PasswordCheck {
                valid: true,
                needs_upgrade: true
            }
        );

        let argon_hash = hash_password("venus-argon2-pass").expect("argon2 hash");
        assert!(argon_hash.starts_with("$argon2id$"));
        assert_eq!(
            verify_password("venus-argon2-pass", &argon_hash),
            PasswordCheck {
                valid: true,
                needs_upgrade: false
            }
        );
        assert_eq!(
            verify_password("wrong", &argon_hash),
            PasswordCheck {
                valid: false,
                needs_upgrade: false
            }
        );
    }
}
