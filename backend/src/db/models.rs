use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Serialize, FromRow)]
pub struct UserRow {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    #[serde(skip_serializing)]
    pub password_hash: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct TenantRow {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct ProjectRow {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub description: String,
    pub primary_source_language: Option<String>,
    pub target_crates: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct RepositoryRow {
    pub id: Uuid,
    pub project_id: Uuid,
    pub tenant_id: Uuid,
    pub source_type: String,
    pub source_url: Option<String>,
    pub branch: Option<String>,
    pub commit_sha: Option<String>,
    #[serde(skip_serializing)]
    pub workspace_path: String,
    pub file_count: i32,
    pub total_bytes: i64,
    pub detected_languages: serde_json::Value,
    pub unsupported_languages: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct MigrationRunRow {
    pub id: Uuid,
    pub project_id: Uuid,
    pub repository_id: Uuid,
    pub tenant_id: Uuid,
    pub parent_run_id: Option<Uuid>,
    pub thread_id: String,
    pub status: String,
    pub current_stage: String,
    pub routing_mode: String,
    pub manual_model: Option<String>,
    pub target_crates: serde_json::Value,
    pub max_repair_attempts: i32,
    pub repair_attempts: i32,
    pub require_human_approval: bool,
    #[serde(skip_serializing)]
    pub target_workspace_path: String,
    pub plan_summary: Option<serde_json::Value>,
    pub architecture_summary: Option<serde_json::Value>,
    pub dependency_mapping: Option<serde_json::Value>,
    pub error_message: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct AgentLogRow {
    pub id: i64,
    pub migration_run_id: Uuid,
    pub agent_name: String,
    pub stage: String,
    pub level: String,
    pub message: String,
    pub metadata: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct ValidationReportRow {
    pub id: Uuid,
    pub migration_run_id: Uuid,
    pub cargo_check_passed: bool,
    pub cargo_clippy_passed: bool,
    pub cargo_fmt_passed: bool,
    pub cargo_test_passed: bool,
    pub behavioral_equivalence_passed: bool,
    pub overall_passed: bool,
    pub tools_available: bool,
    pub compiler_diagnostics: serde_json::Value,
    pub test_results: serde_json::Value,
    pub behavioral_diff: serde_json::Value,
    pub security_findings: serde_json::Value,
    pub raw_output: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ProviderCredentialView {
    pub provider: String,
    pub key_hint: String,
    pub base_url: Option<String>,
    pub default_model: Option<String>,
    pub is_enabled: bool,
    pub updated_at: DateTime<Utc>,
}
