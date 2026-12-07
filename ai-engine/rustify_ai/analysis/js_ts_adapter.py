from __future__ import annotations

import hashlib
import re
from pathlib import Path

import tree_sitter_javascript as tsjs
import tree_sitter_typescript as tsts
from tree_sitter import Language, Node, Parser

from rustify_ai.analysis.base import LanguageAdapter, make_trace_id
from rustify_ai.ir.schema import (
    IRApiEndpoint,
    IRDataModel,
    IRField,
    IRFunction,
    IRModule,
    IRParameter,
    SupportedLanguage,
)

JS_LANGUAGE = Language(tsjs.language())
TS_LANGUAGE = Language(tsts.language_typescript())
TSX_LANGUAGE = Language(tsts.language_tsx())

EXPRESS_ROUTE_RE = re.compile(
    r"\b(?:app|router)\.(get|post|put|patch|delete)\(\s*['\"`]([^'\"`]+)['\"`]",
    re.IGNORECASE,
)


class JsTsAdapter(LanguageAdapter):
    """Static Tree-sitter analyzer for JavaScript and TypeScript (Express, Fastify, Next.js, NestJS, Prisma)."""

    def __init__(self, lang: SupportedLanguage = "typescript") -> None:
        self.language = lang
        if lang == "javascript":
            self.extensions = (".js", ".mjs", ".cjs", ".jsx")
            self.parser = Parser(JS_LANGUAGE)
        else:
            self.extensions = (".ts", ".tsx", ".mts", ".cts")
            self.parser = Parser(TS_LANGUAGE)
            self.tsx_parser = Parser(TSX_LANGUAGE)

    def parse_file(self, file_path: Path, rel_path: str, source_bytes: bytes) -> IRModule:
        parser = self.parser
        if self.language == "typescript" and rel_path.endswith(".tsx"):
            parser = self.tsx_parser

        tree = parser.parse(source_bytes)
        root = tree.root_node
        text = source_bytes.decode("utf-8", errors="replace")

        imports: list[str] = []
        external_deps: set[str] = set()
        frameworks: set[str] = set()
        functions: list[IRFunction] = []
        models: list[IRDataModel] = []
        endpoints: list[IRApiEndpoint] = []

        self._walk_top_level(root, rel_path, source_bytes, imports, external_deps, frameworks, functions, models)

        # Extract Express/Fastify HTTP endpoints
        for line_idx, line in enumerate(text.splitlines(), start=1):
            m = EXPRESS_ROUTE_RE.search(line)
            if m:
                method = m.group(1).upper()
                route_path = m.group(2)
                frameworks.add("express")
                endpoints.append(
                    IRApiEndpoint(
                        trace_id=make_trace_id(rel_path, f"{method}:{route_path}", line_idx),
                        method=method,
                        path=route_path,
                        handler_name=f"handle_{method.lower()}_{line_idx}",
                        source_file=rel_path,
                        line_number=line_idx,
                        framework="express",
                    )
                )

        # Next.js App Router route.ts export convention
        if rel_path.endswith(("route.ts", "route.js")):
            for fn in functions:
                if fn.name in {"GET", "POST", "PUT", "PATCH", "DELETE"}:
                    frameworks.add("nextjs")
                    endpoints.append(
                        IRApiEndpoint(
                            trace_id=make_trace_id(rel_path, f"{fn.name}:next", fn.line_start),
                            method=fn.name,
                            path="/" + rel_path.replace("/route.ts", "").replace("/route.js", ""),
                            handler_name=fn.name,
                            source_file=rel_path,
                            line_number=fn.line_start,
                            framework="nextjs",
                        )
                    )

        return IRModule(
            trace_id=make_trace_id(rel_path, "module", 1),
            path=rel_path,
            language=self.language,
            sha256=hashlib.sha256(source_bytes).hexdigest(),
            size_bytes=len(source_bytes),
            imports=sorted(set(imports)),
            external_dependencies=sorted(external_deps),
            functions=functions,
            models=models,
            endpoints=endpoints,
            db_tables=[],
            detected_frameworks=sorted(frameworks),
        )

    def _walk_top_level(
        self,
        root: Node,
        rel_path: str,
        source_bytes: bytes,
        imports: list[str],
        external_deps: set[str],
        frameworks: set[str],
        functions: list[IRFunction],
        models: list[IRDataModel],
    ) -> None:
        for child in root.children:
            node = child
            if child.type == "export_statement":
                decl = child.child_by_field_name("declaration")
                if decl is not None:
                    node = decl
            if node.type == "import_statement":
                src = node.child_by_field_name("source")
                if src is not None:
                    mod = self._text(src, source_bytes).strip("'\"")
                    imports.append(mod)
                    if not mod.startswith((".", "/", "node:")):
                        pkg = "/".join(mod.split("/")[:2]) if mod.startswith("@") else mod.split("/")[0]
                        external_deps.add(pkg)
                        if pkg in {"express", "fastify", "next", "@nestjs/core", "prisma", "@prisma/client", "typeorm", "axios", "zod"}:
                            frameworks.add(pkg)
            elif node.type in {"function_declaration", "generator_function_declaration"}:
                functions.append(self._extract_fn(node, rel_path, source_bytes))
            elif node.type == "lexical_declaration":
                for decl in node.children:
                    if decl.type == "variable_declarator":
                        name_n = decl.child_by_field_name("name")
                        val_n = decl.child_by_field_name("value")
                        if name_n and val_n and val_n.type in {"arrow_function", "function_expression"}:
                            functions.append(
                                self._extract_fn(val_n, rel_path, source_bytes, override_name=self._text(name_n, source_bytes))
                            )
            elif node.type in {"class_declaration", "interface_declaration", "type_alias_declaration"}:
                models.append(self._extract_model(node, rel_path, source_bytes))

    def _extract_fn(
        self, node: Node, rel_path: str, source_bytes: bytes, override_name: str | None = None
    ) -> IRFunction:
        name_node = node.child_by_field_name("name")
        name = override_name or (self._text(name_node, source_bytes) if name_node else "anonymous")
        params_node = node.child_by_field_name("parameters")
        params: list[IRParameter] = []
        if params_node is not None:
            for p in params_node.children:
                if p.type in {"required_parameter", "optional_parameter", "identifier"}:
                    ident = p.child_by_field_name("pattern") or p
                    type_n = p.child_by_field_name("type")
                    pname = self._text(ident, source_bytes)
                    if pname not in {"(", ")", ","}:
                        params.append(
                            IRParameter(
                                name=pname,
                                type_hint=self._text(type_n, source_bytes).lstrip(": ") if type_n else None,
                            )
                        )
        ret_n = node.child_by_field_name("return_type")
        is_async = self._text(node, source_bytes).lstrip().startswith("async ")
        return IRFunction(
            trace_id=make_trace_id(rel_path, name, node.start_point[0] + 1),
            name=name,
            is_async=is_async,
            parameters=params,
            return_type=self._text(ret_n, source_bytes).lstrip(": ") if ret_n else None,
            line_start=node.start_point[0] + 1,
            line_end=node.end_point[0] + 1,
        )

    def _extract_model(self, node: Node, rel_path: str, source_bytes: bytes) -> IRDataModel:
        name_node = node.child_by_field_name("name")
        name = self._text(name_node, source_bytes) if name_node else "Unnamed"
        kind = "interface" if node.type == "interface_declaration" else (
            "type_alias" if node.type == "type_alias_declaration" else "class"
        )
        fields: list[IRField] = []
        body = node.child_by_field_name("body")
        if body is not None:
            for member in body.children:
                if member.type in {"property_signature", "public_field_definition"}:
                    n = member.child_by_field_name("name")
                    t = member.child_by_field_name("type")
                    if n is not None:
                        t_text = self._text(t, source_bytes).lstrip(": ") if t else None
                        fields.append(
                            IRField(
                                name=self._text(n, source_bytes),
                                type_hint=t_text,
                                nullable=("?" in self._text(member, source_bytes) or "null" in (t_text or "")),
                            )
                        )
        return IRDataModel(
            trace_id=make_trace_id(rel_path, name, node.start_point[0] + 1),
            name=name,
            kind=kind,  # type: ignore[arg-type]
            fields=fields,
            line_start=node.start_point[0] + 1,
            line_end=node.end_point[0] + 1,
        )

    @staticmethod
    def _text(node: Node | None, source_bytes: bytes) -> str:
        if node is None:
            return ""
        return source_bytes[node.start_byte : node.end_byte].decode("utf-8", errors="replace")
