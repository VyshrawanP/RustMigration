-- Rustify Initial Database Schema (PostgreSQL 15+)
-- Multi-tenant, RBAC-scoped migration platform schema.

CREATE EXTENSION IF NOT EXISTS "pgcrypto";

-- ============================================================================
-- 1. Tenancy, Users & RBAC
-- ============================================================================

CREATE TABLE IF NOT EXISTS tenants (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name TEXT NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS users (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    email TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS tenant_memberships (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('owner', 'admin', 'engineer', 'viewer')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (tenant_id, user_id)
);

CREATE INDEX IF NOT EXISTS idx_tenant_memberships_user ON tenant_memberships(user_id);

-- ============================================================================
-- 2. Encrypted LLM Provider & Git Credentials Vault
-- ============================================================================

CREATE TABLE IF NOT EXISTS provider_credentials (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    provider TEXT NOT NULL CHECK (provider IN (
        'openai', 'anthropic', 'google_gemini', 'deepseek',
        'mistral', 'groq', 'ollama', 'openai_compatible', 'github'
    )),
    key_hint TEXT NOT NULL,
    encrypted_api_key BYTEA NOT NULL,
    nonce BYTEA NOT NULL,
    base_url TEXT,
    default_model TEXT,
    is_enabled BOOLEAN NOT NULL DEFAULT TRUE,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (tenant_id, provider)
);

-- ============================================================================
-- 3. Projects & Imported Repositories
-- ============================================================================

CREATE TABLE IF NOT EXISTS projects (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    primary_source_language TEXT,
    target_crates JSONB NOT NULL DEFAULT '["axum", "tokio", "serde", "sqlx", "reqwest"]'::jsonb,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_projects_tenant ON projects(tenant_id);

CREATE TABLE IF NOT EXISTS repositories (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    project_id UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    source_type TEXT NOT NULL CHECK (source_type IN ('github', 'gitlab', 'bitbucket', 'zip')),
    source_url TEXT,
    branch TEXT,
    commit_sha TEXT,
    workspace_path TEXT NOT NULL,
    file_count INTEGER NOT NULL DEFAULT 0,
    total_bytes BIGINT NOT NULL DEFAULT 0,
    detected_languages JSONB NOT NULL DEFAULT '{}'::jsonb,
    unsupported_languages JSONB NOT NULL DEFAULT '[]'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_repositories_project ON repositories(project_id, created_at DESC);

-- ============================================================================
-- 4. Migration Runs, Incremental History & IR Snapshots
-- ============================================================================

CREATE TABLE IF NOT EXISTS migration_runs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    project_id UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    repository_id UUID NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    parent_run_id UUID REFERENCES migration_runs(id) ON DELETE SET NULL,
    thread_id TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL CHECK (status IN (
        'queued', 'analyzing', 'planning', 'awaiting_approval',
        'generating', 'repairing', 'validating', 'completed', 'failed', 'cancelled'
    )),
    current_stage TEXT NOT NULL DEFAULT 'queued',
    routing_mode TEXT NOT NULL DEFAULT 'auto' CHECK (routing_mode IN ('auto', 'manual')),
    manual_model TEXT,
    target_crates JSONB NOT NULL DEFAULT '["axum", "tokio", "serde", "sqlx", "reqwest"]'::jsonb,
    max_repair_attempts INTEGER NOT NULL DEFAULT 3,
    repair_attempts INTEGER NOT NULL DEFAULT 0,
    require_human_approval BOOLEAN NOT NULL DEFAULT TRUE,
    target_workspace_path TEXT NOT NULL,
    plan_summary JSONB,
    architecture_summary JSONB,
    dependency_mapping JSONB,
    error_message TEXT,
    triggered_by UUID REFERENCES users(id) ON DELETE SET NULL,
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_migration_runs_project ON migration_runs(project_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_migration_runs_tenant ON migration_runs(tenant_id);

CREATE TABLE IF NOT EXISTS ir_snapshots (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    migration_run_id UUID NOT NULL REFERENCES migration_runs(id) ON DELETE CASCADE,
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    ir_version TEXT NOT NULL DEFAULT '1.0',
    ir_document JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS generated_artifacts (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    migration_run_id UUID NOT NULL REFERENCES migration_runs(id) ON DELETE CASCADE,
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    target_path TEXT NOT NULL,
    source_paths JSONB NOT NULL DEFAULT '[]'::jsonb,
    trace_ids JSONB NOT NULL DEFAULT '[]'::jsonb,
    sha256 TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (migration_run_id, target_path)
);

-- ============================================================================
-- 5. Observability: Agent Logs, LLM Usage Ledger, Validation & Audit Logs
-- ============================================================================

CREATE TABLE IF NOT EXISTS agent_activity_logs (
    id BIGSERIAL PRIMARY KEY,
    migration_run_id UUID NOT NULL REFERENCES migration_runs(id) ON DELETE CASCADE,
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    agent_name TEXT NOT NULL,
    stage TEXT NOT NULL,
    level TEXT NOT NULL CHECK (level IN ('info', 'warn', 'error', 'debug')),
    message TEXT NOT NULL,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_agent_logs_run ON agent_activity_logs(migration_run_id, id);

CREATE TABLE IF NOT EXISTS llm_usage_ledger (
    id BIGSERIAL PRIMARY KEY,
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    migration_run_id UUID REFERENCES migration_runs(id) ON DELETE SET NULL,
    agent_name TEXT NOT NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    prompt_tokens INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    total_tokens INTEGER NOT NULL DEFAULT 0,
    cost_usd DOUBLE PRECISION NOT NULL DEFAULT 0.0,
    latency_ms INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'success',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_llm_usage_tenant ON llm_usage_ledger(tenant_id, created_at DESC);

CREATE TABLE IF NOT EXISTS validation_reports (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    migration_run_id UUID NOT NULL REFERENCES migration_runs(id) ON DELETE CASCADE,
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    cargo_check_passed BOOLEAN NOT NULL DEFAULT FALSE,
    cargo_clippy_passed BOOLEAN NOT NULL DEFAULT FALSE,
    cargo_fmt_passed BOOLEAN NOT NULL DEFAULT FALSE,
    cargo_test_passed BOOLEAN NOT NULL DEFAULT FALSE,
    behavioral_equivalence_passed BOOLEAN NOT NULL DEFAULT FALSE,
    overall_passed BOOLEAN NOT NULL DEFAULT FALSE,
    tools_available BOOLEAN NOT NULL DEFAULT TRUE,
    compiler_diagnostics JSONB NOT NULL DEFAULT '[]'::jsonb,
    test_results JSONB NOT NULL DEFAULT '{}'::jsonb,
    behavioral_diff JSONB NOT NULL DEFAULT '{}'::jsonb,
    security_findings JSONB NOT NULL DEFAULT '[]'::jsonb,
    raw_output TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS audit_logs (
    id BIGSERIAL PRIMARY KEY,
    tenant_id UUID REFERENCES tenants(id) ON DELETE CASCADE,
    user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    action TEXT NOT NULL,
    resource_type TEXT NOT NULL,
    resource_id TEXT,
    ip_address TEXT,
    details JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_audit_logs_tenant ON audit_logs(tenant_id, created_at DESC);
