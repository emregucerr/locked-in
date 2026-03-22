import { notFound } from "next/navigation";

import DailyStructuredReport from "@/app/_components/DailyStructuredReport";

type SearchParams = Promise<{ periodStart?: string }>;

export default async function DevReportPreviewPage(props: { searchParams: SearchParams }) {
  if (process.env.NODE_ENV === "production") {
    notFound();
  }

  const searchParams = await props.searchParams;
  const periodStart = searchParams.periodStart;
  if (!periodStart) {
    return (
      <main className="tracker-content tracker-clean">
        <section className="panel action-panel">
          <p className="eyebrow">Dev preview</p>
          <h1>Missing `periodStart` query parameter.</h1>
        </section>
      </main>
    );
  }

  const base = process.env.BACKEND_BASE_URL ?? "http://127.0.0.1:8080";
  const response = await fetch(`${base}/reports/daily/${encodeURIComponent(periodStart)}`, {
    cache: "no-store"
  });

  if (!response.ok) {
    return (
      <main className="tracker-content tracker-clean">
        <section className="panel action-panel">
          <p className="eyebrow">Dev preview</p>
          <h1>Failed to load report.</h1>
          <p className="error-text">HTTP {response.status}</p>
        </section>
      </main>
    );
  }

  const report = await response.json();
  if (report?.format !== "structured_v2" || !report?.content_json) {
    return (
      <main className="tracker-content tracker-clean">
        <section className="panel action-panel">
          <p className="eyebrow">Dev preview</p>
          <h1>Daily report is not in the structured format yet.</h1>
        </section>
      </main>
    );
  }

  const periodLabel = new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    year: "numeric",
    timeZone: "UTC"
  }).format(new Date(report.period_start));

  return (
    <main className="tracker-content tracker-clean">
      <DailyStructuredReport
        content={report.content_json}
        periodLabel={periodLabel}
        periodRange={`${report.period_start} - ${report.period_end}`}
        periodStart={report.period_start}
      />
    </main>
  );
}
