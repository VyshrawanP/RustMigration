use rustify_backend::{config::AppConfig, routes::build_router, state::AppState};
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with(tracing_subscriber::fmt::layer().json())
        .init();

    let config = AppConfig::from_env()?;
    std::fs::create_dir_all(&config.workspaces_dir)?;

    let db = PgPoolOptions::new()
        .max_connections(16)
        .connect(&config.database_url)
        .await?;

    // Ensure schema tables & indexes exist idempotently on startup
    sqlx::raw_sql(include_str!("../migrations/0001_initial_schema.sql"))
        .execute(&db)
        .await?;

    let addr = format!("{}:{}", config.host, config.port);
    let state = AppState::new(db, config);
    let app = build_router(state);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(%addr, "Rustify backend listening");
    axum::serve(listener, app).await?;
    Ok(())
}
