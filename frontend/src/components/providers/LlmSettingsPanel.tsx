"use client";

import React, { useEffect, useState } from "react";
import { api, ModelSpec, ProviderCredentialView } from "@/lib/api";
import { Badge, Button, Card } from "@/components/ui/primitives";

const PROVIDERS = [
  { id: "openai", label: "OpenAI" },
  { id: "anthropic", label: "Anthropic Claude" },
  { id: "google_gemini", label: "Google Gemini" },
  { id: "deepseek", label: "DeepSeek" },
  { id: "mistral", label: "Mistral" },
  { id: "groq", label: "Groq" },
  { id: "ollama", label: "Ollama (Local)" },
  { id: "openai_compatible", label: "OpenAI-Compatible Custom" },
  { id: "github", label: "GitHub PAT (for PR Export)" },
];

export function LlmSettingsPanel() {
  const [creds, setCreds] = useState<ProviderCredentialView[]>([]);
  const [models, setModels] = useState<ModelSpec[]>([]);
  const [analytics, setAnalytics] = useState<{
    total_calls: number;
    total_tokens: number;
    total_cost_usd: number;
    breakdown: Array<{ provider: string; model: string; total_tokens: number; cost_usd: number; avg_latency_ms: number }>;
  } | null>(null);

  const [provider, setProvider] = useState("openai");
  const [apiKey, setApiKey] = useState("");
  const [baseUrl, setBaseUrl] = useState("");
  const [defaultModel, setDefaultModel] = useState("");
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  const loadAll = async () => {
    try {
      const [c, a] = await Promise.all([api.listCredentials(), api.usageAnalytics()]);
      setCreds(c);
      setAnalytics(a);
    } catch (e) {
      setStatusMsg((e as Error).message);
    }
    try {
      const m = await api.listModels();
      setModels(m.models);
    } catch {
      // AI engine may be starting up
    }
  };

  useEffect(() => {
    void loadAll();
  }, []);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setStatusMsg(null);
    try {
      await api.upsertCredential({
        provider,
        api_key: apiKey,
        base_url: baseUrl || undefined,
        default_model: defaultModel || undefined,
        is_enabled: true,
      });
      setApiKey("");
      setStatusMsg(`Saved encrypted credential for ${provider}.`);
      await loadAll();
    } catch (err) {
      setStatusMsg((err as Error).message);
    }
  };

  return (
    <div className="space-y-6">
      <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
        <Card>
          <div className="text-xs uppercase tracking-wider text-zinc-400">LLM Calls</div>
          <div className="mt-1 font-mono text-2xl font-semibold">{analytics?.total_calls ?? 0}</div>
        </Card>
        <Card>
          <div className="text-xs uppercase tracking-wider text-zinc-400">Total Tokens</div>
          <div className="mt-1 font-mono text-2xl font-semibold">
            {(analytics?.total_tokens ?? 0).toLocaleString()}
          </div>
        </Card>
        <Card>
          <div className="text-xs uppercase tracking-wider text-zinc-400">Estimated Cost (USD)</div>
          <div className="mt-1 font-mono text-2xl font-semibold text-orange-400">
            ${(analytics?.total_cost_usd ?? 0).toFixed(4)}
          </div>
        </Card>
      </div>

      <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <Card>
          <h3 className="text-sm font-semibold text-zinc-100">Configure Encrypted Provider Credential</h3>
          <p className="mt-1 text-xs text-zinc-400">
            Keys are encrypted at rest using AES-256-GCM in the Rust backend vault.
          </p>
          <form onSubmit={handleSave} className="mt-4 space-y-3">
            <div>
              <label className="block text-xs text-zinc-400">Provider</label>
              <select
                value={provider}
                onChange={(e) => setProvider(e.target.value)}
                className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
              >
                {PROVIDERS.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.label}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="block text-xs text-zinc-400">API Key / Token</label>
              <input
                type="password"
                value={apiKey}
                onChange={(e) => setApiKey(e.target.value)}
                placeholder={provider === "ollama" ? "optional for local ollama" : "sk-..."}
                className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-sm"
              />
            </div>
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block text-xs text-zinc-400">Custom Base URL (optional)</label>
                <input
                  value={baseUrl}
                  onChange={(e) => setBaseUrl(e.target.value)}
                  placeholder="http://localhost:11434"
                  className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-xs"
                />
              </div>
              <div>
                <label className="block text-xs text-zinc-400">Default Model Override</label>
                <input
                  value={defaultModel}
                  onChange={(e) => setDefaultModel(e.target.value)}
                  placeholder="gpt-4o / qwen2.5-coder:32b"
                  className="mt-1 w-full rounded border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-xs"
                />
              </div>
            </div>
            {statusMsg && <p className="text-xs text-orange-300">{statusMsg}</p>}
            <Button type="submit">Save Encrypted Credential</Button>
          </form>
        </Card>

        <Card>
          <h3 className="text-sm font-semibold text-zinc-100">Configured Providers</h3>
          <div className="mt-3 space-y-2">
            {creds.length === 0 && (
              <p className="text-xs text-zinc-500">No provider credentials configured yet.</p>
            )}
            {creds.map((c) => (
              <div
                key={c.provider}
                className="flex items-center justify-between rounded border border-zinc-800 bg-zinc-950 px-3 py-2"
              >
                <div>
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-xs font-medium text-zinc-100">{c.provider}</span>
                    <Badge variant="success">{c.key_hint}</Badge>
                  </div>
                  {c.default_model && (
                    <div className="mt-0.5 font-mono text-[11px] text-zinc-400">{c.default_model}</div>
                  )}
                </div>
                <Button
                  variant="ghost"
                  className="text-xs text-red-400"
                  onClick={async () => {
                    await api.deleteCredential(c.provider);
                    await loadAll();
                  }}
                >
                  Remove
                </Button>
              </div>
            ))}
          </div>

          <h4 className="mt-5 text-xs font-semibold uppercase tracking-wider text-zinc-400">
            Centralized Model Registry ({models.length})
          </h4>
          <div className="mt-2 max-h-44 space-y-1.5 overflow-y-auto pr-1">
            {models.map((m) => (
              <div
                key={m.id}
                className="flex items-center justify-between rounded border border-zinc-800/80 bg-zinc-950/60 px-2.5 py-1.5 text-xs"
              >
                <span className="font-mono text-zinc-200">{m.display_name}</span>
                <span className="font-mono text-[11px] text-zinc-400">
                  {m.provider} · {(m.context_window / 1000).toFixed(0)}k · ${m.input_cost_per_1m}/1M
                </span>
              </div>
            ))}
          </div>
        </Card>
      </div>
    </div>
  );
}
