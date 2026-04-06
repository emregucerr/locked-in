"use client";

import React, { useState, useEffect, useMemo, useCallback, useRef, Component } from "react";
import { transform } from "sucrase";
import * as Tremor from "@tremor/react";

// ── Types ──

export interface ReportData {
  title: string;
  code: string;
  duration:
    | { type: "relative"; value: number; unit: string }
    | { type: "absolute"; from: string; to: string };
}

// ── Rate-limited helpers to prevent infinite loops in report code ──

function makeRateLimitedFetcher<P, R>(
  name: string,
  url: string,
  maxCalls: number = 5,
  windowMs: number = 10_000,
): (params: P) => Promise<R> {
  let callCount = 0;
  let windowStart = Date.now();

  return async (params: P = {} as P): Promise<R> => {
    const now = Date.now();
    if (now - windowStart > windowMs) {
      callCount = 0;
      windowStart = now;
    }
    callCount++;
    if (callCount > maxCalls) {
      throw new Error(
        `${name} called too many times (>${maxCalls} in ${windowMs / 1000}s). This usually means useEffect is missing a [] dependency array.`,
      );
    }

    const res = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(params),
    });
    if (!res.ok) throw new Error(`${name} failed: ${res.status}`);
    return res.json();
  };
}

const fetchLogs = makeRateLimitedFetcher<
  { member?: string; from?: string; to?: string; limit?: number },
  { count: number; entries: Array<{ window_start: string; window_end: string; summary: string }> }
>("fetchLogs", "/api/backend/v2/reports/query-logs");

const queryLLM = makeRateLimitedFetcher<
  { prompt: string; system?: string; response_format?: {
    type: "json_schema";
    json_schema: {
      name: string;
      strict: boolean;
      schema: Record<string, unknown>;
    };
  }},
  { content: string }
>("queryLLM", "/api/backend/v2/reports/query-llm", 3, 10_000);

// ── Tremor component scope ──

const TREMOR_SCOPE: Record<string, unknown> = {
  BarChart: Tremor.BarChart,
  LineChart: Tremor.LineChart,
  AreaChart: Tremor.AreaChart,
  DonutChart: Tremor.DonutChart,
  ScatterChart: Tremor.ScatterChart,
  FunnelChart: Tremor.FunnelChart,
  SparkAreaChart: Tremor.SparkAreaChart,
  SparkBarChart: Tremor.SparkBarChart,
  SparkLineChart: Tremor.SparkLineChart,
  Card: Tremor.Card,
  Badge: Tremor.Badge,
  ProgressBar: Tremor.ProgressBar,
  ProgressCircle: Tremor.ProgressCircle,
  CategoryBar: Tremor.CategoryBar,
  BarList: Tremor.BarList,
  Callout: Tremor.Callout,
  Divider: Tremor.Divider,
  Legend: Tremor.Legend,
  List: Tremor.List,
  ListItem: Tremor.ListItem,
  Tracker: Tremor.Tracker,
  Button: Tremor.Button,
  Table: Tremor.Table,
  TableHead: Tremor.TableHead,
  TableHeaderCell: Tremor.TableHeaderCell,
  TableBody: Tremor.TableBody,
  TableRow: Tremor.TableRow,
  TableCell: Tremor.TableCell,
  TableFoot: Tremor.TableFoot,
  TableFooterCell: Tremor.TableFooterCell,
  TabGroup: Tremor.TabGroup,
  TabList: Tremor.TabList,
  Tab: Tremor.Tab,
  TabPanels: Tremor.TabPanels,
  TabPanel: Tremor.TabPanel,
};

const SCOPE_NAMES = [
  "React",
  "useState",
  "useEffect",
  "useMemo",
  "useCallback",
  "useRef",
  "fetchLogs",
  "queryLLM",
  ...Object.keys(TREMOR_SCOPE),
];

const SCOPE_VALUES = [
  React,
  useState,
  useEffect,
  useMemo,
  useCallback,
  useRef,
  fetchLogs,
  queryLLM,
  ...Object.values(TREMOR_SCOPE),
];

// ── Error boundary ──

interface ErrorBoundaryProps {
  children: React.ReactNode;
}
interface ErrorBoundaryState {
  error: Error | null;
}

class ReportErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  constructor(props: ErrorBoundaryProps) {
    super(props);
    this.state = { error: null };
  }

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  render() {
    if (this.state.error) {
      return (
        <div className="report-error">
          <strong>Report rendering error</strong>
          <pre>{this.state.error.message}</pre>
        </div>
      );
    }
    return this.props.children;
  }
}

// ── Dynamic component compiler ──

function stripCodeFences(code: string): string {
  let cleaned = code.trim();
  // Strip leading ```jsx / ```tsx / ``` and trailing ```
  if (cleaned.startsWith("```")) {
    cleaned = cleaned.replace(/^```\w*\n?/, "");
  }
  if (cleaned.endsWith("```")) {
    cleaned = cleaned.replace(/\n?```$/, "");
  }
  return cleaned.trim();
}

function compileReport(code: string): React.FC | { error: string } {
  try {
    const cleanCode = stripCodeFences(code);
    const result = transform(cleanCode, {
      transforms: ["jsx", "typescript"],
      jsxRuntime: "classic",
    });

    const factory = new Function(
      ...SCOPE_NAMES,
      `return function ReportComponent() { ${result.code} }`
    );

    return factory(...SCOPE_VALUES) as React.FC;
  } catch (e: unknown) {
    const msg = e instanceof Error ? e.message : String(e);
    return { error: msg };
  }
}

// ── Duration formatter ──

function formatDuration(duration: ReportData["duration"]): string {
  if (duration.type === "relative") {
    return `Last ${duration.value} ${duration.unit}`;
  }
  return `${duration.from} to ${duration.to}`;
}

// ── Main component ──

export default function ReportRenderer({ report }: { report: ReportData }) {
  // Defer rendering by one frame so the container is in the DOM with proper
  // dimensions before Tremor/Recharts charts measure via ResizeObserver.
  const [ready, setReady] = useState(false);
  useEffect(() => {
    const frame = requestAnimationFrame(() => setReady(true));
    return () => cancelAnimationFrame(frame);
  }, []);

  const compiled = useMemo(() => compileReport(report.code), [report.code]);

  const header = (
    <div className="report-header">
      <h3 className="report-title">{report.title}</h3>
      <span className="report-duration">{formatDuration(report.duration)}</span>
    </div>
  );

  if ("error" in compiled) {
    return (
      <div className="report-container">
        {header}
        <div className="report-error">
          <strong>Compilation error</strong>
          <pre>{compiled.error}</pre>
        </div>
      </div>
    );
  }

  const ReportComponent = compiled;

  return (
    <div className="report-container">
      {header}
      <div className="report-body">
        {ready ? (
          <ReportErrorBoundary>
            <ReportComponent />
          </ReportErrorBoundary>
        ) : (
          <div style={{ minHeight: 200, display: "flex", alignItems: "center", justifyContent: "center", color: "var(--text-secondary)" }}>
            Loading report…
          </div>
        )}
      </div>
    </div>
  );
}
