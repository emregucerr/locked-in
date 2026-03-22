export const REPORT_TYPES = ["daily", "weekly", "monthly", "quarterly", "yearly"] as const;

export type ReportType = (typeof REPORT_TYPES)[number];

export type ReportListItem = {
  type: ReportType;
  period_start: string;
  period_end: string;
  period_key: string;
  updated_at: string;
  source: string;
};

export type ReportTypeOverview = {
  type: ReportType;
  count: number;
  latest: ReportListItem | null;
};

export type ReportsOverview = {
  types: ReportTypeOverview[];
  latest_report: ReportListItem | null;
  recent_log: {
    window_start: string;
    window_end: string;
    created_at: string;
    summary: string;
  } | null;
};

export type DerivedSection = {
  title: string;
  lines: string[];
};

export type DailyLogAnalysis = {
  id: string;
  window_start: string;
  window_end: string;
  title: string;
  summary: string;
  productivity_score: number;
  productivity_band: string;
  distraction_flag: boolean;
};

export type DailyTodoItem = {
  title: string;
  status: string;
  evidence_log_ids: string[];
};

export type DailyTimelineSegment = {
  start: string;
  end: string;
  title: string;
  productivity_score: number;
  productivity_band: string;
  evidence_log_ids: string[];
};

export type DailyReportContent = {
  score: number;
  breakdown: {
    focus: number;
    duration: number;
    completion: number;
  };
  rationale: string;
  logs: DailyLogAnalysis[];
  todos_ongoing: DailyTodoItem[];
  todos_completed: DailyTodoItem[];
  notes: {
    summary: string;
    remember: string[];
  };
  timeline_segments: DailyTimelineSegment[];
};

export type ReportDetail = {
  type: ReportType;
  org_id: string;
  user_id: string;
  tz: string;
  period_start: string;
  period_end: string;
  period_key: string;
  updated_at: string;
  source: string;
  format: "markdown_v1" | "structured_v2";
  static_json: Record<string, unknown>;
  content_json: Record<string, unknown>;
  markdown: string;
  sections: DerivedSection[];
};

export type ActivitySummary = {
  type: ReportType;
  period_start: string;
  period_end: string;
  period_key: string;
  tz: string;
  source: string;
  windows_logged: number;
  recent_summaries: string[];
  static_json: Record<string, unknown>;
};

export type LogEntry = {
  id: string;
  window_start: string;
  window_end: string;
  summary: string;
  created_at: string;
};

export type DetailState =
  | { kind: "report"; report: ReportDetail }
  | { kind: "fallback"; summary: ActivitySummary };

export function isReportType(value: string): value is ReportType {
  return REPORT_TYPES.includes(value as ReportType);
}

export function dailyReportContent(detail: ReportDetail | null) {
  if (!detail || detail.type !== "daily" || detail.format !== "structured_v2") {
    return null;
  }
  const content = detail.content_json as Partial<DailyReportContent> | undefined;
  if (!content || !Array.isArray(content.logs)) {
    return null;
  }
  return content as DailyReportContent;
}

export function formatPeriodLabel(type: ReportType, periodKey: string) {
  if (type === "daily") {
    return formatShortDate(periodKey);
  }
  return periodKey;
}

export function formatShortDate(value: string) {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return value;
  }
  return new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    year: "numeric",
    timeZone: "UTC"
  }).format(date);
}

export function formatRange(start: string, end: string) {
  return `${formatShortDate(start)} - ${formatShortDate(end)}`;
}

export function formatRelativeTime(value: string) {
  const ts = new Date(value).getTime();
  if (Number.isNaN(ts)) {
    return value;
  }
  const deltaMinutes = Math.round((ts - Date.now()) / 60000);
  const formatter = new Intl.RelativeTimeFormat("en", { numeric: "auto" });
  if (Math.abs(deltaMinutes) < 60) {
    return formatter.format(deltaMinutes, "minute");
  }
  const deltaHours = Math.round(deltaMinutes / 60);
  if (Math.abs(deltaHours) < 48) {
    return formatter.format(deltaHours, "hour");
  }
  return formatter.format(Math.round(deltaHours / 24), "day");
}

export function totalTrackedMinutes(detail: DetailState | null) {
  if (!detail) {
    return 0;
  }
  const staticJson = detail.kind === "report" ? detail.report.static_json : detail.summary.static_json;
  const tracked = Number(staticJson.tracked_minutes ?? 0);
  if (tracked > 0) {
    return tracked;
  }
  const slots = Number(staticJson.slots_logged ?? 0);
  return slots * 15;
}

export function slotsLogged(detail: DetailState | null) {
  if (!detail) {
    return 0;
  }
  const staticJson = detail.kind === "report" ? detail.report.static_json : detail.summary.static_json;
  return Number(staticJson.slots_logged ?? 0);
}

export function longestStreak(detail: DetailState | null) {
  if (!detail) {
    return 0;
  }
  const staticJson = detail.kind === "report" ? detail.report.static_json : detail.summary.static_json;
  return Number(staticJson.longest_streak_slots ?? 0) * 15;
}

export function largestGap(detail: DetailState | null) {
  if (!detail) {
    return 0;
  }
  const staticJson = detail.kind === "report" ? detail.report.static_json : detail.summary.static_json;
  return Number(staticJson.largest_gap_minutes ?? 0);
}

export function dailyGrid(detail: DetailState | null) {
  if (!detail) {
    return [] as number[];
  }
  const staticJson = detail.kind === "report" ? detail.report.static_json : detail.summary.static_json;
  const grid = staticJson.grid_15m;
  return Array.isArray(grid) ? grid.map((value) => Number(value)) : [];
}

export function daySeries(detail: DetailState | null) {
  if (!detail) {
    return [] as Array<{ label: string; value: number }>;
  }
  const staticJson = detail.kind === "report" ? detail.report.static_json : detail.summary.static_json;
  const raw = Array.isArray(staticJson.slots_by_day) ? staticJson.slots_by_day : [];
  return raw
    .map((entry) =>
      Array.isArray(entry)
        ? {
            label: String(entry[0]),
            value: Number(entry[1] ?? 0)
          }
        : null
    )
    .filter((entry): entry is { label: string; value: number } => Boolean(entry));
}

export function weekSeries(detail: DetailState | null) {
  if (!detail) {
    return [] as Array<{ label: string; value: number }>;
  }
  const staticJson = detail.kind === "report" ? detail.report.static_json : detail.summary.static_json;
  const raw = Array.isArray(staticJson.slots_by_week) ? staticJson.slots_by_week : [];
  return raw
    .map((entry) =>
      Array.isArray(entry)
        ? {
            label: String(entry[0]),
            value: Number(entry[1] ?? 0)
          }
        : null
    )
    .filter((entry): entry is { label: string; value: number } => Boolean(entry));
}

export function narrativeLines(detail: DetailState | null) {
  if (!detail) {
    return [] as string[];
  }
  if (detail.kind === "fallback") {
    return detail.summary.recent_summaries;
  }
  return detail.report.sections
    .flatMap((section) => section.lines)
    .map((line) => line.replace(/^\*\*[^*]+:\*\*\s*/, "").trim())
    .filter((line) => {
      if (!line || line === "(LLM disabled)" || line.startsWith("<!--")) {
        return false;
      }
      if (line === "UTC" || line.startsWith("dev_")) {
        return false;
      }
      if (/^\d{4}-W\d{2}$/.test(line) || /^\d{4}-\d{2}-\d{2}/.test(line)) {
        return false;
      }
      return true;
    })
    .slice(0, 6);
}

export function activeDaysCount(detail: DetailState | null) {
  const days = daySeries(detail);
  if (days.length) {
    return days.filter((item) => item.value > 0).length;
  }
  if (slotsLogged(detail) > 0) {
    return 1;
  }
  return 0;
}

export function averageTrackedMinutes(detail: DetailState | null) {
  const activeDays = activeDaysCount(detail);
  if (activeDays <= 0) {
    return 0;
  }
  return Math.round(totalTrackedMinutes(detail) / activeDays);
}

export function consistencyScore(detail: DetailState | null) {
  const slots = slotsLogged(detail);
  if (slots <= 0) {
    return 0;
  }
  const days = activeDaysCount(detail);
  const baseline = Math.max(days, 1) * 8;
  return Math.min(100, Math.round((slots / baseline) * 100));
}

export function bottleneckLabel(detail: DetailState | null) {
  const gap = largestGap(detail);
  const streak = longestStreak(detail);
  const tracked = totalTrackedMinutes(detail);

  if (tracked === 0) {
    return "No tracked activity";
  }
  if (gap >= 180) {
    return "Large idle gaps";
  }
  if (streak > 0 && streak < 60) {
    return "Short focus streaks";
  }
  if (tracked < 120) {
    return "Low tracked volume";
  }
  return "Healthy focus rhythm";
}

export function intensityLabel(detail: DetailState | null) {
  const minutes = totalTrackedMinutes(detail);
  if (minutes >= 360) {
    return "High-output";
  }
  if (minutes >= 180) {
    return "Solid";
  }
  if (minutes > 0) {
    return "Light";
  }
  return "Empty";
}
