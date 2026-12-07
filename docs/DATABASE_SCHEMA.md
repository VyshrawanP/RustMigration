# Rustify — Database Schema Specification

PostgreSQL 15+ is the system of record. All multi-tenant tables include `tenant_id` (or join cleanly through `projects.tenant_id`) and UUID primary keys.

Canonical SQL migration: [0001_initial_schema.sql](file:///Users/vyshrawanp/Documents/RustMigration/migrations/0001_initial_schema.sql)

## Entity-Relationship Overview

```
tenants ──< tenant_memberships >── users
   │
   ├──< provider_credentials (AES-256-GCM encrypted API keys + base URLs)
   ├──< audit_logs
   └──< projects
           ├──< repositories (source metadata, language summary, storage path)
           └──< migration_runs (LangGraph thread_id, status, incremental base_run_id)
                   ├──< ir_snapshots (versioned IR v1.0 JSONB + dependency graph)
                   ├──< generated_artifacts (source->target traceability & Rust files)
                   ├──< agent_activity_logs (agent name, phase, level, message, payload)
                   ├──< llm_usage_ledger (provider, model, prompt/completion tokens, USD cost)
                   └──< validation_reports (cargo check/clippy/fmt/test, differential, security)
```

## Table Summary

| Table | Purpose |
| :--- | :--- |
| `tenants` | Organization / workspace isolation boundary |
| `users` | Registered accounts with Argon2id password hashes |
| `tenant_memberships` | RBAC roles (`owner`, `admin`, `engineer`, `viewer`) per tenant |
| `provider_credentials` | Encrypted LLM provider API keys, custom OpenAI-compatible endpoints, GitHub PATs |
| `projects` | Logical migration workspace (source language, target Rust framework profile) |
| `repositories` | Imported repo source (`github`, `gitlab`, `bitbucket`, `zip`), commit SHA, workspace path |
| `migration_runs` | Durable migration execution state (`queued`, `analyzing`, `awaiting_approval`, `generating`, `repairing`, `validating`, `completed`, `failed`), LangGraph `thread_id`, `parent_run_id` for incremental migrations |
| `ir_snapshots` | Versioned Intermediate Representation (`ir_version`), parsed symbols, routes, DB schemas, dependency edges |
| `generated_artifacts` | Generated Rust files with `source_paths` traceability array and content hash |
| `agent_activity_logs` | Timestamped observability stream for all 9 LangGraph agents |
| `llm_usage_ledger` | Per-call token counts, latency_ms, and computed USD cost by provider/model/agent |
| `validation_reports` | Real `cargo check`, `cargo test`, `cargo clippy`, `cargo fmt`, contract/differential test outputs, and security findings |
| `audit_logs` | Immutable security & compliance trail |
