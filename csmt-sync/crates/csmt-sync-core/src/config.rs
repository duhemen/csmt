use crate::client::SyncConfig;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("Gagal menentukan direktori konfigurasi sistem")]
    NoConfigDir,
    #[error("Kesalahan I/O konfigurasi: {0}")]
    Io(#[from] std::io::Error),
    #[error("Kesalahan parsing JSON konfigurasi: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedAppConfig {
    pub server_url: String,
    pub email: String,
    pub password: String,
    pub local_vault_dir: String,
    pub ca_cert_path: Option<String>,
    pub allow_insecure_localhost: bool,
    pub sync_interval_secs: u64,
    pub auto_start_sync: bool,
}

impl Default for SavedAppConfig {
    fn default() -> Self {
        let default_vault = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("CSMT-Vault")
            .to_string_lossy()
            .to_string();

        Self {
            server_url: "https://127.0.0.1:9443".to_string(),
            email: "pusat@csmt.id".to_string(),
            password: String::new(),
            local_vault_dir: default_vault,
            ca_cert_path: None,
            allow_insecure_localhost: true,
            sync_interval_secs: 30,
            auto_start_sync: true,
        }
    }
}

impl From<&SavedAppConfig> for SyncConfig {
    fn from(saved: &SavedAppConfig) -> Self {
        Self {
            server_url: saved.server_url.clone(),
            email: saved.email.clone(),
            password: saved.password.clone(),
            local_vault_dir: saved.local_vault_dir.clone(),
            ca_cert_path: saved.ca_cert_path.clone(),
            allow_insecure_localhost: saved.allow_insecure_localhost,
        }
    }
}

impl SavedAppConfig {
    pub fn config_file_path() -> Result<PathBuf, ConfigError> {
        let base_dir = dirs::config_dir().ok_or(ConfigError::NoConfigDir)?;
        Ok(base_dir.join("csmt-sync").join("config.json"))
    }

    pub fn load_or_create() -> Result<Self, ConfigError> {
        let path = Self::config_file_path()?;

        if !path.exists() {
            let default_cfg = Self::default();
            default_cfg.save()?;
            return Ok(default_cfg);
        }

        let content = fs::read_to_string(&path)?;
        let mut cfg: SavedAppConfig = serde_json::from_str(&content)?;

        if let Ok(env_pass) = std::env::var("CSMT_PASSWORD") {
            if !env_pass.is_empty() {
                cfg.password = env_pass;
            }
        }
        if let Ok(env_url) = std::env::var("CSMT_SERVER_URL") {
            if !env_url.is_empty() {
                cfg.server_url = env_url;
            }
        }
        if let Ok(env_email) = std::env::var("CSMT_EMAIL") {
            if !env_email.is_empty() {
                cfg.email = env_email;
            }
        }
        if let Ok(env_vault) = std::env::var("CSMT_VAULT_DIR") {
            if !env_vault.is_empty() {
                cfg.local_vault_dir = env_vault;
            }
        }

        Ok(cfg)
    }

    pub fn save(&self) -> Result<(), ConfigError> {
        let path = Self::config_file_path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        fs::write(&path, json)?;
        Ok(())
    }
}
