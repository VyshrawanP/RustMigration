"use client";

import React, { useMemo } from "react";
import {
  Background,
  Controls,
  Edge,
  Node,
  ReactFlow,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";

interface Props {
  irDocument: Record<string, unknown> | null;
  dependencyMapping: {
    mappings?: Array<{
      source_package: string;
      rust_crate: string;
      crate_version: string;
    }>;
  } | null;
}

export function ArchitectureGraph({ irDocument, dependencyMapping }: Props) {
  const { nodes, edges } = useMemo(() => {
    const outNodes: Node[] = [];
    const outEdges: Edge[] = [];

    const modules = (irDocument?.modules as Array<{ path: string; language: string }> | undefined) ?? [];
    const mappings = dependencyMapping?.mappings ?? [];

    modules.slice(0, 10).forEach((m, idx) => {
      outNodes.push({
        id: `src:${m.path}`,
        position: { x: 40, y: 40 + idx * 78 },
        data: { label: `${m.path} (${m.language})` },
        style: {
          background: "#18181b",
          color: "#e4e4e7",
          border: "1px solid #3f3f46",
          fontSize: 12,
          fontFamily: "monospace",
          borderRadius: 6,
          padding: 8,
        },
      });
    });

    mappings.slice(0, 10).forEach((dep, idx) => {
      const targetId = `crate:${dep.rust_crate}`;
      if (!outNodes.some((n) => n.id === targetId)) {
        outNodes.push({
          id: targetId,
          position: { x: 440, y: 40 + idx * 78 },
          data: { label: `${dep.rust_crate} ${dep.crate_version}` },
          style: {
            background: "#271409",
            color: "#fdba74",
            border: "1px solid #c2410c",
            fontSize: 12,
            fontFamily: "monospace",
            borderRadius: 6,
            padding: 8,
          },
        });
      }
      if (modules[0]) {
        outEdges.push({
          id: `e:${dep.source_package}->${dep.rust_crate}`,
          source: `src:${modules[0].path}`,
          target: targetId,
          label: dep.source_package,
          animated: true,
          style: { stroke: "#f97316" },
        });
      }
    });

    const rawEdges = (irDocument?.dependency_edges as Array<{ source_module: string; target_module: string }> | undefined) ?? [];
    rawEdges.slice(0, 12).forEach((edge, i) => {
      const srcId = `src:${edge.source_module}`;
      const dstId = `src:${edge.target_module}`;
      if (outNodes.some((n) => n.id === srcId) && outNodes.some((n) => n.id === dstId)) {
        outEdges.push({
          id: `mod-edge-${i}`,
          source: srcId,
          target: dstId,
          style: { stroke: "#52525b" },
        });
      }
    });

    return { nodes: outNodes, edges: outEdges };
  }, [irDocument, dependencyMapping]);

  if (nodes.length === 0) {
    return (
      <div className="flex h-80 items-center justify-center rounded-lg border border-dashed border-zinc-800 text-sm text-zinc-500">
        Import a repository and start a migration run to populate the architecture & dependency graph.
      </div>
    );
  }

  return (
    <div className="h-[460px] w-full overflow-hidden rounded-lg border border-zinc-800 bg-zinc-950">
      <ReactFlow nodes={nodes} edges={edges} fitView>
        <Background color="#27272a" gap={18} />
        <Controls />
      </ReactFlow>
    </div>
  );
}
