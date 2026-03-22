import { NextResponse } from "next/server";

export async function GET() {
  const base = process.env.BACKEND_BASE_URL ?? "http://localhost:8080";
  try {
    const res = await fetch(`${base}/health`, { cache: "no-store" });
    if (!res.ok) {
      return NextResponse.json(
        { ok: false, detail: `backend health returned ${res.status}` },
        { status: 502 }
      );
    }
    const text = await res.text();
    return NextResponse.json({ ok: text.trim() === "ok" });
  } catch (e) {
    return NextResponse.json(
      { ok: false, detail: String(e) },
      { status: 502 }
    );
  }
}

