from __future__ import annotations

from typing import Literal
from pydantic import BaseModel

ProviderId = Literal[
    "openai",
    "anthropic",
    "google_gemini",
    "deepseek",
    "mistral",
    "groq",
    "ollama",
    "openai_compatible",
]


class ModelSpec(BaseModel):
    id: str
    provider: ProviderId
    display_name: str
    context_window: int
    supports_structured_output: bool = True
    supports_tools: bool = True
    input_cost_per_1m: float
    output_cost_per_1m: float
    latency_tier: Literal["ultra_fast", "fast", "medium", "reasoning"]
    strengths: list[str]
    is_local: bool = False


MODEL_REGISTRY: list[ModelSpec] = [
    ModelSpec(
        id="gpt-4o",
        provider="openai",
        display_name="GPT-4o",
        context_window=128_000,
        input_cost_per_1m=2.50,
        output_cost_per_1m=10.00,
        latency_tier="fast",
        strengths=["codegen", "planning", "architecture", "repair"],
    ),
    ModelSpec(
        id="gpt-4o-mini",
        provider="openai",
        display_name="GPT-4o Mini",
        context_window=128_000,
        input_cost_per_1m=0.15,
        output_cost_per_1m=0.60,
        latency_tier="ultra_fast",
        strengths=["analysis", "dependency_mapping", "testing"],
    ),
    ModelSpec(
        id="claude-sonnet-4-20250514",
        provider="anthropic",
        display_name="Claude Sonnet 4",
        context_window=200_000,
        input_cost_per_1m=3.00,
        output_cost_per_1m=15.00,
        latency_tier="medium",
        strengths=["codegen", "repair", "security", "architecture"],
    ),
    ModelSpec(
        id="claude-3-5-haiku-latest",
        provider="anthropic",
        display_name="Claude 3.5 Haiku",
        context_window=200_000,
        input_cost_per_1m=0.80,
        output_cost_per_1m=4.00,
        latency_tier="fast",
        strengths=["analysis", "testing", "dependency_mapping"],
    ),
    ModelSpec(
        id="gemini-2.5-pro",
        provider="google_gemini",
        display_name="Gemini 2.5 Pro",
        context_window=1_000_000,
        input_cost_per_1m=1.25,
        output_cost_per_1m=10.00,
        latency_tier="medium",
        strengths=["architecture", "planning", "codegen", "large_context"],
    ),
    ModelSpec(
        id="gemini-2.5-flash",
        provider="google_gemini",
        display_name="Gemini 2.5 Flash",
        context_window=1_000_000,
        input_cost_per_1m=0.15,
        output_cost_per_1m=0.60,
        latency_tier="ultra_fast",
        strengths=["analysis", "dependency_mapping", "testing", "large_context"],
    ),
    ModelSpec(
        id="deepseek-chat",
        provider="deepseek",
        display_name="DeepSeek V3",
        context_window=64_000,
        input_cost_per_1m=0.27,
        output_cost_per_1m=1.10,
        latency_tier="fast",
        strengths=["codegen", "repair", "testing"],
    ),
    ModelSpec(
        id="deepseek-reasoner",
        provider="deepseek",
        display_name="DeepSeek R1",
        context_window=64_000,
        supports_structured_output=False,
        input_cost_per_1m=0.55,
        output_cost_per_1m=2.19,
        latency_tier="reasoning",
        strengths=["planning", "repair", "security"],
    ),
    ModelSpec(
        id="codestral-latest",
        provider="mistral",
        display_name="Mistral Codestral",
        context_window=256_000,
        input_cost_per_1m=0.30,
        output_cost_per_1m=0.90,
        latency_tier="fast",
        strengths=["codegen", "repair", "testing"],
    ),
    ModelSpec(
        id="openai/gpt-oss-20b",
        provider="groq",
        display_name="GPT OSS 20B (Groq)",
        context_window=128_000,
        input_cost_per_1m=0.075,
        output_cost_per_1m=0.30,
        latency_tier="ultra_fast",
        strengths=[
            "analysis",
            "architecture",
            "dependency_mapping",
            "planning",
            "codegen",
            "repair",
            "testing",
            "security",
        ],
    ),
    ModelSpec(
        id="llama-3.3-70b-versatile",
        provider="groq",
        display_name="Llama 3.3 70B (Groq)",
        context_window=128_000,
        input_cost_per_1m=0.59,
        output_cost_per_1m=0.79,
        latency_tier="ultra_fast",
        strengths=["analysis", "dependency_mapping", "testing"],
    ),
    ModelSpec(
        id="qwen2.5-coder:32b",
        provider="ollama",
        display_name="Qwen 2.5 Coder 32B (Local Ollama)",
        context_window=32_768,
        input_cost_per_1m=0.0,
        output_cost_per_1m=0.0,
        latency_tier="medium",
        strengths=["codegen", "repair", "analysis"],
        is_local=True,
    ),
]


def get_model_spec(model_id: str) -> ModelSpec | None:
    for spec in MODEL_REGISTRY:
        if spec.id == model_id:
            return spec
    return None
