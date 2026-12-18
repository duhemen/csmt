use sqlx::{postgres::PgPoolOptions, PgPool};
use std::time::Duration;

pub async fn init_db_pool(database_url: &str) -> Result<PgPool, sqlx::Error> {
    let pool = PgPoolOptions::new()
        .max_connections(20)
        .acquire_timeout(Duration::from_secs(5))
        .connect(database_url)
        .await?;

    run_spatial_migrations(&pool).await?;
    Ok(pool)
}

async fn run_spatial_migrations(pool: &PgPool) -> Result<(), sqlx::Error> {
    let migrations = [
        "ALTER TABLE folders ADD COLUMN IF NOT EXISTS region_code VARCHAR(16)",
        "ALTER TABLE folders ADD COLUMN IF NOT EXISTS region_name VARCHAR(120)",
        "ALTER TABLE files ADD COLUMN IF NOT EXISTS region_code VARCHAR(16)",
        "ALTER TABLE files ADD COLUMN IF NOT EXISTS region_name VARCHAR(120)",
    ];
    for sql in migrations {
        sqlx::query(sql).execute(pool).await?;
    }
    Ok(())
}