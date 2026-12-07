# Rustify — Production-Grade AI Code Migration Platform

**Rustify** is a multi-LLM AI code migration platform that transforms complete applications written in **Python**, **JavaScript**, and **TypeScript** into idiomatic, compiled, and behaviorally validated **Rust** targeting **Axum**, **Tokio**, **Serde**, **SQLx**, **Diesel**, and **Reqwest**.

> **Important Note on Direction & Service Split:**
> - **Code Migration Direction:** **Python / JavaScript / TypeScript → Rust** (unsupported languages such as Java, Go, C#, PHP, C++, Kotlin, Ruby, and Swift are explicitly detected and flagged as unsupported rather than silently misclassified).
> - **Platform Runtime Bridge (Rust ↔ Python):** The platform itself runs a **Rust Application Backend** (`:8080`, deterministic state, auth, encrypted vault, sandboxed Cargo checks, Git/ZIP I/O) communicating with a **Python AI Engine** (`:8090`, LangGraph 9-agent DAG, LangChain multi-LLM router, Tree-sitter static AST parsers).

---

## Table of Contents

1. [System Architecture (Rust Backend ↔ Python AI Engine)](#1-system-architecture-rust-backend--python-ai-engine)
2. [How Python / JS / TS Migrates to Rust (Semantic Mapping & IR v1.0)](#2-how-python--js--ts-migrates-to-rust-semantic-mapping--ir-v10)
3. [9-Agent LangGraph Orchestration Pipeline](#3-9-agent-langgraph-orchestration-pipeline)
4. [Multi-LLM Registry, Routing & Cost Tracking](#4-multi-llm-registry-routing--cost-tracking)
5. [Repository Structure & File-by-File Breakdown](#5-repository-structure--file-by-file-breakdown)
6. [PostgreSQL Database Schema (13 Tables)](#6-postgresql-database-schema-13-tables)
7. [API Contracts (Public REST/SSE & Internal AI Contract)](#7-api-contracts-public-restsse--internal-ai-contract)
8. [Security, Sandboxing & Deterministic Validation](#8-security-sandboxing--deterministic-validation)
9. [Frontend Workspace (Next.js + Monaco + React Flow)](#9-frontend-workspace-nextjs--monaco--react-flow)
10. [Quickstart: Docker Compose & Local Development](#10-quickstart-docker-compose--local-development)
11. [Current Language & Framework Support Matrix](#11-current-language--framework-support-matrix)

---

## 1. System Architecture (Rust Backend ↔ Python AI Engine)

![Rustify System Architecture](docs/images/rustify-system-architecture.png)

Rustify separates **deterministic platform control** from **agentic AI orchestration**:

- **Next.js 15 Frontend (`:3000`)** — App Router UI with TypeScript, Tailwind CSS, Monaco side-by-side editor, React Flow architecture graph, live SSE agent logs, deterministic validation/security reports, and multi-provider key configuration.
- **Rust Application Backend (`:8080`, Axum + Tokio + SQLx)** — Owns authentication (Argon2id + JWT), multi-tenant RBAC, AES-256-GCM credential vault, safe repository ingestion (Git shallow clone with hooks disabled + ZipSlip-safe ZIP extraction), codebase explorer, sandboxed Cargo runner, PostgreSQL persistence, audit logs, and ZIP / GitHub Pull Request export.
- **Python AI Engine (`:8090`, FastAPI + LangGraph + LangChain + Tree-sitter)** — Owns static AST analysis (`IRDocument` v1.0), multi-LLM routing across 8 provider types, and the checkpointed 9-agent LangGraph `StateGraph` with human-approval `interrupt()` gates.
- **PostgreSQL 15 + Redis 7 + SQLite Checkpointer** — PostgreSQL stores all tenant, project, repository, IR, artifact, agent log, token ledger, validation, and audit records; LangGraph persists resumable execution threads via `AsyncSqliteSaver`.

### Rust ↔ Python Runtime Request Lifecycle

```mermaid
sequenceDiagram
    autonumber
    actor Engineer
    participant UI as Next.js Frontend (:3000)
    participant Rust as Rust Backend / Axum (:8080)
    participant DB as PostgreSQL 15
    participant Py as Python AI Engine / LangGraph (:8090)

    Engineer->>UI: Upload ZIP or Clone Git Repo
    UI->>Rust: POST /api/v1/projects/:id/import/git|zip
    Rust->>Rust: Safe clone (hooksPath=/dev/null) or ZipSlip check
    Rust->>DB: Store repository metadata & language census

    Engineer->>UI: Launch Migration (Auto/Manual LLM + Target Crates)
    UI->>Rust: POST /api/v1/projects/:id/migrations
    Rust->>Rust: Decrypt tenant API keys (AES-256-GCM) in memory
    Rust->>DB: Insert migration_runs (status='analyzing', thread_id)
    Rust->>Py: POST /v1/migrations/start (X-Internal-Secret)

    Py->>Py: Tree-sitter Static Scan -> IR v1.0 (no code executed)
    Py->>Py: Agents 1..4 (Analysis, Architecture, Deps, Planner)
    Py-->>Rust: Pause at Human Approval Gate (status='awaiting_approval')
    Rust->>DB: Persist IR snapshot, plan_summary, logs, token usage

    Engineer->>UI: Review Migration Plan & Click Approve
    UI->>Rust: POST /api/v1/migrations/:run_id/approve
    Rust->>Py: POST /v1/migrations/:thread_id/resume (Command(resume=...))
    Py->>Py: Agent 5 (Rust Codegen) -> Deterministic cargo check loop -> Agents 7..9
    Py-->>Rust: Return generated files, trace_ids, validation & security report
    Rust->>DB: Persist generated_artifacts, validation_reports, llm_usage_ledger
```

---

## 2. How Python / JS / TS Migrates to Rust (Semantic Mapping & IR v1.0)

![Python, JS, and TS to Rust Semantic Mapping](docs/images/rustify-python-to-rust-mapping.png)

Instead of translating files line-by-line blindly, Rustify parses source code into a **Versioned Intermediate Representation (`ir_version: "1.0"`)** using static **Tree-sitter** grammars (`tree-sitter-python`, `tree-sitter-javascript`, `tree-sitter-typescript`), assigning every module, function, data model, API route, and database table a deterministic **`trace_id`** (`tr_<sha1>`):

| Source Construct (Python / JS / TS) | Versioned IR v1.0 Entity | Idiomatic Rust Target |
| :--- | :--- | :--- |
| FastAPI (`@app.get`), Flask (`@app.route`), Express (`app.post`), Next.js `route.ts` | `IRApiEndpoint` (`method`, `path`, `handler_name`, `trace_id`) | **Axum** `Router` handlers & typed extractors (`Json<T>`, `Path<T>`, `State<AppState>`) |
| Pydantic `BaseModel`, Python `@dataclass`, TypeScript `interface` / `type` | `IRDataModel` (`fields`, `nullable`, `trace_id`) | **Serde** structs (`#[derive(Debug, Serialize, Deserialize)]`) with `Option<T>` |
| SQLAlchemy / SQLModel classes (`__tablename__`, `Column`) | `IRDbTable` (`table_name`, `columns`, `trace_id`) | **SQLx** / **Diesel** parameterized queries & `FromRow` structs |
| `async def` / `async function`, `httpx` / `requests` / `axios` | `IRFunction` (`is_async`, `parameters`, `return_type`, `calls`) | **Tokio** `async fn` + **Reqwest** client + `Result<T, AppError>` |
| `pytest` / unit tests & route contracts | `IRDocument.api_contracts` | `#[tokio::test]` / `#[test]` suites + `tests/contract_tests.rs` |

Every generated Rust artifact stored in `generated_artifacts` records `source_paths` and `trace_ids`, allowing the **Side-by-Side Monaco Editor** to link generated `.rs` files back to the original Python/JS/TS modules.

---

## 3. 9-Agent LangGraph Orchestration Pipeline

![9-Agent LangGraph Migration Pipeline](docs/images/rustify-langgraph-pipeline.png)

Implemented in `ai-engine/rustify_ai/graph/workflow.py` and `agents.py` using LangGraph `StateGraph(MigrationState)` with **`AsyncSqliteSaver`** checkpointing:

1. **`RepositoryAnalysisAgent`** (`repository_analysis_agent`) — Runs `RepositoryAnalyzer` (Tree-sitter AST walkers, zero script execution) to emit `IRDocument` v1.0, framework census, and explicit unsupported-language counts.
2. **`ArchitectureAgent`** (`architecture_agent`) — Synthesizes `ArchitecturePlanOutput` (target crate layout, module boundaries, data flow notes, and `risk_flags`).
3. **`DependencyMappingAgent`** (`dependency_mapping_agent`) — Maps Python/JS/TS packages (e.g., `fastapi`, `sqlalchemy`, `pydantic`, `express`, `axios`) to production Rust crates (`axum`, `tokio`, `serde`, `sqlx`, `diesel`, `reqwest`) and surfaces unmapped packages.
4. **`MigrationPlannerAgent`** (`migration_planner_agent`) — Builds an ordered file-by-file `MigrationPlanOutput` preserving `trace_id`s and supporting `parent_target_dir` for incremental migrations.
5. **Human Approval Gate (`_human_approval_gate`)** — Uses LangGraph `interrupt(...)` when `require_human_approval` is enabled or `risk_flags` are present, persisting the checkpoint so execution pauses cleanly until an engineer approves or rejects via the UI/API.
6. **`RustCodeGenerationAgent`** (`rust_codegen_agent`) — Generates `Cargo.toml`, `src/` modules, and domain/route/DB implementations, writing files safely inside `target_dir` (blocking path escapes).
7. **Deterministic Compile Gate (`deterministic_compile_check`) + `CompilerErrorRepairAgent`** — Invokes real `cargo check --message-format=json`, `cargo clippy`, and `cargo fmt --check`. If `cargo` reports compiler errors and `repair_attempts < max_repair_attempts`, the conditional edge routes to `CompilerErrorRepairAgent` to patch failing files and re-check. *(If `cargo` is unavailable on the host, it honestly records `tools_available: false` and skips repair without faking a pass.)*
8. **`TestingAgent`** (`testing_agent`) — Generates unit, integration, and API contract tests (`tests/contract_tests.rs`).
9. **`SecurityReviewAgent`** (`security_review_agent`) — Combines static regex/AST checks (`RUST-UNSAFE-BLOCK`, `RUST-PANIC-UNWRAP`, `RUST-SQL-INJECTION`, `RUST-HARDCODED-SECRET`) with LLM security auditing.
10. **`FinalValidationAgent`** (`final_validation_agent`) — Runs final `cargo check`, `cargo clippy`, `cargo fmt --check`, `cargo test`, and **API Contract Parity** (`check_api_contract_parity`), ensuring compilation alone is never treated as proof of correctness.

---

## 4. Multi-LLM Registry, Routing & Cost Tracking

Implemented in `ai-engine/rustify_ai/llm/` (`registry.py`, `router.py`, `tracking.py`):

- **8 Supported Provider Integrations (LangChain):**
  - **OpenAI** (`gpt-4o`, `gpt-4o-mini`) via `langchain-openai`
  - **Anthropic Claude** (`claude-sonnet-4-20250514`, `claude-3-5-haiku-latest`) via `langchain-anthropic`
  - **Google Gemini** (`gemini-2.5-pro`, `gemini-2.5-flash` — 1M context window) via `langchain-google-genai`
  - **DeepSeek** (`deepseek-chat`, `deepseek-reasoner`) via DeepSeek OpenAI-compatible base URL
  - **Mistral** (`codestral-latest`) via `langchain-mistralai`
  - **Groq** (`llama-3.3-70b-versatile`) via `langchain-groq`
  - **Ollama (Local)** (`qwen2.5-coder:32b` or custom) via `langchain-ollama`
  - **OpenAI-Compatible Custom Endpoints** (vLLM, LiteLLM, LM Studio, Azure-compatible URLs)
- **Routing Modes:**
  - `auto`: Scores configured providers by task (`analysis`, `architecture`, `dependency_mapping`, `planning`, `codegen`, `repair`, `testing`, `security`), required context window, latency tier, and structured output support.
  - `manual`: Pins a user-selected model ID.
- **Resilience & Metering:** Configurable timeouts, retries, ordered provider fallback loop, explicit `NoConfiguredProviderError` if no credentials are active, and `UsageTrackingCallback` recording `prompt_tokens`, `completion_tokens`, `total_tokens`, `cost_usd`, and `latency_ms` into `llm_usage_ledger`.

---

## 5. Repository Structure & File-by-File Breakdown

```text
RustMigration/
├── README.md                                  # Project guide, visual diagrams & setup
├── .env.example                               # Environment template for all 3 services
├── docker-compose.yml                         # Postgres 15, Redis 7, AI Engine, Backend, Frontend
├── .github/workflows/ci.yml                   # CI: pytest, cargo fmt/clippy/test, tsc & next build
├── docs/
│   ├── images/                                # Architecture, pipeline & mapping PNG diagrams
│   ├── ARCHITECTURE.md                        # System architecture & security boundaries
│   ├── DATABASE_SCHEMA.md                     # ER diagram & table descriptions
│   ├── API_CONTRACTS.md                       # Public REST/SSE & internal AI endpoints
│   └── ROADMAP.md                             # 6-phase implementation roadmap
├── migrations/
│   └── 0001_initial_schema.sql                # Canonical PostgreSQL 15+ DDL (13 tables)
├── backend/                                   # Rust Application Backend (Axum + Tokio + SQLx)
│   ├── Cargo.toml & Dockerfile
│   └── src/
│       ├── main.rs / lib.rs / config.rs / state.rs / error.rs
│       ├── auth/mod.rs                        # Argon2id hashing, JWT issue/verify, RBAC Role enum
│       ├── crypto/mod.rs                      # AES-256-GCM envelope encryption + secret masking
│       ├── db/mod.rs & models.rs              # SQLx row structs & audit_logs recorder
│       ├── routes/                            # auth, llm, projects, migrations (incl. SSE), export
│       └── services/
│           ├── repo_importer.rs               # Safe Git clone & ZipSlip/symlink-checked ZIP extractor
│           ├── sandbox_runner.rs              # Real cargo check / clippy / fmt / test subprocess runner
│           ├── ai_client.rs                   # Typed HTTP client to Python AI Engine
│           └── exporter.rs                    # ZIP builder & GitHub Git Data API Pull Request creator
├── ai-engine/                                 # Python AI Engine (FastAPI + LangGraph + LangChain)
│   ├── pyproject.toml & Dockerfile
│   ├── rustify_ai/
│   │   ├── main.py & config.py                # FastAPI endpoints + X-Internal-Secret guard
│   │   ├── ir/schema.py                       # Versioned IRDocument v1.0 & trace_id models
│   │   ├── analysis/                          # LanguageAdapter ABC, Python & JS/TS Tree-sitter parsers
│   │   ├── llm/                               # MODEL_REGISTRY, ModelRouter, UsageTrackingCallback
│   │   ├── validation/deterministic.py        # Cargo runner, security scanner, API contract parity
│   │   └── graph/                             # MigrationState, 9 agents, AsyncSqliteSaver StateGraph
│   └── tests/                                 # Pytest suite (IR, router, LangGraph, API)
└── frontend/                                  # Next.js 15 + TypeScript + Tailwind CSS
    ├── package.json & Dockerfile
    └── src/
        ├── lib/api.ts                         # Typed REST client for Rust Backend
        ├── app/page.tsx                       # Auth, tenant workspace, projects & LLM settings
        ├── app/projects/[id]/page.tsx         # Repo import, migration controls, logs, validation, export
        └── components/
            ├── ui/primitives.tsx              # Card, Badge, Button primitives
            ├── workspace/SideBySideEditor.tsx # Dual Monaco Editor (Source vs Rust + trace_ids)
            ├── workspace/ArchitectureGraph.tsx# React Flow module & crate dependency graph
            └── providers/LlmSettingsPanel.tsx # Encrypted credential manager & token/cost analytics
```

---

## 6. PostgreSQL Database Schema (13 Tables)

Canonical DDL: [`migrations/0001_initial_schema.sql`](migrations/0001_initial_schema.sql)

```mermaid
erDiagram
    tenants ||--o{ tenant_memberships : "has"
    users ||--o{ tenant_memberships : "belongs to"
    tenants ||--o{ provider_credentials : "vaults encrypted keys"
    tenants ||--o{ audit_logs : "records"
    tenants ||--o{ projects : "owns"
    projects ||--o{ repositories : "imports"
    projects ||--o{ migration_runs : "executes"
    migration_runs ||--o| migration_runs : "parent_run_id (incremental)"
    migration_runs ||--o{ ir_snapshots : "captures IR v1.0"
    migration_runs ||--o{ generated_artifacts : "tracks traceability"
    migration_runs ||--o{ agent_activity_logs : "streams logs"
    migration_runs ||--o{ llm_usage_ledger : "meters tokens & USD"
    migration_runs ||--o{ validation_reports : "stores cargo & security results"
```

| Table | Purpose |
| :--- | :--- |
| `tenants` & `users` | Multi-tenant isolation boundary and Argon2id-authenticated user accounts |
| `tenant_memberships` | RBAC roles (`owner`, `admin`, `engineer`, `viewer`) per tenant |
| `provider_credentials` | AES-256-GCM encrypted API keys + nonces, `key_hint`, `base_url`, `default_model` |
| `projects` & `repositories` | Migration workspaces, imported Git/ZIP metadata, detected & unsupported languages |
| `migration_runs` | Durable run status, LangGraph `thread_id`, `parent_run_id`, plan/architecture JSONB |
| `ir_snapshots` | Versioned `IRDocument` (`ir_version = '1.0'`) snapshots |
| `generated_artifacts` | Generated `.rs` / `Cargo.toml` files mapped to `source_paths`, `trace_ids`, SHA-256 |
| `agent_activity_logs` | Timestamped observability stream emitted by all 9 agents |
| `llm_usage_ledger` | Per-call `provider`, `model`, `prompt_tokens`, `completion_tokens`, `cost_usd`, `latency_ms` |
| `validation_reports` | Real `cargo check`/`clippy`/`fmt`/`test` booleans, diagnostics, API parity, security findings |
| `audit_logs` | Immutable security trail for auth, key updates, migrations, approvals, and exports |

---

## 7. API Contracts (Public REST/SSE & Internal AI Contract)

Full contract details live in [`docs/API_CONTRACTS.md`](docs/API_CONTRACTS.md).

### Public API (Rust Axum Backend `:8080/api/v1`)
- **Auth & Audit:** `POST /auth/register`, `POST /auth/login`, `GET /auth/me`, `GET /audit-logs`
- **LLM & Cost Analytics:** `GET /llm/models`, `GET / PUT /api/v1/llm/credentials`, `DELETE /llm/credentials/:provider`, `GET /llm/analytics`
- **Projects & Codebase Explorer:** `GET / POST /projects`, `GET /projects/:id`, `POST /projects/:id/import/git`, `POST /projects/:id/import/zip`, `GET /projects/:id/files`, `GET /projects/:id/files/content`
- **Migrations & LangGraph Control:** `GET / POST /projects/:id/migrations`, `GET /migrations/:run_id`, `GET /migrations/:run_id/events` (SSE), `POST /migrations/:run_id/approve`, `POST /migrations/:run_id/resume`
- **Validation & Export:** `POST /migrations/:run_id/validate`, `GET /migrations/:run_id/export/zip`, `POST /migrations/:run_id/export/github-pr`

### Internal AI Engine API (Python FastAPI `:8090`, requires `X-Internal-Secret`)
- `GET /health` — Service health & honest language support matrix
- `GET /v1/models` — Centralized multi-provider model registry
- `POST /v1/analyze` — Tree-sitter static scan returning `IRDocument` v1.0
- `POST /v1/migrations/start` & `POST /v1/migrations/{thread_id}/resume` — Executes/resumes LangGraph workflow
- `GET /v1/migrations/{thread_id}/stream` — SSE checkpoint state stream
- `POST /v1/validate/deterministic` — Executes `cargo check/clippy/fmt/test` in `target_dir`

---

## 8. Security, Sandboxing & Deterministic Validation

- **Zero Untrusted Execution During Analysis:** Git clones run with `-c core.hooksPath=/dev/null` and `-c submodule.recurse=false` (`.git` removed after reading `HEAD`); ZIP imports reject symlinks, `..` traversal, and oversized extractions; parsing uses static Tree-sitter ASTs only.
- **Secret Protection:** Provider keys and GitHub PATs are encrypted with AES-256-GCM (`ENCRYPTION_MASTER_KEY`), decrypted only inside backend memory when dispatching an authorized migration/PR, and never echoed in API responses (only masked hints like `sk-t••••cdef`).
- **RBAC & Path Guarding:** Every project/run query filters by `tenant_id`; file explorer reads canonicalize paths and verify prefix containment inside the workspace root; owners/admins exclusively manage credentials and audit logs.
- **Honest Deterministic Validation:** Both `backend/src/services/sandbox_runner.rs` and `ai-engine/rustify_ai/validation/deterministic.py` execute real `cargo` commands with timeouts and explicitly report `tools_available: false` when `cargo` is missing—never returning mock pass results.

---

## 9. Frontend Workspace (Next.js + Monaco + React Flow)

- **Workspace & Auth Dashboard (`/`):** Sign in / register a tenant workspace, create projects with target crate selection (`axum`, `tokio`, `serde`, `sqlx`, `diesel`, `reqwest`), and configure encrypted LLM / GitHub credentials with token & USD cost analytics.
- **Project Migration Workspace (`/projects/[id]`):**
  - **Import & Run:** Git URL clone or ZIP upload, language census badges (including unsupported warnings), auto/manual model routing, incremental `parent_run_id` selector, human-approval toggle, and migration run history.
  - **Side-by-Side Code:** Dual read-only **Monaco Editor** panes comparing source Python/JS/TS files against generated Rust files with `tr_...` traceability badges.
  - **Architecture:** Interactive **React Flow** graph mapping source modules to target Rust crates and module dependency edges.
  - **Agent Logs:** Live stream of activity across all 9 LangGraph agents + inline Human Approval banner when `status === "awaiting_approval"`.
  - **Validation & Security:** Pass/fail badges for `cargo check`, `cargo clippy`, `cargo fmt`, `cargo test`, API contract parity, security findings, and raw Cargo compiler output.
  - **Export & PR:** One-click ZIP download or real GitHub Pull Request creation.

---

## 10. Quickstart: Docker Compose & Local Development

### Option A: Full Stack with Docker Compose
```bash
cp .env.example .env
# Edit .env to set strong JWT_SECRET, ENCRYPTION_MASTER_KEY, INTERNAL_AI_SECRET
docker compose up --build
```
- Frontend UI: `http://localhost:3000`
- Rust Backend API: `http://localhost:8080`
- Python AI Engine: `http://localhost:8090`

### Option B: Local Development (Service-by-Service)

#### 1. PostgreSQL 15+ & Redis
```bash
createdb rustify
psql -v ON_ERROR_STOP=1 -d rustify -f migrations/0001_initial_schema.sql
```

#### 2. Python AI Engine (`:8090`)
```bash
cd ai-engine
uv venv --python 3.12
source .venv/bin/activate
uv pip install -e ".[dev]"
pytest -v
uvicorn rustify_ai.main:app --reload --port 8090
```

#### 3. Rust Backend (`:8080`)
```bash
cd backend
cargo test
cargo run
```

#### 4. Next.js Frontend (`:3000`)
```bash
cd frontend
npm install
npm run typecheck
npm run build
npm run dev
```

---

## 11. Current Language & Framework Support Matrix

| Category | Supported Now | Planned (Explicitly Flagged as Unsupported Today) |
| :--- | :--- | :--- |
| **Source Languages** | **Python**, **JavaScript**, **TypeScript** | Java, Go, C#, PHP, C++, Kotlin, Ruby, Swift |
| **Source Frameworks** | FastAPI, Flask, Express, Next.js App Router, SQLAlchemy, Pydantic | Django ORM, NestJS decorators, Prisma schema AST |
| **Target Rust Crates** | **Axum**, **Tokio**, **Serde**, **SQLx**, **Diesel**, **Reqwest** | Actix-web, Tonic (gRPC), SeaORM |
