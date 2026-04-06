"use client";

import React, { useState, useRef, useEffect, useCallback } from "react";
import ReportRenderer, { type ReportData } from "./ReportRenderer";

interface ToolCall {
  name: string;
  arguments: Record<string, unknown>;
  status: "pending" | "done" | "error";
}

export interface Message {
  role: "user" | "assistant";
  content: string;
  toolCalls?: ToolCall[];
  report?: ReportData;
}

/* ── Markdown renderer ── */

function MarkdownLite({ text }: { text: string }) {
  const lines = text.split("\n");
  const elements: React.ReactNode[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    if (line.startsWith("```")) {
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !lines[i].startsWith("```")) {
        codeLines.push(lines[i]);
        i++;
      }
      i++;
      elements.push(
        <pre key={elements.length} className="chat-code-block">
          <code>{codeLines.join("\n")}</code>
        </pre>
      );
      continue;
    }

    if (line.startsWith("### ")) {
      elements.push(<h4 key={elements.length}>{inlineFormat(line.slice(4))}</h4>);
      i++; continue;
    }
    if (line.startsWith("## ")) {
      elements.push(<h3 key={elements.length}>{inlineFormat(line.slice(3))}</h3>);
      i++; continue;
    }
    if (line.startsWith("# ")) {
      elements.push(<h2 key={elements.length}>{inlineFormat(line.slice(2))}</h2>);
      i++; continue;
    }

    if (/^[-*] /.test(line)) {
      const listItems: React.ReactNode[] = [];
      while (i < lines.length && /^[-*] /.test(lines[i])) {
        listItems.push(<li key={listItems.length}>{inlineFormat(lines[i].slice(2))}</li>);
        i++;
      }
      elements.push(<ul key={elements.length}>{listItems}</ul>);
      continue;
    }

    if (/^\d+\. /.test(line)) {
      const listItems: React.ReactNode[] = [];
      while (i < lines.length && /^\d+\. /.test(lines[i])) {
        listItems.push(
          <li key={listItems.length}>{inlineFormat(lines[i].replace(/^\d+\. /, ""))}</li>
        );
        i++;
      }
      elements.push(<ol key={elements.length}>{listItems}</ol>);
      continue;
    }

    if (line.trim() === "") { i++; continue; }

    elements.push(<p key={elements.length}>{inlineFormat(line)}</p>);
    i++;
  }

  return <>{elements}</>;
}

function inlineFormat(text: string): React.ReactNode {
  const parts: React.ReactNode[] = [];
  let remaining = text;
  let key = 0;

  while (remaining.length > 0) {
    const codeMatch = remaining.match(/^(.*?)`([^`]+)`/);
    if (codeMatch) {
      if (codeMatch[1]) parts.push(boldFormat(codeMatch[1], key++));
      parts.push(<code key={key++} className="chat-inline-code">{codeMatch[2]}</code>);
      remaining = remaining.slice(codeMatch[0].length);
      continue;
    }
    const boldMatch = remaining.match(/^(.*?)\*\*([^*]+)\*\*/);
    if (boldMatch) {
      if (boldMatch[1]) parts.push(boldMatch[1]);
      parts.push(<strong key={key++}>{boldMatch[2]}</strong>);
      remaining = remaining.slice(boldMatch[0].length);
      continue;
    }
    parts.push(remaining);
    break;
  }
  return parts.length === 1 ? parts[0] : <>{parts}</>;
}

function boldFormat(text: string, baseKey: number): React.ReactNode {
  const boldMatch = text.match(/^(.*?)\*\*([^*]+)\*\*(.*)/);
  if (boldMatch) {
    return (
      <>
        {boldMatch[1]}
        <strong key={baseKey}>{boldMatch[2]}</strong>
        {boldMatch[3]}
      </>
    );
  }
  return text;
}

/* ── Tool call card ── */

function formatToolLabel(name: string, args: Record<string, unknown>): string {
  if (name === "list_team_members") return "Listing team members";

  if (name === "fetch_member_logs") {
    const parts: string[] = [];
    if (args.member) parts.push(String(args.member));
    if (args.from || args.to) {
      parts.push([args.from, args.to].filter(Boolean).join(" to "));
    }
    return parts.length ? `Fetching logs · ${parts.join(" · ")}` : "Fetching member logs";
  }

  if (name === "create_report") {
    const title = args.title ? String(args.title) : "";
    return title ? `Creating report · ${title}` : "Creating report";
  }
  if (name === "update_report") return "Updating report";
  if (name === "preview_report") return "Previewing report";

  return name;
}

function ToolCallCard({ tc }: { tc: ToolCall }) {
  const label = formatToolLabel(tc.name, tc.arguments);
  const isPending = tc.status === "pending";

  return (
    <div className={`tool-line ${isPending ? "tool-line-pending" : "tool-line-done"}`}>
      {isPending ? (
        <div className="tool-line-spinner" />
      ) : (
        <svg className="tool-line-check" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
          <polyline points="20 6 9 17 4 12" />
        </svg>
      )}
      <span className={`tool-line-label ${isPending ? "tool-line-shimmer" : ""}`}>{label}</span>
    </div>
  );
}

/* ── NDJSON stream reader ── */

interface StreamEvent {
  type: "tool_start" | "tool_done" | "token" | "response" | "error" | "report";
  name?: string;
  arguments?: Record<string, unknown>;
  status?: string;
  content?: string;
  message?: string;
  title?: string;
  code?: string;
  duration?: ReportData["duration"];
}

async function readStream(
  response: Response,
  onToolStart: (name: string, args: Record<string, unknown>) => void,
  onToolDone: (name: string, args: Record<string, unknown>, status: string) => void,
  onToken: (content: string) => void,
  onResponse: (content: string) => void,
  onError: (message: string) => void,
  onReport: (report: ReportData) => void,
) {
  const reader = response.body?.getReader();
  if (!reader) { onError("No response body"); return; }

  const decoder = new TextDecoder();
  let buffer = "";

  while (true) {
    const { done, value } = await reader.read();
    if (done) break;

    buffer += decoder.decode(value, { stream: true });
    const lines = buffer.split("\n");
    buffer = lines.pop() ?? "";

    for (const line of lines) {
      const trimmed = line.trim();
      if (!trimmed) continue;
      try {
        const event: StreamEvent = JSON.parse(trimmed);
        switch (event.type) {
          case "tool_start":
            onToolStart(event.name ?? "", event.arguments ?? {});
            break;
          case "tool_done":
            onToolDone(event.name ?? "", event.arguments ?? {}, event.status ?? "done");
            break;
          case "token":
            onToken(event.content ?? "");
            break;
          case "response":
            onResponse(event.content ?? "");
            break;
          case "error":
            onError(event.message ?? "Unknown error");
            break;
          case "report":
            if (event.title && event.code && event.duration) {
              onReport({ title: event.title, code: event.code, duration: event.duration });
            }
            break;
        }
      } catch {
        // skip malformed lines
      }
    }
  }

  // Process remaining buffer
  if (buffer.trim()) {
    try {
      const event: StreamEvent = JSON.parse(buffer.trim());
      if (event.type === "token") onToken(event.content ?? "");
      else if (event.type === "response") onResponse(event.content ?? "");
      else if (event.type === "error") onError(event.message ?? "Unknown error");
      else if (event.type === "report" && event.title && event.code && event.duration) {
        onReport({ title: event.title, code: event.code, duration: event.duration });
      }
    } catch {
      // ignore
    }
  }
}

/* ── Main chat ── */

const SUGGESTIONS = [
  "Who's on the team?",
  "What did the team work on today?",
  "Show me this week's activity",
];

interface ChatProps {
  initialMessages?: Message[];
  onMessagesChange?: (messages: Message[]) => void;
}

export default function Chat({ initialMessages, onMessagesChange }: ChatProps) {
  const [messages, setMessages] = useState<Message[]>(initialMessages ?? []);
  const [input, setInput] = useState("");
  const [loading, setLoading] = useState(false);
  const [pendingToolCalls, setPendingToolCalls] = useState<ToolCall[]>([]);
  const [streamingContent, setStreamingContent] = useState("");
  const bottomRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);

  // Reset messages when initialMessages changes (switching chats)
  useEffect(() => {
    setMessages(initialMessages ?? []);
  }, [initialMessages]);

  const updateMessages = useCallback(
    (msgs: Message[]) => {
      setMessages(msgs);
      onMessagesChange?.(msgs);
    },
    [onMessagesChange]
  );

  const scrollToBottom = useCallback(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, []);

  useEffect(() => { scrollToBottom(); }, [messages, loading, pendingToolCalls, streamingContent, scrollToBottom]);
  useEffect(() => { inputRef.current?.focus(); }, []);

  const sendMessage = useCallback(
    async (text: string) => {
      const trimmed = text.trim();
      if (!trimmed || loading) return;

      const userMsg: Message = { role: "user", content: trimmed };
      const newMessages = [...messages, userMsg];
      updateMessages(newMessages);
      setInput("");
      setLoading(true);
      setPendingToolCalls([]);

      const toolCalls: ToolCall[] = [];
      let reportData: ReportData | undefined;
      let streamedContent = "";

      try {
        const res = await fetch("/api/chat", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ messages: newMessages }),
        });

        if (!res.ok) {
          const err = await res.json().catch(() => ({ error: "Request failed" }));
          updateMessages([
            ...newMessages,
            { role: "assistant", content: `Something went wrong: ${err.error ?? err.detail ?? "Unknown error"}` },
          ]);
          return;
        }

        await readStream(
          res,
          // onToolStart
          (name, args) => {
            // New tool round — reset streaming content from previous round
            streamedContent = "";
            setStreamingContent("");
            // Update existing pending entry if this is a re-emit with full args
            const existing = toolCalls.find(
              (t) => t.name === name && t.status === "pending"
            );
            if (existing) {
              existing.arguments = args;
            } else {
              toolCalls.push({ name, arguments: args, status: "pending" });
            }
            setPendingToolCalls([...toolCalls]);
          },
          // onToolDone
          (name, args, status) => {
            const idx = toolCalls.findIndex(
              (t) => t.name === name && t.status === "pending"
            );
            if (idx >= 0) {
              toolCalls[idx] = { name, arguments: args, status: status as ToolCall["status"] };
            }
            setPendingToolCalls([...toolCalls]);
          },
          // onToken
          (content) => {
            streamedContent += content;
            setStreamingContent(streamedContent);
          },
          // onResponse
          (content) => {
            setStreamingContent("");
            updateMessages([
              ...newMessages,
              {
                role: "assistant",
                content,
                toolCalls: toolCalls.length > 0 ? [...toolCalls] : undefined,
                report: reportData,
              },
            ]);
            setPendingToolCalls([]);
          },
          // onError
          (message) => {
            setStreamingContent("");
            updateMessages([
              ...newMessages,
              { role: "assistant", content: `Something went wrong: ${message}` },
            ]);
            setPendingToolCalls([]);
          },
          // onReport
          (report) => {
            reportData = report;
          },
        );
      } catch {
        setStreamingContent("");
        updateMessages([
          ...newMessages,
          { role: "assistant", content: "Failed to connect. Please check your connection and try again." },
        ]);
        setPendingToolCalls([]);
      } finally {
        setLoading(false);
        setStreamingContent("");
        inputRef.current?.focus();
      }
    },
    [messages, loading, updateMessages]
  );

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    sendMessage(input);
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      sendMessage(input);
    }
  };

  return (
    <div className="chat-container">
      <div className="chat-messages">
        {messages.length === 0 && !loading && (
          <div className="chat-empty">
            <div className="chat-empty-icon">
              <svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
                <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
              </svg>
            </div>
            <h2>What would you like to know?</h2>
            <p>Ask about your team&apos;s activity, focus time, or what anyone has been working on.</p>
            <div className="chat-suggestions">
              {SUGGESTIONS.map((s) => (
                <button key={s} className="chat-suggestion" onClick={() => sendMessage(s)}>
                  {s}
                </button>
              ))}
            </div>
          </div>
        )}

        {messages.map((msg, i) => (
          <div key={i} className={`chat-bubble chat-bubble-${msg.role}`}>
            {msg.role === "assistant" && msg.toolCalls && msg.toolCalls.length > 0 && (
              <div className="tool-cards">
                {msg.toolCalls.map((tc, j) => (
                  <ToolCallCard key={j} tc={tc} />
                ))}
              </div>
            )}
            {msg.report && <ReportRenderer report={msg.report} />}
            {msg.role === "assistant" ? (
              <div className="chat-bubble-content">
                <MarkdownLite text={msg.content} />
              </div>
            ) : (
              <div className="chat-bubble-content">{msg.content}</div>
            )}
          </div>
        ))}

        {loading && (
          <div className="chat-bubble chat-bubble-assistant">
            {pendingToolCalls.length > 0 && (
              <div className="tool-cards">
                {pendingToolCalls.map((tc, j) => (
                  <ToolCallCard key={j} tc={tc} />
                ))}
              </div>
            )}
            <div className="chat-bubble-content">
              {streamingContent ? (
                <MarkdownLite text={streamingContent} />
              ) : (
                <div className="chat-typing">
                  <span />
                  <span />
                  <span />
                </div>
              )}
            </div>
          </div>
        )}

        <div ref={bottomRef} />
      </div>

      <form className="chat-input-bar" onSubmit={handleSubmit}>
        <textarea
          ref={inputRef}
          className="chat-input"
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={handleKeyDown}
          placeholder="Ask about your team..."
          rows={1}
          disabled={loading}
        />
        <button
          type="submit"
          className="chat-send"
          disabled={!input.trim() || loading}
          aria-label="Send message"
        >
          <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
            <line x1="22" y1="2" x2="11" y2="13" />
            <polygon points="22 2 15 22 11 13 2 9 22 2" />
          </svg>
        </button>
      </form>
    </div>
  );
}
