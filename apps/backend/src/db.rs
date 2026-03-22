use sqlx::{postgres::PgPoolOptions, PgPool};
use tracing::info;

pub async fn connect_and_migrate(database_url: &str) -> anyhow::Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(database_url)
        .await?;

    // Run migrations at startup for local/dev simplicity. For production, you may prefer a
    // one-shot migrator job.
    info!("running db migrations");
    sqlx::migrate!("./migrations").run(&pool).await?;

    Ok(pool)
}

