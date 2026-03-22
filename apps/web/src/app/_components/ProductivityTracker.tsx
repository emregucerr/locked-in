"use client";

import { startTransition, useDeferredValue, useEffect, useState } from "react";

import DailyStructuredReport from "@/app/_components/DailyStructuredReport";
import {
  REPORT_TYPES,
  type ActivitySummary,
  type DetailState,
  type ReportDetail,
  type ReportListItem,
  type ReportType,
  type ReportsOverview,
  activeDaysCount,
  averageTrackedMinutes,
  bottleneckLabel,
  consistencyScore,
  dailyReportContent,
  dailyGrid,
  daySeries,
  formatPeriodLabel,
  formatRange,
  intensityLabel,
  isReportType,
  largestGap,
  longestStreak,
  narrativeLines,
  slotsLogged,
  totalTrackedMinutes,
  weekSeries
} from "@/lib/productivity";

type LoadState = "idle" | "loading" | "ready" | "error";
type TimePreset = { id: string; label: string; offset: number };

const PRESETS: Record<ReportType, TimePreset[]> = {
  daily: [
    { id: "today", label: "Today", offset: 0 },
    { id: "yesterday", label: "Yesterday", offset: -1 },
    { id: "two-days", label: "2d ago", offset: -2 }
  ],
  weekly: [
    { id: "this-week", label: "This week", offset: 0 },
    { id: "last-week", label: "Last week", offset: -1 },
    { id: "two-weeks", label: "2w ago", offset: -2 }
  ],
  monthly: [
    { id: "this-month", label: "This month", offset: 0 },
    { id: "last-month", label: "Last month", offset: -1 },
    { id: "two-months", label: "2m ago", offset: -2 }
  ],
  quarterly: [
    { id: "this-quarter", label: "This quarter", offset: 0 },
    { id: "last-quarter", label: "Last quarter", offset: -1 },
    { id: "two-quarters", label: "2q ago", offset: -2 }
  ],
  yearly: [
    { id: "this-year", label: "This year", offset: 0 },
    { id: "last-year", label: "Last year", offset: -1 },
    { id: "two-years", label: "2y ago", offset: -2 }
  ]
};

export default function ProductivityTracker() {
  const [overview, setOverview] = useState<ReportsOverview | null>(null);
  const [selectedType, setSelectedType] = useState<ReportType>("daily");
  const [reportItems, setReportItems] = useState<ReportListItem[]>([]);
  const [selectedAnchor, setSelectedAnchor] = useState(() => new Date().toISOString());
  const [detail, setDetail] = useState<DetailState | null>(null);
  const [query, setQuery] = useState("");
  const [overviewState, setOverviewState] = useState<LoadState>("idle");
  const [detailState, setDetailState] = useState<LoadState>("idle");
  const [error, setError] = useState<string | null>(null);

  const deferredQuery = useDeferredValue(query);
  const filteredItems = reportItems.filter((item) =>
    item.period_key.toLowerCase().includes(deferredQuery.trim().toLowerCase())
  );
  const selectedItem =
    findReportForAnchor(filteredItems.length ? filteredItems : reportItems, selectedType, selectedAnchor) ??
    filteredItems[0] ??
    reportItems[0] ??
    null;

  useEffect(() => {
    let cancelled = false;

    async function loadOverview() {
      setOverviewState("loading");
      try {
        const data = await fetchJson<ReportsOverview>("/api/backend/reports/overview");
        if (cancelled) {
          return;
        }
        setOverview(data);

        const preferredType =
          data.latest_report?.type ??
          data.types.find((item) => item.count > 0)?.type ??
          "daily";
        if (isReportType(preferredType)) {
          setSelectedType(preferredType);
          setSelectedAnchor(
            data.latest_report?.period_start ?? data.recent_log?.window_start ?? new Date().toISOString()
          );
        }
        setOverviewState("ready");
      } catch (loadError) {
        if (cancelled) {
          return;
        }
        setOverviewState("error");
        setError(String(loadError));
      }
    }

    loadOverview();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;

    async function loadReports() {
      try {
        const items = await fetchJson<ReportListItem[]>(
          `/api/backend/reports?type=${selectedType}&limit=48`
        );
        if (cancelled) {
          return;
        }
        setReportItems(items);
        const matched = findReportForAnchor(items, selectedType, selectedAnchor);
        if (!matched && items[0]) {
          setSelectedAnchor(items[0].period_start);
        }
      } catch (loadError) {
        if (!cancelled) {
          setError(String(loadError));
        }
      }
    }

    loadReports();
    return () => {
      cancelled = true;
    };
  }, [selectedAnchor, selectedType]);

  useEffect(() => {
    let cancelled = false;

    async function loadDetail() {
      setDetailState("loading");
      setError(null);
      const reportMatch = findReportForAnchor(reportItems, selectedType, selectedAnchor);

      try {
        if (reportMatch) {
          const report = await fetchJson<ReportDetail>(
            `/api/backend/reports/${selectedType}/${encodeURIComponent(reportMatch.period_start)}`
          );
          if (!cancelled) {
            setDetail({ kind: "report", report });
            setDetailState("ready");
          }
          return;
        }

        const summary = await fetchJson<ActivitySummary>(
          `/api/backend/activity/summary?type=${selectedType}&anchor=${encodeURIComponent(selectedAnchor)}`
        );
        if (!cancelled) {
          setDetail({ kind: "fallback", summary });
          setDetailState("ready");
        }
      } catch (loadError) {
        if (!cancelled) {
          setDetailState("error");
          setError(String(loadError));
        }
      }
    }

    if (overviewState === "ready") {
      loadDetail();
    }

    return () => {
      cancelled = true;
    };
  }, [overviewState, reportItems, selectedAnchor, selectedType]);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      const target = event.target as HTMLElement | null;
      const tag = target?.tagName ?? "";
      if (tag === "INPUT" || tag === "TEXTAREA") {
        return;
      }
      if (event.key === "ArrowLeft") {
        event.preventDefault();
        shiftWindow(selectedType, selectedAnchor, -1, setSelectedAnchor);
      }
      if (event.key === "ArrowRight") {
        event.preventDefault();
        shiftWindow(selectedType, selectedAnchor, 1, setSelectedAnchor);
      }
    }

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [selectedAnchor, selectedType]);

  const totalMinutes = totalTrackedMinutes(detail);
  const activeDays = activeDaysCount(detail);
  const averageMinutes = averageTrackedMinutes(detail);
  const consistency = consistencyScore(detail);
  const intensity = intensityLabel(detail);
  const bottleneck = bottleneckLabel(detail);
  const streakMinutes = longestStreak(detail);
  const gapMinutes = largestGap(detail);
  const slots = slotsLogged(detail);
  const narrative = narrativeLines(detail);
  const savedCount = overview?.types.find((item) => item.type === selectedType)?.count ?? 0;
  const sourceLabel = detail?.kind === "report" ? "Saved report" : detail ? "Live summary" : "Loading";
  const periodLabel = getCurrentPeriodLabel(selectedType, detail, selectedItem);
  const periodRange = getCurrentPeriodRange(detail, selectedItem);
  const score = Math.min(99, Math.max(0, Math.round((consistency * 0.55) + (Math.min(totalMinutes, 420) / 420) * 45)));
  const verdict = getVerdict(score, bottleneck);
  const nextMove = getNextMove({ totalMinutes, consistency, bottleneck, streakMinutes, gapMinutes });
  const trendValues = selectedType === "weekly" ? daySeries(detail) : weekSeries(detail);
  const structuredDaily =
    detail?.kind === "report" && detail.report.type === "daily"
      ? dailyReportContent(detail.report)
      : null;

  if (structuredDaily) {
    return (
      <main className="tracker-content tracker-clean">
        <section className="panel control-deck">
          <div className="controls-header">
            <div>
              <p className="eyebrow">Window</p>
              <h2>{periodLabel}</h2>
              <p className="subtle">{periodRange}</p>
            </div>
            <div className="period-nav">
              <button type="button" onClick={() => shiftWindow(selectedType, selectedAnchor, -1, setSelectedAnchor)}>Previous</button>
              <button type="button" onClick={() => shiftWindow(selectedType, selectedAnchor, 1, setSelectedAnchor)}>Next</button>
            </div>
          </div>

          <div className="period-switch">
            {REPORT_TYPES.map((type) => (
              <button
                key={type}
                type="button"
                className={selectedType === type ? "is-active" : ""}
                onClick={() => {
                  startTransition(() => {
                    setSelectedType(type);
                    setSelectedAnchor(
                      overview?.types.find((item) => item.type === type)?.latest?.period_start ?? new Date().toISOString()
                    );
                  });
                }}
              >
                {type}
              </button>
            ))}
          </div>

          <div className="filter-cluster filter-cluster-spread">
            <div className="quick-preset-group">
              {PRESETS[selectedType].map((preset) => (
                <button
                  key={preset.id}
                  type="button"
                  onClick={() => applyPreset(selectedType, preset.offset, setSelectedAnchor)}
                >
                  {preset.label}
                </button>
              ))}
            </div>
            <input
              aria-label="Search saved periods"
              className="search-input"
              placeholder="Find a saved window"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
          </div>

          <WindowPicker
            selectedType={selectedType}
            selectedAnchor={selectedAnchor}
            reportItems={filteredItems.length ? filteredItems : reportItems}
            onSelect={setSelectedAnchor}
          />
        </section>

        <DailyStructuredReport
          content={structuredDaily}
          periodLabel={periodLabel}
          periodRange={periodRange}
          periodStart={detail?.kind === "report" ? detail.report.period_start : selectedAnchor}
        />

        {detailState === "loading" ? <p className="subtle">Loading window…</p> : null}
        {detailState === "error" && error ? <p className="error-text">{error}</p> : null}
      </main>
    );
  }

  return (
    <main className="tracker-content tracker-clean">
      <section className="insight-hero panel">
        <div className="insight-hero-copy">
          <p className="eyebrow">Productivity review</p>
          <h1>{verdict.title}</h1>
          <p className="hero-summary">{verdict.body}</p>
        </div>
        <div className="focus-score-card">
          <span className="focus-score-label">Focus score</span>
          <strong>{score}</strong>
          <small>{sourceLabel}</small>
        </div>
      </section>

      <section className="insight-strip">
        <InsightStat label="Tracked" value={`${totalMinutes}m`} meta={periodLabel} />
        <InsightStat label="Average day" value={`${averageMinutes}m`} meta={`${activeDays} active day${activeDays === 1 ? "" : "s"}`} />
        <InsightStat label="Consistency" value={`${consistency}%`} meta={intensity} />
        <InsightStat label="Watchout" value={formatShortIssue(bottleneck)} meta={`Gap ${gapMinutes}m`} />
      </section>

      <section className="insight-layout">
        <div className="insight-main">
          <section className="panel control-deck">
            <div className="controls-header">
              <div>
                <p className="eyebrow">Window</p>
                <h2>{periodLabel}</h2>
                <p className="subtle">{periodRange}</p>
              </div>
              <div className="period-nav">
                <button type="button" onClick={() => shiftWindow(selectedType, selectedAnchor, -1, setSelectedAnchor)}>Previous</button>
                <button type="button" onClick={() => shiftWindow(selectedType, selectedAnchor, 1, setSelectedAnchor)}>Next</button>
              </div>
            </div>

            <div className="period-switch">
              {REPORT_TYPES.map((type) => (
                <button
                  key={type}
                  type="button"
                  className={selectedType === type ? "is-active" : ""}
                  onClick={() => {
                    startTransition(() => {
                      setSelectedType(type);
                      setSelectedAnchor(
                        overview?.types.find((item) => item.type === type)?.latest?.period_start ?? new Date().toISOString()
                      );
                    });
                  }}
                >
                  {type}
                </button>
              ))}
            </div>

            <div className="filter-cluster filter-cluster-spread">
              <div className="quick-preset-group">
                {PRESETS[selectedType].map((preset) => (
                  <button
                    key={preset.id}
                    type="button"
                    onClick={() => applyPreset(selectedType, preset.offset, setSelectedAnchor)}
                  >
                    {preset.label}
                  </button>
                ))}
              </div>
              <input
                aria-label="Search saved periods"
                className="search-input"
                placeholder="Find a saved window"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
              />
            </div>

            <WindowPicker
              selectedType={selectedType}
              selectedAnchor={selectedAnchor}
              reportItems={filteredItems.length ? filteredItems : reportItems}
              onSelect={setSelectedAnchor}
            />
          </section>

          {structuredDaily ? (
            <DailyStructuredReport
              content={structuredDaily}
              periodLabel={periodLabel}
              periodRange={periodRange}
              periodStart={detail?.kind === "report" ? detail.report.period_start : selectedAnchor}
            />
          ) : (
            <>
              <section className="panel story-panel">
                <Header eyebrow="Immediate insight" title={nextMove.title} />
                <p className="story-lead">{nextMove.body}</p>
                <div className="story-grid">
                  <RecommendationCard title="Keep" body={getKeepAdvice({ consistency, streakMinutes, totalMinutes })} />
                  <RecommendationCard title="Fix next" body={getFixAdvice({ bottleneck, gapMinutes, totalMinutes })} />
                  <RecommendationCard title="Target tomorrow" body={getTargetAdvice({ averageMinutes, slots, savedCount })} />
                </div>
              </section>

              <section className="panel visual-focus-panel">
                <Header eyebrow="Pattern" title={selectedType === "daily" ? "Your day at a glance" : "Load across the period"} />
                {selectedType === "daily" ? (
                  <DailyHeatmap grid={dailyGrid(detail)} />
                ) : (
                  <TrendBars values={trendValues} />
                )}
              </section>
            </>
          )}
        </div>

        {!structuredDaily ? (
          <aside className="insight-side">
            <section className="panel action-panel">
              <Header eyebrow="Summary" title="What this window says" />
              <div className="summary-stack">
                <SummaryRow label="Mode" value={sourceLabel} />
                <SummaryRow label="Intensity" value={intensity} />
                <SummaryRow label="Longest streak" value={`${streakMinutes}m`} />
                <SummaryRow label="Largest gap" value={`${gapMinutes}m`} />
              </div>
            </section>

            <section className="panel action-panel">
              <Header eyebrow="Takeaways" title="Most useful observations" />
              <ul className="takeaway-list">
                {buildTakeaways(narrative, detail).map((item) => (
                  <li key={item}>{item}</li>
                ))}
              </ul>
            </section>
          </aside>
        ) : null}
      </section>

      {detailState === "loading" ? <p className="subtle">Loading window…</p> : null}
      {detailState === "error" && error ? <p className="error-text">{error}</p> : null}
    </main>
  );
}

function Header(props: { eyebrow: string; title: string }) {
  return (
    <div className="panel-header">
      <div>
        <p className="eyebrow">{props.eyebrow}</p>
        <h2>{props.title}</h2>
      </div>
    </div>
  );
}

function InsightStat(props: { label: string; value: string; meta: string }) {
  return (
    <article className="insight-stat panel">
      <span>{props.label}</span>
      <strong>{props.value}</strong>
      <small>{props.meta}</small>
    </article>
  );
}

function RecommendationCard(props: { title: string; body: string }) {
  return (
    <article className="recommendation-card">
      <span>{props.title}</span>
      <p>{props.body}</p>
    </article>
  );
}

function SummaryRow(props: { label: string; value: string }) {
  return (
    <div className="summary-row">
      <span>{props.label}</span>
      <strong>{props.value}</strong>
    </div>
  );
}

function WindowPicker(props: {
  selectedType: ReportType;
  selectedAnchor: string;
  reportItems: ReportListItem[];
  onSelect: (value: string) => void;
}) {
  const windows = buildWindowOptions(props.selectedType, props.selectedAnchor, props.reportItems);

  return (
    <div className={`window-picker window-picker-${props.selectedType}`}>
      {windows.map((window) => (
        <button
          key={window.key}
          type="button"
          className={`window-cell ${window.selected ? "is-selected" : ""} ${window.hasReport ? "has-report" : ""} ${window.muted ? "is-muted" : ""}`}
          onClick={() => props.onSelect(window.anchor)}
        >
          <strong>{window.label}</strong>
          {window.subtitle ? <small>{window.subtitle}</small> : null}
        </button>
      ))}
    </div>
  );
}

function DailyHeatmap(props: { grid: number[] }) {
  const cells = props.grid.length ? props.grid : Array.from({ length: 96 }, () => 0);

  return (
    <div className="heatmap-shell">
      <div className="heatmap-labels">
        <span>00</span>
        <span>06</span>
        <span>12</span>
        <span>18</span>
      </div>
      <div className="heatmap-grid">
        {cells.map((value, index) => (
          <span key={index} className={`heat-cell ${value > 0 ? "level-on" : "level-off"}`} />
        ))}
      </div>
    </div>
  );
}

function TrendBars(props: { values: Array<{ label: string; value: number }> }) {
  const peak = props.values.reduce((max, item) => Math.max(max, item.value), 1);

  return (
    <div className="trend-bars">
      {props.values.length ? props.values.map((item) => (
        <div key={item.label} className="trend-bar-wrap">
          <div className="trend-bar-track">
            <div className="trend-bar-fill" style={{ height: `${Math.max(8, (item.value / peak) * 100)}%` }} />
          </div>
          <span>{item.label.replace("2026-", "")}</span>
        </div>
      )) : <p className="subtle">No saved buckets yet for this view.</p>}
    </div>
  );
}

function buildTakeaways(lines: string[], detail: DetailState | null) {
  const concise = lines
    .map((line) => line.replace(/\s+/g, " ").trim())
    .filter((line) => line.length > 0 && line.length <= 140 && !line.includes("entry_id="));
  if (concise.length) {
    return concise.slice(0, 3);
  }

  const bottleneck = bottleneckLabel(detail);
  const consistency = consistencyScore(detail);
  const total = totalTrackedMinutes(detail);
  return [
    `${total} minutes were captured in this window.`,
    `Consistency landed at ${consistency}%.`,
    `Primary watchout: ${bottleneck.toLowerCase()}.`
  ];
}

function getVerdict(score: number, bottleneck: string) {
  if (score >= 80) {
    return {
      title: "You had a strong focus window.",
      body: `The signal is clean and sustained. The only thing to watch is ${bottleneck.toLowerCase()}.`
    };
  }
  if (score >= 55) {
    return {
      title: "You made progress, but the pattern is uneven.",
      body: `There is enough work here to build on, but ${bottleneck.toLowerCase()} is dragging the period down.`
    };
  }
  return {
    title: "This period needs a reset.",
    body: `The work signal is too thin to trust. Start by reducing ${bottleneck.toLowerCase()} and rebuilding a clear first block.`
  };
}

function getNextMove(props: {
  totalMinutes: number;
  consistency: number;
  bottleneck: string;
  streakMinutes: number;
  gapMinutes: number;
}) {
  if (props.totalMinutes === 0) {
    return {
      title: "Start with one clean block.",
      body: "Pick a single focused session and protect it from context switching. The dashboard can help once there is a real signal."
    };
  }
  if (props.gapMinutes >= 180) {
    return {
      title: "Your next gain is fewer long breaks.",
      body: "The main drag on productivity is idle time between work bursts. Compress the gaps before trying to increase total hours."
    };
  }
  if (props.consistency < 60) {
    return {
      title: "Stabilize the rhythm before pushing volume.",
      body: "Your output is real, but it is not yet repeatable. Keep the schedule and start at the same time for the next few windows."
    };
  }
  return {
    title: "Protect the pattern you already have.",
    body: "You do not need a bigger system right now. Keep the first work block long enough to preserve momentum and avoid unnecessary switches."
  };
}

function getKeepAdvice(props: { consistency: number; streakMinutes: number; totalMinutes: number }) {
  if (props.streakMinutes >= 90) {
    return `Your best uninterrupted stretch was ${props.streakMinutes} minutes. Preserve the setup that made that possible.`;
  }
  if (props.totalMinutes >= 240) {
    return "You are putting real time on the board. Keep the first half of the day protected because it is carrying the result.";
  }
  return `Consistency is at ${props.consistency}%. Keep the schedule simple and repeatable.`;
}

function getFixAdvice(props: { bottleneck: string; gapMinutes: number; totalMinutes: number }) {
  if (props.gapMinutes >= 180) {
    return `There is a ${props.gapMinutes} minute dead zone in this window. Shorten the transition between sessions instead of adding more tasks.`;
  }
  if (props.totalMinutes < 120) {
    return "The issue is not complexity. It is insufficient concentrated time. Create one block that is impossible to fragment.";
  }
  return `Main drag: ${props.bottleneck.toLowerCase()}. Design the next window to remove that specific failure mode.`;
}

function getTargetAdvice(props: { averageMinutes: number; slots: number; savedCount: number }) {
  if (props.savedCount <= 1) {
    return "Build a streak of comparable windows first. One good report is useful, but two or three reveal whether the pattern is real.";
  }
  if (props.averageMinutes < 180) {
    return `Aim for ${Math.max(180, props.averageMinutes + 45)} focused minutes in the next comparable window.`;
  }
  return `You logged ${props.slots} focused slots. Keep that level and reduce drag instead of chasing more volume.`;
}

function formatShortIssue(value: string) {
  if (value === "Healthy focus rhythm") {
    return "Stable";
  }
  if (value === "No tracked activity") {
    return "No signal";
  }
  return value.replace("Large ", "").replace("Short ", "");
}

type WindowOption = {
  key: string;
  label: string;
  subtitle?: string;
  anchor: string;
  selected: boolean;
  hasReport: boolean;
  muted?: boolean;
};

function buildWindowOptions(type: ReportType, selectedAnchor: string, items: ReportListItem[]): WindowOption[] {
  if (type === "daily") {
    return buildDailyWindowOptions(selectedAnchor, items);
  }

  const count = type === "weekly" ? 8 : type === "monthly" ? 12 : type === "quarterly" ? 8 : 6;
  return Array.from({ length: count }, (_, index) => {
    const offset = index - Math.floor(count / 2);
    const date = moveAnchorByType(new Date(selectedAnchor), type, offset);
    const anchor = date.toISOString();
    const report = findReportForAnchor(items, type, anchor);
    return {
      key: `${type}-${anchor}`,
      label: labelForWindow(type, date),
      subtitle: report ? "Saved" : "Live",
      anchor,
      selected: isSameWindow(type, anchor, selectedAnchor),
      hasReport: Boolean(report)
    };
  });
}

function buildDailyWindowOptions(selectedAnchor: string, items: ReportListItem[]): WindowOption[] {
  const anchor = new Date(selectedAnchor);
  const monthStart = new Date(Date.UTC(anchor.getUTCFullYear(), anchor.getUTCMonth(), 1, 12));
  const startDay = monthStart.getUTCDay();
  const gridStart = new Date(monthStart);
  gridStart.setUTCDate(monthStart.getUTCDate() - startDay);

  return Array.from({ length: 42 }, (_, index) => {
    const date = new Date(gridStart);
    date.setUTCDate(gridStart.getUTCDate() + index);
    const iso = date.toISOString();
    const report = findReportForAnchor(items, "daily", iso);
    return {
      key: `day-${iso}`,
      label: String(date.getUTCDate()),
      subtitle: report ? "Saved" : undefined,
      anchor: iso,
      selected: isSameWindow("daily", iso, selectedAnchor),
      hasReport: Boolean(report),
      muted: date.getUTCMonth() !== monthStart.getUTCMonth()
    };
  });
}

function labelForWindow(type: ReportType, date: Date) {
  if (type === "daily") {
    return date.toISOString().slice(0, 10);
  }
  if (type === "weekly") {
    return weekLabel(date);
  }
  if (type === "monthly") {
    return new Intl.DateTimeFormat("en-US", { month: "short", year: "numeric", timeZone: "UTC" }).format(date);
  }
  if (type === "quarterly") {
    return `${date.getUTCFullYear()} Q${Math.floor(date.getUTCMonth() / 3) + 1}`;
  }
  return String(date.getUTCFullYear());
}

function weekLabel(date: Date) {
  const d = new Date(Date.UTC(date.getUTCFullYear(), date.getUTCMonth(), date.getUTCDate()));
  d.setUTCDate(d.getUTCDate() + 4 - (d.getUTCDay() || 7));
  const yearStart = new Date(Date.UTC(d.getUTCFullYear(), 0, 1));
  const weekNo = Math.ceil((((d.getTime() - yearStart.getTime()) / 86400000) + 1) / 7);
  return `${d.getUTCFullYear()}-W${String(weekNo).padStart(2, "0")}`;
}

function isSameWindow(type: ReportType, left: string, right: string) {
  return labelForWindow(type, new Date(left)) === labelForWindow(type, new Date(right));
}

function getCurrentPeriodLabel(type: ReportType, detail: DetailState | null, selectedItem: ReportListItem | null) {
  if (detail?.kind === "report") {
    return formatPeriodLabel(type, detail.report.period_key);
  }
  if (detail?.kind === "fallback") {
    return formatPeriodLabel(type, detail.summary.period_key);
  }
  if (selectedItem) {
    return formatPeriodLabel(type, selectedItem.period_key);
  }
  return "Choose a period";
}

function getCurrentPeriodRange(detail: DetailState | null, selectedItem: ReportListItem | null) {
  if (detail?.kind === "report") {
    return formatRange(detail.report.period_start, detail.report.period_end);
  }
  if (detail?.kind === "fallback") {
    return formatRange(detail.summary.period_start, detail.summary.period_end);
  }
  if (selectedItem) {
    return formatRange(selectedItem.period_start, selectedItem.period_end);
  }
  return "Move to a saved or live window";
}

function findReportForAnchor(items: ReportListItem[], type: ReportType, anchor: string) {
  const anchorDate = new Date(anchor);
  if (Number.isNaN(anchorDate.getTime())) {
    return null;
  }
  return (
    items.find((item) => isAnchorWithinPeriod(anchorDate, item.period_start, item.period_end)) ??
    items.find((item) => item.type === type && item.period_start === anchor) ??
    null
  );
}

function isAnchorWithinPeriod(anchor: Date, periodStart: string, periodEnd: string) {
  const start = new Date(periodStart).getTime();
  const end = new Date(periodEnd).getTime();
  const value = anchor.getTime();
  if (Number.isNaN(start) || Number.isNaN(end) || Number.isNaN(value)) {
    return false;
  }
  return value >= start && value < end;
}

function applyPreset(type: ReportType, offset: number, onChange: (next: string) => void) {
  onChange(moveAnchorByType(new Date(), type, offset).toISOString());
}

function shiftWindow(type: ReportType, anchor: string, direction: number, onChange: (next: string) => void) {
  onChange(moveAnchorByType(new Date(anchor), type, direction).toISOString());
}

function moveAnchorByType(anchor: Date, type: ReportType, offset: number) {
  const next = new Date(anchor);
  if (Number.isNaN(next.getTime())) {
    return new Date();
  }
  if (type === "daily") {
    next.setUTCDate(next.getUTCDate() + offset);
    return next;
  }
  if (type === "weekly") {
    next.setUTCDate(next.getUTCDate() + offset * 7);
    return next;
  }
  if (type === "monthly") {
    next.setUTCMonth(next.getUTCMonth() + offset);
    return next;
  }
  if (type === "quarterly") {
    next.setUTCMonth(next.getUTCMonth() + offset * 3);
    return next;
  }
  next.setUTCFullYear(next.getUTCFullYear() + offset);
  return next;
}

async function fetchJson<T>(url: string): Promise<T> {
  const response = await fetch(url, { cache: "no-store" });
  if (!response.ok) {
    const body = await response.text();
    throw new Error(`${response.status} ${body}`);
  }
  return (await response.json()) as T;
}
