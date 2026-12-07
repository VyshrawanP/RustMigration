use axum::{
    extract::{DefaultBodyLimit, State},
    routing::{delete, get, post},
    Json, Router,
};
use tower_http::{
    cors::{Any, CorsLayer},
    limit::RequestBodyLimitLayer,
    trace::TraceLayer,
};

use crate::state::AppState;

pub mod auth;
pub mod export;
pub mod llm;
pub mod migrations;
pub mod projects;

pub fn build_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/health", get(health_check))
        // Auth & Tenancy
        .route("/api/v1/auth/register", post(auth::register))
        .route("/api/v1/auth/login", post(auth::login))
        .route("/api/v1/auth/me", get(auth::me))
        // LLM Registry, Encrypted Credentials & Cost Analytics
        .route("/api/v1/llm/models", get(llm::list_models))
        .route("/api/v1/llm/credentials", get(llm::list_credentials).put(llm::upsert_credential))
        .route("/api/v1/llm/credentials/:provider", delete(llm::delete_credential))
        .route("/api/v1/llm/analytics", get(llm::usage_analytics))
        // Projects, Repo Import & Codebase Explorer
        .route("/api/v1/projects", get(projects::list_projects).post(projects::create_project))
        .route("/api/v1/projects/:project_id", get(projects::get_project))
        .route("/api/v1/projects/:project_id/import/git", post(projects::import_git))
        .route("/api/v1/projects/:project_id/import/zip", post(projects::import_zip))
        .route("/api/v1/projects/:project_id/files", get(projects::list_files))
        .route("/api/v1/projects/:project_id/files/content", get(projects::read_file_content))
        // Migration Runs, LangGraph Control, Logs & History
        .route(
            "/api/v1/projects/:project_id/migrations",
            get(migrations::list_project_migrations).post(migrations::start_migration),
        )
        .route("/api/v1/migrations/:run_id", get(migrations::get_migration))
        .route("/api/v1/migrations/:run_id/events", get(migrations::stream_events))
        .route("/api/v1/migrations/:run_id/approve", post(migrations::approve_migration))
        .route("/api/v1/migrations/:run_id/resume", post(migrations::resume_migration))
        // Deterministic Validation & Export
        .route("/api/v1/internal/cargo-validate", post(export::internal_cargo_validate))
        .route("/api/v1/migrations/:run_id/validate", post(export::run_validation))
        .route("/api/v1/migrations/:run_id/export/zip", get(export::export_zip))
        .route("/api/v1/migrations/:run_id/export/github-pr", post(export::export_github_pr))
        .route("/api/v1/audit-logs", get(auth::list_audit_logs))
        .layer(DefaultBodyLimit::max(state.config.max_zip_bytes + 4 * 1024 * 1024))
        .layer(RequestBodyLimitLayer::new(state.config.max_zip_bytes + 4 * 1024 * 1024))
        .layer(TraceLayer::new_for_http())
        .layer(cors)
        .with_state(state)
}

async fn health_check(State(state): State<AppState>) -> Json<serde_json::Value> {
    let db_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.db)
        .await
        .is_ok();
    Json(serde_json::json!({
        "status": if db_ok { "ok" } else { "degraded" },
        "service": "rustify-backend",
        "database": db_ok,
    }))
}
