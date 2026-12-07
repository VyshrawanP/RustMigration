use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub jwt_secret: String,
    pub encryption_master_key: [u8; 32],
    pub workspaces_dir: PathBuf,
    pub ai_engine_url: String,
    pub internal_ai_secret: String,
    pub max_zip_bytes: usize,
    pub cargo_timeout_secs: u64,
}

impl AppConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        let host = std::env::var("BACKEND_HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
        let port = std::env::var("BACKEND_PORT")
            .unwrap_or_else(|_| "8080".to_string())
            .parse::<u16>()?;
        let database_url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://rustify:rustify@localhost:5432/rustify".to_string());
        let jwt_secret = std::env::var("JWT_SECRET")
            .unwrap_or_else(|_| "dev-insecure-jwt-secret-change-in-production-32chars".to_string());
        let raw_key = std::env::var("ENCRYPTION_MASTER_KEY").unwrap_or_else(|_| {
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()
        });
        let encryption_master_key = parse_master_key(&raw_key)?;

        let workspaces_dir = PathBuf::from(
            std::env::var("WORKSPACES_DIR").unwrap_or_else(|_| "/tmp/rustify-workspaces".to_string()),
        );
        let ai_engine_url = std::env::var("AI_ENGINE_URL")
            .unwrap_or_else(|_| "http://localhost:8090".to_string());
        let internal_ai_secret = std::env::var("INTERNAL_AI_SECRET")
            .unwrap_or_else(|_| "dev-internal-ai-secret".to_string());

        Ok(Self {
            host,
            port,
            database_url,
            jwt_secret,
            encryption_master_key,
            workspaces_dir,
            ai_engine_url,
            internal_ai_secret,
            max_zip_bytes: 1024 * 1024 * 1024, // 1 GiB limit
            cargo_timeout_secs: 180,
        })
    }
}

fn parse_master_key(raw: &str) -> anyhow::Result<[u8; 32]> {
    let trimmed = raw.trim();
    if trimmed.len() == 64 {
        let decoded = hex::decode(trimmed)?;
        let arr: [u8; 32] = decoded
            .try_into()
            .map_err(|_| anyhow::anyhow!("Invalid hex key length"))?;
        return Ok(arr);
    }
    use base64::Engine;
    let decoded = base64::engine::general_purpose::STANDARD.decode(trimmed)?;
    let arr: [u8; 32] = decoded
        .try_into()
        .map_err(|_| anyhow::anyhow!("ENCRYPTION_MASTER_KEY must be 32 bytes (64 hex or base64)"))?;
    Ok(arr)
}
