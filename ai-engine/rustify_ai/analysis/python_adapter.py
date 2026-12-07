from __future__ import annotations

import hashlib
import re
from pathlib import Path

import tree_sitter_python as tspython
from tree_sitter import Language, Node, Parser

from rustify_ai.analysis.base import LanguageAdapter, make_trace_id
from rustify_ai.ir.schema import (
    IRApiEndpoint,
    IRDataModel,
    IRDbTable,
    IRField,
    IRFunction,
    IRModule,
    IRParameter,
)

PY_LANGUAGE = Language(tspython.language())

ROUTE_DECORATOR_RE = re.compile(
    r"@?(?:\w+\.)?(get|post|put|patch|delete|route)\(\s*['\"]([^'\"]+)['\"]",
    re.IGNORECASE,
)


class PythonAdapter(LanguageAdapter):
    """Static Tree-sitter analyzer for Python (FastAPI, Flask, SQLAlchemy, Pydantic, HTTPX/Requests)."""

    language = "python"
    extensions = (".py",)

    def __init__(self) -> None:
        self.parser = Parser(PY_LANGUAGE)

    def parse_file(self, file_path: Path, rel_path: str, source_bytes: bytes) -> IRModule:
        tree = self.parser.parse(source_bytes)
        root = tree.root_node
        text = source_bytes.decode("utf-8", errors="replace")

        imports: list[str] = []
        external_deps: set[str] = set()
        frameworks: set[str] = set()
        functions: list[IRFunction] = []
        models: list[IRDataModel] = []
        endpoints: list[IRApiEndpoint] = []
        db_tables: list[IRDbTable] = []

        for child in root.children:
            if child.type == "import_statement":
                mod = self._node_text(child, source_bytes).replace("import ", "").strip()
                for part in mod.split(","):
                    pkg = part.strip().split(" as ")[0].split(".")[0]
                    if pkg:
                        imports.append(pkg)
                        self._classify_pkg(pkg, external_deps, frameworks)
            elif child.type == "import_from_statement":
                mod_node = child.child_by_field_name("module_name")
                if mod_node is not None:
                    mod_name = self._node_text(mod_node, source_bytes)
                    imports.append(mod_name)
                    top_pkg = mod_name.split(".")[0]
                    self._classify_pkg(top_pkg, external_deps, frameworks)
            elif child.type == "decorated_definition":
                decs = [
                    self._node_text(c, source_bytes)
                    for c in child.children
                    if c.type == "decorator"
                ]
                defn = child.child_by_field_name("definition")
                if defn is not None and defn.type == "function_definition":
                    fn = self._extract_function(defn, rel_path, source_bytes, decs)
                    functions.append(fn)
                    self._extract_route_from_decorators(decs, fn, rel_path, frameworks, endpoints)
                elif defn is not None and defn.type == "class_definition":
                    cls, tbl = self._extract_class(defn, rel_path, source_bytes, decs, frameworks)
                    models.append(cls)
                    if tbl is not None:
                        db_tables.append(tbl)
            elif child.type == "function_definition":
                functions.append(self._extract_function(child, rel_path, source_bytes, []))
            elif child.type == "class_definition":
                cls, tbl = self._extract_class(child, rel_path, source_bytes, [], frameworks)
                models.append(cls)
                if tbl is not None:
                    db_tables.append(tbl)

        # Fallback scan for frameworks if referenced directly
        for kw, fw in (("FastAPI(", "fastapi"), ("Flask(", "flask"), ("SQLAlchemy", "sqlalchemy")):
            if kw in text:
                frameworks.add(fw)

        return IRModule(
            trace_id=make_trace_id(rel_path, "module", 1),
            path=rel_path,
            language="python",
            sha256=hashlib.sha256(source_bytes).hexdigest(),
            size_bytes=len(source_bytes),
            imports=sorted(set(imports)),
            external_dependencies=sorted(external_deps),
            functions=functions,
            models=models,
            endpoints=endpoints,
            db_tables=db_tables,
            detected_frameworks=sorted(frameworks),
        )

    def _classify_pkg(self, pkg: str, external_deps: set[str], frameworks: set[str]) -> None:
        stdlib = {
            "os", "sys", "json", "re", "typing", "pathlib", "datetime", "uuid",
            "asyncio", "logging", "dataclasses", "enum", "math", "hashlib", "collections",
            "functools", "itertools", "contextlib", "time", "io", "unittest", "subprocess",
        }
        if pkg and pkg not in stdlib:
            external_deps.add(pkg)
        if pkg in {"fastapi", "flask", "django", "starlette", "sqlalchemy", "sqlmodel", "pydantic", "httpx", "requests", "aiohttp"}:
            frameworks.add(pkg)

    def _extract_function(
        self, node: Node, rel_path: str, source_bytes: bytes, decorators: list[str]
    ) -> IRFunction:
        name_node = node.child_by_field_name("name")
        name = self._node_text(name_node, source_bytes) if name_node else "anonymous"
        params_node = node.child_by_field_name("parameters")
        params: list[IRParameter] = []
        if params_node is not None:
            for p in params_node.children:
                if p.type == "identifier":
                    pname = self._node_text(p, source_bytes)
                    if pname not in {"self", "cls"}:
                        params.append(IRParameter(name=pname))
                elif p.type in {"typed_parameter", "typed_default_parameter"}:
                    ident = next((c for c in p.children if c.type == "identifier"), None)
                    type_n = p.child_by_field_name("type")
                    pname = self._node_text(ident, source_bytes) if ident else self._node_text(p, source_bytes)
                    if pname not in {"self", "cls"}:
                        params.append(
                            IRParameter(
                                name=pname,
                                type_hint=self._node_text(type_n, source_bytes) if type_n else None,
                            )
                        )
                elif p.type == "default_parameter":
                    ident = p.child_by_field_name("name")
                    pname = self._node_text(ident, source_bytes) if ident else "arg"
                    if pname not in {"self", "cls"}:
                        params.append(IRParameter(name=pname))

        ret_node = node.child_by_field_name("return_type")
        ret_type = self._node_text(ret_node, source_bytes) if ret_node else None
        is_async = self._node_text(node, source_bytes).lstrip().startswith("async ")

        calls = self._collect_calls(node, source_bytes)
        return IRFunction(
            trace_id=make_trace_id(rel_path, name, node.start_point[0] + 1),
            name=name,
            is_async=is_async,
            parameters=params,
            return_type=ret_type,
            decorators=decorators,
            calls=calls[:25],
            line_start=node.start_point[0] + 1,
            line_end=node.end_point[0] + 1,
        )

    def _extract_class(
        self,
        node: Node,
        rel_path: str,
        source_bytes: bytes,
        decorators: list[str],
        frameworks: set[str],
    ) -> tuple[IRDataModel, IRDbTable | None]:
        name_node = node.child_by_field_name("name")
        name = self._node_text(name_node, source_bytes) if name_node else "UnnamedClass"
        super_node = node.child_by_field_name("superclasses")
        bases: list[str] = []
        if super_node is not None:
            for c in super_node.children:
                if c.type in {"identifier", "attribute"}:
                    bases.append(self._node_text(c, source_bytes))

        kind: str = "class"
        if any("BaseModel" in b for b in bases):
            kind = "pydantic"
        elif any("Base" in b or "Model" in b or "SQLModel" in b for b in bases):
            kind = "orm_model"
        elif any("dataclass" in d for d in decorators):
            kind = "dataclass"

        fields: list[IRField] = []
        methods: list[IRFunction] = []
        table_name: str | None = None

        body = node.child_by_field_name("body")
        if body is not None:
            for stmt in body.children:
                if stmt.type == "expression_statement":
                    stmt_text = self._node_text(stmt, source_bytes)
                    if stmt_text.startswith("__tablename__"):
                        m = re.search(r"['\"]([^'\"]+)['\"]", stmt_text)
                        if m:
                            table_name = m.group(1)
                    elif ":" in stmt_text and not stmt_text.startswith("#"):
                        left, _, right = stmt_text.partition(":")
                        fname = left.strip()
                        ftype = right.split("=")[0].strip()
                        if fname.isidentifier():
                            fields.append(
                                IRField(
                                    name=fname,
                                    type_hint=ftype,
                                    nullable=("Optional" in ftype or "None" in ftype),
                                )
                            )
                    elif "= Column(" in stmt_text or "= mapped_column(" in stmt_text:
                        fname = stmt_text.split("=")[0].strip()
                        if fname.isidentifier():
                            fields.append(IRField(name=fname, type_hint="Column"))
                elif stmt.type == "function_definition":
                    methods.append(self._extract_function(stmt, rel_path, source_bytes, []))

        model = IRDataModel(
            trace_id=make_trace_id(rel_path, name, node.start_point[0] + 1),
            name=name,
            kind=kind,  # type: ignore[arg-type]
            bases=bases,
            fields=fields,
            methods=methods,
            line_start=node.start_point[0] + 1,
            line_end=node.end_point[0] + 1,
        )

        db_table = None
        if kind == "orm_model" or table_name is not None:
            frameworks.add("sqlalchemy")
            db_table = IRDbTable(
                trace_id=make_trace_id(rel_path, f"table:{table_name or name}", node.start_point[0] + 1),
                table_name=table_name or name.lower() + "s",
                model_name=name,
                columns=fields,
                source_file=rel_path,
            )

        return model, db_table

    def _extract_route_from_decorators(
        self,
        decorators: list[str],
        fn: IRFunction,
        rel_path: str,
        frameworks: set[str],
        endpoints: list[IRApiEndpoint],
    ) -> None:
        for dec in decorators:
            match = ROUTE_DECORATOR_RE.search(dec)
            if match:
                method = match.group(1).upper()
                if method == "ROUTE":
                    method = "GET"
                path = match.group(2)
                fw = "flask" if ".route(" in dec else "fastapi"
                frameworks.add(fw)
                endpoints.append(
                    IRApiEndpoint(
                        trace_id=make_trace_id(rel_path, f"{method}:{path}", fn.line_start),
                        method=method,
                        path=path,
                        handler_name=fn.name,
                        source_file=rel_path,
                        line_number=fn.line_start,
                        framework=fw,
                    )
                )

    def _collect_calls(self, node: Node, source_bytes: bytes) -> list[str]:
        calls: list[str] = []
        stack = [node]
        while stack:
            curr = stack.pop()
            if curr.type == "call":
                fn = curr.child_by_field_name("function")
                if fn is not None:
                    calls.append(self._node_text(fn, source_bytes))
            stack.extend(curr.children)
        return sorted(set(calls))

    @staticmethod
    def _node_text(node: Node | None, source_bytes: bytes) -> str:
        if node is None:
            return ""
        return source_bytes[node.start_byte : node.end_byte].decode("utf-8", errors="replace")
