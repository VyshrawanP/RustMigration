import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "Rustify — AI Multi-LLM Code Migration Platform",
  description: "Migrate Python, JavaScript, and TypeScript applications into compiled, validated Rust.",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className="dark">
      <body className="min-h-screen bg-zinc-950 text-zinc-100 antialiased">{children}</body>
    </html>
  );
}
