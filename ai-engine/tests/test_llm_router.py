import pytest

from rustify_ai.llm.router import ModelRouter, NoConfiguredProviderError, ProviderCredential


def test_auto_routing_selects_task_appropriate_model() -> None:
    router = ModelRouter(
        credentials=[
            ProviderCredential(provider="openai", api_key="sk-test-openai"),
            ProviderCredential(provider="anthropic", api_key="sk-ant-test"),
            ProviderCredential(provider="google_gemini", api_key="gem-test"),
        ]
    )

    codegen_candidates = router.select_candidates(task="codegen", routing_mode="auto")
    assert len(codegen_candidates) >= 3
    assert any(spec.provider in {"openai", "anthropic", "google_gemini"} for spec, _ in codegen_candidates)

    # Large context (>300k tokens) filters out 128k/200k models and picks Gemini 1M context
    large_candidates = router.select_candidates(task="architecture", estimated_tokens=500_000)
    assert all(spec.context_window >= 500_000 for spec, _ in large_candidates)
    assert large_candidates[0][0].provider == "google_gemini"


def test_manual_routing_pins_specific_model() -> None:
    router = ModelRouter(
        credentials=[
            ProviderCredential(provider="openai", api_key="sk-test"),
            ProviderCredential(provider="groq", api_key="gsk-test"),
        ]
    )
    candidates = router.select_candidates(
        task="codegen",
        routing_mode="manual",
        manual_model="llama-3.3-70b-versatile",
    )
    assert len(candidates) == 1
    assert candidates[0][0].id == "llama-3.3-70b-versatile"
    assert candidates[0][0].provider == "groq"


@pytest.mark.asyncio
async def test_no_configured_provider_raises_explicit_error(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("grok_api_key", raising=False)
    router = ModelRouter(credentials=[])
    # Clear any env-derived keys for deterministic test
    router.credentials.clear()
    with pytest.raises(NoConfiguredProviderError):
        await router.invoke_structured(
            agent_name="TestAgent",
            task="codegen",
            schema=ProviderCredential,
            messages=[],
        )


def test_groq_gpt_oss_20b_routing_and_grok_env_alias(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("grok_api_key", "gsk-env-alias-test")
    router = ModelRouter(credentials=[])
    assert "groq" in router.credentials
    candidates = router.select_candidates(task="codegen", routing_mode="auto")
    groq_models = [spec.id for spec, _ in candidates if spec.provider == "groq"]
    assert "openai/gpt-oss-20b" in groq_models
    assert groq_models[0] == "openai/gpt-oss-20b"
