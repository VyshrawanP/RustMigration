from __future__ import annotations

from typing import Literal
from pydantic import BaseModel, Field


SupportedLanguage = Literal["python", "javascript", "typescript"]
SupportedRustTarget = Literal["axum", "tokio", "serde", "sqlx", "diesel", "reqwest"]


class IRParameter(BaseModel):
    name: str
    type_hint: str | None = None


class IRFunction(BaseModel):
    trace_id: str
    name: str
    is_async: bool = False
    parameters: list[IRParameter] = Field(default_factory=list)
    return_type: str | None = None
    decorators: list[str] = Field(default_factory=list)
    calls: list[str] = Field(default_factory=list)
    line_start: int
    line_end: int
    docstring: str | None = None


class IRField(BaseModel):
    name: str
    type_hint: str | None = None
    nullable: bool = False


class IRDataModel(BaseModel):
    trace_id: str
    name: str
    kind: Literal["class", "interface", "dataclass", "pydantic", "orm_model", "type_alias"]
    bases: list[str] = Field(default_factory=list)
    fields: list[IRField] = Field(default_factory=list)
    methods: list[IRFunction] = Field(default_factory=list)
    line_start: int
    line_end: int


class IRApiEndpoint(BaseModel):
    trace_id: str
    method: str
    path: str
    handler_name: str
    source_file: str
    line_number: int
    framework: str


class IRDbTable(BaseModel):
    trace_id: str
    table_name: str
    model_name: str
    columns: list[IRField] = Field(default_factory=list)
    source_file: str


class IRDependencyEdge(BaseModel):
    source_module: str
    target_module: str
    kind: Literal["internal_import", "external_package", "api_call", "db_access"]


class IRModule(BaseModel):
    trace_id: str
    path: str
    language: SupportedLanguage
    sha256: str
    size_bytes: int
    imports: list[str] = Field(default_factory=list)
    external_dependencies: list[str] = Field(default_factory=list)
    functions: list[IRFunction] = Field(default_factory=list)
    models: list[IRDataModel] = Field(default_factory=list)
    endpoints: list[IRApiEndpoint] = Field(default_factory=list)
    db_tables: list[IRDbTable] = Field(default_factory=list)
    detected_frameworks: list[str] = Field(default_factory=list)


class IRDocument(BaseModel):
    """Versioned Intermediate Representation (v1.0) preserving semantics & traceability."""

    ir_version: str = "1.0"
    workspace_path: str
    supported_languages_found: dict[str, int] = Field(default_factory=dict)
    unsupported_languages_found: dict[str, int] = Field(default_factory=dict)
    modules: list[IRModule] = Field(default_factory=list)
    dependency_edges: list[IRDependencyEdge] = Field(default_factory=list)
    external_packages: list[str] = Field(default_factory=list)
    frameworks_detected: list[str] = Field(default_factory=list)
    api_contracts: list[IRApiEndpoint] = Field(default_factory=list)
    database_schemas: list[IRDbTable] = Field(default_factory=list)
