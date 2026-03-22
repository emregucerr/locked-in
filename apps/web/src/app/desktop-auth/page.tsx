"use client";

import { SignIn, SignedIn, SignedOut, useAuth } from "@clerk/nextjs";
import { Suspense, useEffect, useMemo, useState } from "react";
import { useSearchParams } from "next/navigation";

function encode(s: string) {
  // Avoid pulling in extra deps; enough for our callback/state query usage.
  return encodeURIComponent(s);
}

export default function DesktopAuthPage() {
  return (
    <Suspense fallback={<div style={{ padding: 20, fontFamily: "system-ui" }}>Loading…</div>}>
      <DesktopAuthInner />
    </Suspense>
  );
}

function DesktopAuthInner() {
  const sp = useSearchParams();
  const callback = sp.get("callback") ?? "";
  const callbackForm = sp.get("callback_form") ?? "";
  const state = sp.get("state") ?? "";
  const template = sp.get("template") ?? "";

  const { isSignedIn } = useAuth();
  const [status, setStatus] = useState<string>("idle");
  const [error, setError] = useState<string>("");

  const canSend = useMemo(() => {
    return Boolean((callback || callbackForm) && state);
  }, [callback, callbackForm, state]);

  useEffect(() => {
    let cancelled = false;
    async function run() {
      if (!isSignedIn) return;
      if (!canSend) {
        setStatus("error");
        setError("Missing callback or state query parameters.");
        return;
      }

      try {
        setStatus("minting_collector_token");
        const mintRes = await fetch(`/api/backend/collector-token?template=${encode(template)}`, {
          method: "GET"
        });
        const mintText = await mintRes.text();
        if (!mintRes.ok) {
          throw new Error(`Failed to mint collector token: ${mintRes.status} ${mintText}`.trim());
        }
        let minted: any;
        try {
          minted = JSON.parse(mintText);
        } catch {
          throw new Error(`Invalid mint response: ${mintText}`.trim());
        }
        const token = String(minted?.token ?? "");
        const tokenId = minted?.token_id ? String(minted.token_id) : "";
        if (!token) throw new Error("Minted collector token missing token.");
        if (cancelled) return;

        // Prefer an actual form POST to the loopback server.
        // This avoids CORS and avoids "mixed content" blocks if this page is served over HTTPS.
        if (callbackForm) {
          setStatus("posting");
          const form = document.createElement("form");
          form.method = "POST";
          form.action = callbackForm;
          form.style.display = "none";

          const add = (name: string, value: string) => {
            const i = document.createElement("input");
            i.type = "hidden";
            i.name = name;
            i.value = value;
            form.appendChild(i);
          };
          add("token", token);
          add("state", state);
          if (tokenId) add("token_id", tokenId);

          document.body.appendChild(form);
          form.submit();
          return;
        }

        // Fallback: JSON POST (requires CORS + no mixed-content blocks).
        setStatus("posting");
        const res = await fetch(callback, {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ token, token_id: tokenId || undefined, state })
        });
        if (!res.ok) {
          const body = await res.text().catch(() => "");
          throw new Error(`Callback failed: ${res.status} ${body}`.trim());
        }
        if (cancelled) return;

        setStatus("done");
      } catch (e: any) {
        if (cancelled) return;
        setStatus("error");
        setError(e?.message ?? String(e));
      }
    }
    run();
    return () => {
      cancelled = true;
    };
  }, [isSignedIn, canSend, callback, callbackForm, state, template]);

  return (
    <div style={{ maxWidth: 720, margin: "40px auto", padding: 20, fontFamily: "system-ui" }}>
      <h1>Desktop Sign-In</h1>
      <p>
        This page mints a collector token (for uploads) and sends it to your local desktop app.
      </p>

      <SignedOut>
        <SignIn />
      </SignedOut>

      <SignedIn>
        {!canSend ? (
          <pre style={{ whiteSpace: "pre-wrap" }}>
            Missing query params. Expected: `?callback=...&state=...`
          </pre>
        ) : null}

        {status === "idle" || status === "minting_collector_token" || status === "posting" ? (
          <p>Completing sign-in: {status}…</p>
        ) : null}

        {status === "done" ? (
          <>
            <p>Success. You can close this tab and return to the desktop app.</p>
            <p style={{ opacity: 0.7 }}>
              (If the desktop app is still not uploading, it may be rejecting the token or the backend
              may require a specific token template.)
            </p>
          </>
        ) : null}

        {status === "error" ? (
          <>
            <p>Failed.</p>
            <pre style={{ whiteSpace: "pre-wrap" }}>{error}</pre>
            <p style={{ opacity: 0.7 }}>
              Make sure you opened this page from the desktop app (so callback/state are present).
            </p>
          </>
        ) : null}
      </SignedIn>
    </div>
  );
}
