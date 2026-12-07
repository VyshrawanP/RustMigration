# Rustify — API Contracts

## 1. Public REST API (Rust Axum Backend — Default `:8080/api/v1`)

All endpoints except `/health` and `/api/v1/auth/*` require `Authorization: Bearer <jwt>` and enforce tenant RBAC.

### Auth & Tenancy
- `POST /api/v1/auth/register` — `{ email, password, name, tenant_name? }` → `{ token, user, tenant }`
- `POST /api/v1/auth/login` — `{ email, password }` → `{ token, user, memberships }`
- `GET /api/v1/auth/me` — Current user profile, active tenant, role

### LLM Providers & Model Registry
- `GET /api/v1/llm/models` — Proxies centralized model registry (capabilities, context window, cost/1M tokens, supported providers)
- `GET /api/v1/llm/credentials` — Lists configured providers for current tenant (masked hints, never raw keys)
- `PUT /api/v1/llm/credentials` — `{ provider, api_key, base_url?, default_model?, is_enabled }` → encrypts with AES-256-GCM
- `DELETE /api/v1/llm/credentials/{provider}` — Removes provider key
- `GET /api/v1/llm/analytics` — Aggregated token usage, cost USD, latency by provider/model/agent

### Projects & Repository Import
- `GET /api/v1/projects` — List tenant projects
- `POST /api/v1/projects` — `{ name, description?, target_stack }` (Axum/Tokio/Serde/SQLx/Diesel/Reqwest)
- `GET /api/v1/projects/{project_id}` — Project details + latest repository & migration runs
- `POST /api/v1/projects/{project_id}/import/git` — `{ provider: "github"|"gitlab"|"bitbucket", repo_url, branch? }` (shallow clone, hooks disabled, static scan only)
- `POST /api/v1/projects/{project_id}/import/zip` — `multipart/form-data` ZIP upload (safe extraction, path traversal protection)
- `GET /api/v1/projects/{project_id}/files` — List source & generated Rust file tree
- `GET /api/v1/projects/{project_id}/files/content?scope=source|target&path=...` — Read file safely

### Migrations & LangGraph Control
- `POST /api/v1/projects/{project_id}/migrations` — Start migration `{ routing_mode: "auto"|"manual", manual_model?, parent_run_id?, target_crates, max_repair_attempts, require_human_approval }`
- `GET /api/v1/migrations/{run_id}` — Full migration state, IR snapshot summary, validation reports, traceability
- `GET /api/v1/migrations/{run_id}/events` — Server-Sent Events (SSE) stream of agent activity logs & stage updates
- `POST /api/v1/migrations/{run_id}/approve` — `{ approved: boolean, feedback?: string }` (resumes interrupted LangGraph workflow)
- `POST /api/v1/migrations/{run_id}/resume` — Resume checkpointed run after failure/restart
- `GET /api/v1/projects/{project_id}/migrations` — Migration history for incremental comparison

### Validation & Export
- `POST /api/v1/migrations/{run_id}/validate` — Triggers real deterministic Cargo validation (`check`, `clippy`, `fmt --check`, `test`)
- `GET /api/v1/migrations/{run_id}/export/zip` — Downloads generated Rust workspace as `.zip`
- `POST /api/v1/migrations/{run_id}/export/github-pr` — `{ owner, repo, base_branch, branch_name, title, body }` — Creates branch, commits generated Rust files, and opens a real GitHub PR via GitHub REST API

---

## 2. Internal AI Engine Contract (Python FastAPI + LangGraph — Default `:8090/v1`)

Authenticated via `X-Internal-Secret` shared service token.

- `GET /health` — Engine readiness + supported language adapters + available LangGraph checkpointer
- `GET /v1/models` — Centralized model registry JSON
- `POST /v1/analyze` — `{ workspace_path }` → Runs Tree-sitter static analysis & returns `IRDocument` (`ir_version: "1.0"`)
- `POST /v1/migrations/start` — `{ run_id, thread_id, workspace_path, target_dir, config, provider_credentials }` → Runs/resumes LangGraph workflow
- `POST /v1/migrations/{thread_id}/resume` — `{ approved, feedback?, provider_credentials }` → Resumes LangGraph `interrupt()`
- `GET /v1/migrations/{thread_id}/stream` — SSE stream of structured agent events, token usage, and state snapshots
- `POST /v1/validate/deterministic` — Runs real `cargo check`, `cargo clippy`, `cargo fmt --check`, `cargo test` in `target_dir` (returns `tool_unavailable` if `cargo` is missing — never fakes success)
