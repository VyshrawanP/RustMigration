# Rustify — Phased Development Roadmap

| Phase | Scope | Key Deliverables | Status |
| :--- | :--- | :--- | :--- |
| **1. Foundation** | Auth, RBAC, PostgreSQL schema, API contracts, safe repo import | `0001_initial_schema.sql`, Rust Axum API, JWT+Argon2 auth, AES-256-GCM key vault, ZIP & Git importer, Next.js auth & project dashboard | Implemented |
| **2. Analysis & IR** | Language detection, Tree-sitter AST parsing, dependency graph, Versioned IR v1.0 | `LanguageAdapter` interface, Python adapter, JS/TS adapter, `IRDocument` schema with source-to-target IDs, React Flow visualization | Implemented |
| **3. AI Orchestration** | LangGraph 9-agent DAG, LangChain multi-LLM registry & routing | Support for OpenAI, Anthropic, Gemini, DeepSeek, Mistral, Groq, Ollama, Custom OpenAI-compatible; fallback/retry/cost tracking; SQLite/Postgres checkpointing & human-approval interrupt | Implemented |
| **4. Migration Engine** | Framework mappings & Rust codegen | Target mapping to Axum, Tokio, Serde, SQLx, Diesel, Reqwest; generated Cargo workspace + traceability map + Monaco side-by-side editor | Implemented |
| **5. Validation & Repair** | Deterministic compilation, repair loop, tests, security review | Real `cargo check/clippy/fmt/test` execution, LangGraph compiler-error repair loop, contract & differential test runner, security audit report | Implemented |
| **6. Production & Export** | GitHub PR export, incremental migration, Docker, CI/CD | ZIP download, GitHub REST API PR creation, `parent_run_id` incremental diff migrations, audit logs, Docker Compose & GitHub Actions CI | Implemented |

## Supported Languages & Targets Matrix

| Category | Currently Supported | Planned (Explicitly Marked Unsupported Today) |
| :--- | :--- | :--- |
| **Source Languages** | Python, JavaScript, TypeScript | Java, Go, C#, PHP, C++, Kotlin, Ruby, Swift |
| **Rust Target Crates** | Axum, Tokio, Serde, SQLx, Diesel, Reqwest | Actix-web, Tonic (gRPC), SeaORM |
