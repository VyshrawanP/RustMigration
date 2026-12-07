from pathlib import Path

from rustify_ai.analysis.analyzer import RepositoryAnalyzer


def test_python_and_ts_ir_extraction_and_unsupported_detection(tmp_path: Path) -> None:
    (tmp_path / "app.py").write_text(
        '''
from fastapi import FastAPI
from pydantic import BaseModel
from sqlalchemy import Column, String

app = FastAPI()

class UserModel(BaseModel):
    id: int
    email: str

class UserRecord(Base):
    __tablename__ = "users"
    id: int
    email: str

@app.get("/users")
async def list_users(limit: int = 10) -> list[UserModel]:
    return []
''',
        encoding="utf-8",
    )

    (tmp_path / "server.ts").write_text(
        '''
import express from "express";

export interface OrderDTO {
  orderId: string;
  total?: number;
}

const app = express();
app.post("/orders", async (req, res) => {
  res.json({ ok: true });
});
''',
        encoding="utf-8",
    )

    (tmp_path / "Main.java").write_text("public class Main {}", encoding="utf-8")

    ir = RepositoryAnalyzer().analyze(str(tmp_path))
    assert ir.ir_version == "1.0"
    assert ir.supported_languages_found == {"python": 1, "typescript": 1}
    assert ir.unsupported_languages_found == {"java": 1}
    assert "fastapi" in ir.frameworks_detected
    assert "express" in ir.frameworks_detected

    # Check API contracts extracted from both Python and TypeScript
    routes = {(e.method, e.path) for e in ir.api_contracts}
    assert ("GET", "/users") in routes
    assert ("POST", "/orders") in routes

    # Check DB table extracted
    assert len(ir.database_schemas) == 1
    assert ir.database_schemas[0].table_name == "users"

    # Check trace_ids are deterministic and non-empty
    py_mod = next(m for m in ir.modules if m.path == "app.py")
    assert py_mod.trace_id.startswith("tr_")
    assert py_mod.functions[0].name == "list_users"
    assert py_mod.functions[0].is_async is True
