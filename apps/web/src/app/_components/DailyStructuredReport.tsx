"use client";

import { useEffect, useMemo, useState } from "react";

import type {
  DailyLogAnalysis,
  DailyReportContent,
  DailyTimelineSegment
} from "@/lib/productivity";

type Props = {
  content: DailyReportContent;
  periodLabel: string;
  periodRange: string;
  periodStart: string;
};

type MinuteCell = {
  minute: number;
  log: DailyLogAnalysis | null;
};

export default function DailyStructuredReport(props: Props) {
  const logs = useMemo(
    () => [...props.content.logs].sort((left, right) => left.window_start.localeCompare(right.window_start)),
    [props.content.logs]
  );
  const [activeLogId, setActiveLogId] = useState<string | null>(logs[0]?.id ?? null);
  const activeLog = logs.find((log) => log.id === activeLogId) ?? logs[0] ?? null;
  const cells = useMemo(() => buildMinuteCells(logs, props.periodStart), [logs, props.periodStart]);
  const insights = useMemo(() => buildInsights(props.content), [props.content]);
  const noteSummary = useMemo(() => truncateCopy(props.content.notes.summary, 220), [props.content.notes.summary]);
  const rememberItems = useMemo(
    () => (props.content.notes.remember.length ? props.content.notes.remember.slice(0, 3) : ["No carry-forward notes."]),
    [props.content.notes.remember]
  );

  useEffect(() => {
    if (!logs.some((log) => log.id === activeLogId)) {
      setActiveLogId(logs[0]?.id ?? null);
    }
  }, [activeLogId, logs]);

  function shiftActiveLog(direction: 1 | -1) {
    if (!logs.length) {
      return;
    }
    const currentIndex = Math.max(
      0,
      logs.findIndex((log) => log.id === activeLogId)
    );
    const nextIndex = Math.min(logs.length - 1, Math.max(0, currentIndex + direction));
    setActiveLogId(logs[nextIndex]?.id ?? null);
  }

  return (
    <section className="daily-report-surface">
      <section className="panel daily-score-panel">
        <div className="panel-header">
          <div>
            <p className="eyebrow">Daily report</p>
            <h2>{props.periodLabel}</h2>
            <p className="subtle">{props.periodRange}</p>
          </div>
        </div>
        <div className="daily-score-grid">
          <div className="daily-score-hero">
            <span className="daily-score-label">Score</span>
            <strong>{props.content.score.toFixed(1)}</strong>
            <p>{props.content.rationale}</p>
          </div>
          <div className="daily-breakdown-list">
            <ScoreRow label="Focus" value={props.content.breakdown.focus} max={5} />
            <ScoreRow label="Duration" value={props.content.breakdown.duration} max={3} />
            <ScoreRow label="Completion" value={props.content.breakdown.completion} max={2} />
          </div>
          <div className="daily-notes-card">
            <span>Notes</span>
            <p>{noteSummary}</p>
            <div className="remember-heading">Remember</div>
            <div className="remember-list">
              {rememberItems.map((item) => (
                <small key={item}>{item}</small>
              ))}
            </div>
          </div>
        </div>
        <div className="daily-insights-strip">
          {insights.map((insight) => (
            <article key={insight.label} className="daily-insight-card">
              <span>{insight.label}</span>
              <strong>{insight.value}</strong>
              <small>{insight.detail}</small>
            </article>
          ))}
        </div>
      </section>

      <section className="daily-report-grid">
        <div className="daily-report-main">
          <section className="panel daily-heatmap-panel">
            <div className="panel-header">
              <div>
                <p className="eyebrow">Minute heatmap</p>
                <h2>Productive signal across the day</h2>
              </div>
              <div className="heatmap-scale">
                <span>Distracted</span>
                <span>Focused</span>
              </div>
            </div>
            <div className="minute-heatmap">
              <div className="minute-heatmap-hours">
                {Array.from({ length: 24 }, (_, hour) => (
                  <span key={hour}>{String(hour).padStart(2, "0")}</span>
                ))}
              </div>
              <div className="minute-heatmap-grid">
                {cells.map((cell) => (
                  <button
                    key={cell.minute}
                    type="button"
                    className={`minute-cell ${cell.log ? bandClass(cell.log.productivity_band) : "is-empty"} ${cell.log?.id === activeLog?.id ? "is-active" : ""}`}
                    aria-label={cell.log ? `${formatTime(cell.log.window_start)} ${cell.log.title}` : `No saved log at minute ${cell.minute}`}
                    onMouseEnter={() => cell.log ? setActiveLogId(cell.log.id) : undefined}
                    onFocus={() => cell.log ? setActiveLogId(cell.log.id) : undefined}
                    onClick={() => cell.log ? setActiveLogId(cell.log.id) : undefined}
                    tabIndex={-1}
                  />
                ))}
              </div>
            </div>
            <div className="active-log-card">
              {activeLog ? (
                <>
                  <div>
                    <p className="eyebrow">Active log</p>
                    <h3>{activeLog.title}</h3>
                  </div>
                  <span className={`band-pill ${bandClass(activeLog.productivity_band)}`}>
                    {formatTime(activeLog.window_start)} - {formatTime(activeLog.window_end)} · {activeLog.productivity_band}
                  </span>
                  <p>{activeLog.summary}</p>
                </>
              ) : (
                <p className="subtle">No saved logs for this day yet.</p>
              )}
            </div>
          </section>

          <section className="panel daily-timeline-panel">
            <div className="panel-header">
              <div>
                <p className="eyebrow">Timeline</p>
                <h2>24-hour work blocks</h2>
              </div>
            </div>
            <div className="timeline-ruler">
              {Array.from({ length: 7 }, (_, index) => (
                <span key={index}>{String(index * 4).padStart(2, "0")}:00</span>
              ))}
            </div>
            <div className="timeline-track">
              {props.content.timeline_segments.map((segment) => (
                <TimelineSegmentButton
                  key={`${segment.start}-${segment.end}-${segment.title}`}
                  segment={segment}
                  logs={logs}
                  periodStart={props.periodStart}
                  activeLogId={activeLog?.id ?? null}
                  onActivate={setActiveLogId}
                />
              ))}
            </div>
          </section>
        </div>

        <aside className="daily-report-side">
          <section className="panel todo-panel">
            <div className="panel-header">
              <div>
                <p className="eyebrow">Todos</p>
                <h2>Ongoing and done</h2>
              </div>
              <div className="todo-summary-badges">
                <span>{props.content.todos_ongoing.length} ongoing</span>
                <span>{props.content.todos_completed.length} done</span>
              </div>
            </div>
            <div className="todo-board">
              <TodoGroup title="Ongoing" items={props.content.todos_ongoing} logs={logs} />
              <TodoGroup title="Done" items={props.content.todos_completed} logs={logs} />
            </div>
          </section>

          <section className="panel loglist-panel">
            <div className="panel-header">
              <div>
                <p className="eyebrow">Logs</p>
                <h2>Saved 15-minute windows</h2>
              </div>
            </div>
            <div className="loglist-actions">
              <button type="button" onClick={() => shiftActiveLog(-1)}>Previous log</button>
              <button type="button" onClick={() => shiftActiveLog(1)}>Next log</button>
            </div>
            <div className="daily-log-list" role="list">
              {logs.map((log) => (
                <button
                  key={log.id}
                  type="button"
                  className={`daily-log-row ${log.id === activeLog?.id ? "is-selected" : ""}`}
                  onMouseEnter={() => setActiveLogId(log.id)}
                  onFocus={() => setActiveLogId(log.id)}
                  onClick={() => setActiveLogId(log.id)}
                >
                  <div>
                    <strong>{log.title}</strong>
                    <small>{formatTime(log.window_start)} - {formatTime(log.window_end)}</small>
                  </div>
                  <span className={`band-pill ${bandClass(log.productivity_band)}`}>{log.productivity_score}</span>
                </button>
              ))}
            </div>
          </section>
        </aside>
      </section>
    </section>
  );
}

function ScoreRow(props: { label: string; value: number; max: number }) {
  return (
    <div className="score-row">
      <span>{props.label}</span>
      <strong>{props.value.toFixed(1)} / {props.max}</strong>
    </div>
  );
}

function buildInsights(content: DailyReportContent) {
  const focusedLogs = content.logs.filter((log) => log.productivity_band === "focused");
  const distractedLogs = content.logs.filter((log) => log.distraction_flag);
  const strongest = [...content.logs].sort((left, right) => right.productivity_score - left.productivity_score)[0];
  const longestSegment = [...content.timeline_segments]
    .sort((left, right) => durationMinutes(right) - durationMinutes(left))[0];

  return [
    {
      label: "Signal",
      value: `${content.logs.length * 15}m`,
      detail: `${content.logs.length} saved windows across ${content.timeline_segments.length} work blocks`
    },
    {
      label: "Best block",
      value: strongest ? strongest.title : "None",
      detail: strongest ? `${formatTime(strongest.window_start)} at ${strongest.productivity_score}/100` : "No productive block detected"
    },
    {
      label: "Tasks moved",
      value: `${content.todos_completed.length} done`,
      detail: content.todos_completed.length
        ? content.todos_completed[0].title
        : focusedLogs.length
          ? `${focusedLogs.length} focused windows, but nothing closed`
          : "No completed task inferred"
    },
    {
      label: "Main drag",
      value: distractedLogs.length ? distractedLogs[0].title : "Contained",
      detail: distractedLogs.length
        ? `${formatTime(distractedLogs[0].window_start)} at ${distractedLogs[0].productivity_score}/100`
        : longestSegment
          ? `Longest block was ${longestSegment.title}`
          : "No major distraction cluster inferred"
    }
  ];
}

function TodoGroup(props: { title: string; items: Props["content"]["todos_ongoing"]; logs: DailyLogAnalysis[] }) {
  return (
    <div className="todo-group">
      <div className="todo-group-header">
        <span>{props.title}</span>
        <small>{props.items.length}</small>
      </div>
      <div className="todo-list-clean">
        {props.items.length ? props.items.map((item) => (
          <div key={`${props.title}-${item.title}`} className="todo-row-clean">
            <strong>{item.title}</strong>
            <div className="todo-evidence-strip">
              {item.evidence_log_ids.length ? item.evidence_log_ids.map((logId) => {
                const log = props.logs.find((entry) => entry.id === logId);
                return (
                  <small key={logId}>{log ? formatTime(log.window_start) : "Log"}</small>
                );
              }) : <small>No linked log</small>}
            </div>
          </div>
        )) : <p className="subtle">None inferred.</p>}
      </div>
    </div>
  );
}

function TimelineSegmentButton(props: {
  segment: DailyTimelineSegment;
  logs: DailyLogAnalysis[];
  periodStart: string;
  activeLogId: string | null;
  onActivate: (logId: string | null) => void;
}) {
  const startMinute = minuteIndex(props.segment.start, props.periodStart);
  const endMinute = minuteIndex(props.segment.end, props.periodStart);
  const left = (startMinute / 1440) * 100;
  const width = Math.max(3, ((Math.max(endMinute, startMinute + 15) - startMinute) / 1440) * 100);
  const primaryLogId = props.segment.evidence_log_ids[0] ?? null;

  return (
    <button
      type="button"
      className={`timeline-segment ${bandClass(props.segment.productivity_band)} ${primaryLogId && primaryLogId === props.activeLogId ? "is-selected" : ""}`}
      style={{ left: `${left}%`, width: `${width}%` }}
      onMouseEnter={() => props.onActivate(primaryLogId)}
      onFocus={() => props.onActivate(primaryLogId)}
      onClick={() => props.onActivate(primaryLogId)}
      title={`${props.segment.title} (${formatTime(props.segment.start)} - ${formatTime(props.segment.end)})`}
    >
      <span>{props.segment.title}</span>
    </button>
  );
}

function buildMinuteCells(logs: DailyLogAnalysis[], periodStart: string): MinuteCell[] {
  const cells = Array.from({ length: 1440 }, (_, minute) => ({ minute, log: null as DailyLogAnalysis | null }));
  for (const log of logs) {
    const start = minuteIndex(log.window_start, periodStart);
    const end = Math.max(start + 15, minuteIndex(log.window_end, periodStart));
    for (let minute = start; minute < Math.min(1440, end); minute += 1) {
      cells[minute] = { minute, log };
    }
  }
  return cells;
}

function minuteIndex(value: string, periodStart: string) {
  const date = new Date(value).getTime();
  const start = new Date(periodStart).getTime();
  return Math.max(0, Math.floor((date - start) / 60000));
}

function formatTime(value: string) {
  const date = new Date(value);
  return new Intl.DateTimeFormat("en-US", {
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
    timeZone: "UTC"
  }).format(date);
}

function bandClass(band: string) {
  if (band === "focused") {
    return "is-focused";
  }
  if (band === "steady") {
    return "is-steady";
  }
  if (band === "low") {
    return "is-low";
  }
  return "is-distracted";
}

function durationMinutes(segment: DailyTimelineSegment) {
  return Math.max(0, Math.round((new Date(segment.end).getTime() - new Date(segment.start).getTime()) / 60000));
}

function truncateCopy(value: string, maxChars: number) {
  if (value.length <= maxChars) {
    return value;
  }
  return `${value.slice(0, maxChars - 1).trimEnd()}…`;
}
