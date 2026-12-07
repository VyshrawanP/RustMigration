import http from "node:http";
import https from "node:https";
import { Readable } from "node:stream";
import type { ReadableStream as WebReadableStream } from "node:stream/web";
import { NextRequest } from "next/server";

export const dynamic = "force-dynamic";
export const runtime = "nodejs";

function getBackendBaseUrl(): string {
  return (
    process.env.BACKEND_INTERNAL_URL ||
    process.env.NEXT_PUBLIC_API_URL ||
    "http://localhost:8080"
  ).replace(/\/$/, "");
}

async function proxyRequest(
  req: NextRequest,
  context: { params: Promise<{ path: string[] }> }
): Promise<Response> {
  const { path } = await context.params;
  const targetUrl = new URL(`${getBackendBaseUrl()}/api/${path.join("/")}${req.nextUrl.search}`);
  const client = targetUrl.protocol === "https:" ? https : http;

  const outHeaders: Record<string, string> = {};
  for (const [key, value] of req.headers.entries()) {
    const lower = key.toLowerCase();
    if (lower === "host" || lower === "connection" || lower === "expect") {
      continue;
    }
    outHeaders[key] = value;
  }

  return new Promise<Response>((resolve) => {
    const proxyReq = client.request(
      targetUrl,
      {
        method: req.method,
        headers: outHeaders,
      },
      (proxyRes) => {
        const respHeaders = new Headers();
        for (const [key, value] of Object.entries(proxyRes.headers)) {
          if (!value) continue;
          const lower = key.toLowerCase();
          if (lower === "transfer-encoding" || lower === "connection") {
            continue;
          }
          if (Array.isArray(value)) {
            value.forEach((v) => respHeaders.append(key, v));
          } else {
            respHeaders.set(key, value);
          }
        }

        const webStream = Readable.toWeb(proxyRes) as unknown as globalThis.ReadableStream;
        resolve(
          new Response(webStream, {
            status: proxyRes.statusCode || 502,
            statusText: proxyRes.statusMessage || "",
            headers: respHeaders,
          })
        );
      }
    );

    proxyReq.setTimeout(0);

    proxyReq.on("error", (err) => {
      console.error(`[api-proxy] ${req.method} ${targetUrl.toString()} failed:`, err.message);
      resolve(
        Response.json(
          {
            error: {
              code: "proxy_error",
              message: `Failed connecting to Rust backend (${targetUrl.toString()}): ${err.message}`,
            },
          },
          { status: 502 }
        )
      );
    });

    const hasBody = req.method !== "GET" && req.method !== "HEAD";
    if (hasBody && req.body) {
      const nodeBody = Readable.fromWeb(req.body as unknown as WebReadableStream);
      nodeBody.on("error", (err) => {
        proxyReq.destroy(err);
      });
      nodeBody.pipe(proxyReq);
    } else {
      proxyReq.end();
    }
  });
}

export const GET = proxyRequest;
export const POST = proxyRequest;
export const PUT = proxyRequest;
export const PATCH = proxyRequest;
export const DELETE = proxyRequest;
export const OPTIONS = proxyRequest;
