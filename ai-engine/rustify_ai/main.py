from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from fastapi import Depends, FastAPI, Header, HTTPException
from pydantic import BaseModel, Field
from sse_starlette.sse import EventSourceResponse

from rustify_ai.analysis.analyzer import RepositoryAnalyzer
from rustify_ai.config import settings
from rustify_ai.graph.workflow import MigrationWorkflowRunner
from rustify_ai.llm.registry import MODEL_REGISTRY
from rustify_ai.llm.router import ModelRouter, NoConfiguredProviderError, ProviderCredential
from rustify_ai.validation.deterministic import run_deterministic_cargo_checks

app = FastAPI(title="Rustify AI Orchestration Engine", version="0.1.0")


def verify_internal_secret(x_internal_secret: str | None = Header(default=None)) -> None:
    if x_internal_secret != settings.internal_ai_secret:
        raise HTTPException(status_code=401, detail="Invalid internal service secret")


class AnalyzeRequest(BaseModel):
    workspace_path: str


class StartMigrationRequest(BaseModel):
    run_id: str
    thread_id: str
    workspace_path: str
    target_dir: str
    routing_mode: str = "auto"
    manual_model: str | None = None
    target_crates: list[str] = Field(default_factory=lambda: ["axum", "tokio", "serde", "sqlx", "reqwest"])
    max_repair_attempts: int = 3
    require_human_approval: bool = True
    parent_target_dir: str | None = None
    provider_credentials: list[ProviderCredential] = Field(default_factory=list)


class ResumeMigrationRequest(BaseModel):
    approved: bool
    feedback: str | None = None
    provider_credentials: list[ProviderCredential] = Field(default_factory=list)


class DeterministicValidateRequest(BaseModel):
    target_dir: str


@app.get("/health")
async def health() -> dict[str, Any]:
    return {
        "status": "ok",
        "service": "rustify-ai-engine",
        "supported_languages": ["python", "javascript", "typescript"],
        "unsupported_languages_planned": ["java", "go", "csharp", "php", "cpp", "kotlin", "ruby", "swift"],
        "target_crates": ["axum", "tokio", "serde", "sqlx", "diesel", "reqwest"],
    }


@app.get("/v1/models", dependencies=[Depends(verify_internal_secret)])
async def list_models() -> dict[str, Any]:
    return {
        "providers": [
            "openai",
            "anthropic",
            "google_gemini",
            "deepseek",
            "mistral",
            "groq",
            "ollama",
            "openai_compatible",
        ],
        "models": [m.model_dump() for m in MODEL_REGISTRY],
    }


@app.post("/v1/analyze", dependencies=[Depends(verify_internal_secret)])
async def analyze_workspace(req: AnalyzeRequest) -> dict[str, Any]:
    analyzer = RepositoryAnalyzer()
    try:
        ir = analyzer.analyze(req.workspace_path)
        return ir.model_dump()
    except FileNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@app.post("/v1/migrations/start", dependencies=[Depends(verify_internal_secret)])
async def start_migration(req: StartMigrationRequest) -> dict[str, Any]:
    router = ModelRouter(credentials=req.provider_credentials)
    runner = MigrationWorkflowRunner(router=router)
    try:
        return await runner.start(
            {
                "run_id": req.run_id,
                "thread_id": req.thread_id,
                "workspace_path": req.workspace_path,
                "target_dir": req.target_dir,
                "parent_target_dir": req.parent_target_dir,
                "routing_mode": req.routing_mode,
                "manual_model": req.manual_model,
                "target_crates": req.target_crates,
                "max_repair_attempts": req.max_repair_attempts,
                "repair_attempts": 0,
                "require_human_approval": req.require_human_approval,
                "agent_logs": [],
                "usage_records": [],
            }
        )
    except NoConfiguredProviderError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    except Exception as exc:
        raise HTTPException(status_code=500, detail=f"Migration workflow error: {exc}") from exc


@app.post("/v1/migrations/{thread_id}/resume", dependencies=[Depends(verify_internal_secret)])
async def resume_migration(thread_id: str, req: ResumeMigrationRequest) -> dict[str, Any]:
    router = ModelRouter(credentials=req.provider_credentials)
    runner = MigrationWorkflowRunner(router=router)
    try:
        return await runner.resume(thread_id=thread_id, approved=req.approved, feedback=req.feedback)
    except Exception as exc:
        raise HTTPException(status_code=500, detail=f"Failed resuming workflow: {exc}") from exc


@app.get("/v1/migrations/{thread_id}/stream", dependencies=[Depends(verify_internal_secret)])
async def stream_migration(thread_id: str) -> EventSourceResponse:
    router = ModelRouter()
    runner = MigrationWorkflowRunner(router=router)
    snap = await runner.get_state_snapshot(thread_id)

    async def event_gen():
        payload = {
            "thread_id": thread_id,
            "next": snap.get("next", []),
            "values": snap.get("values", {}),
        }
        yield {"event": "state", "data": json.dumps(payload, default=str)}

    return EventSourceResponse(event_gen())


@app.post("/v1/validate/deterministic", dependencies=[Depends(verify_internal_secret)])
async def validate_deterministic(req: DeterministicValidateRequest) -> dict[str, Any]:
    result = run_deterministic_cargo_checks(Path(req.target_dir))
    return result.model_dump()
