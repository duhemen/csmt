use aes_gcm::{
    aead::{Aead, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use ml_dsa::{
    signature::{Keypair, Signer, Verifier}, MlDsa65, Seed, SigningKey as DsaSigningKey, VerifyingKey as DsaVerifyingKey,
};
use ml_kem::{
    kem::{Decapsulate, Encapsulate},
    EncodedSizeUser, KemCore, MlKem1024,
};
use rand::RngCore;

/// Struktur pasangan kunci PQC milik pengguna
pub struct UserPqcKeys {
    pub kem_encaps_key: Vec<u8>, // Kunci publik untuk enkripsi file (ML-KEM-1024)
    pub kem_decaps_key: Vec<u8>, // Kunci privat untuk dekripsi file
    pub dsa_verify_key: Vec<u8>, // Kunci publik untuk verifikasi tanda tangan (ML-DSA-65)
    pub dsa_sign_seed: [u8; 32], // Seed 32-byte kunci privat ML-DSA-65 (Standar FIPS 204)
}

/// Hasil pembungkusan file terenkripsi PQE
pub struct PqeEncryptedPayload {
    pub kem_ciphertext: Vec<u8>, // Kunci simetris yang dibungkus ML-KEM-1024
    pub nonce: [u8; 12],         // Nonce unik AES-256-GCM
    pub encrypted_data: Vec<u8>, // Isi file terenkripsi
    pub signature: Vec<u8>,      // Tanda tangan digital ML-DSA-65
}

/// 1. Membangkitkan identitas PQC lengkap (ML-KEM-1024 + ML-DSA-65)
pub fn generate_user_pqc_keys() -> UserPqcKeys {
    let mut rng = OsRng;

    // Generate ML-KEM-1024 Keypair
    let (dk, ek) = MlKem1024::generate(&mut rng);

    // Generate ML-DSA-65 Keypair dari 32-byte OS Random Seed
    let mut seed_bytes = [0u8; 32];
    rng.fill_bytes(&mut seed_bytes);
    let seed = Seed::from(seed_bytes);
    let signing_key = DsaSigningKey::<MlDsa65>::from_seed(&seed);
    let verifying_key = signing_key.verifying_key();

    UserPqcKeys {
        kem_encaps_key: ek.as_bytes().to_vec(),
        kem_decaps_key: dk.as_bytes().to_vec(),
        dsa_verify_key: verifying_key.encode().to_vec(),
        dsa_sign_seed: seed_bytes,
    }
}

/// 2. Enkripsi data dengan PQE (ML-KEM-1024 + AES-256-GCM) & tanda tangan ML-DSA-65
pub fn encrypt_and_sign_pqe(
    plaintext: &[u8],
    recipient_kem_ek_bytes: &[u8],
    sender_dsa_seed: &[u8; 32],
) -> Result<PqeEncryptedPayload, &'static str> {
    let mut rng = OsRng;

    // Muat Encapsulation Key (Kunci Publik ML-KEM-1024)
    let ek_array = recipient_kem_ek_bytes
        .try_into()
        .map_err(|_| "Panjang kunci publik ML-KEM tidak valid")?;
    let ek = <MlKem1024 as KemCore>::EncapsulationKey::from_bytes(ek_array);

    // Lakukan Encapsulation untuk menghasilkan Shared Secret (256-bit) & KEM Ciphertext
    let (kem_ct, shared_secret) = ek
        .encapsulate(&mut rng)
        .map_err(|_| "Gagal melakukan ML-KEM encapsulation")?;

    // Gunakan Shared Secret (32 byte) sebagai kunci AES-256-GCM
    let cipher = Aes256Gcm::new_from_slice(shared_secret.as_slice())
        .map_err(|_| "Kunci AES-256 tidak valid")?;

    let mut nonce_bytes = [0u8; 12];
    rng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let encrypted_data = cipher
        .encrypt(nonce, plaintext)
        .map_err(|_| "Gagal mengenkripsi payload dengan AES-256-GCM")?;

    // Rekonstruksi SigningKey dari Seed 32-byte & tanda tangani ciphertext
    let seed = Seed::from(*sender_dsa_seed);
    let signing_key = DsaSigningKey::<MlDsa65>::from_seed(&seed);
    let signature = signing_key.sign(&encrypted_data);

    Ok(PqeEncryptedPayload {
        kem_ciphertext: kem_ct.as_slice().to_vec(),
        nonce: nonce_bytes,
        encrypted_data,
        signature: signature.encode().to_vec(),
    })
}

/// 3. Verifikasi tanda tangan ML-DSA-65 & Dekripsi data PQE
pub fn verify_and_decrypt_pqe(
    payload: &PqeEncryptedPayload,
    recipient_kem_dk_bytes: &[u8],
    sender_dsa_vk_bytes: &[u8],
) -> Result<Vec<u8>, &'static str> {
    // Verifikasi integritas & keaslian tanda tangan ML-DSA-65 terlebih dahulu
    let vk_array = sender_dsa_vk_bytes
        .try_into()
        .map_err(|_| "Panjang kunci publik ML-DSA tidak valid")?;
    let verifying_key = DsaVerifyingKey::<MlDsa65>::decode(vk_array);

    let sig_array = payload
        .signature
        .as_slice()
        .try_into()
        .map_err(|_| "Format tanda tangan ML-DSA tidak valid")?;
    let signature = ml_dsa::Signature::<MlDsa65>::decode(sig_array)
        .ok_or("Gagal mendekode tanda tangan ML-DSA")?;

    verifying_key
        .verify(&payload.encrypted_data, &signature)
        .map_err(|_| "PERINGATAN KEAMANAN: Tanda tangan PQC tidak valid atau file telah diubah!")?;

    // Dekapsulasi kunci menggunakan kunci privat ML-KEM-1024
    let dk_array = recipient_kem_dk_bytes
        .try_into()
        .map_err(|_| "Panjang kunci privat ML-KEM tidak valid")?;
    let dk = <MlKem1024 as KemCore>::DecapsulationKey::from_bytes(dk_array);

    let ct_array = payload
        .kem_ciphertext
        .as_slice()
        .try_into()
        .map_err(|_| "Panjang KEM ciphertext tidak valid")?;

    let shared_secret = dk
        .decapsulate(ct_array)
        .map_err(|_| "Gagal melakukan ML-KEM decapsulation")?;

    // Dekripsi data dengan AES-256-GCM
    let cipher = Aes256Gcm::new_from_slice(shared_secret.as_slice())
        .map_err(|_| "Kunci AES-256 tidak valid")?;
    let nonce = Nonce::from_slice(&payload.nonce);

    cipher
        .decrypt(nonce, payload.encrypted_data.as_ref())
        .map_err(|_| "Gagal mendekripsi data file")
}

use argon2::Argon2;

/// 4. Turunkan Key Encryption Key (KEK) 32-byte dari password & key_salt menggunakan Argon2id
pub fn derive_kek_from_password(password: &str, key_salt: &[u8]) -> Result<[u8; 32], &'static str> {
    let mut kek = [0u8; 32];
    Argon2::default()
        .hash_password_into(password.as_bytes(), key_salt, &mut kek)
        .map_err(|_| "Gagal menurunkan KEK dengan Argon2id")?;
    Ok(kek)
}

/// 5. Bungkus (enkripsi) kunci privat menggunakan KEK dengan AES-256-GCM (hasil: 12-byte nonce || ciphertext)
pub fn wrap_private_key(plaintext_key: &[u8], kek: &[u8; 32]) -> Result<Vec<u8>, &'static str> {
    let mut rng = OsRng;
    let cipher = Aes256Gcm::new_from_slice(kek).map_err(|_| "KEK AES-256 tidak valid")?;

    let mut nonce_bytes = [0u8; 12];
    rng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext_key)
        .map_err(|_| "Gagal mengenkripsi kunci privat dengan KEK")?;

    let mut wrapped = Vec::with_capacity(12 + ciphertext.len());
    wrapped.extend_from_slice(&nonce_bytes);
    wrapped.extend_from_slice(&ciphertext);
    Ok(wrapped)
}

/// 6. Buka bungkus (dekripsi) kunci privat menggunakan KEK dengan AES-256-GCM
pub fn unwrap_private_key(wrapped_key: &[u8], kek: &[u8; 32]) -> Result<Vec<u8>, &'static str> {
    if wrapped_key.len() < 13 {
        return Err("Data kunci privat terenkripsi rusak atau terlalu pendek");
    }
    let (nonce_bytes, ciphertext) = wrapped_key.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(kek).map_err(|_| "KEK AES-256 tidak valid")?;
    let nonce = Nonce::from_slice(nonce_bytes);

    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| "Gagal membuka kunci privat: password/KEK salah atau data korup")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pqe_encrypt_sign_and_decrypt() {
        let keys = generate_user_pqc_keys();
        let rahasia = b"Dokumen Rahasia Negara & Kunci Master Cloud Storage 2026!";

        let terenkripsi = encrypt_and_sign_pqe(
            rahasia,
            &keys.kem_encaps_key,
            &keys.dsa_sign_seed,
        )
        .expect("Enkripsi PQE gagal");

        let hasil_dekripsi = verify_and_decrypt_pqe(
            &terenkripsi,
            &keys.kem_decaps_key,
            &keys.dsa_verify_key,
        )
        .expect("Dekripsi PQE gagal");

        assert_eq!(rahasia.to_vec(), hasil_dekripsi);
    }

    #[test]
    fn test_zero_knowledge_key_wrapping() {
        let keys = generate_user_pqc_keys();
        let salt = b"0123456789abcdef";
        let kek = derive_kek_from_password("PasswordSuperKuat2026!", salt).expect("KEK gagal");

        let wrapped_dk = wrap_private_key(&keys.kem_decaps_key, &kek).expect("Wrap DK gagal");
        let unwrapped_dk = unwrap_private_key(&wrapped_dk, &kek).expect("Unwrap DK gagal");
        assert_eq!(keys.kem_decaps_key, unwrapped_dk);

        let kek_salah = derive_kek_from_password("PasswordSalah", salt).expect("KEK gagal");
        assert!(unwrap_private_key(&wrapped_dk, &kek_salah).is_err());
    }
}
