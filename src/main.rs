pub mod api;
pub mod auth;
pub mod config;
pub mod crypto;
pub mod db;

use axum_server::tls_rustls::RustlsConfig;
use std::{net::SocketAddr, path::Path, sync::Arc};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    // 1. Pasang aws-lc-rs sebagai CryptoProvider default (mengaktifkan TLS 1.3 X25519MLKEM768)
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("Gagal memasang aws-lc-rs PQC provider");

    let cfg = Arc::new(config::AppConfig::from_env());

    // 2. Pastikan direktori storage_data & certs tersedia
    tokio::fs::create_dir_all(&cfg.storage_dir)
        .await
        .expect("Gagal membuat direktori storage_data");
    tokio::fs::create_dir_all("./certs")
        .await
        .expect("Gagal membuat direktori certs");

    // 3. Buat sertifikat TLS mandiri (self-signed) untuk pengembangan lokal jika belum ada
    let cert_path = Path::new("./certs/cert.pem");
    let key_path = Path::new("./certs/key.pem");
    if !cert_path.exists() || !key_path.exists() {
        tracing::info!("Membangkitkan sertifikat TLS pengembangan lokal (localhost)...");
        let subject_alt_names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
        let cert = rcgen::generate_simple_self_signed(subject_alt_names)
            .expect("Gagal membuat sertifikat TLS lokal");
        tokio::fs::write(cert_path, cert.cert.pem()).await.unwrap();
        tokio::fs::write(key_path, cert.signing_key.serialize_pem()).await.unwrap();
    }

    // 4. Hubungkan ke database PostgreSQL
    let pool = db::init_db_pool(&cfg.database_url)
        .await
        .expect("Gagal terhubung ke PostgreSQL. Pastikan Docker/PostgreSQL sudah aktif!");

    // 5. Bangkitkan pasangan kunci ML-DSA-65 server untuk penandatanganan PQC Session Token
    let auth_keys = auth::ServerAuthKeys::generate();

    let state = api::AppState {
        db: pool,
        config: cfg.clone(),
        auth_keys,
    };

    let tls_config = RustlsConfig::from_pem_file(cert_path, key_path)
        .await
        .expect("Gagal memuat konfigurasi Rustls PQC");

    let app = api::create_router(state);
    let addr: SocketAddr = format!("{}:{}", cfg.server_host, cfg.server_port)
        .parse()
        .expect("Format alamat server tidak valid");

    tracing::info!("CSMT PQC Cloud Storage aktif di https://{} (TLS 1.3 X25519MLKEM768)", addr);

    axum_server::bind_rustls(addr, tls_config)
        .serve(app.into_make_service())
        .await
        .unwrap();
}
