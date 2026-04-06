import { NextResponse } from "next/server";
import { transform } from "sucrase";

/**
 * Preview endpoint for report components.
 * Called by the Rust backend during the agent's preview_report tool.
 *
 * Validates that the report code:
 * 1. Compiles as JSX/TypeScript (Sucrase transform)
 * 2. Can be instantiated as a function (no syntax errors in function body)
 * 3. Doesn't throw during initial invocation with mock scope
 *
 * Full rendering with Tremor happens client-side only.
 *
 * POST { code: string }
 * Returns { ok: true, validated: true } on success
 * or { errors: string[] } on failure.
 */

// Tremor component names the LLM can reference — used as no-op stubs for validation
const TREMOR_COMPONENT_NAMES = [
  "BarChart", "LineChart", "AreaChart", "DonutChart", "ScatterChart", "FunnelChart",
  "SparkAreaChart", "SparkBarChart", "SparkLineChart",
  "Card", "Badge", "ProgressBar", "ProgressCircle", "CategoryBar",
  "BarList", "Callout", "Divider", "Legend", "List", "ListItem", "Tracker", "Button",
  "Table", "TableHead", "TableHeaderCell", "TableBody", "TableRow", "TableCell",
  "TableFoot", "TableFooterCell",
  "TabGroup", "TabList", "Tab", "TabPanels", "TabPanel",
];

// Minimal mock React for validation (no actual rendering)
function createMockReact() {
  const createElement = (..._args: unknown[]) => ({ $$typeof: Symbol.for("react.element") });
  const noop = () => {};
  const useStateMock = (init: unknown) => [init, noop];
  const useEffectMock = noop;
  const useMemoMock = (fn: () => unknown) => fn();
  const useCallbackMock = (fn: unknown) => fn;
  const useRefMock = (init: unknown) => ({ current: init });

  const mockReact = {
    createElement,
    useState: useStateMock,
    useEffect: useEffectMock,
    useMemo: useMemoMock,
    useCallback: useCallbackMock,
    useRef: useRefMock,
    Fragment: Symbol.for("react.fragment"),
  };

  return mockReact;
}

// Stub component factory — returns a function that calls React.createElement
function stubComponent() {
  return (..._args: unknown[]) => ({ $$typeof: Symbol.for("react.element") });
}

const SCOPE_NAMES = [
  "React",
  "useState",
  "useEffect",
  "useMemo",
  "useCallback",
  "useRef",
  "fetchLogs",
  "queryLLM",
  ...TREMOR_COMPONENT_NAMES,
];

function buildScopeValues() {
  const mockReact = createMockReact();
  const mockFetchLogs = async () => ({ count: 0, entries: [] });
  const mockQueryLLM = async () => ({ content: "" });

  return [
    mockReact,
    mockReact.useState,
    mockReact.useEffect,
    mockReact.useMemo,
    mockReact.useCallback,
    mockReact.useRef,
    mockFetchLogs,
    mockQueryLLM,
    ...TREMOR_COMPONENT_NAMES.map(() => stubComponent()),
  ];
}

export async function POST(req: Request) {
  try {
    const { code } = await req.json();

    if (!code || typeof code !== "string") {
      return NextResponse.json(
        { errors: ["'code' field is required and must be a string"] },
        { status: 400 }
      );
    }

    // Strip code fences if LLM wrapped in ```
    let cleanCode = code.trim();
    if (cleanCode.startsWith("```")) {
      cleanCode = cleanCode.replace(/^```\w*\n?/, "");
    }
    if (cleanCode.endsWith("```")) {
      cleanCode = cleanCode.replace(/\n?```$/, "");
    }
    cleanCode = cleanCode.trim();

    // Step 1: Transform JSX to JS
    let transformed: string;
    try {
      const result = transform(cleanCode, {
        transforms: ["jsx", "typescript"],
        jsxRuntime: "classic",
      });
      transformed = result.code;
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : String(e);
      return NextResponse.json({ errors: [`JSX compilation error: ${msg}`] });
    }

    // Step 2: Create component function
    let componentFn: () => unknown;
    try {
      const factory = new Function(
        ...SCOPE_NAMES,
        `return function ReportComponent() { ${transformed} }`
      );
      componentFn = factory(...buildScopeValues());
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : String(e);
      return NextResponse.json({
        errors: [`Component creation error: ${msg}`],
      });
    }

    // Step 3: Try invoking the component with mock scope
    // This catches runtime errors like undefined variables, bad logic, etc.
    try {
      componentFn();
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : String(e);
      return NextResponse.json({
        errors: [`Component execution error: ${msg}`],
      });
    }

    return NextResponse.json({ ok: true, validated: true });
  } catch (e: unknown) {
    const msg = e instanceof Error ? e.message : String(e);
    return NextResponse.json(
      { errors: [`Unexpected error: ${msg}`] },
      { status: 500 }
    );
  }
}
