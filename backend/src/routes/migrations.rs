use std::convert::Infallible;
use std::time::Duration;

use async_stream::stream;
use axum::{
    extract::{Path, State},
    response::sse::{Event, KeepAlive, Sse},
    Json,
};
use futures::Stream;
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    auth::AuthContext,
    crypto::decrypt_secret,
    db::{
        models::{AgentLogRow, MigrationRunRow, RepositoryRow, ValidationReportRow},
        record_audit_log,
    },
    error::{AppError, AppResult},
    services::ai_client::{
        AiMigrationStatusResponse, DecryptedProviderCredential, ResumeMigrationPayload,
        StartMigrationPayload,
    },
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct StartMigrationRequest {
    pub routing_mode: Option<String>,
    pub manual_model: Option<String>,
    pub target_crates: Option<Vec<String>>,
    pub max_repair_attempts: Option<i32>,
    pub require_human_approval: Option<bool>,
    pub parent_run_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct ApproveMigrationRequest {
    pub approved: bool,
    pub feedback: Option<String>,
}

pub async fn list_project_migrations(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> AppResult<Json<Vec<MigrationRunRow>>> {
    let rows: Vec<MigrationRunRow> = sqlx::query_as(
        r#"
        SELECT id, project_id, repository_id, tenant_id, parent_run_id, thread_id, status,
               current_stage, routing_mode, manual_model, target_crates, max_repair_attempts,
               repair_attempts, require_human_approval, target_workspace_path, plan_summary,
               architecture_summary, dependency_mapping, error_message, created_at, updated_at
        FROM migration_runs
        WHERE project_id = $1 AND tenant_id = $2
        ORDER BY created_at DESC
        "#,
    )
    .bind(project_id)
    .bind(auth.tenant_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

pub async fn start_migration(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<StartMigrationRequest>,
) -> AppResult<Json<MigrationRunRow>> {
    if !auth.role.can_write() {
        return Err(AppError::Forbidden("Insufficient permissions".to_string()));
    }

    let repo: RepositoryRow = sqlx::query_as(
        r#"
        SELECT id, project_id, tenant_id, source_type, source_url, branch, commit_sha,
               workspace_path, file_count, total_bytes, detected_languages, unsupported_languages, created_at
        FROM repositories
        WHERE project_id = $1 AND tenant_id = $2
        ORDER BY created_at DESC
        LIMIT 1
        "#,
    )
    .bind(project_id)
    .bind(auth.tenant_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::BadRequest("Import a repository before starting migration".to_string()))?;

    let parent_target_dir: Option<String> = if let Some(pid) = req.parent_run_id {
        sqlx::query_scalar(
            "SELECT target_workspace_path FROM migration_runs WHERE id = $1 AND project_id = $2 AND tenant_id = $3",
        )
        .bind(pid)
        .bind(project_id)
        .bind(auth.tenant_id)
        .fetch_optional(&state.db)
        .await?
    } else {
        None
    };

    let run_id = Uuid::new_v4();
    let thread_id = format!("rustify-{run_id}");
    let routing_mode = req.routing_mode.unwrap_or_else(|| "auto".to_string());
    let target_crates = req
        .target_crates
        .unwrap_or_else(|| vec!["axum".into(), "tokio".into(), "serde".into(), "sqlx".into(), "reqwest".into()]);
    let max_repair_attempts = req.max_repair_attempts.unwrap_or(3).clamp(0, 8);
    let require_human_approval = req.require_human_approval.unwrap_or(true);

    let target_dir = state
        .config
        .workspaces_dir
        .join(auth.tenant_id.to_string())
        .join(project_id.to_string())
        .join("target")
        .join(run_id.to_string());
    std::fs::create_dir_all(&target_dir).map_err(|e| AppError::Internal(e.into()))?;

    let run: MigrationRunRow = sqlx::query_as(
        r#"
        INSERT INTO migration_runs
            (id, project_id, repository_id, tenant_id, parent_run_id, thread_id, status,
             current_stage, routing_mode, manual_model, target_crates, max_repair_attempts,
             require_human_approval, target_workspace_path, triggered_by, started_at)
        VALUES ($1, $2, $3, $4, $5, $6, 'analyzing', 'repository_analysis', $7, $8, $9, $10, $11, $12, $13, NOW())
        RETURNING id, project_id, repository_id, tenant_id, parent_run_id, thread_id, status,
                  current_stage, routing_mode, manual_model, target_crates, max_repair_attempts,
                  repair_attempts, require_human_approval, target_workspace_path, plan_summary,
                  architecture_summary, dependency_mapping, error_message, created_at, updated_at
        "#,
    )
    .bind(run_id)
    .bind(project_id)
    .bind(repo.id)
    .bind(auth.tenant_id)
    .bind(req.parent_run_id)
    .bind(&thread_id)
    .bind(&routing_mode)
    .bind(&req.manual_model)
    .bind(serde_json::json!(target_crates))
    .bind(max_repair_attempts)
    .bind(require_human_approval)
    .bind(target_dir.to_string_lossy().to_string())
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await?;

    let creds = load_decrypted_llm_credentials(&state, auth.tenant_id).await?;
    let payload = StartMigrationPayload {
        run_id: run.id.to_string(),
        thread_id: run.thread_id.clone(),
        workspace_path: repo.workspace_path,
        target_dir: run.target_workspace_path.clone(),
        routing_mode,
        manual_model: req.manual_model,
        target_crates,
        max_repair_attempts,
        require_human_approval,
        parent_target_dir,
        provider_credentials: creds,
    };

    // Spawn durable background orchestration task so HTTP responds immediately and clients stream via SSE
    let state_bg = state.clone();
    let tenant_id = auth.tenant_id;
    tokio::spawn(async move {
        match state_bg.ai_client.start_migration(&payload).await {
            Ok(resp) => {
                if let Err(e) = persist_ai_response(&state_bg, run_id, tenant_id, resp).await {
                    tracing::error!(error = ?e, %run_id, "Failed persisting AI migration result");
                }
            }
            Err(e) => {
                let _ = sqlx::query(
                    "UPDATE migration_runs SET status = 'failed', error_message = $1, updated_at = NOW() WHERE id = $2",
                )
                .bind(e.to_string())
                .bind(run_id)
                .execute(&state_bg.db)
                .await;
            }
        }
    });

    record_audit_log(
        &state.db,
        Some(auth.tenant_id),
        Some(auth.user_id),
        "migration.start",
        "migration_run",
        Some(&run_id.to_string()),
        serde_json::json!({ "project_id": project_id }),
    )
    .await;

    Ok(Json(run))
}

pub async fn get_migration(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(run_id): Path<Uuid>,
) -> AppResult<Json<serde_json::Value>> {
    let run: MigrationRunRow = sqlx::query_as(
        "SELECT * FROM migration_runs WHERE id = $1 AND tenant_id = $2",
    )
    .bind(run_id)
    .bind(auth.tenant_id)
    .fetch_one(&state.db)
    .await?;

    let ir_doc: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT ir_document FROM ir_snapshots WHERE migration_run_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(run_id)
    .fetch_optional(&state.db)
    .await?;

    let logs: Vec<AgentLogRow> = sqlx::query_as(
        "SELECT id, migration_run_id, agent_name, stage, level, message, metadata, created_at FROM agent_activity_logs WHERE migration_run_id = $1 ORDER BY id ASC LIMIT 500",
    )
    .bind(run_id)
    .fetch_all(&state.db)
    .await?;

    let validation: Option<ValidationReportRow> = sqlx::query_as(
        "SELECT id, migration_run_id, cargo_check_passed, cargo_clippy_passed, cargo_fmt_passed, cargo_test_passed, behavioral_equivalence_passed, overall_passed, tools_available, compiler_diagnostics, test_results, behavioral_diff, security_findings, raw_output, created_at FROM validation_reports WHERE migration_run_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(run_id)
    .fetch_optional(&state.db)
    .await?;

    let artifacts: Vec<(String, serde_json::Value, serde_json::Value, String, i32)> = sqlx::query_as(
        "SELECT target_path, source_paths, trace_ids, sha256, size_bytes FROM generated_artifacts WHERE migration_run_id = $1 ORDER BY target_path ASC",
    )
    .bind(run_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(serde_json::json!({
        "run": run,
        "ir_document": ir_doc,
        "logs": logs,
        "validation_report": validation,
        "artifacts": artifacts.into_iter().map(|a| serde_json::json!({
            "target_path": a.0,
            "source_paths": a.1,
            "trace_ids": a.2,
            "sha256": a.3,
            "size_bytes": a.4,
        })).collect::<Vec<_>>(),
    })))
}

pub async fn approve_migration(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(run_id): Path<Uuid>,
    Json(req): Json<ApproveMigrationRequest>,
) -> AppResult<Json<MigrationRunRow>> {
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

    let creds = load_decrypted_llm_credentials(&state, auth.tenant_id).await?;
    let payload = ResumeMigrationPayload {
        approved: req.approved,
        feedback: req.feedback,
        provider_credentials: creds,
    };

    let next_status = if req.approved { "generating" } else { "cancelled" };
    sqlx::query("UPDATE migration_runs SET status = $1, updated_at = NOW() WHERE id = $2")
        .bind(next_status)
        .bind(run_id)
        .execute(&state.db)
        .await?;

    let state_bg = state.clone();
    let thread_id = run.thread_id.clone();
    let tenant_id = auth.tenant_id;
    tokio::spawn(async move {
        match state_bg.ai_client.resume_migration(&thread_id, &payload).await {
            Ok(resp) => {
                let _ = persist_ai_response(&state_bg, run_id, tenant_id, resp).await;
            }
            Err(e) => {
                let _ = sqlx::query(
                    "UPDATE migration_runs SET status = 'failed', error_message = $1, updated_at = NOW() WHERE id = $2",
                )
                .bind(e.to_string())
                .bind(run_id)
                .execute(&state_bg.db)
                .await;
            }
        }
    });

    record_audit_log(
        &state.db,
        Some(auth.tenant_id),
        Some(auth.user_id),
        "migration.approve",
        "migration_run",
        Some(&run_id.to_string()),
        serde_json::json!({ "approved": req.approved }),
    )
    .await;

    let updated: MigrationRunRow = sqlx::query_as("SELECT * FROM migration_runs WHERE id = $1")
        .bind(run_id)
        .fetch_one(&state.db)
        .await?;
    Ok(Json(updated))
}

pub async fn resume_migration(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(run_id): Path<Uuid>,
) -> AppResult<Json<MigrationRunRow>> {
    approve_migration(
        auth,
        State(state),
        Path(run_id),
        Json(ApproveMigrationRequest {
            approved: true,
            feedback: Some("Resumed from checkpoint".to_string()),
        }),
    )
    .await
}

pub async fn stream_events(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(run_id): Path<Uuid>,
) -> AppResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let _run: MigrationRunRow = sqlx::query_as(
        "SELECT * FROM migration_runs WHERE id = $1 AND tenant_id = $2",
    )
    .bind(run_id)
    .bind(auth.tenant_id)
    .fetch_one(&state.db)
    .await?;

    let s = stream! {
        let mut last_log_id: i64 = 0;
        for _ in 0..180 {
            let logs: Vec<AgentLogRow> = sqlx::query_as(
                "SELECT id, migration_run_id, agent_name, stage, level, message, metadata, created_at FROM agent_activity_logs WHERE migration_run_id = $1 AND id > $2 ORDER BY id ASC",
            )
            .bind(run_id)
            .bind(last_log_id)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();

            for log in logs {
                last_log_id = log.id;
                if let Ok(data) = serde_json::to_string(&log) {
                    yield Ok(Event::default().event("agent_log").data(data));
                }
            }

            if let Ok((status, stage)) = sqlx::query_as::<_, (String, String)>(
                "SELECT status, current_stage FROM migration_runs WHERE id = $1",
            )
            .bind(run_id)
            .fetch_one(&state.db)
            .await
            {
                let payload = serde_json::json!({ "status": status, "current_stage": stage }).to_string();
                yield Ok(Event::default().event("status").data(payload));
                if matches!(status.as_str(), "completed" | "failed" | "cancelled") {
                    break;
                }
            }

            tokio::time::sleep(Duration::from_millis(1000)).await;
        }
    };

    Ok(Sse::new(s).keep_alive(KeepAlive::default()))
}

async fn load_decrypted_llm_credentials(
    state: &AppState,
    tenant_id: Uuid,
) -> AppResult<Vec<DecryptedProviderCredential>> {
    let rows: Vec<(String, Vec<u8>, Vec<u8>, Option<String>, Option<String>)> = sqlx::query_as(
        r#"
        SELECT provider, encrypted_api_key, nonce, base_url, default_model
        FROM provider_credentials
        WHERE tenant_id = $1 AND is_enabled = TRUE AND provider != 'github'
        "#,
    )
    .bind(tenant_id)
    .fetch_all(&state.db)
    .await?;

    let mut creds = Vec::new();
    for (provider, ct, nonce, base_url, default_model) in rows {
        let api_key = decrypt_secret(&state.config.encryption_master_key, &ct, &nonce)?;
        creds.push(DecryptedProviderCredential {
            provider,
            api_key,
            base_url,
            default_model,
        });
    }
    Ok(creds)
}

pub async fn persist_ai_response(
    state: &AppState,
    run_id: Uuid,
    tenant_id: Uuid,
    resp: AiMigrationStatusResponse,
) -> AppResult<()> {
    let completed_at = matches!(resp.status.as_str(), "completed" | "failed" | "cancelled");
    sqlx::query(
        r#"
        UPDATE migration_runs
        SET status = $1,
            current_stage = $2,
            architecture_summary = COALESCE($3, architecture_summary),
            dependency_mapping = COALESCE($4, dependency_mapping),
            plan_summary = COALESCE($5, plan_summary),
            error_message = $6,
            completed_at = CASE WHEN $7 THEN NOW() ELSE completed_at END,
            repair_attempts = COALESCE($8, repair_attempts),
            updated_at = NOW()
        WHERE id = $9
        "#,
    )
    .bind(&resp.status)
    .bind(&resp.current_stage)
    .bind(&resp.architecture_summary)
    .bind(&resp.dependency_mapping)
    .bind(&resp.plan_summary)
    .bind(&resp.error_message)
    .bind(completed_at)
    .bind(resp.repair_attempts)
    .bind(run_id)
    .execute(&state.db)
    .await?;

    if let Some(ir) = resp.ir_document {
        let ir_exists: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ir_snapshots WHERE migration_run_id = $1",
        )
        .bind(run_id)
        .fetch_one(&state.db)
        .await?;
        if ir_exists == 0 {
            sqlx::query(
                "INSERT INTO ir_snapshots (migration_run_id, tenant_id, ir_version, ir_document) VALUES ($1, $2, '1.0', $3)",
            )
            .bind(run_id)
            .bind(tenant_id)
            .bind(ir)
            .execute(&state.db)
            .await?;
        }
    }

    for f in resp.generated_files {
        sqlx::query(
            r#"
            INSERT INTO generated_artifacts (migration_run_id, tenant_id, target_path, source_paths, trace_ids, sha256, size_bytes)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            ON CONFLICT (migration_run_id, target_path) DO UPDATE SET
                source_paths = EXCLUDED.source_paths,
                trace_ids = EXCLUDED.trace_ids,
                sha256 = EXCLUDED.sha256,
                size_bytes = EXCLUDED.size_bytes
            "#,
        )
        .bind(run_id)
        .bind(tenant_id)
        .bind(&f.target_path)
        .bind(serde_json::json!(f.source_paths))
        .bind(serde_json::json!(f.trace_ids))
        .bind(&f.sha256)
        .bind(f.size_bytes)
        .execute(&state.db)
        .await?;
    }

    let existing_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM agent_activity_logs WHERE migration_run_id = $1",
    )
    .bind(run_id)
    .fetch_one(&state.db)
    .await?;

    for log in resp.agent_logs.into_iter().skip(existing_logs.max(0) as usize) {
        let agent_name = log["agent_name"].as_str().unwrap_or("workflow");
        let stage = log["stage"].as_str().unwrap_or("unknown");
        let level = log["level"].as_str().unwrap_or("info");
        let message = log["message"].as_str().unwrap_or("");
        let metadata = log.get("metadata").cloned().unwrap_or_else(|| serde_json::json!({}));
        sqlx::query(
            r#"
            INSERT INTO agent_activity_logs (migration_run_id, tenant_id, agent_name, stage, level, message, metadata)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            "#,
        )
        .bind(run_id)
        .bind(tenant_id)
        .bind(agent_name)
        .bind(stage)
        .bind(level)
        .bind(message)
        .bind(metadata)
        .execute(&state.db)
        .await?;
    }

    let existing_usage: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM llm_usage_ledger WHERE migration_run_id = $1",
    )
    .bind(run_id)
    .fetch_one(&state.db)
    .await?;

    for usage in resp.usage_records.into_iter().skip(existing_usage.max(0) as usize) {
        sqlx::query(
            r#"
            INSERT INTO llm_usage_ledger
                (tenant_id, migration_run_id, agent_name, provider, model, prompt_tokens, completion_tokens, total_tokens, cost_usd, latency_ms, status)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#,
        )
        .bind(tenant_id)
        .bind(run_id)
        .bind(usage["agent_name"].as_str().unwrap_or("unknown"))
        .bind(usage["provider"].as_str().unwrap_or("unknown"))
        .bind(usage["model"].as_str().unwrap_or("unknown"))
        .bind(usage["prompt_tokens"].as_i64().unwrap_or(0) as i32)
        .bind(usage["completion_tokens"].as_i64().unwrap_or(0) as i32)
        .bind(usage["total_tokens"].as_i64().unwrap_or(0) as i32)
        .bind(usage["cost_usd"].as_f64().unwrap_or(0.0))
        .bind(usage["latency_ms"].as_i64().unwrap_or(0) as i32)
        .bind(usage["status"].as_str().unwrap_or("success"))
        .execute(&state.db)
        .await?;
    }

    if let Some(vr) = resp.validation_report {
        sqlx::query(
            r#"
            INSERT INTO validation_reports
                (migration_run_id, tenant_id, cargo_check_passed, cargo_clippy_passed,
                 cargo_fmt_passed, cargo_test_passed, behavioral_equivalence_passed,
                 overall_passed, tools_available, compiler_diagnostics, test_results,
                 behavioral_diff, security_findings, raw_output)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
            "#,
        )
        .bind(run_id)
        .bind(tenant_id)
        .bind(vr["cargo_check_passed"].as_bool().unwrap_or(false))
        .bind(vr["cargo_clippy_passed"].as_bool().unwrap_or(false))
        .bind(vr["cargo_fmt_passed"].as_bool().unwrap_or(false))
        .bind(vr["cargo_test_passed"].as_bool().unwrap_or(false))
        .bind(vr["behavioral_equivalence_passed"].as_bool().unwrap_or(false))
        .bind(vr["overall_passed"].as_bool().unwrap_or(false))
        .bind(vr["tools_available"].as_bool().unwrap_or(true))
        .bind(vr.get("compiler_diagnostics").cloned().unwrap_or_else(|| serde_json::json!([])))
        .bind(vr.get("test_results").cloned().unwrap_or_else(|| serde_json::json!({})))
        .bind(vr.get("behavioral_diff").cloned().unwrap_or_else(|| serde_json::json!({})))
        .bind(vr.get("security_findings").cloned().unwrap_or_else(|| serde_json::json!([])))
        .bind(vr["raw_output"].as_str().unwrap_or(""))
        .execute(&state.db)
        .await?;
    }

    Ok(())
}
