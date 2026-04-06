"use client";

import React, { useState } from "react";
import { OrganizationSwitcher, UserButton } from "@clerk/nextjs";

export interface ChatHistoryEntry {
  id: string;
  title: string;
  createdAt: number;
}

interface SidebarProps {
  chats: ChatHistoryEntry[];
  activeChatId: string | null;
  onSelectChat: (id: string) => void;
  onNewChat: () => void;
  onDeleteChat: (id: string) => void;
}

export default function Sidebar({
  chats,
  activeChatId,
  onSelectChat,
  onNewChat,
  onDeleteChat,
}: SidebarProps) {
  const [collapsed, setCollapsed] = useState(false);

  return (
    <aside className={`sidebar ${collapsed ? "sidebar-collapsed" : ""}`}>
      <div className="sidebar-top">
        <div className="sidebar-brand">
          <span className="chat-brand-dot" />
          {!collapsed && <strong>Tangerine</strong>}
        </div>
        <button
          className="sidebar-toggle"
          onClick={() => setCollapsed(!collapsed)}
          aria-label={collapsed ? "Expand sidebar" : "Collapse sidebar"}
        >
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
            {collapsed ? (
              <polyline points="9 18 15 12 9 6" />
            ) : (
              <polyline points="15 18 9 12 15 6" />
            )}
          </svg>
        </button>
      </div>

      {!collapsed && (
        <>
          <button className="sidebar-new-chat" onClick={onNewChat}>
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <line x1="12" y1="5" x2="12" y2="19" />
              <line x1="5" y1="12" x2="19" y2="12" />
            </svg>
            New chat
          </button>

          <div className="sidebar-list">
            {chats.map((chat) => (
              <div
                key={chat.id}
                className={`sidebar-item ${chat.id === activeChatId ? "sidebar-item-active" : ""}`}
                onClick={() => onSelectChat(chat.id)}
              >
                <span className="sidebar-item-title">{chat.title}</span>
                <button
                  className="sidebar-item-delete"
                  onClick={(e) => {
                    e.stopPropagation();
                    onDeleteChat(chat.id);
                  }}
                  aria-label="Delete chat"
                >
                  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                    <line x1="18" y1="6" x2="6" y2="18" />
                    <line x1="6" y1="6" x2="18" y2="18" />
                  </svg>
                </button>
              </div>
            ))}
          </div>

          <div className="sidebar-bottom">
            <div className="sidebar-auth">
              <OrganizationSwitcher />
            </div>
            <div className="sidebar-auth">
              <UserButton showName />
            </div>
          </div>
        </>
      )}
    </aside>
  );
}
