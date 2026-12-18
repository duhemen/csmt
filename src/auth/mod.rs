use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
    time::{SystemTime, UNIX_EPOCH},
};
use axum::{
    extract::{FromRef, FromRequestParts},
    http::{header, request::Parts, StatusCode},
};
use ml_dsa::{
    signature::{Keypair, Signer, Verifier},
    MlDsa65, Seed, SigningKey as DsaSigningKey, VerifyingKey as DsaVerifyingKey,
};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::api::AppState;

/// Kunci privat PQC pengguna yang sudah dibuka (unwrapped) sementara di memori selama sesi aktif
#[derive(Clone)]
pub struct UnlockedUserKeys {
    pub kem_decaps_key: Vec<u8>,
    pub dsa_sign_seed: [u8; 32],
    pub exp: u64,
}

/// Kunci PQC milik server + Session Vault (Zero-Knowledge In-Memory Key Cache)
#[derive(Clone)]
pub struct ServerAuthKeys {
    pub sign_seed: [u8; 32],
    pub verify_key: Vec<u8>,
    pub vault: Arc<RwLock<HashMap<Uuid, UnlockedUserKeys>>>,
}

impl ServerAuthKeys {
    pub fn generate() -> Self {
        let mut rng = OsRng;
        let mut seed_bytes = [0u8; 32];
        rng.fill_bytes(&mut seed_bytes);

        let seed = Seed::from(seed_bytes);
        let signing_key = DsaSigningKey::<MlDsa65>::from_seed(&seed);
        let verifying_key = signing_key.verifying_key();

        Self {
            sign_seed: seed_bytes,
            verify_key: verifying_key.encode().to_vec(),
            vault: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionClaims {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub email: String,
    pub exp: u64,
}

#[derive(Clone)]
pub struct AuthenticatedUser {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub email: String,
    pub role: String,
    pub kem_decaps_key: Vec<u8>,
    pub dsa_sign_seed: [u8; 32],
}

impl<S> FromRequestParts<S> for AuthenticatedUser
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = (StatusCode, String);

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app_state = AppState::from_ref(state);
        let auth_header = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|val| val.to_str().ok())
            .ok_or((StatusCode::UNAUTHORIZED, "Header Authorization: Bearer <token> wajib disertakan".to_string()))?;

        let token = auth_header
            .strip_prefix("Bearer ")
            .ok_or((StatusCode::UNAUTHORIZED, "Format Authorization harus 'Bearer <token>'".to_string()))?;

        let claims = verify_pqc_token(token.trim(), &app_state.auth_keys)
            .map_err(|e| (StatusCode::UNAUTHORIZED, e.to_string()))?;

        let unlocked = {
            let vault = app_state.auth_keys.vault.read().map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, "Gagal mengakses session vault".to_string())
            })?;
            vault.get(&claims.session_id).cloned()
        };

        let keys = unlocked.ok_or((
            StatusCode::UNAUTHORIZED,
            "Sesi kunci tidak aktif atau telah logout, silakan login ulang".to_string(),
        ))?;

        let user_row = sqlx::query("SELECT role, is_active FROM users WHERE id = $1")
            .bind(claims.user_id)
            .fetch_optional(&app_state.db)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
            .ok_or((StatusCode::UNAUTHORIZED, "Akun pengguna tidak ditemukan".to_string()))?;

        let is_active: bool = user_row.get("is_active");
        if !is_active {
            return Err((StatusCode::FORBIDDEN, "Akun Anda telah dinonaktifkan oleh administrator".to_string()));
        }

        let role: String = user_row.get("role");

        Ok(AuthenticatedUser {
            session_id: claims.session_id,
            user_id: claims.user_id,
            email: claims.email,
            role,
            kem_decaps_key: keys.kem_decaps_key,
            dsa_sign_seed: keys.dsa_sign_seed,
        })
    }
}
/// Extractor khusus untuk endpoint yang hanya boleh diakses oleh Role 'admin'
#[derive(Clone)]
pub struct AdminUser(pub AuthenticatedUser);

impl<S> FromRequestParts<S> for AdminUser
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = (StatusCode, String);

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let user = AuthenticatedUser::from_request_parts(parts, state).await?;
        if user.role != "admin" {
            return Err((
                StatusCode::FORBIDDEN,
                "Akses ditolak: Endpoint ini memerlukan hak akses administrator".to_string(),
            ));
        }
        Ok(AdminUser(user))
    }
}

pub fn revoke_session(session_id: Uuid, server_keys: &ServerAuthKeys) -> Result<(), &'static str> {
    let mut vault = server_keys.vault.write().map_err(|_| "Gagal mengunci session vault")?;
    vault.remove(&session_id);
    Ok(())
}

pub fn issue_pqc_token(
    user_id: Uuid,
    email: &str,
    ttl_seconds: u64,
    unlocked_keys: UnlockedUserKeys,
    server_keys: &ServerAuthKeys,
) -> Result<String, &'static str> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Gagal membaca waktu sistem")?
        .as_secs();

    let session_id = Uuid::new_v4();
    let exp = now + ttl_seconds;

    {
        let mut vault = server_keys.vault.write().map_err(|_| "Gagal mengunci session vault")?;
        vault.retain(|_, v| v.exp > now);
        vault.insert(session_id, UnlockedUserKeys { exp, ..unlocked_keys });
    }

    let payload_bytes = format!(
        "{{\"session_id\":\"{}\",\"user_id\":\"{}\",\"email\":\"{}\",\"exp\":{}}}",
        session_id, user_id, email, exp
    )
    .into_bytes();

    let seed = Seed::from(server_keys.sign_seed);
    let signing_key = DsaSigningKey::<MlDsa65>::from_seed(&seed);
    let signature = signing_key.sign(&payload_bytes);

    Ok(format!("{}.{}", hex::encode(&payload_bytes), hex::encode(signature.encode())))
}

pub fn verify_pqc_token(
    token: &str,
    server_keys: &ServerAuthKeys,
) -> Result<SessionClaims, &'static str> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 2 {
        return Err("Format PQC token tidak valid");
    }

    let payload_bytes = hex::decode(parts[0]).map_err(|_| "Payload token bukan hex valid")?;
    let sig_bytes = hex::decode(parts[1]).map_err(|_| "Signature token bukan hex valid")?;

    let vk_array = server_keys.verify_key.as_slice().try_into().map_err(|_| "Kunci publik ML-DSA server tidak valid")?;
    let verifying_key = DsaVerifyingKey::<MlDsa65>::decode(vk_array);

    let sig_array = sig_bytes.as_slice().try_into().map_err(|_| "Panjang signature ML-DSA-65 tidak sesuai")?;
    let signature = ml_dsa::Signature::<MlDsa65>::decode(sig_array).ok_or("Gagal mendekode signature ML-DSA-65")?;

    verifying_key
        .verify(&payload_bytes, &signature)
        .map_err(|_| "Tanda tangan PQC token tidak sah atau telah dimodifikasi!")?;

    let payload_str = std::str::from_utf8(&payload_bytes).map_err(|_| "Payload token bukan UTF-8 valid")?;
    let claims = parse_claims_json(payload_str)?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Gagal membaca waktu sistem")?
        .as_secs();

    if now > claims.exp {
        return Err("Sesi token telah kedaluwarsa, silakan login ulang");
    }

    Ok(claims)
}

fn parse_claims_json(raw: &str) -> Result<SessionClaims, &'static str> {
    let trimmed = raw.trim().trim_start_matches('{').trim_end_matches('}');
    let mut session_id: Option<Uuid> = None;
    let mut user_id: Option<Uuid> = None;
    let mut email: Option<String> = None;
    let mut exp: Option<u64> = None;

    for pair in trimmed.split(',') {
        let mut kv = pair.splitn(2, ':');
        let k = kv.next().unwrap_or("").trim().trim_matches('"');
        let v = kv.next().unwrap_or("").trim().trim_matches('"');
        match k {
            "session_id" => session_id = Some(Uuid::parse_str(v).map_err(|_| "UUID session_id tidak valid")?),
            "user_id" => user_id = Some(Uuid::parse_str(v).map_err(|_| "UUID user_id tidak valid")?),
            "email" => email = Some(v.to_string()),
            "exp" => exp = Some(v.parse::<u64>().map_err(|_| "Timestamp exp tidak valid")?),
            _ => {}
        }
    }

    Ok(SessionClaims {
        session_id: session_id.ok_or("Field session_id hilang di token")?,
        user_id: user_id.ok_or("Field user_id hilang di token")?,
        email: email.ok_or("Field email hilang di token")?,
        exp: exp.ok_or("Field exp hilang di token")?,
    })
}
