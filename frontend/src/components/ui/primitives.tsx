import React from "react";
import { clsx } from "clsx";

export function Card({
  className,
  children,
}: {
  className?: string;
  children: React.ReactNode;
}) {
  return (
    <div className={clsx("rounded-lg border border-zinc-800 bg-zinc-900/70 p-4", className)}>
      {children}
    </div>
  );
}

export function Badge({
  variant = "neutral",
  children,
}: {
  variant?: "neutral" | "success" | "warn" | "error" | "rust";
  children: React.ReactNode;
}) {
  const styles = {
    neutral: "border-zinc-700 bg-zinc-800 text-zinc-300",
    success: "border-emerald-800/70 bg-emerald-950/60 text-emerald-300",
    warn: "border-amber-800/70 bg-amber-950/60 text-amber-300",
    error: "border-red-800/70 bg-red-950/60 text-red-300",
    rust: "border-orange-700/70 bg-orange-950/60 text-orange-300",
  }[variant];

  return (
    <span className={clsx("inline-flex items-center rounded border px-2 py-0.5 font-mono text-xs", styles)}>
      {children}
    </span>
  );
}

export function Button({
  variant = "primary",
  className,
  ...props
}: React.ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "primary" | "secondary" | "danger" | "ghost";
}) {
  const styles = {
    primary: "bg-orange-600 text-white hover:bg-orange-500 disabled:opacity-50",
    secondary: "border border-zinc-700 bg-zinc-800 text-zinc-100 hover:bg-zinc-700 disabled:opacity-50",
    danger: "bg-red-600 text-white hover:bg-red-500 disabled:opacity-50",
    ghost: "text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100",
  }[variant];

  return (
    <button
      {...props}
      className={clsx(
        "inline-flex items-center justify-center gap-2 rounded-md px-3 py-1.5 text-sm font-medium transition-colors",
        styles,
        className
      )}
    />
  );
}
