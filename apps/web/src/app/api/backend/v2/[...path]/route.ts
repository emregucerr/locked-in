import { auth } from "@clerk/nextjs/server";
import { NextResponse } from "next/server";

async function proxy(req: Request, paramsPromise: Promise<{ path: string[] }>) {
  const { userId, getToken } = await auth();
  if (!userId) {
    return NextResponse.json({ error: "unauthorized" }, { status: 401 });
  }

  const { path } = await paramsPromise;
  const base = process.env.BACKEND_BASE_URL ?? "http://localhost:8080";
  const url = new URL(req.url);
  const targetPath = `/${path.map(encodeURIComponent).join("/")}${url.search}`;
  const token = await getToken();

  const init: RequestInit = {
    method: req.method,
    headers: token ? { Authorization: `Bearer ${token}` } : undefined,
    cache: "no-store"
  };

  if (req.method !== "GET" && req.method !== "HEAD") {
    init.headers = {
      ...(init.headers ?? {}),
      "content-type": req.headers.get("content-type") ?? "application/json"
    };
    init.body = await req.text();
  }

  const res = await fetch(`${base}${targetPath}`, init);
  const body = await res.arrayBuffer();

  return new NextResponse(body, {
    status: res.status,
    headers: {
      "content-type": res.headers.get("content-type") ?? "application/json",
      "cache-control": "no-store"
    }
  });
}

export async function GET(
  req: Request,
  { params }: { params: Promise<{ path: string[] }> }
) {
  return proxy(req, params);
}

export async function POST(
  req: Request,
  { params }: { params: Promise<{ path: string[] }> }
) {
  return proxy(req, params);
}
