import { auth } from "@clerk/nextjs/server";
import { NextResponse } from "next/server";

export const dynamic = "force-dynamic";

export async function GET(req: Request) {
  const { userId, getToken } = await auth();
  if (!userId) {
    return NextResponse.json({ error: "unauthorized" }, { status: 401 });
  }

  const url = new URL(req.url);
  const template = url.searchParams.get("template") ?? "";
  const name = url.searchParams.get("name");

  const base = process.env.BACKEND_BASE_URL ?? "http://localhost:8080";
  const token = await getToken(template ? { template } : undefined);
  if (!token) {
    return NextResponse.json({ error: "no_token" }, { status: 401 });
  }

  const res = await fetch(`${base}/auth/collector-token`, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      Authorization: `Bearer ${token}`
    },
    body: JSON.stringify({ name: name?.trim() ? name : null })
  });

  const body = await res.text();
  return new NextResponse(body, {
    status: res.status,
    headers: { "content-type": res.headers.get("content-type") ?? "application/json" }
  });
}
