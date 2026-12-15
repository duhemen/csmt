use std::env;

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub server_host: String,
    pub server_port: u16,
    pub storage_dir: String,
    pub database_url: String,
}

impl AppConfig {
    pub fn from_env() -> Self {
        dotenvy::dotenv().ok();

        Self {
            server_host: env::var("SERVER_HOST").unwrap_or_else(|_| "127.0.0.1".to_string()),
            server_port: env::var("SERVER_PORT")
                .unwrap_or_else(|_| "8443".to_string())
                .parse()
                .expect("SERVER_PORT harus berupa angka"),
            storage_dir: env::var("STORAGE_DIR").unwrap_or_else(|_| "./storage_data".to_string()),
            database_url: env::var("DATABASE_URL")
                .expect("DATABASE_URL wajib diatur di dalam file .env"),
        }
    }
}
