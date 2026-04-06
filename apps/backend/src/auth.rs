use std::{collections::HashMap, sync::Arc, time::Duration};

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderMap, Request, StatusCode},
    middleware::Next,
    response::Response,
};
use chrono::{DateTime, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use sqlx::PgPool;
use tokio::sync::RwLock;
use tracing::{debug, warn};
use uuid::Uuid;

use crate::config::AuthConfig;
use crate::collector_tokens;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrgRole {
    Admin,
    Member,
}

impl OrgRole {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "admin" | "org:admin" => Some(Self::Admin),
            "member" | "org:member" => Some(Self::Member),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Member => "member",
        }
    }

    /// Returns true if this role can view other users' data (admin only).
    pub fn can_view_others(&self) -> bool {
        matches!(self, Self::Admin)
    }
}

#[derive(Debug, Clone)]
pub struct AuthContext {
    pub user_id: String,
    pub org_id: String,
    pub org_role: OrgRole,
    pub display_name: Option<String>,
    pub authn_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthKind {
    ClerkJwt,
    CollectorToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollectorTokenMeta {
    pub id: Uuid,
}

#[derive(Clone)]
pub struct AuthState {
    cfg: AuthConfig,
    http: reqwest::Client,
    jwks: Arc<RwLock<JwksCache>>,
}

#[derive(Clone)]
pub struct AuthMiddlewareState {
    pub auth: AuthState,
    pub pool: PgPool,
}

impl AuthState {
    pub fn new(cfg: AuthConfig) -> Self {
        Self {
            cfg,
            http: reqwest::Client::new(),
            jwks: Arc::new(RwLock::new(JwksCache::default())),
        }
    }

    pub fn cfg(&self) -> &AuthConfig {
        &self.cfg
    }
}

#[derive(Debug, Default)]
struct JwksCache {
    fetched_at: Option<std::time::Instant>,
    keys_by_kid: HashMap<String, JwkKey>,
}

#[derive(Debug, Deserialize)]
struct Jwks {
    keys: Vec<JwkKey>,
}

#[derive(Debug, Clone, Deserialize)]
struct JwkKey {
    kid: String,
    kty: String,
    n: Option<String>,
    e: Option<String>,
    alg: Option<String>,
    #[serde(rename = "use")]
    use_: Option<String>,
}

/// Clerk v2 nests org data under "o" with shortened keys.
#[derive(Debug, Deserialize)]
struct ClerkOrgClaims {
    id: Option<String>,
    rol: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ClerkClaims {
    sub: String,
    // v1 format (top-level)
    org_id: Option<String>,
    org_role: Option<String>,
    // v2 format (nested)
    o: Option<ClerkOrgClaims>,
    aud: Option<serde_json::Value>,
    iss: Option<String>,
    exp: Option<u64>,
    first_name: Option<String>,
    last_name: Option<String>,
}

pub async fn auth_middleware(
    State(state): State<AuthMiddlewareState>,
    mut req: Request<Body>,
    next: Next,
) -> Result<Response, StatusCode> {
    let token = match bearer_token(req.headers()) {
        Some(token) => token,
        None => return Err(StatusCode::UNAUTHORIZED),
    };

    if token.starts_with("li_ct_") {
        let rec = collector_tokens::lookup_collector_token(&state.pool, &token)
            .await
            .map_err(|_| StatusCode::UNAUTHORIZED)?;
        let Some(rec) = rec else {
            return Err(StatusCode::UNAUTHORIZED);
        };
        if rec.revoked_at.is_some() {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let org_role = OrgRole::parse(&rec.org_role).ok_or(StatusCode::UNAUTHORIZED)?;
        let ctx = AuthContext {
            user_id: rec.user_id,
            org_id: rec.org_id,
            org_role,
            display_name: None,
            authn_at: Utc::now(),
        };
        req.extensions_mut().insert(ctx);
        req.extensions_mut().insert(AuthKind::CollectorToken);
        req.extensions_mut().insert(CollectorTokenMeta { id: rec.id });
        return Ok(next.run(req).await);
    }

    // Debug: log the JWT payload to see what claims are present
    if let Some(payload) = token.split('.').nth(1) {
        use base64::Engine;
        if let Ok(decoded) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload) {
            if let Ok(json) = String::from_utf8(decoded) {
                debug!("JWT payload: {json}");
            }
        }
    }

    let ctx = match verify_clerk_jwt(&state.auth, &token).await {
        Ok(ctx) => ctx,
        Err(e) => {
            warn!("JWT verification failed: {e:#}");
            return Err(StatusCode::UNAUTHORIZED);
        }
    };

    // Cache display name from JWT into user_profiles (fire-and-forget).
    if let Some(ref name) = ctx.display_name {
        let pool = state.pool.clone();
        let org_id = ctx.org_id.clone();
        let user_id = ctx.user_id.clone();
        let name = name.clone();
        tokio::spawn(async move {
            let _ = sqlx::query(
                r#"INSERT INTO user_profiles (org_id, user_id, display_name, updated_at)
                   VALUES ($1, $2, $3, now())
                   ON CONFLICT (org_id, user_id) DO UPDATE SET display_name = $3, updated_at = now()"#,
            )
            .bind(&org_id)
            .bind(&user_id)
            .bind(&name)
            .execute(&pool)
            .await;
        });
    }

    req.extensions_mut().insert(ctx);
    req.extensions_mut().insert(AuthKind::ClerkJwt);
    Ok(next.run(req).await)
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let h = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let h = h.strip_prefix("Bearer ")?;
    if h.trim().is_empty() {
        None
    } else {
        Some(h.trim().to_string())
    }
}

async fn verify_clerk_jwt(state: &AuthState, token: &str) -> anyhow::Result<AuthContext> {
    let header = jsonwebtoken::decode_header(token)?;
    let kid = header.kid.ok_or_else(|| anyhow::anyhow!("missing kid"))?;

    let jwk = get_jwk_for_kid(state, &kid).await?;
    if jwk.kty != "RSA" {
        return Err(anyhow::anyhow!("unsupported kty {}", jwk.kty));
    }

    let n = jwk.n.clone().ok_or_else(|| anyhow::anyhow!("missing n"))?;
    let e = jwk.e.clone().ok_or_else(|| anyhow::anyhow!("missing e"))?;
    let decoding_key = DecodingKey::from_rsa_components(&n, &e)?;

    let mut validation = Validation::new(Algorithm::RS256);
    validation.validate_aud = false; // we validate manually due to aud being string-or-array
    validation.set_issuer(&[state.cfg().clerk_issuer.as_str()]);

    let decoded = jsonwebtoken::decode::<ClerkClaims>(token, &decoding_key, &validation)?;
    let claims = decoded.claims;

    if let Some(expected_aud) = state.cfg().clerk_audience.as_deref() {
        if !aud_contains(&claims.aud, expected_aud) {
            return Err(anyhow::anyhow!("aud mismatch"));
        }
    }

    // Support both v1 (top-level org_id/org_role) and v2 (nested o.id/o.rol)
    let org_id = claims
        .org_id
        .or_else(|| claims.o.as_ref().and_then(|o| o.id.clone()))
        .ok_or_else(|| anyhow::anyhow!("missing org_id in JWT (configure Clerk token template)"))?;
    let org_role_raw = claims
        .org_role
        .or_else(|| claims.o.as_ref().and_then(|o| o.rol.clone()))
        .ok_or_else(|| anyhow::anyhow!("missing org_role in JWT (configure Clerk token template)"))?;
    let org_role = OrgRole::parse(&org_role_raw).ok_or_else(|| anyhow::anyhow!("invalid org_role"))?;

    let display_name = [claims.first_name.as_deref(), claims.last_name.as_deref()]
        .iter()
        .filter_map(|s| *s)
        .collect::<Vec<_>>()
        .join(" ");
    let display_name = if display_name.is_empty() { None } else { Some(display_name) };

    Ok(AuthContext {
        user_id: claims.sub,
        org_id,
        org_role,
        display_name,
        authn_at: Utc::now(),
    })
}

fn aud_contains(aud: &Option<serde_json::Value>, expected: &str) -> bool {
    match aud {
        None => false,
        Some(serde_json::Value::String(s)) => s == expected,
        Some(serde_json::Value::Array(arr)) => arr.iter().any(|v| v.as_str() == Some(expected)),
        _ => false,
    }
}

async fn get_jwk_for_kid(state: &AuthState, kid: &str) -> anyhow::Result<JwkKey> {
    {
        let cache = state.jwks.read().await;
        if let Some(key) = cache.keys_by_kid.get(kid) {
            return Ok(key.clone());
        }
    }

    // Cache miss: refresh JWKS (at most once every 10 minutes).
    let refresh = {
        let cache = state.jwks.read().await;
        match cache.fetched_at {
            None => true,
            Some(t) => t.elapsed() > Duration::from_secs(600),
        }
    };

    if refresh {
        refresh_jwks(state).await?;
    }

    let cache = state.jwks.read().await;
    cache
        .keys_by_kid
        .get(kid)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("kid not found in JWKS"))
}

async fn refresh_jwks(state: &AuthState) -> anyhow::Result<()> {
    let jwks_url = state.cfg().clerk_jwks_url.as_str();

    debug!("refreshing JWKS from {jwks_url}");
    let jwks: Jwks = state.http.get(jwks_url).send().await?.error_for_status()?.json().await?;

    let mut keys_by_kid = HashMap::new();
    for k in jwks.keys {
        // Skip non-RS256 keys (defensive).
        if let Some(alg) = &k.alg {
            if alg != "RS256" {
                continue;
            }
        }
        if let Some(use_) = &k.use_ {
            if use_ != "sig" {
                continue;
            }
        }
        keys_by_kid.insert(k.kid.clone(), k);
    }

    if keys_by_kid.is_empty() {
        warn!("JWKS refresh returned no usable keys");
    }

    let mut cache = state.jwks.write().await;
    cache.fetched_at = Some(std::time::Instant::now());
    cache.keys_by_kid = keys_by_kid;
    Ok(())
}
