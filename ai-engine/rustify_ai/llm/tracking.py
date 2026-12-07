from __future__ import annotations

import time
from typing import Any
from langchain_core.callbacks import BaseCallbackHandler
from langchain_core.outputs import LLMResult
from pydantic import BaseModel

from rustify_ai.llm.registry import get_model_spec


class UsageRecord(BaseModel):
    agent_name: str
    provider: str
    model: str
    prompt_tokens: int
    completion_tokens: int
    total_tokens: int
    cost_usd: float
    latency_ms: int
    status: str = "success"


class UsageTrackingCallback(BaseCallbackHandler):
    """LangChain callback tracking token usage, latency, and estimated USD cost."""

    def __init__(self, agent_name: str, provider: str, model_id: str) -> None:
        self.agent_name = agent_name
        self.provider = provider
        self.model_id = model_id
        self._start_ts = time.perf_counter()
        self.records: list[UsageRecord] = []

    def on_llm_start(self, serialized: dict[str, Any], prompts: list[str], **kwargs: Any) -> None:
        self._start_ts = time.perf_counter()

    def on_llm_end(self, response: LLMResult, **kwargs: Any) -> None:
        elapsed_ms = int((time.perf_counter() - self._start_ts) * 1000)
        usage = (response.llm_output or {}).get("token_usage") or (response.llm_output or {}).get("usage") or {}
        prompt_tokens = int(usage.get("prompt_tokens") or usage.get("input_tokens") or 0)
        completion_tokens = int(usage.get("completion_tokens") or usage.get("output_tokens") or 0)
        total_tokens = int(usage.get("total_tokens") or (prompt_tokens + completion_tokens))

        spec = get_model_spec(self.model_id)
        cost = 0.0
        if spec is not None:
            cost = (
                (prompt_tokens / 1_000_000.0) * spec.input_cost_per_1m
                + (completion_tokens / 1_000_000.0) * spec.output_cost_per_1m
            )

        self.records.append(
            UsageRecord(
                agent_name=self.agent_name,
                provider=self.provider,
                model=self.model_id,
                prompt_tokens=prompt_tokens,
                completion_tokens=completion_tokens,
                total_tokens=total_tokens,
                cost_usd=round(cost, 6),
                latency_ms=elapsed_ms,
                status="success",
            )
        )
