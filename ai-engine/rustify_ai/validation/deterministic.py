from __future__ import annotations

import json
import re
import shutil
import subprocess
from pathlib import Path
import httpx
from pydantic import BaseModel, Field

from rustify_ai.config import settings
from rustify_ai.ir.schema import IRDocument


class ValidationResult(BaseModel):
    tools_available: bool = True
    cargo_check_passed: bool = False
    cargo_clippy_passed: bool = False
    cargo_fmt_passed: bool = False
    cargo_test_passed: bool = False
    behavioral_equivalence_passed: bool = False
    overall_passed: bool = False
    compiler_diagnostics: list[dict] = Field(default_factory=list)
    test_results: dict = Field(default_factory=dict)
    behavioral_diff: dict = Field(default_factory=dict)
    security_findings: list[dict] = Field(default_factory=list)
    raw_output: str = ""


def _run_cargo_cmd(target_dir: Path, args: list[str]) -> tuple[bool, str, str]:
    try:
        proc = subprocess.run(
            ["cargo", *args],
            cwd=str(target_dir),
            capture_output=True,
            text=True,
            timeout=settings.cargo_timeout_secs,
            env={"CARGO_TERM_COLOR": "never", "PATH": __import__("os").environ.get("PATH", "")},
        )
        return proc.returncode == 0, proc.stdout, proc.stderr
    except subprocess.TimeoutExpired:
        return False, "", f"cargo {' '.join(args)} timed out after {settings.cargo_timeout_secs}s"
    except Exception as exc:
        return False, "", f"Failed executing cargo {' '.join(args)}: {exc}"


def _parse_cargo_json_diagnostics(stdout: str) -> list[dict]:
    diags: list[dict] = []
    for line in stdout.splitlines():
        try:
            obj = json.loads(line)
        except json.JSONDecodeError:
            continue
        if obj.get("reason") == "compiler-message" and isinstance(obj.get("message"), dict):
            msg = obj["message"]
            diags.append(
                {
                    "level": msg.get("level"),
                    "message": msg.get("message"),
                    "rendered": msg.get("rendered"),
                    "spans": msg.get("spans", []),
                }
            )
    return diags[:50]


def scan_rust_security(target_dir: Path) -> list[dict]:
    """Static security checks across generated Rust source files."""
    findings: list[dict] = []
    if not target_dir.exists():
        return findings

    secret_re = re.compile(r"""(?:api_key|secret|password|token)\s*[:=]\s*["'][A-Za-z0-9_\-]{12,}["']""", re.IGNORECASE)
    sql_fmt_re = re.compile(r"""format!\(\s*["']\s*(?:SELECT|INSERT|UPDATE|DELETE)\b""", re.IGNORECASE)

    for rs_file in sorted(target_dir.rglob("*.rs")):
        rel = rs_file.relative_to(target_dir).as_posix()
        text = rs_file.read_text(encoding="utf-8", errors="replace")
        for idx, line in enumerate(text.splitlines(), start=1):
            if "unsafe " in line or "unsafe{" in line:
                findings.append(
                    {
                        "severity": "high",
                        "rule": "RUST-UNSAFE-BLOCK",
                        "file": rel,
                        "line": idx,
                        "message": "Generated code contains an unsafe block; requires manual security review.",
                    }
                )
            if ".unwrap()" in line and "tests" not in rel and "#[cfg(test)]" not in text[: text.find(line)]:
                findings.append(
                    {
                        "severity": "medium",
                        "rule": "RUST-PANIC-UNWRAP",
                        "file": rel,
                        "line": idx,
                        "message": "Avoid .unwrap() in production request/business logic; propagate errors via Result.",
                    }
                )
            if sql_fmt_re.search(line):
                findings.append(
                    {
                        "severity": "critical",
                        "rule": "RUST-SQL-INJECTION",
                        "file": rel,
                        "line": idx,
                        "message": "Dynamic SQL string interpolation detected; use parameterized SQLx/Diesel bindings.",
                    }
                )
            if secret_re.search(line):
                findings.append(
                    {
                        "severity": "critical",
                        "rule": "RUST-HARDCODED-SECRET",
                        "file": rel,
                        "line": idx,
                        "message": "Potential hardcoded credential literal detected.",
                    }
                )
    return findings


def check_api_contract_parity(ir_doc: IRDocument, target_dir: Path) -> dict:
    """Checks API contract parity between source IR endpoints and generated Axum routes."""
    if not target_dir.exists():
        return {"matched": 0, "total": len(ir_doc.api_contracts), "missing": [e.path for e in ir_doc.api_contracts]}

    rust_text = "\n".join(
        p.read_text(encoding="utf-8", errors="replace")
        for p in sorted(target_dir.rglob("*.rs"))
    )
    matched: list[str] = []
    missing: list[str] = []
    for ep in ir_doc.api_contracts:
        # Check normalized path presence (converting FastAPI {id} or Express :id)
        norm_fastapi = ep.path
        norm_axum_colon = re.sub(r"\{([^}]+)\}", r":\1", ep.path)
        if norm_fastapi in rust_text or norm_axum_colon in rust_text:
            matched.append(f"{ep.method} {ep.path}")
        else:
            missing.append(f"{ep.method} {ep.path}")

    return {
        "total_contracts": len(ir_doc.api_contracts),
        "matched_contracts": len(matched),
        "matched": matched,
        "missing": missing,
        "parity_passed": len(missing) == 0,
    }


def run_deterministic_cargo_checks(target_dir: Path, ir_doc: IRDocument | None = None) -> ValidationResult:
    """Executes real deterministic Cargo checks. Never fabricates success if cargo is absent."""
    sec_findings = scan_rust_security(target_dir)
    contract_diff = check_api_contract_parity(ir_doc, target_dir) if ir_doc else {"parity_passed": True}

    if shutil.which("cargo") is None:
        if settings.cargo_runner_url:
            try:
                url = f"{settings.cargo_runner_url.rstrip('/')}/api/v1/internal/cargo-validate"
                resp = httpx.post(
                    url,
                    json={"target_dir": str(target_dir)},
                    headers={"X-Internal-Secret": settings.internal_ai_secret},
                    timeout=settings.cargo_timeout_secs + 15,
                )
                if resp.status_code == 200:
                    remote = resp.json()
                    check_ok = bool(remote.get("cargo_check_passed", False))
                    clippy_ok = bool(remote.get("cargo_clippy_passed", False))
                    fmt_ok = bool(remote.get("cargo_fmt_passed", False))
                    test_ok = bool(remote.get("cargo_test_passed", False))
                    contract_ok = bool(contract_diff.get("parity_passed", False))
                    behavioral_ok = test_ok and contract_ok
                    critical_sec = any(f.get("severity") == "critical" for f in sec_findings)
                    overall = (
                        bool(remote.get("tools_available", False))
                        and check_ok
                        and clippy_ok
                        and fmt_ok
                        and test_ok
                        and behavioral_ok
                        and not critical_sec
                    )
                    return ValidationResult(
                        tools_available=bool(remote.get("tools_available", False)),
                        cargo_check_passed=check_ok,
                        cargo_clippy_passed=clippy_ok,
                        cargo_fmt_passed=fmt_ok,
                        cargo_test_passed=test_ok,
                        behavioral_equivalence_passed=behavioral_ok,
                        overall_passed=overall,
                        compiler_diagnostics=remote.get("compiler_diagnostics", []),
                        test_results={"cargo_test_passed": test_ok},
                        behavioral_diff=contract_diff,
                        security_findings=sec_findings,
                        raw_output=str(remote.get("raw_output", ""))[:32000],
                    )
            except Exception as exc:
                return ValidationResult(
                    tools_available=False,
                    behavioral_diff=contract_diff,
                    security_findings=sec_findings,
                    raw_output=f"Remote cargo runner error: {exc}",
                )

        return ValidationResult(
            tools_available=False,
            cargo_check_passed=False,
            cargo_clippy_passed=False,
            cargo_fmt_passed=False,
            cargo_test_passed=False,
            behavioral_equivalence_passed=False,
            overall_passed=False,
            compiler_diagnostics=[
                {
                    "level": "error",
                    "message": "cargo toolchain is unavailable in this runtime environment; compilation & tests remain unverified.",
                }
            ],
            behavioral_diff=contract_diff,
            security_findings=sec_findings,
            raw_output="cargo binary not found on PATH",
        )

    check_ok, check_out, check_err = _run_cargo_cmd(target_dir, ["check", "--message-format=json"])
    diagnostics = _parse_cargo_json_diagnostics(check_out)

    clippy_ok, clippy_out, clippy_err = _run_cargo_cmd(
        target_dir, ["clippy", "--all-targets", "--", "-D", "warnings"]
    )
    fmt_ok, fmt_out, fmt_err = _run_cargo_cmd(target_dir, ["fmt", "--check"])

    if check_ok:
        test_ok, test_out, test_err = _run_cargo_cmd(target_dir, ["test"])
    else:
        test_ok, test_out, test_err = False, "", "Skipped cargo test because cargo check failed"

    contract_ok = bool(contract_diff.get("parity_passed", False))
    behavioral_ok = test_ok and contract_ok
    critical_sec = any(f.get("severity") == "critical" for f in sec_findings)
    overall = check_ok and clippy_ok and fmt_ok and test_ok and behavioral_ok and not critical_sec

    raw_output = (
        f"=== cargo check ===\n{check_err}\n"
        f"=== cargo clippy ===\n{clippy_out}\n{clippy_err}\n"
        f"=== cargo fmt --check ===\n{fmt_out}\n{fmt_err}\n"
        f"=== cargo test ===\n{test_out}\n{test_err}"
    )

    return ValidationResult(
        tools_available=True,
        cargo_check_passed=check_ok,
        cargo_clippy_passed=clippy_ok,
        cargo_fmt_passed=fmt_ok,
        cargo_test_passed=test_ok,
        behavioral_equivalence_passed=behavioral_ok,
        overall_passed=overall,
        compiler_diagnostics=diagnostics,
        test_results={"cargo_test_passed": test_ok, "stdout": test_out[:8000]},
        behavioral_diff=contract_diff,
        security_findings=sec_findings,
        raw_output=raw_output[:32000],
    )
