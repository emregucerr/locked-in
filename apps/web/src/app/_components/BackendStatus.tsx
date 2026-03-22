"use client";

import { useEffect, useState } from "react";

type Health = { ok: boolean; detail?: string };

export default function BackendStatus() {
  const [health, setHealth] = useState<Health | null>(null);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const res = await fetch("/api/backend/health");
        const json = (await res.json()) as Health;
        if (!cancelled) setHealth(json);
      } catch (e) {
        if (!cancelled) setErr(String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  if (err) return <pre>{err}</pre>;
  if (!health) return <p className="muted">Checking…</p>;

  return <pre>{JSON.stringify(health, null, 2)}</pre>;
}

