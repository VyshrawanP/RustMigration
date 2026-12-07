from pathlib import Path

from pydantic import AliasChoices, Field
from pydantic_settings import BaseSettings

_ROOT_ENV = Path(__file__).resolve().parents[2] / ".env"


class AISettings(BaseSettings):
    ai_host: str = "0.0.0.0"
    ai_port: int = 8090
    internal_ai_secret: str = "dev-internal-ai-secret"
    langgraph_checkpoint_db: str = "/tmp/rustify-checkpoints.sqlite"
    cargo_timeout_secs: int = 180
    cargo_runner_url: str = ""
    llm_timeout_secs: int = 90
    llm_max_retries: int = 2

    openai_api_key: str = ""
    anthropic_api_key: str = ""
    google_api_key: str = ""
    deepseek_api_key: str = ""
    mistral_api_key: str = ""
    groq_api_key: str = Field(
        default="",
        validation_alias=AliasChoices("GROQ_API_KEY", "groq_api_key", "grok_api_key"),
    )
    ollama_base_url: str = "http://localhost:11434"

    model_config = {
        "env_file": (str(_ROOT_ENV), ".env"),
        "extra": "ignore",
    }


settings = AISettings()
