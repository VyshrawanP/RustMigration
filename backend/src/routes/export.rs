use std::path::PathBuf;

use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    auth::AuthContext,
    crypto::decrypt_secret,
    db::{models::{MigrationRunRow, ValidationReportRow}, record_audit_log},
    error::{AppError, AppResult},
    services::{
        exporter::{build_zip_from_dir, create_github_pull_request, GithubPrRequest, GithubPrResponse},
        sandbox_runner::{run_cargo_validation, DeterministicValidationOutput},
    },
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct InternalCargoValidateRequest {
    pub target_dir: String,
}

/// Internal endpoint called by the Python AI Engine to execute real `cargo check/clippy/fmt/test`
/// inside the Rust backend's toolchain container. Protected by `X-Internal-Secret` and workspace containment.
pub async fn internal_cargo_validate(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<InternalCargoValidateRequest>,
) -> AppResult<Json<DeterministicValidationOutput>> {
    let secret = headers
        .get("X-Internal-Secret")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if secret != state.config.internal_ai_secret {
        return Err(AppError::Unauthorized("Invalid internal service secret".to_string()));
    }

    let base = state
        .config
        .workspaces_dir
        .canonicalize()
        .map_err(|e| AppError::Internal(e.into()))?;
    let candidate = PathBuf::from(&req.target_dir)
        .canonicalize()
        .map_err(|_| AppError::BadRequest("Target directory does not exist".to_string()))?;

    if !candidate.starts_with(&base) {
        return Err(AppError::Forbidden(
            "Target directory must reside inside workspaces_dir".to_string(),
        ));
    }

    let result = run_cargo_validation(&candidate, state.config.cargo_timeout_secs).await;
    Ok(Json(result))
}

pub async fn run_validation(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(run_id): Path<Uuid>,
) -> AppResult<Json<ValidationReportRow>> {
    if !auth.role.can_write() {
        return Err(AppError::Forbidden("Insufficient permissions".to_string()));
    }

    let run: MigrationRunRow = sqlx::query_as(
        "SELECT * FROM migration_runs WHERE id = $1 AND tenant_id = $2",
    )
    .bind(run_id)
    .bind(auth.tenant_id)
    .fetch_one(&state.db)
    .await?;

    let target_dir = PathBuf::from(&run.target_workspace_path);
    let result = run_cargo_validation(&target_dir, state.config.cargo_timeout_secs).await;

    let report: ValidationReportRow = sqlx::query_as(
        r#"
        INSERT INTO validation_reports
            (migration_run_id, tenant_id, cargo_check_passed, cargo_clippy_passed,
             cargo_fmt_passed, cargo_test_passed, behavioral_equivalence_passed,
             overall_passed, tools_available, compiler_diagnostics, raw_output)
        VALUES ($1, $2, $3, $4, $5, $6, FALSE, $7, $8, $9, $10)
        RETURNING id, migration_run_id, cargo_check_passed, cargo_clippy_passed,
                  cargo_fmt_passed, cargo_test_passed, behavioral_equivalence_passed,
                  overall_passed, tools_available, compiler_diagnostics, test_results,
                  behavioral_diff, security_findings, raw_output, created_at
        "#,
    )
    .bind(run_id)
    .bind(auth.tenant_id)
    .bind(result.cargo_check_passed)
    .bind(result.cargo_clippy_passed)
    .bind(result.cargo_fmt_passed)
    .bind(result.cargo_test_passed)
    .bind(result.overall_passed)
    .bind(result.tools_available)
    .bind(serde_json::json!(result.compiler_diagnostics))
    .bind(&result.raw_output)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(report))
}

pub async fn export_zip(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(run_id): Path<Uuid>,
) -> AppResult<impl IntoResponse> {
    let run: MigrationRunRow = sqlx::query_as(
        "SELECT * FROM migration_runs WHERE id = $1 AND tenant_id = $2",
    )
    .bind(run_id)
    .bind(auth.tenant_id)
    .fetch_one(&state.db)
    .await?;

    let bytes = build_zip_from_dir(&PathBuf::from(&run.target_workspace_path))?;

    record_audit_log(
        &state.db,
        Some(auth.tenant_id),
        Some(auth.user_id),
        "export.zip",
        "migration_run",
        Some(&run_id.to_string()),
        serde_json::json!({ "bytes": bytes.len() }),
    )
    .await;

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/zip"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"rustify-migrated.zip\"",
            ),
        ],
        bytes,
    ))
}

pub async fn export_github_pr(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(run_id): Path<Uuid>,
    Json(req): Json<GithubPrRequest>,
) -> AppResult<Json<GithubPrResponse>> {
    if !auth.role.can_write() {
        return Err(AppError::Forbidden("Insufficient permissions".to_string()));
    }

    let run: MigrationRunRow = sqlx::query_as(
        "SELECT * FROM migration_runs WHERE id = $1 AND tenant_id = $2",
    )
    .bind(run_id)
    .bind(auth.tenant_id)
    .fetch_one(&state.db)
    .await?;

    let row: (Vec<u8>, Vec<u8>) = sqlx::query_as(
        "SELECT encrypted_api_key, nonce FROM provider_credentials WHERE tenant_id = $1 AND provider = 'github' AND is_enabled = TRUE",
    )
    .bind(auth.tenant_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::BadRequest("Configure a GitHub PAT under LLM & Integrations first".to_string()))?;

    let token = decrypt_secret(&state.config.encryption_master_key, &row.0, &row.1)?;
    let pr = create_github_pull_request(
        &state.http,
        &token,
        &PathBuf::from(&run.target_workspace_path),
        &req,
    )
    .await?;

    record_audit_log(
        &state.db,
        Some(auth.tenant_id),
        Some(auth.user_id),
        "export.github_pr",
        "migration_run",
        Some(&run_id.to_string()),
        serde_json::json!({ "pr_url": pr.html_url }),
    )
    .await;

    Ok(Json(pr))
}
