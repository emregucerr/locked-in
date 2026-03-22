"use client";

import { useState } from "react";

type JobAcceptedResponse = { job_id: string; status: string };

export default function ReportLogForm() {
  const [eventsFile, setEventsFile] = useState<File | null>(null);
  const [zipFile, setZipFile] = useState<File | null>(null);
  const [windowStart, setWindowStart] = useState<string>(
    new Date(Date.now() - 15 * 60 * 1000).toISOString()
  );
  const [windowEnd, setWindowEnd] = useState<string>(new Date().toISOString());
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<any>(null);
  const [jobId, setJobId] = useState<string>("");
  const [jobStatus, setJobStatus] = useState<any>(null);

  async function submit() {
    if (!eventsFile || !zipFile) {
      setResult({ error: "Pick both events_jsonl and screenshots_zip." });
      return;
    }
    if (!windowStart || !windowEnd) {
      setResult({ error: "Set window_start and window_end." });
      return;
    }

    setBusy(true);
    setResult(null);
    setJobStatus(null);
    try {
      const fd = new FormData();
      // Backend expects RFC3339. Use ISO strings like 2026-02-06T11:35:25Z.
      fd.set("window_start", windowStart);
      fd.set("window_end", windowEnd);
      fd.set("events_jsonl", eventsFile);
      fd.set("screenshots_zip", zipFile);

      const res = await fetch("/api/backend/report-log", {
        method: "POST",
        body: fd
      });
      const json = await res.json().catch(() => null);
      setResult({ status: res.status, body: json });

      if (res.ok && json?.job_id) {
        setJobId((json as JobAcceptedResponse).job_id);
      }
    } catch (e) {
      setResult({ error: String(e) });
    } finally {
      setBusy(false);
    }
  }

  async function poll() {
    if (!jobId) return;
    setBusy(true);
    try {
      const res = await fetch(`/api/backend/job/${jobId}`, { cache: "no-store" });
      const json = await res.json().catch(() => null);
      setJobStatus({ status: res.status, body: json });
    } catch (e) {
      setJobStatus({ error: String(e) });
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="row">
      <div className="row two">
        <div>
          <label>window_start (RFC3339)</label>
          <input
            type="text"
            value={windowStart}
            onChange={(e) => setWindowStart(e.target.value)}
          />
        </div>
        <div>
          <label>window_end (RFC3339)</label>
          <input
            type="text"
            value={windowEnd}
            onChange={(e) => setWindowEnd(e.target.value)}
          />
        </div>
      </div>

      <div className="row two">
        <div>
          <label>events_jsonl</label>
          <input
            type="file"
            accept=".jsonl,.txt,application/json"
            onChange={(e) => setEventsFile(e.target.files?.[0] ?? null)}
          />
        </div>
        <div>
          <label>screenshots_zip</label>
          <input
            type="file"
            accept=".zip,application/zip"
            onChange={(e) => setZipFile(e.target.files?.[0] ?? null)}
          />
        </div>
      </div>

      <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
        <button onClick={submit} disabled={busy}>
          Send
        </button>
        <button onClick={poll} disabled={busy || !jobId}>
          Poll Job
        </button>
      </div>

      {result ? <pre>{JSON.stringify(result, null, 2)}</pre> : null}
      {jobId ? (
        <div>
          <div className="muted">job_id</div>
          <pre>{jobId}</pre>
        </div>
      ) : null}
      {jobStatus ? <pre>{JSON.stringify(jobStatus, null, 2)}</pre> : null}
    </div>
  );
}
