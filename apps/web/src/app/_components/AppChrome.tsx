"use client";

import React, { useState, useCallback, useEffect, useRef } from "react";
import Sidebar, { ChatHistoryEntry } from "./Sidebar";
import Chat, { Message } from "./Chat";

const STORAGE_KEY = "tangerine_chats";

interface StoredChat {
  id: string;
  title: string;
  createdAt: number;
  messages: Message[];
}

function loadChats(): StoredChat[] {
  if (typeof window === "undefined") return [];
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    return raw ? JSON.parse(raw) : [];
  } catch {
    return [];
  }
}

function saveChats(chats: StoredChat[]) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(chats));
  } catch {
    // storage full or unavailable
  }
}

function generateId(): string {
  return Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
}

function deriveTitle(messages: Message[]): string {
  const first = messages.find((m) => m.role === "user");
  if (!first) return "New chat";
  const text = first.content.trim();
  return text.length > 40 ? text.slice(0, 40) + "..." : text;
}

export default function AppChrome() {
  const [chats, setChats] = useState<StoredChat[]>([]);
  const [activeChatId, setActiveChatId] = useState<string | null>(null);
  const [mounted, setMounted] = useState(false);

  // chatKey controls when the Chat component remounts. It only changes
  // on explicit user actions (select chat, new chat), NOT when we
  // auto-assign an id to a fresh conversation.
  const [chatKey, setChatKey] = useState(0);

  const activeChatIdRef = useRef(activeChatId);
  activeChatIdRef.current = activeChatId;

  useEffect(() => {
    setChats(loadChats());
    setMounted(true);
  }, []);

  const activeChat = chats.find((c) => c.id === activeChatId) ?? null;

  const handleMessagesChange = useCallback((messages: Message[]) => {
    const currentId = activeChatIdRef.current;

    if (currentId) {
      setChats((prev) => {
        const updated = prev.map((c) =>
          c.id === currentId
            ? { ...c, messages, title: deriveTitle(messages) }
            : c
        );
        saveChats(updated);
        return updated;
      });
    } else {
      // First message in a new chat — assign an id without remounting
      const newId = generateId();
      activeChatIdRef.current = newId;
      setActiveChatId(newId);
      setChats((prev) => {
        const newChat: StoredChat = {
          id: newId,
          title: deriveTitle(messages),
          createdAt: Date.now(),
          messages,
        };
        const updated = [newChat, ...prev];
        saveChats(updated);
        return updated;
      });
    }
  }, []);

  const handleNewChat = useCallback(() => {
    setActiveChatId(null);
    setChatKey((k) => k + 1); // remount Chat to reset state
  }, []);

  const handleSelectChat = useCallback((id: string) => {
    setActiveChatId(id);
    setChatKey((k) => k + 1); // remount Chat to load different conversation
  }, []);

  const handleDeleteChat = useCallback((id: string) => {
    setChats((prev) => {
      const updated = prev.filter((c) => c.id !== id);
      saveChats(updated);
      return updated;
    });
    if (activeChatIdRef.current === id) {
      setActiveChatId(null);
      setChatKey((k) => k + 1);
    }
  }, []);

  const historyEntries: ChatHistoryEntry[] = chats.map((c) => ({
    id: c.id,
    title: c.title,
    createdAt: c.createdAt,
  }));

  if (!mounted) {
    return (
      <div className="app-layout">
        <aside className="sidebar" />
        <main className="chat-main">
          <div className="chat-container" />
        </main>
      </div>
    );
  }

  return (
    <div className="app-layout">
      <Sidebar
        chats={historyEntries}
        activeChatId={activeChatId}
        onSelectChat={handleSelectChat}
        onNewChat={handleNewChat}
        onDeleteChat={handleDeleteChat}
      />
      <main className="chat-main">
        <Chat
          key={chatKey}
          initialMessages={activeChat?.messages}
          onMessagesChange={handleMessagesChange}
        />
      </main>
    </div>
  );
}
