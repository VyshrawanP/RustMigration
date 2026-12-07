use std::sync::Arc;
use sqlx::PgPool;

use crate::{config::AppConfig, services::ai_client::AiEngineClient};

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<AppConfig>,
    pub ai_client: AiEngineClient,
    pub http: reqwest::Client,
}

impl AppState {
    pub fn new(db: PgPool, config: AppConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .expect("reqwest client");
        let ai_http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(600))
            .build()
            .expect("ai reqwest client");
        let ai_client = AiEngineClient::new(
            config.ai_engine_url.clone(),
            config.internal_ai_secret.clone(),
            ai_http,
        );
        Self {
            db,
            config: Arc::new(config),
            ai_client,
            http,
        }
    }
}
