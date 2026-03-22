import { auth } from "@clerk/nextjs/server";
import { NextResponse } from "next/server";

export async function proxyBackend(req: Request, path: string) {
  const { userId, getToken } = await auth();
  if (!userId) {
    return NextResponse.json({ error: "unauthorized" }, { status: 401 });
  }

  const base = process.env.BACKEND_BASE_URL ?? "http://localhost:8080";
  const token = await getToken();
  const res = await fetch(`${base}${path}`, {
    headers: token ? { Authorization: `Bearer ${token}` } : undefined,
    cache: "no-store"
  });

  const body = await res.text();
  return new NextResponse(body, {
    status: res.status,
    headers: { "content-type": res.headers.get("content-type") ?? "application/json" }
  });
}

export function withQuery(req: Request, path: string) {
  const url = new URL(req.url);
  const query = url.searchParams.toString();
  return `${path}${query ? `?${query}` : ""}`;
}
