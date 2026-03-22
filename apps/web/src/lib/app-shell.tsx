"use client";

import { createContext, useContext, useEffect, useMemo, useState } from "react";

export type NavTab = "overview" | "sessions" | "trends" | "reports" | "team";

export const NAV_ITEMS: Array<{ id: NavTab; label: string; hint: string }> = [
  { id: "overview", label: "Overview", hint: "Daily operating surface" },
  { id: "sessions", label: "Sessions", hint: "Execution quality and cadence" },
  { id: "trends", label: "Trends", hint: "Patterns, consistency, bottlenecks" },
  { id: "reports", label: "Reports", hint: "Period history and narratives" },
  { id: "team", label: "Team", hint: "Manager layer next" }
];

type AppShellContextValue = {
  activeTab: NavTab;
  setActiveTab: (tab: NavTab) => void;
  sidebarCollapsed: boolean;
  setSidebarCollapsed: (collapsed: boolean) => void;
};

const AppShellContext = createContext<AppShellContextValue | null>(null);

export function AppShellProvider(props: { children: React.ReactNode }) {
  const [activeTab, setActiveTab] = useState<NavTab>("overview");
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);

  useEffect(() => {
    const stored = globalThis.window?.localStorage.getItem("tracker-sidebar-collapsed");
    if (stored === "1") {
      setSidebarCollapsed(true);
    }
  }, []);

  useEffect(() => {
    globalThis.window?.localStorage.setItem(
      "tracker-sidebar-collapsed",
      sidebarCollapsed ? "1" : "0"
    );
  }, [sidebarCollapsed]);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      const target = event.target as HTMLElement | null;
      const tag = target?.tagName ?? "";
      if (tag === "INPUT" || tag === "TEXTAREA") {
        return;
      }

      if (event.key === "1") {
        setActiveTab("overview");
      }
      if (event.key === "2") {
        setActiveTab("sessions");
      }
      if (event.key === "3") {
        setActiveTab("trends");
      }
      if (event.key === "4") {
        setActiveTab("reports");
      }
      if (event.key === "5") {
        setActiveTab("team");
      }
      if (event.key === "[") {
        setSidebarCollapsed(true);
      }
      if (event.key === "]") {
        setSidebarCollapsed(false);
      }
    }

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const value = useMemo(
    () => ({
      activeTab,
      setActiveTab,
      sidebarCollapsed,
      setSidebarCollapsed
    }),
    [activeTab, sidebarCollapsed]
  );

  return <AppShellContext.Provider value={value}>{props.children}</AppShellContext.Provider>;
}

export function useAppShell() {
  const value = useContext(AppShellContext);
  if (!value) {
    throw new Error("useAppShell must be used within AppShellProvider");
  }
  return value;
}
