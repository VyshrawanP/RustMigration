use serde::{Deserialize, Serialize};
use crate::error::{AppError, AppResult};

#[derive(Clone)]
pub struct AiEngineClient {
    base_url: String,
    internal_secret: String,
    http: reqwest::Client,
}

#[derive(Debug, Serialize)]
pub struct StartMigrationPayload {
    pub run_id: String,
    pub thread_id: String,
    pub workspace_path: String,
    pub target_dir: String,
    pub routing_mode: String,
    pub manual_model: Option<String>,
    pub target_crates: Vec<String>,
    pub max_repair_attempts: i32,
    pub require_human_approval: bool,
    pub parent_target_dir: Option<String>,
    pub provider_credentials: Vec<DecryptedProviderCredential>,
}

#[derive(Debug, Serialize)]
pub struct DecryptedProviderCredential {
    pub provider: String,
    pub api_key: String,
    pub base_url: Option<String>,
    pub default_model: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ResumeMigrationPayload {
    pub approved: bool,
    pub feedback: Option<String>,
    pub provider_credentials: Vec<DecryptedProviderCredential>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct AiMigrationStatusResponse {
    pub thread_id: String,
    pub status: String,
    pub current_stage: String,
    pub awaiting_approval: bool,
    pub ir_document: Option<serde_json::Value>,
    pub architecture_summary: Option<serde_json::Value>,
    pub dependency_mapping: Option<serde_json::Value>,
    pub plan_summary: Option<serde_json::Value>,
    pub generated_files: Vec<GeneratedFileRecord>,
    pub validation_report: Option<serde_json::Value>,
    pub repair_attempts: Option<i32>,
    pub agent_logs: Vec<serde_json::Value>,
    pub usage_records: Vec<serde_json::Value>,
    pub error_message: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GeneratedFileRecord {
    pub target_path: String,
    pub source_paths: Vec<String>,
    pub trace_ids: Vec<String>,
    pub sha256: String,
    pub size_bytes: i32,
}

impl AiEngineClient {
    pub fn new(base_url: String, internal_secret: String, http: reqwest::Client) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            internal_secret,
            http,
        }
    }

    pub async fn list_models(&self) -> AppResult<serde_json::Value> {
        let resp = self
            .http
            .get(format!("{}/v1/models", self.base_url))
            .header("X-Internal-Secret", &self.internal_secret)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("AI engine unreachable: {e}")))?;

        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::Upstream(format!("AI engine /v1/models failed: {text}")));
        }

        resp.json::<serde_json::Value>()
            .await
            .map_err(|e| AppError::Upstream(format!("Invalid JSON from AI engine: {e}")))
    }

    pub async fn analyze_workspace(&self, workspace_path: &str) -> AppResult<serde_json::Value> {
        let resp = self
            .http
            .post(format!("{}/v1/analyze", self.base_url))
            .header("X-Internal-Secret", &self.internal_secret)
            .json(&serde_json::json!({ "workspace_path": workspace_path }))
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("AI engine analyze error: {e}")))?;

        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::Upstream(format!("AI engine /v1/analyze failed: {text}")));
        }

        resp.json::<serde_json::Value>()
            .await
            .map_err(|e| AppError::Upstream(format!("Invalid JSON from AI engine: {e}")))
    }

    pub async fn start_migration(&self, payload: &StartMigrationPayload) -> AppResult<AiMigrationStatusResponse> {
        let resp = self
            .http
            .post(format!("{}/v1/migrations/start", self.base_url))
            .header("X-Internal-Secret", &self.internal_secret)
            .json(payload)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("AI engine start_migration error: {e}")))?;

        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::Upstream(format!("AI engine start failed: {text}")));
        }

        resp.json::<AiMigrationStatusResponse>()
            .await
            .map_err(|e| AppError::Upstream(format!("Invalid JSON from AI engine: {e}")))
    }

    pub async fn resume_migration(
        &self,
        thread_id: &str,
        payload: &ResumeMigrationPayload,
    ) -> AppResult<AiMigrationStatusResponse> {
        let resp = self
            .http
            .post(format!("{}/v1/migrations/{thread_id}/resume", self.base_url))
            .header("X-Internal-Secret", &self.internal_secret)
            .json(payload)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("AI engine resume error: {e}")))?;

        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::Upstream(format!("AI engine resume failed: {text}")));
        }

        resp.json::<AiMigrationStatusResponse>()
            .await
            .map_err(|e| AppError::Upstream(format!("Invalid JSON from AI engine: {e}")))
    }
}
