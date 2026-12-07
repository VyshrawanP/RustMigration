"use client";

import React, { useEffect, useState } from "react";
import Link from "next/link";
import { api, Project } from "@/lib/api";
import { Badge, Button, Card } from "@/components/ui/primitives";
import { LlmSettingsPanel } from "@/components/providers/LlmSettingsPanel";
import { Cpu, FolderGit2, KeyRound, LogOut, Plus, ShieldCheck } from "lucide-react";

const TARGET_CRATE_OPTIONS = ["axum", "tokio", "serde", "sqlx", "diesel", "reqwest"];

export default function HomePage() {
  const [token, setToken] = useState<string | null>(null);
  const [userInfo, setUserInfo] = useState<{
    user: { name: string; email: string };
    tenant: { name: string };
    role: string;
  } | null>(null);
  const [tab, setTab] = useState<"projects" | "providers">("projects");
  const [projects, setProjects] = useState<Project[]>([]);

  // Auth form
  const [authMode, setAuthMode] = useState<"login" | "register">("login");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [name, setName] = useState("");
  const [tenantName, setTenantName] = useState("");
  const [authError, setAuthError] = useState<string | null>(null);

  // Create project form
  const [projName, setProjName] = useState("");
  const [projDesc, setProjDesc] = useState("");
  const [selectedCrates, setSelectedCrates] = useState<string[]>(["axum", "tokio", "serde", "sqlx", "reqwest"]);
  const [projError, setProjError] = useState<string | null>(null);

  const loadSession = async () => {
    const t = localStorage.getItem("rustify_token");
    if (!t) return;
    setToken(t);
    try {
      const [me, list] = await Promise.all([api.me(), api.listProjects()]);
      setUserInfo(me);
      setProjects(list);
    } catch {
      localStorage.removeItem("rustify_token");
      setToken(null);
      setUserInfo(null);
    }
  };

  useEffect(() => {
    void loadSession();
  }, []);

  const handleAuth = async (e: React.FormEvent) => {
    e.preventDefault();
    setAuthError(null);
    try {
      const res =
        authMode === "register"
          ? await api.register({ email, password, name, tenant_name: tenantName || undefined })
          : await api.login({ email, password });
      localStorage.setItem("rustify_token", res.token);
      setToken(res.token);
      await loadSession();
    } catch (err) {
      setAuthError((err as Error).message);
    }
  };

  const handleCreateProject = async (e: React.FormEvent) => {
    e.preventDefault();
    setProjError(null);
    try {
      await api.createProject({ name: projName, description: projDesc, target_crates: selectedCrates });
      setProjName("");
      setProjDesc("");
      setProjects(await api.listProjects());
    } catch (err) {
      setProjError((err as Error).message);
    }
  };

  const toggleCrate = (crate: string) => {
    setSelectedCrates((prev) =>
      prev.includes(crate) ? prev.filter((c) => c !== crate) : [...prev, crate]
    );
  };

  if (!token) {
    return (
      <main className="flex min-h-screen items-center justify-center px-4">
        <div className="w-full max-w-md space-y-6">
          <div className="space-y-2 text-center">
            <div className="inline-flex items-center gap-2 rounded-full border border-orange-800/60 bg-orange-950/40 px-3 py-1 font-mono text-xs text-orange-300">
              <Cpu className="h-3.5 w-3.5" />
              LangGraph + Rust Migration Engine
            </div>
            <h1 className="text-3xl font-bold tracking-tight">Rustify</h1>
            <p className="text-sm text-zinc-400">
              Migrate Python, JavaScript, and TypeScript apps into compiled, validated Rust.
            </p>
          </div>

          <Card>
            <div className="mb-4 flex gap-2 border-b border-zinc-800 pb-3">
              <button
                onClick={() => setAuthMode("login")}
                className={`rounded px-3 py-1 text-sm font-medium ${
                  authMode === "login" ? "bg-zinc-800 text-white" : "text-zinc-400"
                }`}
              >
                Sign In
              </button>
              <button
                onClick={() => setAuthMode("register")}
                className={`rounded px-3 py-1 text-sm font-medium ${
                  authMode === "register" ? "bg-zinc-800 text-white" : "text-zinc-400"
                }`}
              >
                Create Workspace
              </button>
            </div>

            <form onSubmit={handleAuth} className="space-y-3">
              {authMode === "register" && (
                <>
                  <div>
                    <label className="block text-xs text-zinc-400">Full Name</label>
                    <input
                      required
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
                    />
                  </div>
                  <div>
                    <label className="block text-xs text-zinc-400">Workspace / Tenant Name</label>
                    <input
                      value={tenantName}
                      onChange={(e) => setTenantName(e.target.value)}
                      placeholder="Acme Engineering"
                      className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
                    />
                  </div>
                </>
              )}
              <div>
                <label className="block text-xs text-zinc-400">Email</label>
                <input
                  required
                  type="email"
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                  className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
                />
              </div>
              <div>
                <label className="block text-xs text-zinc-400">Password (min 8 chars)</label>
                <input
                  required
                  type="password"
                  minLength={8}
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
                />
              </div>
              {authError && <p className="text-xs text-red-400">{authError}</p>}
              <Button type="submit" className="w-full">
                {authMode === "login" ? "Sign In" : "Create Account & Workspace"}
              </Button>
            </form>
          </Card>
        </div>
      </main>
    );
  }

  return (
    <div className="min-h-screen">
      <header className="border-b border-zinc-800 bg-zinc-950/90 backdrop-blur">
        <div className="mx-auto flex max-w-7xl items-center justify-between px-6 py-3">
          <div className="flex items-center gap-4">
            <span className="font-mono text-lg font-bold tracking-tight text-orange-400">
              RUSTIFY
            </span>
            {userInfo && (
              <div className="flex items-center gap-2 text-xs text-zinc-400">
                <span>{userInfo.tenant.name}</span>
                <Badge>{userInfo.role}</Badge>
              </div>
            )}
          </div>

          <div className="flex items-center gap-2">
            <Button
              variant={tab === "projects" ? "secondary" : "ghost"}
              onClick={() => setTab("projects")}
            >
              <FolderGit2 className="h-4 w-4" />
              Projects
            </Button>
            <Button
              variant={tab === "providers" ? "secondary" : "ghost"}
              onClick={() => setTab("providers")}
            >
              <KeyRound className="h-4 w-4" />
              LLM & Integrations
            </Button>
            <Button
              variant="ghost"
              onClick={() => {
                localStorage.removeItem("rustify_token");
                setToken(null);
              }}
            >
              <LogOut className="h-4 w-4" />
            </Button>
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-7xl px-6 py-8">
        {tab === "providers" ? (
          <LlmSettingsPanel />
        ) : (
          <div className="grid grid-cols-1 gap-6 lg:grid-cols-3">
            <Card className="lg:col-span-1">
              <h2 className="flex items-center gap-2 text-sm font-semibold">
                <Plus className="h-4 w-4 text-orange-400" />
                New Migration Project
              </h2>
              <form onSubmit={handleCreateProject} className="mt-4 space-y-3">
                <div>
                  <label className="block text-xs text-zinc-400">Project Name</label>
                  <input
                    required
                    value={projName}
                    onChange={(e) => setProjName(e.target.value)}
                    placeholder="billing-api-python"
                    className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
                  />
                </div>
                <div>
                  <label className="block text-xs text-zinc-400">Description</label>
                  <textarea
                    rows={2}
                    value={projDesc}
                    onChange={(e) => setProjDesc(e.target.value)}
                    placeholder="FastAPI + SQLAlchemy service to Axum + SQLx"
                    className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
                  />
                </div>
                <div>
                  <label className="block text-xs text-zinc-400">Target Rust Crates</label>
                  <div className="mt-1.5 flex flex-wrap gap-1.5">
                    {TARGET_CRATE_OPTIONS.map((c) => (
                      <button
                        type="button"
                        key={c}
                        onClick={() => toggleCrate(c)}
                        className={`rounded border px-2 py-1 font-mono text-xs ${
                          selectedCrates.includes(c)
                            ? "border-orange-600 bg-orange-950/60 text-orange-200"
                            : "border-zinc-700 bg-zinc-950 text-zinc-400"
                        }`}
                      >
                        {c}
                      </button>
                    ))}
                  </div>
                </div>
                {projError && <p className="text-xs text-red-400">{projError}</p>}
                <Button type="submit" className="w-full">
                  Create Project
                </Button>
              </form>

              <div className="mt-6 rounded border border-zinc-800 bg-zinc-950/70 p-3 text-xs text-zinc-400">
                <div className="flex items-center gap-1.5 font-semibold text-zinc-200">
                  <ShieldCheck className="h-3.5 w-3.5 text-emerald-400" />
                  Supported Source Languages
                </div>
                <p className="mt-1">
                  Currently supported: <span className="font-mono text-zinc-200">Python</span>,{" "}
                  <span className="font-mono text-zinc-200">JavaScript</span>,{" "}
                  <span className="font-mono text-zinc-200">TypeScript</span>. Unsupported files
                  (Java, Go, C#, PHP, etc.) are flagged explicitly and never silently executed.
                </p>
              </div>
            </Card>

            <div className="space-y-3 lg:col-span-2">
              <h2 className="text-sm font-semibold uppercase tracking-wider text-zinc-400">
                Workspace Projects ({projects.length})
              </h2>
              {projects.length === 0 ? (
                <Card className="py-12 text-center text-sm text-zinc-500">
                  No projects yet. Create a project on the left to import a repository.
                </Card>
              ) : (
                projects.map((p) => (
                  <Link key={p.id} href={`/projects/${p.id}`} className="block">
                    <Card className="transition-colors hover:border-orange-700/70">
                      <div className="flex items-start justify-between">
                        <div>
                          <h3 className="font-mono text-base font-semibold text-zinc-100">
                            {p.name}
                          </h3>
                          <p className="mt-1 text-xs text-zinc-400">
                            {p.description || "No description"}
                          </p>
                        </div>
                        <div className="flex items-center gap-1.5">
                          {p.primary_source_language && (
                            <Badge variant="rust">{p.primary_source_language}</Badge>
                          )}
                          {(p.target_crates || []).slice(0, 3).map((c) => (
                            <Badge key={c}>{c}</Badge>
                          ))}
                        </div>
                      </div>
                    </Card>
                  </Link>
                ))
              )}
            </div>
          </div>
        )}
      </main>
    </div>
  );
}
