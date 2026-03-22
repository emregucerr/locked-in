import { auth } from "@clerk/nextjs/server";
import { NextResponse } from "next/server";

export async function POST(req: Request) {
  const { userId, getToken } = await auth();
  if (!userId) {
    return NextResponse.json({ error: "unauthorized" }, { status: 401 });
  }

  const base = process.env.BACKEND_BASE_URL ?? "http://localhost:8080";
  const token = await getToken();

  const fdIn = await req.formData();
  const fdOut = new FormData();

  // Pass through expected fields.
  for (const key of ["window_start", "window_end", "events_jsonl", "screenshots_zip"]) {
    const v = fdIn.get(key);
    if (v !== null) fdOut.set(key, v as any);
  }

  const res = await fetch(`${base}/report/log`, {
    method: "POST",
    headers: token ? { Authorization: `Bearer ${token}` } : undefined,
    body: fdOut
  });

  const body = await res.text();
  return new NextResponse(body, {
    status: res.status,
    headers: { "content-type": res.headers.get("content-type") ?? "application/json" }
  });
}

