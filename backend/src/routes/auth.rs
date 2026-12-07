use axum::{extract::State, Json};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    auth::{hash_password, issue_jwt, verify_password, AuthContext, Role},
    db::{models::{TenantRow, UserRow}, record_audit_log},
    error::{AppError, AppResult},
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
    pub name: String,
    pub tenant_name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: UserRow,
    pub tenant: TenantRow,
    pub role: String,
}

pub async fn register(
    State(state): State<AppState>,
    Json(req): Json<RegisterRequest>,
) -> AppResult<Json<AuthResponse>> {
    let email = req.email.trim().to_lowercase();
    if !email.contains('@') || req.password.len() < 8 {
        return Err(AppError::BadRequest(
            "Provide a valid email and a password of at least 8 characters".to_string(),
        ));
    }

    let password_hash = hash_password(&req.password)?;
    let tenant_name = req
        .tenant_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("{}'s Workspace", req.name.trim()));
    let slug = format!(
        "{}-{}",
        tenant_name
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .trim_matches('-'),
        &Uuid::new_v4().to_string()[..6]
    );

    let mut tx = state.db.begin().await?;

    let user: UserRow = sqlx::query_as(
        r#"
        INSERT INTO users (email, name, password_hash)
        VALUES ($1, $2, $3)
        RETURNING id, email, name, password_hash, created_at
        "#,
    )
    .bind(&email)
    .bind(req.name.trim())
    .bind(&password_hash)
    .fetch_one(&mut *tx)
    .await?;

    let tenant: TenantRow = sqlx::query_as(
        r#"
        INSERT INTO tenants (name, slug)
        VALUES ($1, $2)
        RETURNING id, name, slug, created_at
        "#,
    )
    .bind(&tenant_name)
    .bind(&slug)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO tenant_memberships (tenant_id, user_id, role)
        VALUES ($1, $2, 'owner')
        "#,
    )
    .bind(tenant.id)
    .bind(user.id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    record_audit_log(
        &state.db,
        Some(tenant.id),
        Some(user.id),
        "auth.register",
        "user",
        Some(&user.id.to_string()),
        serde_json::json!({ "email": email }),
    )
    .await;

    let token = issue_jwt(&state.config.jwt_secret, user.id, tenant.id, Role::Owner, &user.email)?;
    Ok(Json(AuthResponse {
        token,
        user,
        tenant,
        role: "owner".to_string(),
    }))
}

pub async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> AppResult<Json<AuthResponse>> {
    let email = req.email.trim().to_lowercase();
    let user: UserRow = sqlx::query_as(
        "SELECT id, email, name, password_hash, created_at FROM users WHERE email = $1 AND is_active = TRUE",
    )
    .bind(&email)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Unauthorized("Invalid email or password".to_string()))?;

    if !verify_password(&req.password, &user.password_hash) {
        return Err(AppError::Unauthorized("Invalid email or password".to_string()));
    }

    let (tenant, role_str): (TenantRow, String) = {
        let row: (Uuid, String, String, chrono::DateTime<chrono::Utc>, String) = sqlx::query_as(
            r#"
            SELECT t.id, t.name, t.slug, t.created_at, tm.role
            FROM tenants t
            JOIN tenant_memberships tm ON tm.tenant_id = t.id
            WHERE tm.user_id = $1
            ORDER BY tm.created_at ASC
            LIMIT 1
            "#,
        )
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
        (
            TenantRow {
                id: row.0,
                name: row.1,
                slug: row.2,
                created_at: row.3,
            },
            row.4,
        )
    };

    let role = Role::from_str(&role_str).unwrap_or(Role::Viewer);
    let token = issue_jwt(&state.config.jwt_secret, user.id, tenant.id, role, &user.email)?;

    record_audit_log(
        &state.db,
        Some(tenant.id),
        Some(user.id),
        "auth.login",
        "user",
        Some(&user.id.to_string()),
        serde_json::json!({}),
    )
    .await;

    Ok(Json(AuthResponse {
        token,
        user,
        tenant,
        role: role_str,
    }))
}

pub async fn me(
    auth: AuthContext,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let user: UserRow = sqlx::query_as(
        "SELECT id, email, name, password_hash, created_at FROM users WHERE id = $1",
    )
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await?;

    let tenant: TenantRow = sqlx::query_as(
        "SELECT id, name, slug, created_at FROM tenants WHERE id = $1",
    )
    .bind(auth.tenant_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(serde_json::json!({
        "user": user,
        "tenant": tenant,
        "role": auth.role.as_str(),
    })))
}

pub async fn list_audit_logs(
    auth: AuthContext,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<serde_json::Value>>> {
    if !auth.role.can_manage_secrets() {
        return Err(AppError::Forbidden("Only owners and admins can view audit logs".to_string()));
    }
    let rows: Vec<(i64, Option<Uuid>, String, String, Option<String>, serde_json::Value, chrono::DateTime<chrono::Utc>)> =
        sqlx::query_as(
            r#"
            SELECT id, user_id, action, resource_type, resource_id, details, created_at
            FROM audit_logs
            WHERE tenant_id = $1
            ORDER BY id DESC
            LIMIT 100
            "#,
        )
        .bind(auth.tenant_id)
        .fetch_all(&state.db)
        .await?;

    let items = rows
        .into_iter()
        .map(|r| {
            serde_json::json!({
                "id": r.0,
                "user_id": r.1,
                "action": r.2,
                "resource_type": r.3,
                "resource_id": r.4,
                "details": r.5,
                "created_at": r.6,
            })
        })
        .collect();

    Ok(Json(items))
}
