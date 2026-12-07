pub mod models;

use sqlx::PgPool;
use uuid::Uuid;

pub async fn record_audit_log(
    db: &PgPool,
    tenant_id: Option<Uuid>,
    user_id: Option<Uuid>,
    action: &str,
    resource_type: &str,
    resource_id: Option<&str>,
    details: serde_json::Value,
) {
    let res = sqlx::query(
        r#"
        INSERT INTO audit_logs (tenant_id, user_id, action, resource_type, resource_id, details)
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(tenant_id)
    .bind(user_id)
    .bind(action)
    .bind(resource_type)
    .bind(resource_id)
    .bind(details)
    .execute(db)
    .await;

    if let Err(err) = res {
        tracing::warn!(error = ?err, action, "Failed to write audit log");
    }
}
