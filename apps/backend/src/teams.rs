use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::auth::{AuthContext, OrgRole};

#[derive(Debug, Serialize)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub member_count: i64,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct TeamMember {
    pub user_id: String,
    pub role: String,
    pub added_at: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateTeamRequest {
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct AddTeamMemberRequest {
    pub user_id: String,
    pub role: Option<String>, // defaults to "member"
}

#[derive(Debug, Deserialize)]
pub struct UpdateTeamMemberRequest {
    pub role: String,
}

pub async fn list_teams(pool: &PgPool, org_id: &str) -> anyhow::Result<Vec<Team>> {
    let rows = sqlx::query(
        r#"
        SELECT t.id, t.name, t.created_at, COUNT(tm.user_id) AS member_count
        FROM teams t
        LEFT JOIN team_members tm ON tm.team_id = t.id
        WHERE t.org_id = $1
        GROUP BY t.id
        ORDER BY t.name ASC
        "#,
    )
    .bind(org_id)
    .fetch_all(pool)
    .await?;

    let mut teams = Vec::with_capacity(rows.len());
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let name: String = row.try_get("name")?;
        let member_count: i64 = row.try_get("member_count")?;
        let created_at: DateTime<Utc> = row.try_get("created_at")?;
        teams.push(Team {
            id: id.to_string(),
            name,
            member_count,
            created_at: created_at.to_rfc3339(),
        });
    }
    Ok(teams)
}

pub async fn create_team(pool: &PgPool, org_id: &str, name: &str) -> anyhow::Result<Team> {
    let id = Uuid::new_v4();
    let now = Utc::now();
    sqlx::query(
        r#"
        INSERT INTO teams (id, org_id, name, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $4)
        "#,
    )
    .bind(id)
    .bind(org_id)
    .bind(name)
    .bind(now)
    .execute(pool)
    .await?;

    Ok(Team {
        id: id.to_string(),
        name: name.to_string(),
        member_count: 0,
        created_at: now.to_rfc3339(),
    })
}

pub async fn delete_team(pool: &PgPool, org_id: &str, team_id: Uuid) -> anyhow::Result<bool> {
    let result = sqlx::query(
        r#"DELETE FROM teams WHERE id = $1 AND org_id = $2"#,
    )
    .bind(team_id)
    .bind(org_id)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn list_team_members(
    pool: &PgPool,
    org_id: &str,
    team_id: Uuid,
) -> anyhow::Result<Vec<TeamMember>> {
    let rows = sqlx::query(
        r#"
        SELECT user_id, role, added_at
        FROM team_members
        WHERE team_id = $1 AND org_id = $2
        ORDER BY added_at ASC
        "#,
    )
    .bind(team_id)
    .bind(org_id)
    .fetch_all(pool)
    .await?;

    let mut members = Vec::with_capacity(rows.len());
    for row in rows {
        let user_id: String = row.try_get("user_id")?;
        let role: String = row.try_get("role")?;
        let added_at: DateTime<Utc> = row.try_get("added_at")?;
        members.push(TeamMember {
            user_id,
            role,
            added_at: added_at.to_rfc3339(),
        });
    }
    Ok(members)
}

pub async fn add_team_member(
    pool: &PgPool,
    org_id: &str,
    team_id: Uuid,
    user_id: &str,
    role: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        INSERT INTO team_members (team_id, org_id, user_id, role)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (team_id, user_id) DO UPDATE SET role = EXCLUDED.role
        "#,
    )
    .bind(team_id)
    .bind(org_id)
    .bind(user_id)
    .bind(role)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_team_member_role(
    pool: &PgPool,
    org_id: &str,
    team_id: Uuid,
    user_id: &str,
    role: &str,
) -> anyhow::Result<bool> {
    let result = sqlx::query(
        r#"
        UPDATE team_members SET role = $1
        WHERE team_id = $2 AND org_id = $3 AND user_id = $4
        "#,
    )
    .bind(role)
    .bind(team_id)
    .bind(org_id)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn remove_team_member(
    pool: &PgPool,
    org_id: &str,
    team_id: Uuid,
    user_id: &str,
) -> anyhow::Result<bool> {
    let result = sqlx::query(
        r#"
        DELETE FROM team_members
        WHERE team_id = $1 AND org_id = $2 AND user_id = $3
        "#,
    )
    .bind(team_id)
    .bind(org_id)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// Returns the list of user_ids that the given auth context is allowed to see.
/// - Admin: returns None (meaning "all users in org" — no filter).
/// - Member: returns Some(vec![own user_id]).
pub async fn visible_user_ids(
    _pool: &PgPool,
    ctx: &AuthContext,
) -> anyhow::Result<Option<Vec<String>>> {
    match ctx.org_role {
        OrgRole::Admin => Ok(None), // no filter, sees everyone
        OrgRole::Member => Ok(Some(vec![ctx.user_id.clone()])),
    }
}
