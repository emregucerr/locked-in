use std::sync::Arc;

use locked_in_backend::{
    auth::AuthState,
    config::AppConfig,
    db,
    http::{self, ApiState},
};
use tracing::info;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let cfg = Arc::new(AppConfig::from_env()?);
    let pool = db::connect_and_migrate(&cfg.database_url).await?;

    tokio::fs::create_dir_all(&cfg.uploads_dir).await?;

    let auth_state = AuthState::new(cfg.auth.clone());
    let api_state = ApiState {
        cfg: Arc::clone(&cfg),
        pool,
        http: reqwest::Client::new(),
    };

    let app = http::router(api_state, auth_state);
    let listener = tokio::net::TcpListener::bind(cfg.http_addr).await?;
    info!("api listening on {}", cfg.http_addr);

    axum::serve(listener, app).await?;
    Ok(())
}

