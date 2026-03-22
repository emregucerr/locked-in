use std::path::{Path, PathBuf};

use tokio::io::AsyncWriteExt;
use tracing::{debug, warn};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct UploadPaths {
    pub dir: PathBuf,
    pub events_jsonl: PathBuf,
    pub screenshots_zip: PathBuf,
}

pub async fn create_job_upload_dir(base: &Path, job_id: Uuid) -> anyhow::Result<UploadPaths> {
    let dir = base.join("job").join(job_id.to_string());
    tokio::fs::create_dir_all(&dir).await?;
    Ok(UploadPaths {
        events_jsonl: dir.join("events.jsonl"),
        screenshots_zip: dir.join("screenshots.zip"),
        dir,
    })
}

pub async fn write_stream_to_file(
    mut stream: axum::extract::multipart::Field<'_>,
    path: &Path,
    max_bytes: usize,
) -> anyhow::Result<u64> {
    let mut f = tokio::fs::File::create(path).await?;
    let mut written: u64 = 0;

    while let Some(chunk) = stream.chunk().await? {
        written += chunk.len() as u64;
        if written as usize > max_bytes {
            return Err(anyhow::anyhow!("upload too large (>{} bytes)", max_bytes));
        }
        f.write_all(&chunk).await?;
    }

    f.flush().await?;
    Ok(written)
}

pub async fn delete_dir_if_exists(path: &Path) {
    match tokio::fs::remove_dir_all(path).await {
        Ok(_) => debug!("deleted uploads dir {}", path.display()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => warn!("failed deleting uploads dir {}: {err}", path.display()),
    }
}

