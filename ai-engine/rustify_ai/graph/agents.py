from __future__ import annotations

import hashlib
from pathlib import Path
from typing import Any

from langchain_core.messages import HumanMessage, SystemMessage
from pydantic import BaseModel, Field

from rustify_ai.analysis.analyzer import RepositoryAnalyzer
from rustify_ai.graph.state import MigrationState
from rustify_ai.ir.schema import IRDocument
from rustify_ai.llm.router import ModelRouter
from rustify_ai.validation.deterministic import (
    check_api_contract_parity,
    run_deterministic_cargo_checks,
    scan_rust_security,
)


# ============================================================================
# Structured Output Schemas for LangChain Agents
# ============================================================================


class ArchitecturePlanOutput(BaseModel):
    system_pattern: str
    rust_crate_layout: str
    modules: list[dict[str, str]]
    data_flow_notes: str
    risk_flags: list[str] = Field(default_factory=list)


class DependencyMappingItem(BaseModel):
    source_package: str
    rust_crate: str
    crate_version: str
    purpose: str
    mapping_confidence: str


class DependencyMappingOutput(BaseModel):
    mappings: list[DependencyMappingItem]
    unsupported_packages: list[str] = Field(default_factory=list)


class PlannedFileStep(BaseModel):
    target_path: str
    source_paths: list[str]
    trace_ids: list[str]
    responsibility: str
    risk_level: str = "low"


class MigrationPlanOutput(BaseModel):
    crate_name: str
    steps: list[PlannedFileStep]
    requires_human_approval: bool
    approval_reason: str = ""


class GeneratedFileItem(BaseModel):
    path: str
    content: str
    source_paths: list[str] = Field(default_factory=list)
    trace_ids: list[str] = Field(default_factory=list)


class RustCodegenOutput(BaseModel):
    files: list[GeneratedFileItem]


class SecurityReviewItem(BaseModel):
    severity: str
    rule: str
    file: str
    message: str
    recommendation: str


class SecurityReviewOutput(BaseModel):
    findings: list[SecurityReviewItem]
    summary: str


def _append_log(
    state: MigrationState,
    agent_name: str,
    stage: str,
    message: str,
    level: str = "info",
    metadata: dict[str, Any] | None = None,
) -> list[dict[str, Any]]:
    logs = list(state.get("agent_logs") or [])
    logs.append(
        {
            "agent_name": agent_name,
            "stage": stage,
            "level": level,
            "message": message,
            "metadata": metadata or {},
        }
    )
    return logs


def _write_target_files(target_dir: Path, files: list[GeneratedFileItem]) -> list[dict[str, Any]]:
    target_dir.mkdir(parents=True, exist_ok=True)
    records: list[dict[str, Any]] = []
    for item in files:
        rel = Path(item.path)
        if rel.is_absolute() or ".." in rel.parts:
            continue
        dest = (target_dir / rel).resolve()
        if not str(dest).startswith(str(target_dir.resolve())):
            continue
        dest.parent.mkdir(parents=True, exist_ok=True)
        raw = item.content.encode("utf-8")
        dest.write_bytes(raw)
        records.append(
            {
                "target_path": rel.as_posix(),
                "source_paths": item.source_paths,
                "trace_ids": item.trace_ids,
                "sha256": hashlib.sha256(raw).hexdigest(),
                "size_bytes": len(raw),
            }
        )
    return records


class RustifyAgents:
    """Encapsulates the 9 specialized LangGraph agents with ModelRouter injection."""

    def __init__(self, router: ModelRouter) -> None:
        self.router = router
        self.analyzer = RepositoryAnalyzer()

    async def repository_analysis_agent(self, state: MigrationState) -> MigrationState:
        ir_doc = self.analyzer.analyze(state["workspace_path"])
        msg = (
            f"Static Tree-sitter scan complete: {len(ir_doc.modules)} supported modules, "
            f"{len(ir_doc.api_contracts)} API endpoints, {len(ir_doc.database_schemas)} DB models."
        )
        if ir_doc.unsupported_languages_found:
            msg += f" Unsupported files detected (excluded): {ir_doc.unsupported_languages_found}."

        return {
            **state,
            "status": "analyzing",
            "current_stage": "repository_analysis",
            "ir_document": ir_doc.model_dump(),
            "agent_logs": _append_log(
                state,
                "RepositoryAnalysisAgent",
                "repository_analysis",
                msg,
                metadata={
                    "supported": ir_doc.supported_languages_found,
                    "unsupported": ir_doc.unsupported_languages_found,
                },
            ),
        }

    async def architecture_agent(self, state: MigrationState) -> MigrationState:
        ir_summary = state["ir_document"]
        prompt = (
            "Analyze this versioned IR v1.0 summary and design an idiomatic Rust target architecture "
            f"using crates {state.get('target_crates', ['axum', 'tokio', 'serde', 'sqlx', 'reqwest'])}.\n"
            f"IR Summary:\n{ir_summary}"
        )
        res, usage, model_used = await self.router.invoke_structured(
            agent_name="ArchitectureAgent",
            task="architecture",
            schema=ArchitecturePlanOutput,
            messages=[
                SystemMessage(content="You are a senior Rust systems architect. Produce clean modular Axum/Tokio crate designs."),
                HumanMessage(content=prompt),
            ],
            routing_mode=state.get("routing_mode", "auto"),
            manual_model=state.get("manual_model"),
        )
        assert isinstance(res, ArchitecturePlanOutput)
        usages = list(state.get("usage_records") or []) + [u.model_dump() for u in usage]
        return {
            **state,
            "current_stage": "architecture",
            "architecture_summary": res.model_dump(),
            "usage_records": usages,
            "agent_logs": _append_log(
                state,
                "ArchitectureAgent",
                "architecture",
                f"Architecture synthesized ({res.system_pattern}) via {model_used}.",
                metadata={"risk_flags": res.risk_flags},
            ),
        }

    async def dependency_mapping_agent(self, state: MigrationState) -> MigrationState:
        ir = state["ir_document"]
        pkgs = ir.get("external_packages", [])
        fws = ir.get("frameworks_detected", [])
        prompt = (
            f"Map source external packages {pkgs} and frameworks {fws} to idiomatic Rust crates "
            f"(prefer {state.get('target_crates', ['axum', 'tokio', 'serde', 'sqlx', 'diesel', 'reqwest'])})."
        )
        res, usage, model_used = await self.router.invoke_structured(
            agent_name="DependencyMappingAgent",
            task="dependency_mapping",
            schema=DependencyMappingOutput,
            messages=[
                SystemMessage(content="You are a Rust dependency engineer. Map Python/JS/TS libraries to production Rust crates."),
                HumanMessage(content=prompt),
            ],
            routing_mode=state.get("routing_mode", "auto"),
            manual_model=state.get("manual_model"),
        )
        assert isinstance(res, DependencyMappingOutput)
        usages = list(state.get("usage_records") or []) + [u.model_dump() for u in usage]
        return {
            **state,
            "current_stage": "dependency_mapping",
            "dependency_mapping": res.model_dump(),
            "usage_records": usages,
            "agent_logs": _append_log(
                state,
                "DependencyMappingAgent",
                "dependency_mapping",
                f"Mapped {len(res.mappings)} dependencies to Rust crates via {model_used}.",
            ),
        }

    async def migration_planner_agent(self, state: MigrationState) -> MigrationState:
        incremental_note = ""
        if state.get("parent_target_dir"):
            incremental_note = f"\nIncremental migration base directory: {state['parent_target_dir']}."

        prompt = (
            "Create an ordered file-by-file Rust migration plan preserving source-to-target trace_ids.\n"
            f"Architecture: {state.get('architecture_summary')}\n"
            f"Dependencies: {state.get('dependency_mapping')}\n"
            f"IR Modules: {state['ir_document'].get('modules', [])}{incremental_note}"
        )
        res, usage, model_used = await self.router.invoke_structured(
            agent_name="MigrationPlannerAgent",
            task="planning",
            schema=MigrationPlanOutput,
            messages=[
                SystemMessage(content="You are a Rust migration planner. Output deterministic file steps with trace_ids."),
                HumanMessage(content=prompt),
            ],
            routing_mode=state.get("routing_mode", "auto"),
            manual_model=state.get("manual_model"),
        )
        assert isinstance(res, MigrationPlanOutput)
        usages = list(state.get("usage_records") or []) + [u.model_dump() for u in usage]
        return {
            **state,
            "status": "planning",
            "current_stage": "migration_planning",
            "plan_summary": res.model_dump(),
            "usage_records": usages,
            "agent_logs": _append_log(
                state,
                "MigrationPlannerAgent",
                "migration_planning",
                f"Planned {len(res.steps)} Rust target files via {model_used}.",
            ),
        }

    async def rust_codegen_agent(self, state: MigrationState) -> MigrationState:
        workspace = Path(state["workspace_path"])
        source_snippets: dict[str, str] = {}
        for mod in state["ir_document"].get("modules", [])[:25]:
            p = workspace / mod["path"]
            if p.exists():
                source_snippets[mod["path"]] = p.read_text(encoding="utf-8", errors="replace")[:4000]

        prompt = (
            "Generate a complete, compilable Rust crate (Cargo.toml, src/main.rs or src/lib.rs, domain/route/db modules) "
            "using Axum, Tokio, Serde, SQLx/Diesel, Reqwest as appropriate. Do not use .unwrap() in handlers.\n"
            f"Plan: {state.get('plan_summary')}\n"
            f"Dependencies: {state.get('dependency_mapping')}\n"
            f"Source Files:\n{source_snippets}"
        )
        res, usage, model_used = await self.router.invoke_structured(
            agent_name="RustCodeGenerationAgent",
            task="codegen",
            schema=RustCodegenOutput,
            messages=[
                SystemMessage(content="You are a staff Rust engineer. Generate idiomatic, strongly-typed, zero-mock Rust code."),
                HumanMessage(content=prompt),
            ],
            routing_mode=state.get("routing_mode", "auto"),
            manual_model=state.get("manual_model"),
        )
        assert isinstance(res, RustCodegenOutput)
        target_dir = Path(state["target_dir"])
        written = _write_target_files(target_dir, res.files)
        usages = list(state.get("usage_records") or []) + [u.model_dump() for u in usage]
        return {
            **state,
            "status": "generating",
            "current_stage": "rust_codegen",
            "generated_files": written,
            "usage_records": usages,
            "agent_logs": _append_log(
                state,
                "RustCodeGenerationAgent",
                "rust_codegen",
                f"Generated {len(written)} Rust files via {model_used}.",
            ),
        }

    async def deterministic_compile_check(self, state: MigrationState) -> MigrationState:
        target_dir = Path(state["target_dir"])
        ir_doc = IRDocument.model_validate(state["ir_document"])
        result = run_deterministic_cargo_checks(target_dir, ir_doc)
        return {
            **state,
            "current_stage": "compile_check",
            "validation_report": result.model_dump(),
            "agent_logs": _append_log(
                state,
                "DeterministicCargoRunner",
                "compile_check",
                (
                    f"cargo check={'PASS' if result.cargo_check_passed else 'FAIL'}, "
                    f"tools_available={result.tools_available}"
                ),
                level="info" if result.cargo_check_passed else "warn",
            ),
        }

    async def compiler_error_repair_agent(self, state: MigrationState) -> MigrationState:
        attempt = int(state.get("repair_attempts") or 0) + 1
        target_dir = Path(state["target_dir"])
        current_files = {
            p.relative_to(target_dir).as_posix(): p.read_text(encoding="utf-8", errors="replace")[:3500]
            for p in sorted(target_dir.rglob("*"))
            if p.is_file() and "target" not in p.parts
        }
        vr = state.get("validation_report") or {}
        diags = [d.get("rendered") or d.get("message") for d in (vr.get("compiler_diagnostics") or [])[:10]]
        prompt = (
            f"Repair attempt #{attempt}. Fix the Rust compiler and clippy errors below and return updated files.\n"
            f"Diagnostics:\n{diags}\n"
            f"Raw Cargo Output:\n{vr.get('raw_output', '')[:2500]}\n"
            f"Current Files:\n{current_files}"
        )
        res, usage, model_used = await self.router.invoke_structured(
            agent_name="CompilerErrorRepairAgent",
            task="repair",
            schema=RustCodegenOutput,
            messages=[
                SystemMessage(content="You are an expert Rust compiler debugger. Fix all borrow checker, trait, and type errors cleanly."),
                HumanMessage(content=prompt),
            ],
            routing_mode=state.get("routing_mode", "auto"),
            manual_model=state.get("manual_model"),
        )
        assert isinstance(res, RustCodegenOutput)
        written = _write_target_files(target_dir, res.files)
        existing = {f["target_path"]: f for f in (state.get("generated_files") or [])}
        for w in written:
            existing[w["target_path"]] = w

        usages = list(state.get("usage_records") or []) + [u.model_dump() for u in usage]
        return {
            **state,
            "status": "repairing",
            "current_stage": "compiler_repair",
            "repair_attempts": attempt,
            "generated_files": list(existing.values()),
            "usage_records": usages,
            "agent_logs": _append_log(
                state,
                "CompilerErrorRepairAgent",
                "compiler_repair",
                f"Applied repair patch #{attempt} to {len(written)} files via {model_used}.",
            ),
        }

    async def testing_agent(self, state: MigrationState) -> MigrationState:
        ir = state["ir_document"]
        prompt = (
            "Generate idiomatic Rust unit, integration, and API contract tests (tests/contract_tests.rs) "
            "validating behavioral equivalence with these source endpoints and functions.\n"
            f"API Contracts: {ir.get('api_contracts', [])}\n"
            f"Modules: {[m['path'] for m in ir.get('modules', [])]}"
        )
        res, usage, model_used = await self.router.invoke_structured(
            agent_name="TestingAgent",
            task="testing",
            schema=RustCodegenOutput,
            messages=[
                SystemMessage(content="You are a Rust QA & behavioral equivalence engineer. Write deterministic tests."),
                HumanMessage(content=prompt),
            ],
            routing_mode=state.get("routing_mode", "auto"),
            manual_model=state.get("manual_model"),
        )
        assert isinstance(res, RustCodegenOutput)
        target_dir = Path(state["target_dir"])
        written = _write_target_files(target_dir, res.files)
        existing = {f["target_path"]: f for f in (state.get("generated_files") or [])}
        for w in written:
            existing[w["target_path"]] = w

        usages = list(state.get("usage_records") or []) + [u.model_dump() for u in usage]
        return {
            **state,
            "current_stage": "testing",
            "generated_files": list(existing.values()),
            "usage_records": usages,
            "agent_logs": _append_log(
                state,
                "TestingAgent",
                "testing",
                f"Generated {len(written)} test files via {model_used}.",
            ),
        }

    async def security_review_agent(self, state: MigrationState) -> MigrationState:
        target_dir = Path(state["target_dir"])
        static_sec = scan_rust_security(target_dir)
        files_text = {
            p.relative_to(target_dir).as_posix(): p.read_text(encoding="utf-8", errors="replace")[:2500]
            for p in sorted(target_dir.rglob("*.rs"))[:8]
        }
        prompt = (
            f"Audit the generated Rust code and static findings for security flaws.\n"
            f"Static findings: {static_sec}\nFiles: {files_text}"
        )
        res, usage, model_used = await self.router.invoke_structured(
            agent_name="SecurityReviewAgent",
            task="security",
            schema=SecurityReviewOutput,
            messages=[
                SystemMessage(content="You are an AppSec & Rust security auditor. Identify unsafe blocks, SQLi, auth gaps, and panics."),
                HumanMessage(content=prompt),
            ],
            routing_mode=state.get("routing_mode", "auto"),
            manual_model=state.get("manual_model"),
        )
        assert isinstance(res, SecurityReviewOutput)
        merged_findings = static_sec + [f.model_dump() for f in res.findings]
        usages = list(state.get("usage_records") or []) + [u.model_dump() for u in usage]
        return {
            **state,
            "current_stage": "security_review",
            "security_findings": merged_findings,
            "usage_records": usages,
            "agent_logs": _append_log(
                state,
                "SecurityReviewAgent",
                "security_review",
                f"Security review complete ({len(merged_findings)} findings) via {model_used}. {res.summary}",
            ),
        }

    async def final_validation_agent(self, state: MigrationState) -> MigrationState:
        target_dir = Path(state["target_dir"])
        ir_doc = IRDocument.model_validate(state["ir_document"])
        result = run_deterministic_cargo_checks(target_dir, ir_doc)
        result_dict = result.model_dump()
        # Merge LLM + static security findings
        existing_sec = state.get("security_findings") or []
        result_dict["security_findings"] = existing_sec or result.security_findings
        result_dict["behavioral_diff"] = check_api_contract_parity(ir_doc, target_dir)

        final_status = "completed"
        msg = (
            "Final deterministic validation PASSED."
            if result.overall_passed
            else (
                "Generated Rust project ready, but deterministic cargo verification could not run (cargo unavailable)."
                if not result.tools_available
                else "Final validation finished with compiler/test/parity failures; review Validation Report."
            )
        )

        return {
            **state,
            "status": final_status,
            "current_stage": "final_validation",
            "validation_report": result_dict,
            "agent_logs": _append_log(
                state,
                "FinalValidationAgent",
                "final_validation",
                msg,
                level="info" if result.overall_passed else "warn",
            ),
        }
