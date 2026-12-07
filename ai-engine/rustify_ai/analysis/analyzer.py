from __future__ import annotations

import os
from pathlib import Path

from rustify_ai.analysis.base import LanguageAdapter
from rustify_ai.analysis.js_ts_adapter import JsTsAdapter
from rustify_ai.analysis.python_adapter import PythonAdapter
from rustify_ai.ir.schema import (
    IRApiEndpoint,
    IRDbTable,
    IRDependencyEdge,
    IRDocument,
    IRModule,
)

SKIP_DIRS = {"node_modules", ".venv", "venv", "__pycache__", "target", ".git", "dist", "build"}

UNSUPPORTED_EXTENSIONS = {
    ".java": "java",
    ".go": "go",
    ".cs": "csharp",
    ".php": "php",
    ".rb": "ruby",
    ".cpp": "cpp",
    ".cc": "cpp",
    ".cxx": "cpp",
    ".kt": "kotlin",
    ".kts": "kotlin",
    ".swift": "swift",
}


class RepositoryAnalyzer:
    """Multi-language static repository analyzer emitting versioned IRDocument v1.0."""

    def __init__(self) -> None:
        adapters: list[LanguageAdapter] = [
            PythonAdapter(),
            JsTsAdapter("javascript"),
            JsTsAdapter("typescript"),
        ]
        self.ext_map: dict[str, LanguageAdapter] = {}
        for adapter in adapters:
            for ext in adapter.extensions:
                self.ext_map[ext] = adapter

    def analyze(self, workspace_path: str) -> IRDocument:
        root = Path(workspace_path)
        if not root.exists():
            raise FileNotFoundError(f"Workspace path does not exist: {workspace_path}")

        supported_counts: dict[str, int] = {}
        unsupported_counts: dict[str, int] = {}
        modules: list[IRModule] = []
        edges: list[IRDependencyEdge] = []
        external_pkgs: set[str] = set()
        frameworks: set[str] = set()
        api_contracts: list[IRApiEndpoint] = []
        db_schemas: list[IRDbTable] = []

        for dirpath, dirnames, filenames in os.walk(root):
            dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIRS)
            for fname in sorted(filenames):
                full_path = Path(dirpath) / fname
                rel_path = full_path.relative_to(root).as_posix()
                ext = full_path.suffix.lower()

                if ext in self.ext_map:
                    adapter = self.ext_map[ext]
                    source_bytes = full_path.read_bytes()
                    mod = adapter.parse_file(full_path, rel_path, source_bytes)
                    modules.append(mod)
                    supported_counts[adapter.language] = supported_counts.get(adapter.language, 0) + 1
                    external_pkgs.update(mod.external_dependencies)
                    frameworks.update(mod.detected_frameworks)
                    api_contracts.extend(mod.endpoints)
                    db_schemas.extend(mod.db_tables)

                    for imp in mod.imports:
                        kind = "internal_import" if imp.startswith(".") else "external_package"
                        edges.append(
                            IRDependencyEdge(
                                source_module=rel_path,
                                target_module=imp,
                                kind=kind,
                            )
                        )
                elif ext in UNSUPPORTED_EXTENSIONS:
                    lang = UNSUPPORTED_EXTENSIONS[ext]
                    unsupported_counts[lang] = unsupported_counts.get(lang, 0) + 1

        return IRDocument(
            ir_version="1.0",
            workspace_path=str(root),
            supported_languages_found=supported_counts,
            unsupported_languages_found=unsupported_counts,
            modules=modules,
            dependency_edges=edges,
            external_packages=sorted(external_pkgs),
            frameworks_detected=sorted(frameworks),
            api_contracts=api_contracts,
            database_schemas=db_schemas,
        )
