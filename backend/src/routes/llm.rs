use axum::{
    extract::{Path, State},
    Json,
};
use serde::Deserialize;

use crate::{
    auth::AuthContext,
    crypto::encrypt_secret,
    db::{models::ProviderCredentialView, record_audit_log},
    error::{AppError, AppResult},
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct UpsertCredentialRequest {
    pub provider: String,
    pub api_key: String,
    pub base_url: Option<String>,
    pub default_model: Option<String>,
    pub is_enabled: Option<bool>,
}

const ALLOWED_PROVIDERS: &[&str] = &[
    "openai",
    "anthropic",
    "google_gemini",
    "deepseek",
    "mistral",
    "groq",
    "ollama",
    "openai_compatible",
    "github",
];

pub async fn list_models(
    _auth: AuthContext,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let models = state.ai_client.list_models().await?;
    Ok(Json(models))
}

pub async fn list_credentials(
    auth: AuthContext,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<ProviderCredentialView>>> {
    let rows: Vec<(String, String, Option<String>, Option<String>, bool, chrono::DateTime<chrono::Utc>)> =
        sqlx::query_as(
            r#"
            SELECT provider, key_hint, base_url, default_model, is_enabled, updated_at
            FROM provider_credentials
            WHERE tenant_id = $1
            ORDER BY provider ASC
            "#,
        )
        .bind(auth.tenant_id)
        .fetch_all(&state.db)
        .await?;

    let list = rows
        .into_iter()
        .map(|r| ProviderCredentialView {
            provider: r.0,
            key_hint: r.1,
            base_url: r.2,
            default_model: r.3,
            is_enabled: r.4,
            updated_at: r.5,
        })
        .collect();

    Ok(Json(list))
}

pub async fn upsert_credential(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(req): Json<UpsertCredentialRequest>,
) -> AppResult<Json<ProviderCredentialView>> {
    if !auth.role.can_manage_secrets() {
        return Err(AppError::Forbidden(
            "Only owners and admins can configure API keys".to_string(),
        ));
    }

    let provider = req.provider.trim().to_lowercase();
    if !ALLOWED_PROVIDERS.contains(&provider.as_str()) {
        return Err(AppError::BadRequest(format!("Unsupported provider '{provider}'")));
    }

    if provider != "ollama" && req.api_key.trim().is_empty() {
        return Err(AppError::BadRequest("API key cannot be empty".to_string()));
    }

    let (ciphertext, nonce, key_hint) =
        encrypt_secret(&state.config.encryption_master_key, req.api_key.trim())?;
    let is_enabled = req.is_enabled.unwrap_or(true);

    let updated_at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        r#"
        INSERT INTO provider_credentials
            (tenant_id, provider, key_hint, encrypted_api_key, nonce, base_url, default_model, is_enabled, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        ON CONFLICT (tenant_id, provider)
        DO UPDATE SET
            key_hint = EXCLUDED.key_hint,
            encrypted_api_key = EXCLUDED.encrypted_api_key,
            nonce = EXCLUDED.nonce,
            base_url = EXCLUDED.base_url,
            default_model = EXCLUDED.default_model,
            is_enabled = EXCLUDED.is_enabled,
            updated_at = NOW()
        RETURNING updated_at
        "#,
    )
    .bind(auth.tenant_id)
    .bind(&provider)
    .bind(&key_hint)
    .bind(&ciphertext)
    .bind(&nonce)
    .bind(&req.base_url)
    .bind(&req.default_model)
    .bind(is_enabled)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await?;

    record_audit_log(
        &state.db,
        Some(auth.tenant_id),
        Some(auth.user_id),
        "llm.credential.upsert",
        "provider_credential",
        Some(&provider),
        serde_json::json!({ "is_enabled": is_enabled }),
    )
    .await;

    Ok(Json(ProviderCredentialView {
        provider,
        key_hint,
        base_url: req.base_url,
        default_model: req.default_model,
        is_enabled,
        updated_at,
    }))
}

pub async fn delete_credential(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(provider): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    if !auth.role.can_manage_secrets() {
        return Err(AppError::Forbidden(
            "Only owners and admins can delete API keys".to_string(),
        ));
    }

    sqlx::query("DELETE FROM provider_credentials WHERE tenant_id = $1 AND provider = $2")
        .bind(auth.tenant_id)
        .bind(&provider)
        .execute(&state.db)
        .await?;

    record_audit_log(
        &state.db,
        Some(auth.tenant_id),
        Some(auth.user_id),
        "llm.credential.delete",
        "provider_credential",
        Some(&provider),
        serde_json::json!({}),
    )
    .await;

    Ok(Json(serde_json::json!({ "deleted": provider })))
}

pub async fn usage_analytics(
    auth: AuthContext,
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let totals: (i64, i64, f64) = sqlx::query_as(
        r#"
        SELECT
            COALESCE(COUNT(*), 0)::bigint,
            COALESCE(SUM(total_tokens), 0)::bigint,
            COALESCE(SUM(cost_usd), 0.0)::double precision
        FROM llm_usage_ledger
        WHERE tenant_id = $1
        "#,
    )
    .bind(auth.tenant_id)
    .fetch_one(&state.db)
    .await?;

    let by_provider: Vec<(String, String, i64, f64, i64)> = sqlx::query_as(
        r#"
        SELECT
            provider,
            model,
            COALESCE(SUM(total_tokens), 0)::bigint,
            COALESCE(SUM(cost_usd), 0.0)::double precision,
            COALESCE(AVG(latency_ms), 0)::bigint
        FROM llm_usage_ledger
        WHERE tenant_id = $1
        GROUP BY provider, model
        ORDER BY SUM(cost_usd) DESC
        "#,
    )
    .bind(auth.tenant_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(serde_json::json!({
        "total_calls": totals.0,
        "total_tokens": totals.1,
        "total_cost_usd": totals.2,
        "breakdown": by_provider.into_iter().map(|r| serde_json::json!({
            "provider": r.0,
            "model": r.1,
            "total_tokens": r.2,
            "cost_usd": r.3,
            "avg_latency_ms": r.4,
        })).collect::<Vec<_>>(),
    })))
}
