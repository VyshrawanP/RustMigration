"use client";

import React, { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { useParams } from "next/navigation";
import {
  API_BASE,
  AgentLog,
  MigrationRun,
  ModelSpec,
  Project,
  Repository,
  ValidationReport,
  api,
} from "@/lib/api";
import { Badge, Button, Card } from "@/components/ui/primitives";
import { ArchitectureGraph } from "@/components/workspace/ArchitectureGraph";
import { SideBySideEditor } from "@/components/workspace/SideBySideEditor";
import {
  Activity,
  AlertTriangle,
  ArrowLeft,
  CheckCircle2,
  Code2,
  Download,
  GitPullRequest,
  Network,
  Play,
  ShieldAlert,
  Upload,
} from "lucide-react";

type WorkspaceTab = "overview" | "editor" | "architecture" | "logs" | "validation" | "export";

export default function ProjectWorkspacePage() {
  const params = useParams<{ id: string }>();
  const projectId = params.id;

  const [tab, setTab] = useState<WorkspaceTab>("overview");
  const [project, setProject] = useState<Project | null>(null);
  const [repo, setRepo] = useState<Repository | null>(null);
  const [runs, setRuns] = useState<MigrationRun[]>([]);
  const [activeRunId, setActiveRunId] = useState<string | null>(null);

  const [runDetail, setRunDetail] = useState<{
    run: MigrationRun;
    ir_document: Record<string, unknown> | null;
    logs: AgentLog[];
    validation_report: ValidationReport | null;
    artifacts: Array<{ target_path: string; source_paths: string[]; trace_ids: string[] }>;
  } | null>(null);

  // Repo importer
  const [gitProvider, setGitProvider] = useState("github");
  const [gitUrl, setGitUrl] = useState("");
  const [gitBranch, setGitBranch] = useState("");
  const [statusBanner, setStatusBanner] = useState<string | null>(null);

  // Migration launcher
  const [routingMode, setRoutingMode] = useState<"auto" | "manual">("auto");
  const [manualModel, setManualModel] = useState("");
  const [models, setModels] = useState<ModelSpec[]>([]);
  const [requireApproval, setRequireApproval] = useState(true);
  const [maxRepair, setMaxRepair] = useState(3);
  const [parentRunId, setParentRunId] = useState<string>("");

  // Codebase explorer
  const [sourceFiles, setSourceFiles] = useState<string[]>([]);
  const [targetFiles, setTargetFiles] = useState<string[]>([]);
  const [selectedSource, setSelectedSource] = useState<string | null>(null);
  const [sourceContent, setSourceContent] = useState("");
  const [selectedTarget, setSelectedTarget] = useState<string | null>(null);
  const [targetContent, setTargetContent] = useState("");

  // GitHub PR export
  const [prOwner, setPrOwner] = useState("");
  const [prRepo, setPrRepo] = useState("");
  const [prBase, setPrBase] = useState("main");
  const [prBranch, setPrBranch] = useState("rustify/migrated-rust");
  const [prTitle, setPrTitle] = useState("feat: Rustify automated Rust migration");
  const [prUrl, setPrUrl] = useState<string | null>(null);

  const refreshProject = useCallback(async () => {
    try {
      const [data, files] = await Promise.all([
        api.getProject(projectId),
        api.listFiles(projectId, activeRunId),
      ]);
      setProject(data.project);
      setRepo(data.latest_repository);
      setRuns(data.migration_runs);
      setSourceFiles(files.source_files);
      setTargetFiles(files.target_files);

      if (!activeRunId && data.migration_runs.length > 0) {
        setActiveRunId(data.migration_runs[0].id);
      }
    } catch (err) {
      setStatusBanner((err as Error).message);
    }
  }, [projectId, activeRunId]);

  const refreshRunDetail = useCallback(async (rid: string) => {
    try {
      const detail = await api.getMigration(rid);
      setRunDetail(detail);
    } catch (err) {
      setStatusBanner((err as Error).message);
    }
  }, []);

  useEffect(() => {
    void refreshProject();
    api.listModels().then((m) => setModels(m.models)).catch(() => {});
  }, [refreshProject]);

  useEffect(() => {
    if (!activeRunId) return;
    void refreshRunDetail(activeRunId);
  }, [activeRunId, refreshRunDetail]);

  const activeStatus = runDetail?.run.status;
  useEffect(() => {
    if (!activeRunId) return;
    if (
      activeStatus === "completed" ||
      activeStatus === "failed" ||
      activeStatus === "cancelled" ||
      activeStatus === "awaiting_approval"
    ) {
      return;
    }
    const interval = setInterval(() => {
      void refreshRunDetail(activeRunId);
      void refreshProject();
    }, 3000);
    return () => clearInterval(interval);
  }, [activeRunId, activeStatus, refreshRunDetail, refreshProject]);

  const openSourceFile = useCallback(
    async (path: string) => {
      try {
        setSelectedSource(path);
        const res = await api.readFile(projectId, "source", path);
        setSourceContent(res.content);
      } catch (err) {
        setStatusBanner((err as Error).message);
      }
    },
    [projectId]
  );

  const openTargetFile = useCallback(
    async (path: string) => {
      try {
        setSelectedTarget(path);
        const res = await api.readFile(projectId, "target", path, activeRunId || undefined);
        setTargetContent(res.content);
      } catch (err) {
        setStatusBanner((err as Error).message);
      }
    },
    [projectId, activeRunId]
  );

  useEffect(() => {
    if (!selectedSource && sourceFiles.length > 0) {
      void openSourceFile(sourceFiles[0]);
    }
  }, [selectedSource, sourceFiles, openSourceFile]);

  useEffect(() => {
    if (!selectedTarget && targetFiles.length > 0) {
      const preferred =
        targetFiles.find((f) => f === "src/main.rs") ||
        targetFiles.find((f) => f.endsWith(".rs")) ||
        targetFiles[0];
      void openTargetFile(preferred);
    }
  }, [selectedTarget, targetFiles, openTargetFile]);

  const handleGitImport = async (e: React.FormEvent) => {
    e.preventDefault();
    setStatusBanner(null);
    try {
      const r = await api.importGit(projectId, {
        provider: gitProvider,
        repo_url: gitUrl,
        branch: gitBranch || undefined,
      });
      setRepo(r);
      setStatusBanner(`Cloned ${r.file_count} files safely without executing repo scripts.`);
      await refreshProject();
    } catch (err) {
      setStatusBanner((err as Error).message);
    }
  };

  const handleZipUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const sizeMb = (file.size / (1024 * 1024)).toFixed(2);
    setStatusBanner(`Uploading ${file.name} (${sizeMb} MB) and scanning with Tree-sitter...`);
    try {
      const r = await api.importZip(projectId, file);
      setRepo(r);
      setStatusBanner(`Extracted ${r.file_count} files safely.`);
      await refreshProject();
    } catch (err) {
      setStatusBanner(`ZIP upload failed (${sizeMb} MB): ${(err as Error).message}`);
    } finally {
      e.target.value = "";
    }
  };

  const handleStartMigration = async () => {
    setStatusBanner(null);
    try {
      const run = await api.startMigration(projectId, {
        routing_mode: routingMode,
        manual_model: routingMode === "manual" ? manualModel : undefined,
        target_crates: project?.target_crates || ["axum", "tokio", "serde", "sqlx", "reqwest"],
        max_repair_attempts: maxRepair,
        require_human_approval: requireApproval,
        parent_run_id: parentRunId || undefined,
      });
      setActiveRunId(run.id);
      setSelectedTarget(null);
      setTargetContent("");
      setTab("logs");
      await refreshProject();
    } catch (err) {
      setStatusBanner((err as Error).message);
    }
  };

  const activeArtifact = runDetail?.artifacts.find((a) => a.target_path === selectedTarget);

  return (
    <div className="min-h-screen">
      <header className="border-b border-zinc-800 bg-zinc-950/90 px-6 py-3">
        <div className="mx-auto flex max-w-7xl items-center justify-between">
          <div className="flex items-center gap-4">
            <Link href="/" className="text-zinc-400 hover:text-zinc-100">
              <ArrowLeft className="h-4 w-4" />
            </Link>
            <div>
              <div className="flex items-center gap-2">
                <h1 className="font-mono text-base font-semibold">{project?.name || "Project"}</h1>
                {runDetail?.run && (
                  <Badge
                    variant={
                      runDetail.run.status === "completed"
                        ? "success"
                        : runDetail.run.status === "failed"
                        ? "error"
                        : "rust"
                    }
                  >
                    {runDetail.run.status} · {runDetail.run.current_stage}
                  </Badge>
                )}
              </div>
              <p className="text-xs text-zinc-400">{project?.description}</p>
            </div>
          </div>

          <div className="flex flex-wrap gap-1.5">
            {(
              [
                ["overview", "Import & Run", Upload],
                ["editor", "Side-by-Side Code", Code2],
                ["architecture", "Architecture", Network],
                ["logs", "Agent Logs", Activity],
                ["validation", "Validation & Security", CheckCircle2],
                ["export", "Export & PR", GitPullRequest],
              ] as const
            ).map(([key, label, Icon]) => (
              <Button
                key={key}
                variant={tab === key ? "secondary" : "ghost"}
                onClick={() => setTab(key)}
              >
                <Icon className="h-3.5 w-3.5" />
                {label}
              </Button>
            ))}
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-7xl space-y-6 px-6 py-6">
        {statusBanner && (
          <div className="rounded border border-orange-800/70 bg-orange-950/40 px-4 py-2 text-xs text-orange-200">
            {statusBanner}
          </div>
        )}

        {runDetail?.run.status === "failed" && runDetail.run.error_message && (
          <Card className="border-red-800/70 bg-red-950/30">
            <h3 className="text-sm font-semibold text-red-300">Migration Run Failed</h3>
            <p className="mt-1 font-mono text-xs text-red-200">{runDetail.run.error_message}</p>
          </Card>
        )}

        {runDetail?.run.status === "awaiting_approval" && (
          <Card className="border-amber-700/70 bg-amber-950/20">
            <div className="flex flex-col justify-between gap-4 md:flex-row md:items-center">
              <div>
                <h3 className="flex items-center gap-2 text-sm font-semibold text-amber-300">
                  <AlertTriangle className="h-4 w-4" />
                  Human Approval Required Before Code Generation
                </h3>
                <p className="mt-1 text-xs text-zinc-300">
                  {runDetail.run.plan_summary?.approval_reason ||
                    "Review the planned target crate layout and architecture before proceeding."}
                </p>
              </div>
              <div className="flex gap-2">
                <Button
                  variant="danger"
                  onClick={async () => {
                    try {
                      await api.approveMigration(runDetail.run.id, false, "Rejected in workspace");
                      await refreshRunDetail(runDetail.run.id);
                    } catch (err) {
                      setStatusBanner((err as Error).message);
                    }
                  }}
                >
                  Reject
                </Button>
                <Button
                  onClick={async () => {
                    try {
                      await api.approveMigration(runDetail.run.id, true, "Approved by engineer");
                      await refreshRunDetail(runDetail.run.id);
                      await refreshProject();
                    } catch (err) {
                      setStatusBanner((err as Error).message);
                    }
                  }}
                >
                  Approve & Generate Rust
                </Button>
              </div>
            </div>
          </Card>
        )}

        {tab === "overview" && (
          <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
            <Card>
              <h2 className="text-sm font-semibold">1. Import Source Repository</h2>
              <p className="mt-1 text-xs text-zinc-400">
                Git hooks disabled; archives checked for ZipSlip; static Tree-sitter scan only.
              </p>

              <form onSubmit={handleGitImport} className="mt-4 space-y-3">
                <div className="grid grid-cols-3 gap-2">
                  <select
                    value={gitProvider}
                    onChange={(e) => setGitProvider(e.target.value)}
                    className="rounded border border-zinc-700 bg-zinc-950 px-2 py-2 text-xs"
                  >
                    <option value="github">GitHub</option>
                    <option value="gitlab">GitLab</option>
                    <option value="bitbucket">Bitbucket</option>
                  </select>
                  <input
                    required
                    value={gitUrl}
                    onChange={(e) => setGitUrl(e.target.value)}
                    placeholder="https://github.com/org/repo"
                    className="col-span-2 rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-xs"
                  />
                </div>
                <div className="flex gap-2">
                  <input
                    value={gitBranch}
                    onChange={(e) => setGitBranch(e.target.value)}
                    placeholder="branch (optional)"
                    className="flex-1 rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-xs"
                  />
                  <Button type="submit">Clone Repository</Button>
                </div>
              </form>

              <div className="mt-4 border-t border-zinc-800 pt-4">
                <label className="block text-xs text-zinc-400">
                  Or upload a ZIP archive (max 1 GB; <span className="font-mono">node_modules</span>,{" "}
                  <span className="font-mono">.venv</span>, <span className="font-mono">.git</span>{" "}
                  are skipped automatically)
                </label>
                <input
                  type="file"
                  accept=".zip"
                  onChange={handleZipUpload}
                  className="mt-2 block w-full text-xs text-zinc-400 file:mr-3 file:rounded file:border-0 file:bg-zinc-800 file:px-3 file:py-1.5 file:text-xs file:text-zinc-200"
                />
              </div>

              {repo && (
                <div className="mt-4 rounded border border-zinc-800 bg-zinc-950 p-3 text-xs">
                  <div className="font-mono text-zinc-200">
                    Latest Import: {repo.source_type.toUpperCase()} · {repo.file_count} files (
                    {(repo.total_bytes / 1024).toFixed(1)} KB)
                  </div>
                  <div className="mt-2 flex flex-wrap gap-1.5">
                    {Object.entries(repo.detected_languages || {}).map(([lang, count]) => (
                      <Badge key={lang} variant="success">
                        {lang}: {count}
                      </Badge>
                    ))}
                    {(repo.unsupported_languages || []).map((u) => (
                      <Badge key={u} variant="warn">
                        unsupported: {u}
                      </Badge>
                    ))}
                  </div>
                </div>
              )}
            </Card>

            <Card>
              <h2 className="text-sm font-semibold">2. Configure & Launch LangGraph Migration</h2>
              <div className="mt-4 space-y-3 text-xs">
                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="block text-zinc-400">Model Routing</label>
                    <select
                      value={routingMode}
                      onChange={(e) => setRoutingMode(e.target.value as "auto" | "manual")}
                      className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2.5 py-2"
                    >
                      <option value="auto">Auto (Task, Cost & Context Router)</option>
                      <option value="manual">Manual Model Selection</option>
                    </select>
                  </div>
                  {routingMode === "manual" && (
                    <div>
                      <label className="block text-zinc-400">Model</label>
                      <select
                        value={manualModel}
                        onChange={(e) => setManualModel(e.target.value)}
                        className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2.5 py-2 font-mono"
                      >
                        <option value="">Select model...</option>
                        {models.map((m) => (
                          <option key={m.id} value={m.id}>
                            {m.display_name} ({m.provider})
                          </option>
                        ))}
                      </select>
                    </div>
                  )}
                </div>

                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="block text-zinc-400">Max Compiler Repair Retries</label>
                    <input
                      type="number"
                      min={0}
                      max={8}
                      value={maxRepair}
                      onChange={(e) => setMaxRepair(Number(e.target.value))}
                      className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono"
                    />
                  </div>
                  <div>
                    <label className="block text-zinc-400">Incremental Base Run (optional)</label>
                    <select
                      value={parentRunId}
                      onChange={(e) => setParentRunId(e.target.value)}
                      className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-2.5 py-2 font-mono"
                    >
                      <option value="">Fresh full migration</option>
                      {runs.map((r) => (
                        <option key={r.id} value={r.id}>
                          {r.id.slice(0, 8)} ({r.status})
                        </option>
                      ))}
                    </select>
                  </div>
                </div>

                <label className="flex items-center gap-2 pt-1 text-zinc-300">
                  <input
                    type="checkbox"
                    checked={requireApproval}
                    onChange={(e) => setRequireApproval(e.target.checked)}
                  />
                  Require human approval after migration planning
                </label>

                <Button onClick={handleStartMigration} disabled={!repo} className="w-full">
                  <Play className="h-4 w-4" />
                  Start 9-Agent Migration Pipeline
                </Button>
              </div>

              {runs.length > 0 && (
                <div className="mt-5 border-t border-zinc-800 pt-4">
                  <h3 className="text-xs font-semibold uppercase tracking-wider text-zinc-400">
                    Migration History ({runs.length})
                  </h3>
                  <div className="mt-2 max-h-40 space-y-1.5 overflow-y-auto">
                    {runs.map((r) => (
                      <button
                        key={r.id}
                        onClick={() => {
                          setActiveRunId(r.id);
                          setSelectedTarget(null);
                          setTargetContent("");
                        }}
                        className={`flex w-full items-center justify-between rounded border px-3 py-1.5 text-left font-mono text-xs ${
                          activeRunId === r.id
                            ? "border-orange-600 bg-orange-950/30"
                            : "border-zinc-800 bg-zinc-950"
                        }`}
                      >
                        <span>{r.id.slice(0, 8)} · {r.current_stage}</span>
                        <Badge>{r.status}</Badge>
                      </button>
                    ))}
                  </div>
                </div>
              )}
            </Card>
          </div>
        )}

        {tab === "editor" && (
          <div className="space-y-4">
            <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
              <Card>
                <div className="mb-2 text-xs font-semibold uppercase tracking-wider text-zinc-400">
                  Source Files ({sourceFiles.length})
                </div>
                <div className="max-h-36 space-y-1 overflow-y-auto font-mono text-xs">
                  {sourceFiles.map((f) => (
                    <button
                      key={f}
                      onClick={() => openSourceFile(f)}
                      className={`block w-full rounded px-2 py-1 text-left ${
                        selectedSource === f ? "bg-zinc-800 text-white" : "text-zinc-400 hover:bg-zinc-900"
                      }`}
                    >
                      {f}
                    </button>
                  ))}
                </div>
              </Card>

              <Card>
                <div className="mb-2 text-xs font-semibold uppercase tracking-wider text-orange-400">
                  Generated Rust Files ({targetFiles.length})
                </div>
                <div className="max-h-36 space-y-1 overflow-y-auto font-mono text-xs">
                  {targetFiles.map((f) => (
                    <button
                      key={f}
                      onClick={() => openTargetFile(f)}
                      className={`block w-full rounded px-2 py-1 text-left ${
                        selectedTarget === f ? "bg-orange-950/60 text-orange-200" : "text-zinc-400 hover:bg-zinc-900"
                      }`}
                    >
                      {f}
                    </button>
                  ))}
                </div>
              </Card>
            </div>

            <SideBySideEditor
              sourcePath={selectedSource}
              sourceContent={sourceContent}
              targetPath={selectedTarget}
              targetContent={targetContent}
              traceIds={activeArtifact?.trace_ids || []}
            />
          </div>
        )}

        {tab === "architecture" && (
          <ArchitectureGraph
            irDocument={runDetail?.ir_document || null}
            dependencyMapping={runDetail?.run.dependency_mapping || null}
          />
        )}

        {tab === "logs" && (
          <Card>
            <h2 className="mb-3 text-sm font-semibold">LangGraph Agent Activity Stream</h2>
            <div className="max-h-[500px] space-y-2 overflow-y-auto font-mono text-xs">
              {(runDetail?.logs || []).length === 0 && (
                <p className="text-zinc-500">No agent logs yet for this run.</p>
              )}
              {(runDetail?.logs || []).map((log) => (
                <div
                  key={log.id}
                  className="rounded border border-zinc-800 bg-zinc-950 px-3 py-2"
                >
                  <div className="flex items-center justify-between text-[11px] text-zinc-400">
                    <span className="text-orange-300">{log.agent_name}</span>
                    <span>{log.stage}</span>
                  </div>
                  <div className="mt-1 text-zinc-200">{log.message}</div>
                </div>
              ))}
            </div>
          </Card>
        )}

        {tab === "validation" && (
          <div className="space-y-4">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-semibold">Deterministic Compilation, Contract & Security Report</h2>
              {activeRunId && (
                <Button
                  onClick={async () => {
                    try {
                      await api.validateMigration(activeRunId);
                      await refreshRunDetail(activeRunId);
                    } catch (err) {
                      setStatusBanner((err as Error).message);
                    }
                  }}
                >
                  Re-run Cargo Check / Clippy / Fmt / Test
                </Button>
              )}
            </div>

            {runDetail?.validation_report ? (
              <>
                <div className="grid grid-cols-2 gap-3 md:grid-cols-5">
                  {[
                    ["cargo check", runDetail.validation_report.cargo_check_passed],
                    ["cargo clippy", runDetail.validation_report.cargo_clippy_passed],
                    ["cargo fmt", runDetail.validation_report.cargo_fmt_passed],
                    ["cargo test", runDetail.validation_report.cargo_test_passed],
                    ["API Parity", runDetail.validation_report.behavioral_equivalence_passed],
                  ].map(([label, ok]) => (
                    <Card key={String(label)}>
                      <div className="font-mono text-xs text-zinc-400">{label}</div>
                      <div className="mt-1">
                        <Badge variant={ok ? "success" : "error"}>
                          {ok ? "PASSED" : runDetail.validation_report?.tools_available ? "FAILED" : "UNAVAILABLE"}
                        </Badge>
                      </div>
                    </Card>
                  ))}
                </div>

                <Card>
                  <h3 className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-zinc-400">
                    <ShieldAlert className="h-4 w-4 text-orange-400" />
                    Security Findings ({runDetail.validation_report.security_findings.length})
                  </h3>
                  <div className="mt-3 space-y-2">
                    {runDetail.validation_report.security_findings.map((f, idx) => (
                      <div key={idx} className="rounded border border-zinc-800 bg-zinc-950 p-2.5 text-xs">
                        <div className="flex items-center gap-2">
                          <Badge variant={f.severity === "critical" || f.severity === "high" ? "error" : "warn"}>
                            {f.severity}
                          </Badge>
                          <span className="font-mono text-zinc-200">{f.rule}</span>
                          <span className="font-mono text-zinc-500">{f.file}</span>
                        </div>
                        <p className="mt-1 text-zinc-300">{f.message}</p>
                      </div>
                    ))}
                    {runDetail.validation_report.security_findings.length === 0 && (
                      <p className="text-xs text-emerald-400">No security findings flagged.</p>
                    )}
                  </div>
                </Card>

                <Card>
                  <h3 className="text-xs font-semibold uppercase tracking-wider text-zinc-400">
                    Raw Deterministic Tool Output
                  </h3>
                  <pre className="mt-2 max-h-72 overflow-auto rounded bg-zinc-950 p-3 font-mono text-xs text-zinc-300">
                    {runDetail.validation_report.raw_output || "No output recorded."}
                  </pre>
                </Card>
              </>
            ) : (
              <Card className="text-xs text-zinc-500">
                No validation report yet. Run a migration or trigger deterministic validation above.
              </Card>
            )}
          </div>
        )}

        {tab === "export" && (
          <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
            <Card>
              <h2 className="text-sm font-semibold">Download Migrated Rust Project (ZIP)</h2>
              <p className="mt-1 text-xs text-zinc-400">
                Exports the complete Cargo workspace (`Cargo.toml`, `src/`, `tests/`).
              </p>
              <Button
                className="mt-4"
                disabled={!activeRunId || runDetail?.run.status !== "completed"}
                onClick={async () => {
                  try {
                    const token = localStorage.getItem("rustify_token");
                    const res = await fetch(`${API_BASE}/api/v1/migrations/${activeRunId}/export/zip`, {
                      headers: { Authorization: `Bearer ${token}` },
                    });
                    if (!res.ok) {
                      throw new Error(`ZIP export failed (${res.status})`);
                    }
                    const blob = await res.blob();
                    const url = URL.createObjectURL(blob);
                    const a = document.createElement("a");
                    a.href = url;
                    a.download = "rustify-migrated.zip";
                    a.click();
                    URL.revokeObjectURL(url);
                  } catch (err) {
                    setStatusBanner((err as Error).message);
                  }
                }}
              >
                <Download className="h-4 w-4" />
                Download Rust ZIP
              </Button>
            </Card>

            <Card>
              <h2 className="text-sm font-semibold">Create GitHub Pull Request</h2>
              <p className="mt-1 text-xs text-zinc-400">
                Requires a GitHub PAT configured in LLM & Integrations. Original repositories are never modified without explicit PR action.
              </p>
              <div className="mt-4 space-y-2.5 text-xs">
                <div className="grid grid-cols-2 gap-2">
                  <input
                    value={prOwner}
                    onChange={(e) => setPrOwner(e.target.value)}
                    placeholder="GitHub owner"
                    className="rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono"
                  />
                  <input
                    value={prRepo}
                    onChange={(e) => setPrRepo(e.target.value)}
                    placeholder="Repository name"
                    className="rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono"
                  />
                </div>
                <div className="grid grid-cols-2 gap-2">
                  <input
                    value={prBase}
                    onChange={(e) => setPrBase(e.target.value)}
                    placeholder="Base branch (main)"
                    className="rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono"
                  />
                  <input
                    value={prBranch}
                    onChange={(e) => setPrBranch(e.target.value)}
                    placeholder="New PR branch"
                    className="rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono"
                  />
                </div>
                <input
                  value={prTitle}
                  onChange={(e) => setPrTitle(e.target.value)}
                  className="w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2"
                />
                <Button
                  disabled={!activeRunId || !prOwner || !prRepo}
                  onClick={async () => {
                    if (!activeRunId) return;
                    try {
                      const res = await api.createGithubPr(activeRunId, {
                        owner: prOwner,
                        repo: prRepo,
                        base_branch: prBase,
                        branch_name: prBranch,
                        title: prTitle,
                        body: "Automated Rust migration generated and validated by Rustify.",
                      });
                      setPrUrl(res.html_url);
                    } catch (err) {
                      setStatusBanner((err as Error).message);
                    }
                  }}
                >
                  <GitPullRequest className="h-4 w-4" />
                  Open GitHub PR
                </Button>
                {prUrl && (
                  <p className="text-emerald-400">
                    PR created:{" "}
                    <a href={prUrl} target="_blank" rel="noreferrer" className="underline">
                      {prUrl}
                    </a>
                  </p>
                )}
              </div>
            </Card>
          </div>
        )}
      </main>
    </div>
  );
}
