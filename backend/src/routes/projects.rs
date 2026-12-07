use std::{fs, path::PathBuf};

use axum::{
    extract::{Multipart, Path, Query, State},
    Json,
};
use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;
use walkdir::WalkDir;

use crate::{
    auth::AuthContext,
    db::{
        models::{MigrationRunRow, ProjectRow, RepositoryRow},
        record_audit_log,
    },
    error::{AppError, AppResult},
    services::repo_importer::{clone_git_repository, extract_zip_from_file},
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct CreateProjectRequest {
    pub name: String,
    pub description: Option<String>,
    pub target_crates: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub struct GitImportRequest {
    pub provider: String,
    pub repo_url: String,
    pub branch: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FileContentQuery {
    pub scope: Option<String>,
    pub path: String,
    pub run_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct ListFilesQuery {
    pub run_id: Option<Uuid>,
}

pub async fn list_projects(
    auth: AuthContext,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<ProjectRow>>> {
    let rows: Vec<ProjectRow> = sqlx::query_as(
        r#"
        SELECT id, tenant_id, name, description, primary_source_language, target_crates, created_at, updated_at
        FROM projects
        WHERE tenant_id = $1
        ORDER BY updated_at DESC
        "#,
    )
    .bind(auth.tenant_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

pub async fn create_project(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(req): Json<CreateProjectRequest>,
) -> AppResult<Json<ProjectRow>> {
    if !auth.role.can_write() {
        return Err(AppError::Forbidden("Viewers cannot create projects".to_string()));
    }
    if req.name.trim().is_empty() {
        return Err(AppError::BadRequest("Project name is required".to_string()));
    }

    let crates = serde_json::json!(req
        .target_crates
        .unwrap_or_else(|| vec!["axum".into(), "tokio".into(), "serde".into(), "sqlx".into(), "reqwest".into()]));

    let project: ProjectRow = sqlx::query_as(
        r#"
        INSERT INTO projects (tenant_id, name, description, target_crates, created_by)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id, tenant_id, name, description, primary_source_language, target_crates, created_at, updated_at
        "#,
    )
    .bind(auth.tenant_id)
    .bind(req.name.trim())
    .bind(req.description.unwrap_or_default())
    .bind(&crates)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await?;

    record_audit_log(
        &state.db,
        Some(auth.tenant_id),
        Some(auth.user_id),
        "project.create",
        "project",
        Some(&project.id.to_string()),
        serde_json::json!({ "name": project.name }),
    )
    .await;

    Ok(Json(project))
}

pub async fn get_project(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> AppResult<Json<serde_json::Value>> {
    let project: ProjectRow = sqlx::query_as(
        r#"
        SELECT id, tenant_id, name, description, primary_source_language, target_crates, created_at, updated_at
        FROM projects
        WHERE id = $1 AND tenant_id = $2
        "#,
    )
    .bind(project_id)
    .bind(auth.tenant_id)
    .fetch_one(&state.db)
    .await?;

    let latest_repo: Option<RepositoryRow> = sqlx::query_as(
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
    .await?;

    let runs: Vec<MigrationRunRow> = sqlx::query_as(
        r#"
        SELECT id, project_id, repository_id, tenant_id, parent_run_id, thread_id, status,
               current_stage, routing_mode, manual_model, target_crates, max_repair_attempts,
               repair_attempts, require_human_approval, target_workspace_path, plan_summary,
               architecture_summary, dependency_mapping, error_message, created_at, updated_at
        FROM migration_runs
        WHERE project_id = $1 AND tenant_id = $2
        ORDER BY created_at DESC
        LIMIT 20
        "#,
    )
    .bind(project_id)
    .bind(auth.tenant_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(serde_json::json!({
        "project": project,
        "latest_repository": latest_repo,
        "migration_runs": runs,
    })))
}

pub async fn import_git(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<GitImportRequest>,
) -> AppResult<Json<RepositoryRow>> {
    if !auth.role.can_write() {
        return Err(AppError::Forbidden("Insufficient permissions".to_string()));
    }

    ensure_project_owned(&state, project_id, auth.tenant_id).await?;

    let repo_id = Uuid::new_v4();
    let dest_dir = state
        .config
        .workspaces_dir
        .join(auth.tenant_id.to_string())
        .join(project_id.to_string())
        .join("source")
        .join(repo_id.to_string());

    let summary = clone_git_repository(
        &req.provider,
        &req.repo_url,
        req.branch.as_deref(),
        &dest_dir,
    )
    .await?;

    persist_repository(
        &state,
        auth,
        project_id,
        repo_id,
        &req.provider,
        Some(req.repo_url),
        req.branch,
        summary,
    )
    .await
    .map(Json)
}

pub async fn import_zip(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    mut multipart: Multipart,
) -> AppResult<Json<RepositoryRow>> {
    if !auth.role.can_write() {
        return Err(AppError::Forbidden("Insufficient permissions".to_string()));
    }

    ensure_project_owned(&state, project_id, auth.tenant_id).await?;

    let repo_id = Uuid::new_v4();
    let temp_zip_path = state
        .config
        .workspaces_dir
        .join(format!("upload-{repo_id}.zip"));

    let mut found_file = false;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Invalid multipart payload: {e}")))?
    {
        if field.name() == Some("file") {
            found_file = true;
            let mut out = tokio::fs::File::create(&temp_zip_path)
                .await
                .map_err(|e| AppError::Internal(e.into()))?;
            let mut total_bytes: usize = 0;

            while let Some(chunk) = field
                .chunk()
                .await
                .map_err(|e| AppError::BadRequest(format!("Failed reading upload chunk: {e}")))?
            {
                total_bytes = total_bytes.saturating_add(chunk.len());
                if total_bytes > state.config.max_zip_bytes {
                    let _ = tokio::fs::remove_file(&temp_zip_path).await;
                    return Err(AppError::BadRequest("ZIP upload exceeds size limit (1 GiB)".to_string()));
                }
                out.write_all(&chunk)
                    .await
                    .map_err(|e| AppError::Internal(e.into()))?;
            }
            out.flush().await.map_err(|e| AppError::Internal(e.into()))?;
            break;
        }
    }

    if !found_file {
        return Err(AppError::BadRequest("Missing 'file' field".to_string()));
    }

    let dest_dir = state
        .config
        .workspaces_dir
        .join(auth.tenant_id.to_string())
        .join(project_id.to_string())
        .join("source")
        .join(repo_id.to_string());

    let max_extracted = (state.config.max_zip_bytes as u64).saturating_mul(2);
    let zip_clone = temp_zip_path.clone();
    let dest_clone = dest_dir.clone();
    let extract_res = tokio::task::spawn_blocking(move || {
        extract_zip_from_file(&zip_clone, &dest_clone, max_extracted)
    })
    .await
    .map_err(|e| AppError::Internal(e.into()))?;

    let _ = tokio::fs::remove_file(&temp_zip_path).await;
    let summary = extract_res?;
    persist_repository(
        &state,
        auth,
        project_id,
        repo_id,
        "zip",
        None,
        None,
        summary,
    )
    .await
    .map(Json)
}

async fn persist_repository(
    state: &AppState,
    auth: AuthContext,
    project_id: Uuid,
    repo_id: Uuid,
    source_type: &str,
    source_url: Option<String>,
    branch: Option<String>,
    summary: crate::services::repo_importer::ImportSummary,
) -> AppResult<RepositoryRow> {
    let primary_lang = summary
        .detected_languages
        .iter()
        .max_by_key(|(_, count)| *count)
        .map(|(lang, _)| lang.clone());

    let repo: RepositoryRow = sqlx::query_as(
        r#"
        INSERT INTO repositories
            (id, project_id, tenant_id, source_type, source_url, branch, commit_sha,
             workspace_path, file_count, total_bytes, detected_languages, unsupported_languages)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        RETURNING id, project_id, tenant_id, source_type, source_url, branch, commit_sha,
                  workspace_path, file_count, total_bytes, detected_languages, unsupported_languages, created_at
        "#,
    )
    .bind(repo_id)
    .bind(project_id)
    .bind(auth.tenant_id)
    .bind(source_type)
    .bind(source_url)
    .bind(branch)
    .bind(summary.commit_sha)
    .bind(summary.workspace_path.to_string_lossy().to_string())
    .bind(summary.file_count)
    .bind(summary.total_bytes)
    .bind(serde_json::json!(summary.detected_languages))
    .bind(serde_json::json!(summary.unsupported_languages))
    .fetch_one(&state.db)
    .await?;

    if let Some(lang) = primary_lang {
        sqlx::query(
            "UPDATE projects SET primary_source_language = $1, updated_at = NOW() WHERE id = $2",
        )
        .bind(lang)
        .bind(project_id)
        .execute(&state.db)
        .await?;
    }

    record_audit_log(
        &state.db,
        Some(auth.tenant_id),
        Some(auth.user_id),
        "repository.import",
        "repository",
        Some(&repo.id.to_string()),
        serde_json::json!({ "source_type": source_type, "file_count": summary.file_count }),
    )
    .await;

    Ok(repo)
}

pub async fn list_files(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Query(q): Query<ListFilesQuery>,
) -> AppResult<Json<serde_json::Value>> {
    ensure_project_owned(&state, project_id, auth.tenant_id).await?;

    let latest_repo: Option<RepositoryRow> = sqlx::query_as(
        r#"
        SELECT id, project_id, tenant_id, source_type, source_url, branch, commit_sha,
               workspace_path, file_count, total_bytes, detected_languages, unsupported_languages, created_at
        FROM repositories WHERE project_id = $1 AND tenant_id = $2
        ORDER BY created_at DESC LIMIT 1
        "#,
    )
    .bind(project_id)
    .bind(auth.tenant_id)
    .fetch_optional(&state.db)
    .await?;

    let latest_run: Option<MigrationRunRow> = if let Some(rid) = q.run_id {
        sqlx::query_as(
            r#"
            SELECT id, project_id, repository_id, tenant_id, parent_run_id, thread_id, status,
                   current_stage, routing_mode, manual_model, target_crates, max_repair_attempts,
                   repair_attempts, require_human_approval, target_workspace_path, plan_summary,
                   architecture_summary, dependency_mapping, error_message, created_at, updated_at
            FROM migration_runs WHERE id = $1 AND project_id = $2 AND tenant_id = $3
            "#,
        )
        .bind(rid)
        .bind(project_id)
        .bind(auth.tenant_id)
        .fetch_optional(&state.db)
        .await?
    } else {
        sqlx::query_as(
            r#"
            SELECT id, project_id, repository_id, tenant_id, parent_run_id, thread_id, status,
                   current_stage, routing_mode, manual_model, target_crates, max_repair_attempts,
                   repair_attempts, require_human_approval, target_workspace_path, plan_summary,
                   architecture_summary, dependency_mapping, error_message, created_at, updated_at
            FROM migration_runs WHERE project_id = $1 AND tenant_id = $2
            ORDER BY created_at DESC LIMIT 1
            "#,
        )
        .bind(project_id)
        .bind(auth.tenant_id)
        .fetch_optional(&state.db)
        .await?
    };

    let source_files = latest_repo
        .as_ref()
        .map(|r| collect_rel_files(&PathBuf::from(&r.workspace_path)))
        .unwrap_or_default();

    let target_files = latest_run
        .as_ref()
        .map(|r| collect_rel_files(&PathBuf::from(&r.target_workspace_path)))
        .unwrap_or_default();

    Ok(Json(serde_json::json!({
        "source_files": source_files,
        "target_files": target_files,
        "latest_run_id": latest_run.map(|r| r.id),
    })))
}

pub async fn read_file_content(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Query(q): Query<FileContentQuery>,
) -> AppResult<Json<serde_json::Value>> {
    ensure_project_owned(&state, project_id, auth.tenant_id).await?;
    let scope = q.scope.as_deref().unwrap_or("source");

    let base_dir: PathBuf = if scope == "target" {
        let run: MigrationRunRow = if let Some(rid) = q.run_id {
            sqlx::query_as(
                "SELECT * FROM migration_runs WHERE id = $1 AND project_id = $2 AND tenant_id = $3",
            )
            .bind(rid)
            .bind(project_id)
            .bind(auth.tenant_id)
            .fetch_one(&state.db)
            .await?
        } else {
            sqlx::query_as(
                "SELECT * FROM migration_runs WHERE project_id = $1 AND tenant_id = $2 ORDER BY created_at DESC LIMIT 1",
            )
            .bind(project_id)
            .bind(auth.tenant_id)
            .fetch_one(&state.db)
            .await?
        };
        PathBuf::from(run.target_workspace_path)
    } else {
        let repo: RepositoryRow = sqlx::query_as(
            "SELECT * FROM repositories WHERE project_id = $1 AND tenant_id = $2 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(project_id)
        .bind(auth.tenant_id)
        .fetch_one(&state.db)
        .await?;
        PathBuf::from(repo.workspace_path)
    };

    let canonical_base = base_dir
        .canonicalize()
        .map_err(|_| AppError::NotFound("Workspace not found".to_string()))?;
    let candidate = canonical_base.join(&q.path);
    let canonical_file = candidate
        .canonicalize()
        .map_err(|_| AppError::NotFound("File not found".to_string()))?;

    if !canonical_file.starts_with(&canonical_base) {
        return Err(AppError::Forbidden("Path escapes workspace root".to_string()));
    }

    let content = fs::read_to_string(&canonical_file)
        .map_err(|_| AppError::BadRequest("File is binary or unreadable as UTF-8".to_string()))?;

    Ok(Json(serde_json::json!({
        "scope": scope,
        "path": q.path,
        "content": content,
    })))
}

async fn ensure_project_owned(state: &AppState, project_id: Uuid, tenant_id: Uuid) -> AppResult<()> {
    let exists: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM projects WHERE id = $1 AND tenant_id = $2",
    )
    .bind(project_id)
    .bind(tenant_id)
    .fetch_optional(&state.db)
    .await?;
    if exists.is_none() {
        return Err(AppError::NotFound("Project not found".to_string()));
    }
    Ok(())
}

fn collect_rel_files(root: &PathBuf) -> Vec<String> {
    if !root.exists() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for entry in WalkDir::new(root).into_iter().filter_map(Result::ok) {
        let p = entry.path();
        if p.is_dir() {
            continue;
        }
        let rel = p.strip_prefix(root).unwrap_or(p);
        if rel.components().any(|c| {
            matches!(
                c.as_os_str().to_str(),
                Some("node_modules" | ".venv" | "venv" | "__pycache__" | "target" | ".git")
            )
        }) {
            continue;
        }
        out.push(rel.to_string_lossy().replace('\\', "/"));
    }
    out.sort();
    out
}
