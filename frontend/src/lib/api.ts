export const API_BASE = "";

export interface Project {
  id: string;
  tenant_id: string;
  name: string;
  description: string;
  primary_source_language: string | null;
  target_crates: string[];
  created_at: string;
  updated_at: string;
}

export interface Repository {
  id: string;
  project_id: string;
  source_type: string;
  source_url: string | null;
  branch: string | null;
  commit_sha: string | null;
  file_count: number;
  total_bytes: number;
  detected_languages: Record<string, number>;
  unsupported_languages: string[];
  created_at: string;
}

export interface MigrationRun {
  id: string;
  project_id: string;
  repository_id: string;
  parent_run_id: string | null;
  thread_id: string;
  status: string;
  current_stage: string;
  routing_mode: string;
  manual_model: string | null;
  target_crates: string[];
  max_repair_attempts: number;
  repair_attempts: number;
  require_human_approval: boolean;
  plan_summary: {
    crate_name?: string;
    steps?: Array<{
      target_path: string;
      source_paths: string[];
      trace_ids: string[];
      responsibility: string;
      risk_level: string;
    }>;
    requires_human_approval?: boolean;
    approval_reason?: string;
  } | null;
  architecture_summary: {
    system_pattern?: string;
    rust_crate_layout?: string;
    modules?: Array<{ name: string; purpose: string }>;
    data_flow_notes?: string;
    risk_flags?: string[];
  } | null;
  dependency_mapping: {
    mappings?: Array<{
      source_package: string;
      rust_crate: string;
      crate_version: string;
      purpose: string;
      mapping_confidence: string;
    }>;
    unsupported_packages?: string[];
  } | null;
  error_message: string | null;
  created_at: string;
  updated_at: string;
}

export interface AgentLog {
  id: number;
  agent_name: string;
  stage: string;
  level: string;
  message: string;
  metadata: Record<string, unknown>;
  created_at: string;
}

export interface ValidationReport {
  id: string;
  cargo_check_passed: boolean;
  cargo_clippy_passed: boolean;
  cargo_fmt_passed: boolean;
  cargo_test_passed: boolean;
  behavioral_equivalence_passed: boolean;
  overall_passed: boolean;
  tools_available: boolean;
  compiler_diagnostics: Array<{ level?: string; message?: string; rendered?: string }>;
  behavioral_diff: {
    total_contracts?: number;
    matched_contracts?: number;
    matched?: string[];
    missing?: string[];
    parity_passed?: boolean;
  };
  security_findings: Array<{
    severity: string;
    rule: string;
    file: string;
    line?: number;
    message: string;
    recommendation?: string;
  }>;
  raw_output: string;
  created_at: string;
}

export interface ModelSpec {
  id: string;
  provider: string;
  display_name: string;
  context_window: number;
  input_cost_per_1m: number;
  output_cost_per_1m: number;
  latency_tier: string;
  strengths: string[];
  is_local: boolean;
}

export interface ProviderCredentialView {
  provider: string;
  key_hint: string;
  base_url: string | null;
  default_model: string | null;
  is_enabled: boolean;
  updated_at: string;
}

class ApiClient {
  private getToken(): string | null {
    if (typeof window === "undefined") return null;
    return localStorage.getItem("rustify_token");
  }

  private async request<T>(path: string, init: RequestInit = {}): Promise<T> {
    const token = this.getToken();
    const headers = new Headers(init.headers);
    if (token) headers.set("Authorization", `Bearer ${token}`);
    if (!(init.body instanceof FormData) && !headers.has("Content-Type")) {
      headers.set("Content-Type", "application/json");
    }

    const res = await fetch(`${API_BASE}${path}`, { ...init, headers });
    if (!res.ok) {
      let msg = `Request failed (${res.status})`;
      try {
        const err = await res.json();
        msg = err?.error?.message || err?.detail || msg;
      } catch {
        // ignore parse failure
      }
      throw new Error(msg);
    }
    return res.json() as Promise<T>;
  }

  register(payload: { email: string; password: string; name: string; tenant_name?: string }) {
    return this.request<{ token: string; user: { name: string; email: string }; tenant: { name: string }; role: string }>(
      "/api/v1/auth/register",
      { method: "POST", body: JSON.stringify(payload) }
    );
  }

  login(payload: { email: string; password: string }) {
    return this.request<{ token: string; user: { name: string; email: string }; tenant: { name: string }; role: string }>(
      "/api/v1/auth/login",
      { method: "POST", body: JSON.stringify(payload) }
    );
  }

  me() {
    return this.request<{ user: { name: string; email: string }; tenant: { name: string }; role: string }>("/api/v1/auth/me");
  }

  listProjects() {
    return this.request<Project[]>("/api/v1/projects");
  }

  createProject(payload: { name: string; description?: string; target_crates?: string[] }) {
    return this.request<Project>("/api/v1/projects", {
      method: "POST",
      body: JSON.stringify(payload),
    });
  }

  getProject(id: string) {
    return this.request<{
      project: Project;
      latest_repository: Repository | null;
      migration_runs: MigrationRun[];
    }>(`/api/v1/projects/${id}`);
  }

  importGit(projectId: string, payload: { provider: string; repo_url: string; branch?: string }) {
    return this.request<Repository>(`/api/v1/projects/${projectId}/import/git`, {
      method: "POST",
      body: JSON.stringify(payload),
    });
  }

  importZip(projectId: string, file: File) {
    const fd = new FormData();
    fd.append("file", file);
    return this.request<Repository>(`/api/v1/projects/${projectId}/import/zip`, {
      method: "POST",
      body: fd,
    });
  }

  listFiles(projectId: string, runId?: string | null) {
    const qs = runId ? `?run_id=${encodeURIComponent(runId)}` : "";
    return this.request<{ source_files: string[]; target_files: string[]; latest_run_id: string | null }>(
      `/api/v1/projects/${projectId}/files${qs}`
    );
  }

  readFile(projectId: string, scope: "source" | "target", path: string, runId?: string) {
    const qs = new URLSearchParams({ scope, path });
    if (runId) qs.set("run_id", runId);
    return this.request<{ scope: string; path: string; content: string }>(
      `/api/v1/projects/${projectId}/files/content?${qs.toString()}`
    );
  }

  startMigration(
    projectId: string,
    payload: {
      routing_mode: "auto" | "manual";
      manual_model?: string;
      target_crates: string[];
      max_repair_attempts: number;
      require_human_approval: boolean;
      parent_run_id?: string;
    }
  ) {
    return this.request<MigrationRun>(`/api/v1/projects/${projectId}/migrations`, {
      method: "POST",
      body: JSON.stringify(payload),
    });
  }

  getMigration(runId: string) {
    return this.request<{
      run: MigrationRun;
      ir_document: Record<string, unknown> | null;
      logs: AgentLog[];
      validation_report: ValidationReport | null;
      artifacts: Array<{
        target_path: string;
        source_paths: string[];
        trace_ids: string[];
        sha256: string;
        size_bytes: number;
      }>;
    }>(`/api/v1/migrations/${runId}`);
  }

  approveMigration(runId: string, approved: boolean, feedback?: string) {
    return this.request<MigrationRun>(`/api/v1/migrations/${runId}/approve`, {
      method: "POST",
      body: JSON.stringify({ approved, feedback }),
    });
  }

  validateMigration(runId: string) {
    return this.request<ValidationReport>(`/api/v1/migrations/${runId}/validate`, {
      method: "POST",
    });
  }

  createGithubPr(
    runId: string,
    payload: { owner: string; repo: string; base_branch: string; branch_name: string; title: string; body: string }
  ) {
    return this.request<{ pr_number: number; html_url: string; branch_name: string }>(
      `/api/v1/migrations/${runId}/export/github-pr`,
      { method: "POST", body: JSON.stringify(payload) }
    );
  }

  listModels() {
    return this.request<{ providers: string[]; models: ModelSpec[] }>("/api/v1/llm/models");
  }

  listCredentials() {
    return this.request<ProviderCredentialView[]>("/api/v1/llm/credentials");
  }

  upsertCredential(payload: {
    provider: string;
    api_key: string;
    base_url?: string;
    default_model?: string;
    is_enabled?: boolean;
  }) {
    return this.request<ProviderCredentialView>("/api/v1/llm/credentials", {
      method: "PUT",
      body: JSON.stringify(payload),
    });
  }

  deleteCredential(provider: string) {
    return this.request<{ deleted: string }>(`/api/v1/llm/credentials/${provider}`, {
      method: "DELETE",
    });
  }

  usageAnalytics() {
    return this.request<{
      total_calls: number;
      total_tokens: number;
      total_cost_usd: number;
      breakdown: Array<{
        provider: string;
        model: string;
        total_tokens: number;
        cost_usd: number;
        avg_latency_ms: number;
      }>;
    }>("/api/v1/llm/analytics");
  }
}

export const api = new ApiClient();
