"use client";

import React from "react";
import dynamic from "next/dynamic";
import { Badge } from "@/components/ui/primitives";

const MonacoEditor = dynamic(() => import("@monaco-editor/react"), { ssr: false });

interface Props {
  sourcePath: string | null;
  sourceContent: string;
  targetPath: string | null;
  targetContent: string;
  traceIds: string[];
}

function detectMonacoLang(path: string | null): string {
  if (!path) return "plaintext";
  if (path.endsWith(".rs")) return "rust";
  if (path.endsWith(".py")) return "python";
  if (path.endsWith(".ts") || path.endsWith(".tsx")) return "typescript";
  if (path.endsWith(".js") || path.endsWith(".jsx")) return "javascript";
  if (path.endsWith(".toml")) return "ini";
  if (path.endsWith(".json")) return "json";
  return "plaintext";
}

export function SideBySideEditor({
  sourcePath,
  sourceContent,
  targetPath,
  targetContent,
  traceIds,
}: Props) {
  return (
    <div className="grid grid-cols-1 gap-3 lg:grid-cols-2">
      <div className="overflow-hidden rounded-lg border border-zinc-800 bg-zinc-950">
        <div className="flex items-center justify-between border-b border-zinc-800 bg-zinc-900 px-3 py-2">
          <span className="font-mono text-xs text-zinc-300">
            SOURCE: {sourcePath || "Select a source file"}
          </span>
          <Badge>{detectMonacoLang(sourcePath)}</Badge>
        </div>
        <div className="h-[460px]">
          <MonacoEditor
            height="100%"
            theme="vs-dark"
            language={detectMonacoLang(sourcePath)}
            value={sourceContent}
            options={{ readOnly: true, minimap: { enabled: false }, fontSize: 12 }}
          />
        </div>
      </div>

      <div className="overflow-hidden rounded-lg border border-zinc-800 bg-zinc-950">
        <div className="flex items-center justify-between border-b border-zinc-800 bg-zinc-900 px-3 py-2">
          <span className="font-mono text-xs text-orange-300">
            RUST TARGET: {targetPath || "Select a generated Rust file"}
          </span>
          <div className="flex items-center gap-1.5">
            {traceIds.slice(0, 2).map((t) => (
              <Badge key={t} variant="rust">
                {t}
              </Badge>
            ))}
          </div>
        </div>
        <div className="h-[460px]">
          <MonacoEditor
            height="100%"
            theme="vs-dark"
            language={detectMonacoLang(targetPath)}
            value={targetContent}
            options={{ readOnly: true, minimap: { enabled: false }, fontSize: 12 }}
          />
        </div>
      </div>
    </div>
  );
}
