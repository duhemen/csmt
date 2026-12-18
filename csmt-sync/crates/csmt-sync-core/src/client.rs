use std::{fs, path::Path};
use reqwest::{multipart, Certificate, Client};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("Kesalahan HTTP/Jaringan: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Kesalahan I/O File Lokal: {0}")]
    Io(#[from] std::io::Error),
    #[error("Server menolak permintaan ({0}): {1}")]
    Api(u16, String),
    #[error("Kesalahan Konfigurasi: {0}")]
    Config(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfig {
    pub server_url: String,
    pub email: String,
    pub password: String,
    pub local_vault_dir: String,
    pub ca_cert_path: Option<String>,
    pub allow_insecure_localhost: bool,
}

#[derive(Serialize)]
struct LoginRequest<'a> {
    email: &'a str,
    password: &'a str,
}

#[derive(Deserialize, Debug, Clone)]
pub struct LoginResponse {
    pub user_id: Uuid,
    pub email: String,
    pub access_token: String,
    pub expires_in_seconds: u64,
}

#[derive(Serialize)]
struct CreateFolderRequest<'a> {
    name: &'a str,
    parent_id: Option<Uuid>,
    region_code: Option<&'a str>,
    region_name: Option<&'a str>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct FolderItem {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub region_code: Option<String>,
    pub region_name: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct FileItem {
    pub id: Uuid,
    pub folder_id: Option<Uuid>,
    pub original_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub blake3_hash: String,
    pub region_code: Option<String>,
    pub region_name: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct ListDirectoryResponse {
    pub current_folder_id: Option<Uuid>,
    pub folders: Vec<FolderItem>,
    pub files: Vec<FileItem>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct UploadResponse {
    pub file_id: Uuid,
    pub original_name: String,
    pub size_bytes: i64,
    pub blake3_hash: String,
    pub region_code: Option<String>,
}

#[derive(Clone)]
pub struct CsmtApiClient {
    http: Client,
    base_url: String,
    token: Option<String>,
}

impl CsmtApiClient {
    pub fn new(config: &SyncConfig) -> Result<Self, SyncError> {
        let mut builder = Client::builder().use_rustls_tls();

        if let Some(cert_path) = &config.ca_cert_path {
            if Path::new(cert_path).exists() {
                let pem = fs::read(cert_path)?;
                if let Ok(cert) = Certificate::from_pem(&pem) {
                    builder = builder.add_root_certificate(cert);
                }
            }
        }

        if config.allow_insecure_localhost {
            builder = builder.danger_accept_invalid_certs(true);
        }

        Ok(Self {
            http: builder.build()?,
            base_url: config.server_url.trim_end_matches('/').to_string(),
            token: None,
        })
    }

    pub async fn login(&mut self, email: &str, password: &str) -> Result<LoginResponse, SyncError> {
        let url = format!("{}/api/v1/login", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&LoginRequest { email, password })
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let msg = resp.text().await.unwrap_or_default();
            return Err(SyncError::Api(status, msg));
        }

        let data: LoginResponse = resp.json().await?;
        self.token = Some(data.access_token.clone());
        Ok(data)
    }

    fn auth_header(&self) -> Result<String, SyncError> {
        self.token
            .as_ref()
            .map(|t| format!("Bearer {}", t))
            .ok_or_else(|| SyncError::Config("Belum login: token tidak tersedia".into()))
    }

    pub async fn list_directory(&self, folder_id: Option<Uuid>) -> Result<ListDirectoryResponse, SyncError> {
        let mut url = format!("{}/api/v1/files", self.base_url);
        if let Some(fid) = folder_id {
            url = format!("{}?folder_id={}", url, fid);
        }

        let resp = self
            .http
            .get(&url)
            .header("Authorization", self.auth_header()?)
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let msg = resp.text().await.unwrap_or_default();
            return Err(SyncError::Api(status, msg));
        }

        Ok(resp.json().await?)
    }

    pub async fn create_folder(
        &self,
        name: &str,
        parent_id: Option<Uuid>,
        region_code: Option<&str>,
    ) -> Result<FolderItem, SyncError> {
        let url = format!("{}/api/v1/folders", self.base_url);
        let resp = self
            .http
            .post(&url)
            .header("Authorization", self.auth_header()?)
            .json(&CreateFolderRequest {
                name,
                parent_id,
                region_code,
                region_name: None,
            })
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let msg = resp.text().await.unwrap_or_default();
            return Err(SyncError::Api(status, msg));
        }

        Ok(resp.json().await?)
    }

    pub async fn upload_file(
        &self,
        local_path: &Path,
        folder_id: Option<Uuid>,
        region_code: Option<&str>,
    ) -> Result<UploadResponse, SyncError> {
        let url = format!("{}/api/v1/files/upload", self.base_url);
        let file_name = local_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unnamed.bin")
            .to_string();
        let bytes = tokio::fs::read(local_path).await?;

        let part = multipart::Part::bytes(bytes).file_name(file_name);
        let mut form = multipart::Form::new().part("file", part);

        if let Some(fid) = folder_id {
            form = form.text("folder_id", fid.to_string());
        }
        if let Some(rcode) = region_code {
            form = form.text("region_code", rcode.to_string());
        }

        let resp = self
            .http
            .post(&url)
            .header("Authorization", self.auth_header()?)
            .multipart(form)
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let msg = resp.text().await.unwrap_or_default();
            return Err(SyncError::Api(status, msg));
        }

        Ok(resp.json().await?)
    }

    pub async fn download_file(&self, file_id: Uuid, target_path: &Path) -> Result<(), SyncError> {
        let url = format!("{}/api/v1/files/{}/download", self.base_url, file_id);
        let resp = self
            .http
            .get(&url)
            .header("Authorization", self.auth_header()?)
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let msg = resp.text().await.unwrap_or_default();
            return Err(SyncError::Api(status, msg));
        }

        let bytes = resp.bytes().await?;
        if let Some(parent) = target_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(target_path, &bytes).await?;
        Ok(())
    }
}
