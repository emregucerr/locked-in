use std::{net::SocketAddr, path::PathBuf, time::Duration};

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub http_addr: SocketAddr,
    pub database_url: String,
    pub uploads_dir: PathBuf,
    pub activity_assets_dir: PathBuf,
    pub upload_ttl: Duration,
    pub job_poll_interval: Duration,
    pub max_upload_bytes: usize,
    pub screenshot_retention_days: i64,
    pub thumbnail_max_edge: u32,
    pub thumbnail_blur_sigma: f32,
    pub live_poll_interval: Duration,

    pub auth: AuthConfig,
    pub openrouter: OpenRouterConfig,
}

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub clerk_issuer: String,
    pub clerk_jwks_url: String,
    pub clerk_audience: Option<String>,
    pub clerk_secret_key: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OpenRouterConfig {
    pub api_key: Option<String>,
    pub model: String,
    pub chat_model: String,
    pub referer: String,
    pub title: String,
    pub max_images_per_request: usize,
    pub frontend_url: String,
}

impl AppConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        // Best-effort: load .env for local dev, ignore if missing.
        let _ = dotenvy::dotenv();

        let http_addr = env_or("HTTP_ADDR", "127.0.0.1:8080").parse()?;
        let database_url = env_req("DATABASE_URL")?;

        let uploads_dir = absolutize(PathBuf::from(env_or("UPLOADS_DIR", "./.local/uploads")))?;
        let activity_assets_dir =
            absolutize(PathBuf::from(env_or("ACTIVITY_ASSETS_DIR", "./.local/activity-assets")))?;
        let upload_ttl = Duration::from_secs(env_u64_or("UPLOAD_TTL_SECONDS", 3600)?);
        let job_poll_interval = Duration::from_millis(env_u64_or("JOB_POLL_INTERVAL_MS", 500)?);
        let max_upload_bytes = env_usize_or("MAX_UPLOAD_BYTES", 200 * 1024 * 1024)?; // 200MB default
        let screenshot_retention_days = env_i64_or("SCREENSHOT_RETENTION_DAYS", 7)?;
        let thumbnail_max_edge = env_u32_or("THUMBNAIL_MAX_EDGE", 320)?;
        let thumbnail_blur_sigma = env_f32_or("THUMBNAIL_BLUR_SIGMA", 14.0)?;
        let live_poll_interval = Duration::from_millis(env_u64_or("LIVE_POLL_INTERVAL_MS", 15_000)?);

        let auth = AuthConfig {
            clerk_issuer: env_req("CLERK_ISSUER")?,
            clerk_jwks_url: env_req("CLERK_JWKS_URL")?,
            clerk_audience: env_opt("CLERK_AUDIENCE"),
            clerk_secret_key: env_opt("CLERK_SECRET_KEY"),
        };

        let openrouter = OpenRouterConfig {
            api_key: env_opt("OPENROUTER_API_KEY"),
            model: env_or("OPENROUTER_MODEL", "openai/gpt-5-nano").to_string(),
            chat_model: env_or("CHAT_MODEL", "anthropic/claude-sonnet-4").to_string(),
            referer: env_or("OPENROUTER_REFERER", "http://localhost").to_string(),
            title: env_or("OPENROUTER_TITLE", "locked-in-local").to_string(),
            max_images_per_request: env_usize_or("OPENROUTER_MAX_IMAGES_PER_REQUEST", 50)?,
            frontend_url: env_or("FRONTEND_URL", "http://localhost:3001").to_string(),
        };

        Ok(Self {
            http_addr,
            database_url,
            uploads_dir,
            activity_assets_dir,
            upload_ttl,
            job_poll_interval,
            max_upload_bytes,
            screenshot_retention_days,
            thumbnail_max_edge,
            thumbnail_blur_sigma,
            live_poll_interval,
            auth,
            openrouter,
        })
    }
}

fn env_req(key: &str) -> anyhow::Result<String> {
    std::env::var(key).map_err(|_| anyhow::anyhow!("{key} is required"))
}

fn env_opt(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|s| !s.trim().is_empty())
}

fn env_or(key: &str, default: &str) -> String {
    env_opt(key).unwrap_or_else(|| default.to_string())
}

fn env_u64_or(key: &str, default: u64) -> anyhow::Result<u64> {
    match env_opt(key) {
        None => Ok(default),
        Some(v) => Ok(v.parse::<u64>()?),
    }
}

fn env_usize_or(key: &str, default: usize) -> anyhow::Result<usize> {
    match env_opt(key) {
        None => Ok(default),
        Some(v) => Ok(v.parse::<usize>()?),
    }
}

fn env_i64_or(key: &str, default: i64) -> anyhow::Result<i64> {
    match env_opt(key) {
        None => Ok(default),
        Some(v) => Ok(v.parse::<i64>()?),
    }
}

fn env_u32_or(key: &str, default: u32) -> anyhow::Result<u32> {
    match env_opt(key) {
        None => Ok(default),
        Some(v) => Ok(v.parse::<u32>()?),
    }
}

fn env_f32_or(key: &str, default: f32) -> anyhow::Result<f32> {
    match env_opt(key) {
        None => Ok(default),
        Some(v) => Ok(v.parse::<f32>()?),
    }
}

fn env_bool_or(key: &str, default: bool) -> bool {
    match env_opt(key) {
        None => default,
        Some(v) => matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES" | "on" | "ON"),
    }
}

fn absolutize(p: PathBuf) -> anyhow::Result<PathBuf> {
    if p.is_absolute() {
        return Ok(p);
    }
    Ok(std::env::current_dir()?.join(p))
}
