"use client";

import { useState } from "react";

export default function LogsMe() {
  const [busy, setBusy] = useState(false);
  const [data, setData] = useState<any>(null);

  async function load() {
    setBusy(true);
    setData(null);
    try {
      const res = await fetch("/api/backend/logs/me?limit=20", { cache: "no-store" });
      const json = await res.json().catch(() => null);
      setData({ status: res.status, body: json });
    } catch (e) {
      setData({ error: String(e) });
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="row">
      <button onClick={load} disabled={busy}>
        Load My Logs
      </button>
      {data ? <pre>{JSON.stringify(data, null, 2)}</pre> : null}
    </div>
  );
}

