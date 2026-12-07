from __future__ import annotations

import asyncio
import json
import os
import re
from typing import Any
from langchain_core.language_models.chat_models import BaseChatModel
from langchain_core.messages import HumanMessage
from pydantic import BaseModel

from rustify_ai.config import settings
from rustify_ai.llm.registry import MODEL_REGISTRY, ModelSpec, get_model_spec
from rustify_ai.llm.tracking import UsageRecord, UsageTrackingCallback


class ProviderCredential(BaseModel):
    provider: str
    api_key: str
    base_url: str | None = None
    default_model: str | None = None


class NoConfiguredProviderError(RuntimeError):
    """Raised when no LLM provider credentials are configured for execution."""


TASK_PREFERENCES: dict[str, list[str]] = {
    "analysis": ["analysis", "large_context"],
    "architecture": ["architecture", "planning", "large_context"],
    "dependency_mapping": ["dependency_mapping", "analysis"],
    "planning": ["planning", "architecture"],
    "codegen": ["codegen", "repair"],
    "repair": ["repair", "codegen"],
    "testing": ["testing", "codegen"],
    "security": ["security", "architecture"],
    "validation": ["analysis", "testing"],
}


class ModelRouter:
    """Routes tasks across configured LangChain providers with retries, timeouts, and fallbacks."""

    def __init__(
        self,
        credentials: list[ProviderCredential] | None = None,
        override_chat_model: BaseChatModel | None = None,
    ) -> None:
        self.credentials: dict[str, ProviderCredential] = {}
        for c in credentials or []:
            self.credentials[c.provider] = c

        # Merge fallback environment keys if not supplied by tenant vault
        env_fallbacks = {
            "openai": settings.openai_api_key,
            "anthropic": settings.anthropic_api_key,
            "google_gemini": settings.google_api_key,
            "deepseek": settings.deepseek_api_key,
            "mistral": settings.mistral_api_key,
            "groq": settings.groq_api_key or os.environ.get("grok_api_key", ""),
        }
        for prov, key in env_fallbacks.items():
            if prov not in self.credentials and key:
                self.credentials[prov] = ProviderCredential(provider=prov, api_key=key)

        self.override_chat_model = override_chat_model

    def select_candidates(
        self,
        task: str,
        routing_mode: str = "auto",
        manual_model: str | None = None,
        estimated_tokens: int = 8000,
    ) -> list[tuple[ModelSpec, ProviderCredential]]:
        if routing_mode == "manual" and manual_model:
            spec = get_model_spec(manual_model)
            if spec and spec.provider in self.credentials:
                return [(spec, self.credentials[spec.provider])]
            if "openai_compatible" in self.credentials:
                custom_spec = ModelSpec(
                    id=manual_model,
                    provider="openai_compatible",
                    display_name=manual_model,
                    context_window=128_000,
                    input_cost_per_1m=0.0,
                    output_cost_per_1m=0.0,
                    latency_tier="fast",
                    strengths=[task],
                )
                return [(custom_spec, self.credentials["openai_compatible"])]

        desired_tags = TASK_PREFERENCES.get(task, ["codegen"])
        candidates: list[tuple[int, ModelSpec, ProviderCredential]] = []

        for spec in MODEL_REGISTRY:
            if spec.provider not in self.credentials:
                continue
            if spec.context_window < estimated_tokens:
                continue
            score = sum(10 for tag in desired_tags if tag in spec.strengths)
            if task in {"codegen", "repair", "security"} and spec.latency_tier != "ultra_fast":
                score += 4
            if task in {"analysis", "dependency_mapping"} and spec.latency_tier == "ultra_fast":
                score += 5
            if spec.supports_structured_output:
                score += 2
            candidates.append((score, spec, self.credentials[spec.provider]))

        if "openai_compatible" in self.credentials:
            cred = self.credentials["openai_compatible"]
            model_id = cred.default_model or "custom-model"
            candidates.append(
                (
                    5,
                    ModelSpec(
                        id=model_id,
                        provider="openai_compatible",
                        display_name=f"Custom ({model_id})",
                        context_window=128_000,
                        input_cost_per_1m=0.0,
                        output_cost_per_1m=0.0,
                        latency_tier="fast",
                        strengths=[task],
                    ),
                    cred,
                )
            )

        candidates.sort(key=lambda item: item[0], reverse=True)
        return [(s, c) for _, s, c in candidates]

    def build_chat_model(self, spec: ModelSpec, cred: ProviderCredential) -> BaseChatModel:
        if self.override_chat_model is not None:
            return self.override_chat_model

        timeout = settings.llm_timeout_secs
        max_retries = settings.llm_max_retries
        model_id = cred.default_model or spec.id

        if spec.provider == "openai":
            from langchain_openai import ChatOpenAI

            return ChatOpenAI(
                model=model_id,
                api_key=cred.api_key,
                timeout=timeout,
                max_retries=max_retries,
                temperature=0.1,
            )
        if spec.provider == "anthropic":
            from langchain_anthropic import ChatAnthropic

            return ChatAnthropic(
                model_name=model_id,
                api_key=cred.api_key,
                timeout=timeout,
                max_retries=max_retries,
                temperature=0.1,
            )
        if spec.provider == "google_gemini":
            from langchain_google_genai import ChatGoogleGenerativeAI

            return ChatGoogleGenerativeAI(
                model=model_id,
                google_api_key=cred.api_key,
                timeout=timeout,
                max_retries=max_retries,
                temperature=0.1,
            )
        if spec.provider == "deepseek":
            from langchain_openai import ChatOpenAI

            return ChatOpenAI(
                model=model_id,
                api_key=cred.api_key,
                base_url=cred.base_url or "https://api.deepseek.com/v1",
                timeout=timeout,
                max_retries=max_retries,
                temperature=0.1,
            )
        if spec.provider == "mistral":
            from langchain_mistralai import ChatMistralAI

            return ChatMistralAI(
                model=model_id,
                api_key=cred.api_key,
                timeout=timeout,
                max_retries=max_retries,
                temperature=0.1,
            )
        if spec.provider == "groq":
            from langchain_groq import ChatGroq

            return ChatGroq(
                model=model_id,
                api_key=cred.api_key,
                timeout=timeout,
                max_retries=max_retries,
                max_tokens=3072,
                temperature=0.1,
            )
        if spec.provider == "ollama":
            from langchain_ollama import ChatOllama

            return ChatOllama(
                model=model_id,
                base_url=cred.base_url or settings.ollama_base_url,
                temperature=0.1,
            )
        if spec.provider == "openai_compatible":
            from langchain_openai import ChatOpenAI

            return ChatOpenAI(
                model=model_id,
                api_key=cred.api_key or "not-required",
                base_url=cred.base_url,
                timeout=timeout,
                max_retries=max_retries,
                temperature=0.1,
            )
        raise ValueError(f"Unsupported provider: {spec.provider}")

    async def invoke_structured(
        self,
        *,
        agent_name: str,
        task: str,
        schema: type[BaseModel],
        messages: list[Any],
        routing_mode: str = "auto",
        manual_model: str | None = None,
        estimated_tokens: int = 8000,
    ) -> tuple[BaseModel, list[UsageRecord], str]:
        """Invokes the highest-ranked provider with structured output and automatic fallback."""
        if self.override_chat_model is not None:
            tracker = UsageTrackingCallback(agent_name, "custom_override", "test-model")
            structured = self.override_chat_model.with_structured_output(schema)
            res = await structured.ainvoke(messages, config={"callbacks": [tracker]})
            return res, tracker.records, "test-model"

        candidates = self.select_candidates(
            task=task,
            routing_mode=routing_mode,
            manual_model=manual_model,
            estimated_tokens=estimated_tokens,
        )
        if not candidates:
            raise NoConfiguredProviderError(
                "No enabled LLM provider credentials found. Configure at least one provider API key (OpenAI, Anthropic, Gemini, DeepSeek, Mistral, Groq, Ollama, or OpenAI-compatible) before running migration."
            )

        last_err: Exception | None = None
        for spec, cred in candidates:
            tracker = UsageTrackingCallback(agent_name, spec.provider, spec.id)
            llm = self.build_chat_model(spec, cred)
            schema_hint = HumanMessage(
                content=(
                    "Return ONLY a valid JSON object matching this schema:\n"
                    f"{json.dumps(schema.model_json_schema(), separators=(',', ':'))}"
                )
            )
            for attempt in range(3):
                try:
                    try:
                        if spec.provider == "groq":
                            structured = llm.with_structured_output(schema, method="json_mode")
                            res = await asyncio.wait_for(
                                structured.ainvoke([*messages, schema_hint], config={"callbacks": [tracker]}),
                                timeout=settings.llm_timeout_secs,
                            )
                        else:
                            structured = llm.with_structured_output(schema)
                            res = await asyncio.wait_for(
                                structured.ainvoke(messages, config={"callbacks": [tracker]}),
                                timeout=settings.llm_timeout_secs,
                            )
                        return res, tracker.records, f"{spec.provider}:{spec.id}"
                    except Exception as inner_exc:
                        if _is_rate_limit_error(inner_exc):
                            raise
                        fallback_llm = (
                            llm.bind(response_format={"type": "json_object"})
                            if spec.provider in {"groq", "openai", "deepseek", "openai_compatible"}
                            else llm
                        )
                        raw_msg = await asyncio.wait_for(
                            fallback_llm.ainvoke([*messages, schema_hint], config={"callbacks": [tracker]}),
                            timeout=settings.llm_timeout_secs,
                        )
                        raw_text = raw_msg.content if isinstance(raw_msg.content, str) else str(raw_msg.content)
                        parsed = _extract_and_validate_json(raw_text, schema)
                        return parsed, tracker.records, f"{spec.provider}:{spec.id}"
                except Exception as exc:
                    last_err = exc
                    if _is_rate_limit_error(exc) and attempt < 2:
                        await asyncio.sleep(15 * (attempt + 1))
                        continue
                    break

        raise RuntimeError(f"All configured LLM providers failed for task '{task}': {last_err}")


def _is_rate_limit_error(exc: Exception) -> bool:
    msg = str(exc).lower()
    return "rate_limit" in msg or "429" in msg or "tokens per minute" in msg


def _extract_and_validate_json(raw_text: str, schema: type[BaseModel]) -> BaseModel:
    cleaned = raw_text.strip()
    fence_match = re.search(r"```(?:json)?\s*(\{.*\})\s*```", cleaned, re.DOTALL)
    if fence_match:
        cleaned = fence_match.group(1)
    else:
        start = cleaned.find("{")
        end = cleaned.rfind("}")
        if start != -1 and end != -1 and end > start:
            cleaned = cleaned[start : end + 1]
    return schema.model_validate_json(cleaned)
