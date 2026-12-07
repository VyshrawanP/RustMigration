from __future__ import annotations

from typing import Any, TypedDict


class MigrationState(TypedDict, total=False):
    run_id: str
    thread_id: str
    workspace_path: str
    target_dir: str
    parent_target_dir: str | None
    routing_mode: str
    manual_model: str | None
    target_crates: list[str]
    max_repair_attempts: int
    repair_attempts: int
    require_human_approval: bool
    human_approved: bool | None
    human_feedback: str | None

    status: str
    current_stage: str
    error_message: str | None

    ir_document: dict[str, Any]
    architecture_summary: dict[str, Any]
    dependency_mapping: dict[str, Any]
    plan_summary: dict[str, Any]
    generated_files: list[dict[str, Any]]
    validation_report: dict[str, Any]
    security_findings: list[dict[str, Any]]
    agent_logs: list[dict[str, Any]]
    usage_records: list[dict[str, Any]]
