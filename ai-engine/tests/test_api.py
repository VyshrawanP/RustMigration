from pathlib import Path
from fastapi.testclient import TestClient

from rustify_ai.config import settings
from rustify_ai.main import app


client = TestClient(app)


def test_health_reports_honest_support_matrix() -> None:
    resp = client.get("/health")
    assert resp.status_code == 200
    data = resp.json()
    assert data["status"] == "ok"
    assert data["supported_languages"] == ["python", "javascript", "typescript"]
    assert "java" in data["unsupported_languages_planned"]


def test_internal_endpoints_require_secret() -> None:
    resp = client.get("/v1/models")
    assert resp.status_code == 401

    resp_ok = client.get("/v1/models", headers={"X-Internal-Secret": settings.internal_ai_secret})
    assert resp_ok.status_code == 200
    assert len(resp_ok.json()["models"]) >= 8


def test_analyze_endpoint(tmp_path: Path) -> None:
    (tmp_path / "hello.py").write_text("def greet(name: str) -> str:\n    return name\n", encoding="utf-8")
    resp = client.post(
        "/v1/analyze",
        headers={"X-Internal-Secret": settings.internal_ai_secret},
        json={"workspace_path": str(tmp_path)},
    )
    assert resp.status_code == 200
    assert resp.json()["supported_languages_found"] == {"python": 1}
