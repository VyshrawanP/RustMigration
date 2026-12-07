from __future__ import annotations

import hashlib
from abc import ABC, abstractmethod
from pathlib import Path

from rustify_ai.ir.schema import IRModule, SupportedLanguage


def make_trace_id(rel_path: str, symbol: str, line: int = 0) -> str:
    raw = f"{rel_path}:{symbol}:{line}".encode("utf-8")
    return f"tr_{hashlib.sha1(raw).hexdigest()[:12]}"


class LanguageAdapter(ABC):
    """Independent language adapter contract for static Tree-sitter analysis."""

    language: SupportedLanguage
    extensions: tuple[str, ...]

    @abstractmethod
    def parse_file(self, file_path: Path, rel_path: str, source_bytes: bytes) -> IRModule:
        """Statically parse a source file into an IRModule without executing any code."""
        raise NotImplementedError
