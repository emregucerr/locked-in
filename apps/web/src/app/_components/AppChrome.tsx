"use client";

import { OrganizationSwitcher, UserButton } from "@clerk/nextjs";

import { AppShellProvider, NAV_ITEMS, useAppShell } from "@/lib/app-shell";

export default function AppChrome(props: { children: React.ReactNode }) {
  return (
    <AppShellProvider>
      <AppChromeInner>{props.children}</AppChromeInner>
    </AppShellProvider>
  );
}

function AppChromeInner(props: { children: React.ReactNode }) {
  const { activeTab, setActiveTab, sidebarCollapsed, setSidebarCollapsed } = useAppShell();

  return (
    <div className={`app-shell ${sidebarCollapsed ? "is-collapsed" : ""}`}>
      <aside className="app-sidebar">
        <div className="app-sidebar-top">
          <div className="app-brand">
            <span className="app-brand-dot" />
            {!sidebarCollapsed ? (
              <div>
                <strong>Locked In</strong>
                <small>Productivity tracker</small>
              </div>
            ) : null}
          </div>
          <button
            type="button"
            className="app-sidebar-toggle"
            onClick={() => setSidebarCollapsed(!sidebarCollapsed)}
            aria-label={sidebarCollapsed ? "Expand sidebar" : "Collapse sidebar"}
          >
            {sidebarCollapsed ? "›" : "‹"}
          </button>
        </div>

        <div className="app-sidebar-section">
          {!sidebarCollapsed ? <p className="eyebrow">Workspace</p> : null}
          {!sidebarCollapsed ? (
            <p className="sidebar-copy subtle">
              Review your own work patterns here. Team rollups stay out of the way until they are actually useful.
            </p>
          ) : null}
        </div>

        <nav className="app-nav" aria-label="App sections">
          {NAV_ITEMS.map((item, index) => (
            <button
              key={item.id}
              type="button"
              className={`app-nav-item ${activeTab === item.id ? "is-active" : ""}`}
              onClick={() => setActiveTab(item.id)}
              title={sidebarCollapsed ? `${item.label}: ${item.hint}` : undefined}
            >
              <span className="app-nav-key">0{index + 1}</span>
              {!sidebarCollapsed ? (
                <span className="app-nav-copy">
                  <strong>{item.label}</strong>
                  <small>{item.hint}</small>
                </span>
              ) : null}
            </button>
          ))}
        </nav>

        <div className="app-sidebar-section app-sidebar-meta">
          {!sidebarCollapsed ? (
            <>
              <div className="sidebar-meta-row">
                <span className="sidebar-label">Mode</span>
                <strong>Personal review</strong>
              </div>
              <div className="sidebar-meta-row">
                <span className="sidebar-label">Scope</span>
                <strong>Saved reports + live fallback</strong>
              </div>
            </>
          ) : null}
        </div>

        <div className="app-sidebar-footer">
          {!sidebarCollapsed ? (
            <div className="app-sidebar-auth">
              <OrganizationSwitcher />
              <UserButton />
            </div>
          ) : (
            <div className="app-sidebar-auth-collapsed">
              <UserButton />
            </div>
          )}
        </div>
      </aside>
      <div className="app-shell-body">{props.children}</div>
    </div>
  );
}
