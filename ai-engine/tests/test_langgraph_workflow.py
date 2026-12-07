from pathlib import Path
from typing import Any

import pytest
from langchain_core.language_models.chat_models import BaseChatModel
from langchain_core.messages import AIMessage
from langchain_core.outputs import ChatGeneration, ChatResult
from langchain_core.runnables import RunnableLambda

from rustify_ai.graph.agents import (
    ArchitecturePlanOutput,
    DependencyMappingItem,
    DependencyMappingOutput,
    GeneratedFileItem,
    MigrationPlanOutput,
    PlannedFileStep,
    RustCodegenOutput,
    SecurityReviewOutput,
)
from rustify_ai.graph.workflow import MigrationWorkflowRunner
from rustify_ai.llm.router import ModelRouter
from rustify_ai.validation.deterministic import check_api_contract_parity, scan_rust_security
from rustify_ai.ir.schema import IRApiEndpoint, IRDocument


class DeterministicSchemaChatModel(BaseChatModel):
    """Test-only LangChain BaseChatModel returning schema-typed responses via with_structured_output."""

    @property
    def _llm_type(self) -> str:
        return "deterministic-test"

    def _generate(self, messages, stop=None, run_manager=None, **kwargs) -> ChatResult:
        return ChatResult(generations=[ChatGeneration(message=AIMessage(content="ok"))])

    def with_structured_output(self, schema: type[Any], **kwargs: Any):
        async def _respond(_input: Any, config: Any = None) -> Any:
            if schema is ArchitecturePlanOutput:
                return ArchitecturePlanOutput(
                    system_pattern="Modular Axum REST Service",
                    rust_crate_layout="Cargo workspace with main.rs, routes.rs, models.rs",
                    modules=[{"name": "routes", "purpose": "HTTP handlers"}],
                    data_flow_notes="JSON request -> Axum extractor -> SQLx pool",
                    risk_flags=[],
                )
            if schema is DependencyMappingOutput:
                return DependencyMappingOutput(
                    mappings=[
                        DependencyMappingItem(
                            source_package="fastapi",
                            rust_crate="axum",
                            crate_version="0.7",
                            purpose="HTTP router",
                            mapping_confidence="high",
                        )
                    ]
                )
            if schema is MigrationPlanOutput:
                return MigrationPlanOutput(
                    crate_name="migrated_service",
                    steps=[
                        PlannedFileStep(
                            target_path="Cargo.toml",
                            source_paths=["app.py"],
                            trace_ids=["tr_1"],
                            responsibility="Crate manifest",
                        ),
                        PlannedFileStep(
                            target_path="src/main.rs",
                            source_paths=["app.py"],
                            trace_ids=["tr_2"],
                            responsibility="Axum server and /health route",
                        ),
                    ],
                    requires_human_approval=True,
                    approval_reason="Review target crate layout before generation",
                )
            if schema is RustCodegenOutput:
                return RustCodegenOutput(
                    files=[
                        GeneratedFileItem(
                            path="Cargo.toml",
                            content='[package]\nname = "migrated_service"\nversion = "0.1.0"\nedition = "2021"\n',
                            source_paths=["app.py"],
                            trace_ids=["tr_1"],
                        ),
                        GeneratedFileItem(
                            path="src/main.rs",
                            content='use axum::{Router, routing::get};\nfn router() -> Router { Router::new().route("/health", get(|| async { "ok" })) }\nfn main() {}\n',
                            source_paths=["app.py"],
                            trace_ids=["tr_2"],
                        ),
                    ]
                )
            if schema is SecurityReviewOutput:
                return SecurityReviewOutput(findings=[], summary="No critical issues.")
            raise ValueError(f"Unexpected schema: {schema}")

        return RunnableLambda(_respond)


@pytest.mark.asyncio
async def test_langgraph_checkpoint_interrupt_and_resume(tmp_path: Path) -> None:
    src_dir = tmp_path / "src_repo"
    src_dir.mkdir()
    (src_dir / "app.py").write_text(
        '@app.get("/health")\nasync def health():\n    return {"ok": True}\n',
        encoding="utf-8",
    )
    target_dir = tmp_path / "rust_out"
    ckpt_db = str(tmp_path / "ckpt.sqlite")

    router = ModelRouter(override_chat_model=DeterministicSchemaChatModel())
    runner = MigrationWorkflowRunner(router=router, checkpoint_db_path=ckpt_db)

    thread_id = "test-thread-1"
    paused = await runner.start(
        {
            "run_id": "run-1",
            "thread_id": thread_id,
            "workspace_path": str(src_dir),
            "target_dir": str(target_dir),
            "routing_mode": "auto",
            "target_crates": ["axum", "tokio", "serde"],
            "max_repair_attempts": 1,
            "repair_attempts": 0,
            "require_human_approval": True,
            "agent_logs": [],
            "usage_records": [],
        }
    )

    assert paused["awaiting_approval"] is True
    assert paused["status"] == "awaiting_approval"
    assert paused["plan_summary"]["crate_name"] == "migrated_service"

    # Resume with human approval using a fresh runner instance (proving checkpoint persistence!)
    resumed_runner = MigrationWorkflowRunner(router=router, checkpoint_db_path=ckpt_db)
    completed = await resumed_runner.resume(thread_id=thread_id, approved=True, feedback="LGTM")
    assert completed["awaiting_approval"] is False
    assert completed["status"] == "completed"
    assert (target_dir / "Cargo.toml").exists()
    assert (target_dir / "src" / "main.rs").exists()
    assert completed["validation_report"]["behavioral_diff"]["parity_passed"] is True


def test_security_and_contract_parity_scanners(tmp_path: Path) -> None:
    (tmp_path / "src").mkdir()
    (tmp_path / "src" / "main.rs").write_text(
        'fn bad() { unsafe { } let x = Some(1).unwrap(); let q = format!("SELECT * FROM users WHERE id={}", 1); }\n',
        encoding="utf-8",
    )
    findings = scan_rust_security(tmp_path)
    rules = {f["rule"] for f in findings}
    assert "RUST-UNSAFE-BLOCK" in rules
    assert "RUST-PANIC-UNWRAP" in rules
    assert "RUST-SQL-INJECTION" in rules

    ir = IRDocument(
        workspace_path=".",
        api_contracts=[
            IRApiEndpoint(
                trace_id="tr_1",
                method="GET",
                path="/missing-route",
                handler_name="h",
                source_file="app.py",
                line_number=1,
                framework="fastapi",
            )
        ],
    )
    parity = check_api_contract_parity(ir, tmp_path)
    assert parity["parity_passed"] is False
    assert "GET /missing-route" in parity["missing"]


def test_remote_cargo_runner_delegation(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    from rustify_ai.validation import deterministic as det

    monkeypatch.setattr(det.shutil, "which", lambda _name: None)
    monkeypatch.setattr(det.settings, "cargo_runner_url", "http://backend:8080")

    class FakeResp:
        status_code = 200

        def json(self) -> dict:
            return {
                "tools_available": True,
                "cargo_check_passed": True,
                "cargo_clippy_passed": True,
                "cargo_fmt_passed": True,
                "cargo_test_passed": True,
                "compiler_diagnostics": [],
                "raw_output": "ok",
            }

    monkeypatch.setattr(det.httpx, "post", lambda *args, **kwargs: FakeResp())
    result = det.run_deterministic_cargo_checks(tmp_path)
    assert result.tools_available is True
    assert result.cargo_check_passed is True
    assert result.overall_passed is True
