from __future__ import annotations

from pathlib import Path
from typing import Literal

from langgraph.checkpoint.memory import MemorySaver
from langgraph.checkpoint.sqlite.aio import AsyncSqliteSaver
from langgraph.graph import END, START, StateGraph
from langgraph.types import Command, interrupt

from rustify_ai.config import settings
from rustify_ai.graph.agents import RustifyAgents, _append_log
from rustify_ai.graph.state import MigrationState
from rustify_ai.llm.router import ModelRouter


def _human_approval_gate(state: MigrationState) -> MigrationState:
    plan = state.get("plan_summary") or {}
    arch = state.get("architecture_summary") or {}
    risk_flags = arch.get("risk_flags") or []
    needs_gate = (
        bool(state.get("require_human_approval", True))
        or bool(plan.get("requires_human_approval", False))
        or bool(risk_flags)
    )

    if not needs_gate:
        return {
            **state,
            "human_approved": True,
            "current_stage": "approval_skipped",
        }

    decision = interrupt(
        {
            "type": "human_approval_required",
            "plan_summary": plan,
            "risk_flags": risk_flags,
            "message": "Review the migration plan and approve before Rust code generation.",
        }
    )
    approved = bool(decision.get("approved", False)) if isinstance(decision, dict) else bool(decision)
    feedback = decision.get("feedback") if isinstance(decision, dict) else None
    return {
        **state,
        "human_approved": approved,
        "human_feedback": feedback,
        "status": "generating" if approved else "cancelled",
        "current_stage": "human_approval",
        "agent_logs": _append_log(
            state,
            "HumanApprovalGate",
            "human_approval",
            f"Human decision: {'APPROVED' if approved else 'REJECTED'}. {feedback or ''}".strip(),
        ),
    }


def _route_after_approval(state: MigrationState) -> Literal["rust_codegen_agent", "__end__"]:
    if state.get("human_approved") is False:
        return "__end__"
    return "rust_codegen_agent"


def _route_after_compile(
    state: MigrationState,
) -> Literal["compiler_error_repair_agent", "testing_agent"]:
    vr = state.get("validation_report") or {}
    tools_available = bool(vr.get("tools_available", False))
    compiled = bool(vr.get("cargo_check_passed", False))
    attempts = int(state.get("repair_attempts") or 0)
    max_attempts = int(state.get("max_repair_attempts") or 3)

    if tools_available and not compiled and attempts < max_attempts:
        return "compiler_error_repair_agent"
    return "testing_agent"


class MigrationWorkflowRunner:
    """Builds and runs the checkpointed, resumable 9-agent LangGraph migration DAG."""

    def __init__(self, router: ModelRouter, checkpoint_db_path: str | None = None) -> None:
        self.router = router
        self.agents = RustifyAgents(router)
        self.db_path = checkpoint_db_path or settings.langgraph_checkpoint_db
        self._memory_saver = MemorySaver() if self.db_path == ":memory:" else None

    def _build_builder(self) -> StateGraph:
        builder = StateGraph(MigrationState)

        builder.add_node("repository_analysis_agent", self.agents.repository_analysis_agent)
        builder.add_node("architecture_agent", self.agents.architecture_agent)
        builder.add_node("dependency_mapping_agent", self.agents.dependency_mapping_agent)
        builder.add_node("migration_planner_agent", self.agents.migration_planner_agent)
        builder.add_node("human_approval_gate", _human_approval_gate)
        builder.add_node("rust_codegen_agent", self.agents.rust_codegen_agent)
        builder.add_node("deterministic_compile_check", self.agents.deterministic_compile_check)
        builder.add_node("compiler_error_repair_agent", self.agents.compiler_error_repair_agent)
        builder.add_node("testing_agent", self.agents.testing_agent)
        builder.add_node("security_review_agent", self.agents.security_review_agent)
        builder.add_node("final_validation_agent", self.agents.final_validation_agent)

        builder.add_edge(START, "repository_analysis_agent")
        builder.add_edge("repository_analysis_agent", "architecture_agent")
        builder.add_edge("architecture_agent", "dependency_mapping_agent")
        builder.add_edge("dependency_mapping_agent", "migration_planner_agent")
        builder.add_edge("migration_planner_agent", "human_approval_gate")
        builder.add_conditional_edges("human_approval_gate", _route_after_approval)
        builder.add_edge("rust_codegen_agent", "deterministic_compile_check")
        builder.add_conditional_edges("deterministic_compile_check", _route_after_compile)
        builder.add_edge("compiler_error_repair_agent", "deterministic_compile_check")
        builder.add_edge("testing_agent", "security_review_agent")
        builder.add_edge("security_review_agent", "final_validation_agent")
        builder.add_edge("final_validation_agent", END)
        return builder

    async def start(self, initial_state: MigrationState) -> dict:
        config = {"configurable": {"thread_id": initial_state["thread_id"]}}
        builder = self._build_builder()
        if self._memory_saver is not None:
            graph = builder.compile(checkpointer=self._memory_saver)
            result = await graph.ainvoke(initial_state, config=config)
            snap = await graph.aget_state(config)
            return self._format_result(initial_state["thread_id"], result, bool(snap.next))

        Path(self.db_path).parent.mkdir(parents=True, exist_ok=True)
        async with AsyncSqliteSaver.from_conn_string(self.db_path) as checkpointer:
            graph = builder.compile(checkpointer=checkpointer)
            result = await graph.ainvoke(initial_state, config=config)
            snap = await graph.aget_state(config)
            return self._format_result(initial_state["thread_id"], result, bool(snap.next))

    async def resume(self, thread_id: str, approved: bool, feedback: str | None = None) -> dict:
        config = {"configurable": {"thread_id": thread_id}}
        builder = self._build_builder()
        cmd = Command(resume={"approved": approved, "feedback": feedback})
        if self._memory_saver is not None:
            graph = builder.compile(checkpointer=self._memory_saver)
            result = await graph.ainvoke(cmd, config=config)
            snap = await graph.aget_state(config)
            return self._format_result(thread_id, result, bool(snap.next))

        async with AsyncSqliteSaver.from_conn_string(self.db_path) as checkpointer:
            graph = builder.compile(checkpointer=checkpointer)
            result = await graph.ainvoke(cmd, config=config)
            snap = await graph.aget_state(config)
            return self._format_result(thread_id, result, bool(snap.next))

    async def get_state_snapshot(self, thread_id: str) -> dict:
        config = {"configurable": {"thread_id": thread_id}}
        builder = self._build_builder()
        if self._memory_saver is not None:
            graph = builder.compile(checkpointer=self._memory_saver)
            snap = await graph.aget_state(config)
            return {"next": list(snap.next), "values": snap.values}

        async with AsyncSqliteSaver.from_conn_string(self.db_path) as checkpointer:
            graph = builder.compile(checkpointer=checkpointer)
            snap = await graph.aget_state(config)
            return {"next": list(snap.next), "values": snap.values}

    def _format_result(self, thread_id: str, state: dict, interrupted: bool) -> dict:
        status = "awaiting_approval" if interrupted else state.get("status", "completed")
        current_stage = "human_approval" if interrupted else state.get("current_stage", "completed")

        return {
            "thread_id": thread_id,
            "status": status,
            "current_stage": current_stage,
            "awaiting_approval": interrupted,
            "ir_document": state.get("ir_document"),
            "architecture_summary": state.get("architecture_summary"),
            "dependency_mapping": state.get("dependency_mapping"),
            "plan_summary": state.get("plan_summary"),
            "generated_files": state.get("generated_files", []),
            "validation_report": state.get("validation_report"),
            "repair_attempts": int(state.get("repair_attempts") or 0),
            "agent_logs": state.get("agent_logs", []),
            "usage_records": state.get("usage_records", []),
            "error_message": state.get("error_message"),
        }
