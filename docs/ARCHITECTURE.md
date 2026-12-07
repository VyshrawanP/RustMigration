# Rustify — System Architecture & Repository Structure

Rustify is a production-grade, multi-LLM AI code migration platform that transforms complete applications in **Python**, **JavaScript**, and **TypeScript** into idiomatic, compiled, and behaviorally validated **Rust** (targeting **Axum**, **Tokio**, **Serde**, **SQLx**, **Diesel**, and **Reqwest**).

---

## 1. High-Level Architecture

Rustify separates deterministic platform state, sandboxing, and repository I/O (**Rust Backend**) from agentic orchestration and semantic analysis (**Python AI Engine**), while keeping the architecture lean (three deployable services + standard infrastructure).

```
┌───────────────────────────────────────────────────────────────────────────┐
│                         Next.js Frontend (Web UI)                         │
│  App Router · TypeScript · Tailwind · shadcn/ui · Monaco · React Flow     │
└──────────────────────────────────┬────────────────────────────────────────┘
                                   │ HTTPS / REST + SSE
                                   ▼
┌───────────────────────────────────────────────────────────────────────────┐
│                   Rust Application Backend (Axum + Tokio)                 │
│  • JWT Auth + RBAC + Tenant Isolation  • Encrypted Provider Key Vault     │
│  • Safe Repo Import (Git / ZIP)        • S3 / Local Artifact Storage      │
│  • Durable Migration Job Orchestrator  • Sandboxed Cargo Validation Runner│
│  • GitHub PR & ZIP Export              • Audit Logs & Rate Limiting       │
└───────────┬──────────────────────────────────┬────────────────────────────┘
            │ SQLx                             │ Internal HTTP + SSE / Webhook
            ▼                                  ▼
┌───────────────────────┐        ┌──────────────────────────────────────────┐
│ PostgreSQL 15 + Redis │        │  Python AI Engine (FastAPI + LangGraph)  │
└───────────────────────┘        │  • Tree-sitter Language Adapters (Py/JS/TS│
                                 │  • Versioned IR (v1.0) & Traceability    │
                                 │  • Multi-LLM Registry & Task Router      │
                                 │  • 9-Agent Checkpointed LangGraph DAG    │
                                 │  • LangGraph Human-Approval Interrupts   │
                                 └──────────────────────────────────────────┘
```

### Key Architectural Principles
1. **Strict Separation of AI vs. Deterministic Control:**
   - LLMs never mark a migration as valid. Deterministic tools (`cargo check`, `cargo clippy`, `cargo fmt --check`, `cargo test`, API contract tests, differential comparison) execute in isolated workspaces via the Rust Backend / Sandbox Runner and feed real compiler diagnostics back to the LangGraph repair loop.
2. **Never Execute Untrusted Source Repositories During Analysis:**
   - Initial ingestion uses `git clone --depth 1` (with hooks disabled: `-c core.hooksPath=/dev/null`) or safe ZIP extraction (rejecting `..` path traversal, symlinks escaping root, and oversized archives). Code parsing relies exclusively on static **Tree-sitter** AST inspection.
3. **Resumable, Checkpointed LangGraph Workflows:**
   - Every migration run has a unique `run_id` / LangGraph `thread_id`. State transitions, human approvals (e.g., before overwriting or when risky architectural patterns are detected), and repair iterations are persisted in a LangGraph checkpointer and mirrored into PostgreSQL (`migration_runs`, `agent_activity_logs`).
4. **Independent Language Adapters & Versioned IR:**
   - Source languages implement `LanguageAdapter` -> emitting canonical `IRDocument` (`ir_version: "1.0"`). Adding Java, Go, C#, PHP, C++, Kotlin, Ruby, or Swift later requires adding an adapter without rewriting the core planner/codegen/validation graph.
   - Unsupported languages are explicitly flagged as `unsupported` rather than silently misclassified.

---

## 2. Repository Structure

```text
RustMigration/
├── README.md
├── docker-compose.yml
├── .env.example
├── .github/
│   └── workflows/
│       └── ci.yml
├── docs/
│   ├── ARCHITECTURE.md
│   ├── DATABASE_SCHEMA.md
│   ├── API_CONTRACTS.md
│   └── ROADMAP.md
├── migrations/
│   └── 0001_initial_schema.sql
├── backend/                          # Rust Application Backend (Axum + Tokio + SQLx)
│   ├── Cargo.toml
│   ├── Dockerfile
│   └── src/
│       ├── main.rs
│       ├── lib.rs
│       ├── config.rs
│       ├── error.rs
│       ├── state.rs
│       ├── auth/                     # JWT, Argon2 password hashing, RBAC extractors
│       ├── crypto/                   # AES-256-GCM API key vault encryption
│       ├── db/                       # SQLx queries & models
│       ├── routes/                   # HTTP route handlers (auth, projects, repos, llm, migrations, export)
│       ├── services/
│       │   ├── repo_importer.rs      # Safe ZIP & Git shallow clone (hooks disabled)
│       │   ├── sandbox_runner.rs     # Isolated cargo check/test/clippy/fmt runner
│       │   ├── ai_client.rs          # Typed HTTP/SSE client to Python AI Engine
│       │   └── exporter.rs           # Safe ZIP builder & GitHub PR REST API integration
│       └── tests/
├── ai-engine/                        # Python AI Orchestration (FastAPI + LangGraph + LangChain)
│   ├── pyproject.toml
│   ├── Dockerfile
│   ├── rustify_ai/
│   │   ├── __init__.py
│   │   ├── config.py
│   │   ├── main.py                   # FastAPI service + SSE streaming
│   │   ├── llm/
│   │   │   ├── registry.py           # Centralized multi-provider model registry
│   │   │   ├── router.py             # Cost/latency/context/capability router + fallbacks
│   │   │   └── tracking.py           # LangChain callback for token & cost metering
│   │   ├── ir/
│   │   │   └── schema.py             # Versioned IR v1.0 (functions, models, routes, DB, traceability)
│   │   ├── analysis/
│   │   │   ├── base.py               # LanguageAdapter ABC
│   │   │   ├── python_adapter.py     # Tree-sitter Python AST + FastAPI/Flask/SQLAlchemy extractor
│   │   │   ├── js_ts_adapter.py      # Tree-sitter JS/TS AST + Express/Next/Prisma/TypeORM extractor
│   │   │   └── analyzer.py           # Multi-file repo scanner & dependency graph builder
│   │   ├── validation/
│   │   │   └── deterministic.py      # Real subprocess cargo check/clippy/fmt/test + contract diff
│   │   └── graph/
│   │       ├── state.py              # Typed LangGraph MigrationState
│   │       ├── agents.py             # 9 specialized LangGraph agents
│   │       └── workflow.py           # Checkpointed StateGraph with conditional edges & interrupts
│   └── tests/
└── frontend/                         # Next.js 15 App Router + TypeScript + Tailwind + shadcn/ui
    ├── package.json
    ├── Dockerfile
    └── src/
        ├── app/
        ├── components/
        │   ├── ui/                   # Reusable shadcn/ui primitives
        │   ├── layout/               # Sidebar, topbar, tenant/project switcher
        │   ├── workspace/            # Monaco diff/side-by-side, React Flow graph, Logs, Validation
        │   └── providers/            # LLM provider config & token analytics
        └── lib/
```

---

## 3. LangGraph 9-Agent Orchestration DAG

```
[1. Repository Analysis Agent]
             │
             ▼
[2. Architecture Agent]
             │
             ▼
[3. Dependency Mapping Agent]
             │
             ▼
[4. Migration Planner Agent] ──(risky changes / policy)──▶ [Human Approval Interrupt]
             │                                                     │
             └─────────────────────────────────────────────────────┘
                                       │
                                       ▼
                        [5. Rust Code Generation Agent]
                                       │
                                       ▼
                   (Deterministic Tool: cargo check / clippy)
                          │                        │
                 [Errors & retries < max]     [Compiles cleanly]
                          │                        │
                          ▼                        ▼
           [6. Compiler Error Repair Agent]  [7. Testing Agent]
                          │                        │
                          └─(re-check)             ▼
                                     [8. Security Review Agent]
                                                   │
                                                   ▼
                                     [9. Final Validation Agent]
                     (cargo test + clippy + fmt + contract & differential tests)
```

---

## 4. Security & Production Controls

- **Tenant & RBAC Isolation:** Every project, repository, secret, and migration run is scoped to `tenant_id` with role checks (`owner`, `admin`, `engineer`, `viewer`).
- **API Key Vault:** User-supplied LLM provider keys and GitHub PATs are encrypted at rest with AES-256-GCM (`ENCRYPTION_MASTER_KEY`), never logged, and passed to the AI Engine only per-execution over an internal authenticated channel.
- **Sandboxed Execution:** Cargo builds run inside isolated per-run temporary directories with `CARGO_HOME` separation, non-privileged execution, wall-clock timeouts, and output byte caps.
- **Audit Trail:** Authentication events, key rotations, migration starts/approvals, and exports write immutable records to `audit_logs`.
