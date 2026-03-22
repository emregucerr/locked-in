use anyhow::Context;
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::{AuthContext, OrgRole};

#[derive(Debug, Clone)]
pub struct InsertedCollectorToken {
    pub id: Uuid,
    pub raw_token: String,
}

#[derive(Debug, Clone)]
pub struct CollectorTokenRecord {
    pub id: Uuid,
    pub org_id: String,
    pub user_id: String,
    pub org_role: String,
    pub revoked_at: Option<chrono::DateTime<chrono::Utc>>,
}

pub fn generate_raw_token() -> String {
    let mut bytes = [0u8; 32];
    let mut rng = rand::rng();
    rng.fill_bytes(&mut bytes);
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    format!("li_ct_{b64}")
}

pub fn hash_token_hex(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    format!("{:x}", h.finalize())
}

pub async fn insert_collector_token(
    pool: &PgPool,
    ctx: &AuthContext,
    name: Option<&str>,
) -> anyhow::Result<InsertedCollectorToken> {
    let id = Uuid::new_v4();
    let raw = generate_raw_token();
    let token_hash = hash_token_hex(&raw);

    let org_role = match ctx.org_role {
        OrgRole::Admin => "admin",
        OrgRole::Member => "member",
    };

    sqlx::query(
        r#"
        INSERT INTO collector_tokens
          (id, org_id, user_id, org_role, token_hash, name)
        VALUES
          ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(id)
    .bind(&ctx.org_id)
    .bind(&ctx.user_id)
    .bind(org_role)
    .bind(&token_hash)
    .bind(name)
    .execute(pool)
    .await
    .context("insert collector token")?;

    Ok(InsertedCollectorToken {
        id,
        raw_token: raw,
    })
}

pub async fn lookup_collector_token(pool: &PgPool, raw: &str) -> anyhow::Result<Option<CollectorTokenRecord>> {
    if !raw.starts_with("li_ct_") {
        return Ok(None);
    }

    let token_hash = hash_token_hex(raw);
    let row = sqlx::query_as::<_, (Uuid, String, String, String, Option<chrono::DateTime<chrono::Utc>>)>(
        r#"
        SELECT id, org_id, user_id, org_role, revoked_at
        FROM collector_tokens
        WHERE token_hash = $1
        "#,
    )
    .bind(&token_hash)
    .fetch_optional(pool)
    .await
    .context("lookup collector token")?;

    Ok(row.map(|(id, org_id, user_id, org_role, revoked_at)| CollectorTokenRecord {
        id,
        org_id,
        user_id,
        org_role,
        revoked_at,
    }))
}

pub async fn touch_last_used(pool: &PgPool, token_id: Uuid) -> anyhow::Result<()> {
    let _ = sqlx::query(
        r#"
        UPDATE collector_tokens
        SET last_used_at = now()
        WHERE id = $1
        "#,
    )
    .bind(token_id)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_format_and_hash_stable() {
        let t = generate_raw_token();
        assert!(t.starts_with("li_ct_"));
        let h1 = hash_token_hex(&t);
        let h2 = hash_token_hex(&t);
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);
    }
}
