/* global window */

function $(id) {
  return document.getElementById(id);
}

function setText(id, text) {
  const el = $(id);
  if (!el) return;
  el.textContent = text;
}

function setBadge(id, text, tone) {
  const el = $(id);
  if (!el) return;
  el.textContent = text;
  el.dataset.tone = tone || "neutral";
}

function setHidden(id, hidden) {
  const el = $(id);
  if (!el) return;
  el.classList.toggle("hidden", hidden);
}

function clearError() {
  setText("errBox", "");
}

function showError(err) {
  const msg = err && err.message ? err.message : String(err);
  setText("errBox", msg);
}

async function invoke(cmd, args) {
  const invokeFn =
    (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) ||
    (window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke);
  if (typeof invokeFn !== "function") {
    throw new Error("Tauri bridge not available (invoke function missing).");
  }
  return await invokeFn(cmd, args || {});
}

function fmtIso(s) {
  if (!s) return "—";
  try {
    const d = new Date(s);
    if (isNaN(d.getTime())) return s;
    return d.toLocaleString();
  } catch {
    return s;
  }
}

function openCommandPalette() {
  const palette = $("commandPalette");
  palette.classList.remove("hidden");
  palette.setAttribute("aria-hidden", "false");
}

function closeCommandPalette() {
  const palette = $("commandPalette");
  palette.classList.add("hidden");
  palette.setAttribute("aria-hidden", "true");
}

async function refreshAuth() {
  const st = await invoke("get_auth_status");
  const signedIn = !!st.signed_in;

  setText("authSignedIn", signedIn ? "Yes" : "No");
  setText("authExp", st.store || "—");
  setText("heroAuth", signedIn ? "Authenticated" : "Needs sign-in");
  setBadge("authBadge", signedIn ? "Active" : "Locked", signedIn ? "success" : "warning");

  if (!signedIn) {
    setText("authHint", "Not signed in. Uploads remain blocked until authentication completes.");
  } else {
    setText("authHint", `Signed in via ${st.token_kind}. Store ${st.store || "default"} is active.`);
  }
}

async function refreshPermissions() {
  const st = await invoke("get_permission_status");
  const missing = [];
  if (!st.screen_recording_granted) missing.push("Screen Recording");
  if (!st.accessibility_granted) missing.push("Accessibility");

  setText("screenRecordingStatus", st.screen_recording_granted ? "Granted" : "Missing");
  setText("accessibilityStatus", st.accessibility_granted ? "Granted" : "Missing");

  if (missing.length === 0) {
    setHidden("permissionBar", true);
    return;
  }

  setHidden("permissionBar", false);
  setText("permissionTitle", `${missing.join(" + ")} access required`);
  setText(
    "permissionHint",
    "Locked In needs these macOS permissions to capture screenshots and global input. Use Grant access to trigger the system prompt or reopen Privacy & Security."
  );
}

async function refreshDiagnostics() {
  const st = await invoke("get_capture_diagnostics");
  setText("diagLatestScreenshot", st.latest_screenshot_at ? fmtIso(st.latest_screenshot_at) : "—");
  setText("diagLatestKeyEvent", st.latest_key_event_at ? fmtIso(st.latest_key_event_at) : "—");
  setText("diagLatestTyping", st.latest_typing_segment_at ? fmtIso(st.latest_typing_segment_at) : "—");
  setText(
    "diagTotals",
    `${st.screenshot_count} shots · ${st.key_event_count} keys · ${st.typing_segment_count} segments`
  );
}

async function refreshCollector() {
  const st = await invoke("get_status");
  const running = !!st.running;
  const paused = st.paused_reason ? String(st.paused_reason) : "Live";

  setText("cRunning", running ? "Running" : "Stopped");
  setText("cLast", st.last_capture_at ? fmtIso(st.last_capture_at) : "—");
  setText("cQueue", String(st.queue_depth ?? "—"));
  setText("cDropped", String(st.dropped_events ?? "—"));
  setText("heroCollector", running ? "Capturing" : "Idle");
  setBadge("collectorBadge", running ? "Running" : "Stopped", running ? "success" : "warning");
  setBadge("pausedBadge", paused, st.paused_reason ? "warning" : "neutral");
}

async function refreshAll() {
  clearError();
  setText("nowPill", new Date().toLocaleTimeString());
  await Promise.all([refreshAuth(), refreshCollector(), refreshPermissions(), refreshDiagnostics()]);
}

async function runAction(action) {
  clearError();

  switch (action) {
    case "refresh":
      await refreshAll();
      break;
    case "pause":
      await invoke("pause_collection");
      await Promise.all([refreshCollector(), refreshDiagnostics()]);
      break;
    case "resume":
      await invoke("resume_collection");
      await Promise.all([refreshCollector(), refreshDiagnostics()]);
      break;
    case "sign-in":
      setText("authHint", "Opening browser…");
      await invoke("start_sign_in");
      await refreshAuth();
      break;
    case "sign-out":
      await invoke("sign_out");
      await refreshAuth();
      break;
    case "upload": {
      setText("reporterHint", "Uploading...");
      const r = await invoke("trigger_report_now", { allowPartial: true });
      if (r && r.job_id) {
        setText("reporterHint", `Triggered ${r.mode} job ${r.job_id}.`);
      } else {
        const extra = r && r.error ? ` Error: ${r.error}` : "";
        setText("reporterHint", `Triggered ${r.mode} without a job.${extra}`);
        if (r && r.error) setText("errBox", String(r.error));
      }
      break;
    }
    case "permissions":
      await invoke("request_permissions");
      await refreshPermissions();
      break;
    case "open-screen-recording":
      await invoke("open_screen_recording_settings");
      break;
    case "open-accessibility":
      await invoke("open_accessibility_settings");
      break;
    default:
      break;
  }
}

function wireButtons() {
  $("btnRefresh").addEventListener("click", () => runAction("refresh").catch(showError));
  $("btnPause").addEventListener("click", () => runAction("pause").catch(showError));
  $("btnResume").addEventListener("click", () => runAction("resume").catch(showError));
  $("btnSignIn").addEventListener("click", () => runAction("sign-in").catch((e) => {
    showError(e);
    setText("authHint", "Sign-in failed.");
  }));
  $("btnSignOut").addEventListener("click", () => runAction("sign-out").catch(showError));
  $("btnUploadNow").addEventListener("click", () => runAction("upload").catch((e) => {
    showError(e);
    setText("reporterHint", String(e).includes("already in progress") ? "Upload busy — try again shortly." : "Upload failed.");
  }));
  $("btnGrantPermissions").addEventListener("click", () => runAction("permissions").catch(showError));
  $("btnOpenScreenRecording").addEventListener("click", () => runAction("open-screen-recording").catch(showError));
  $("btnOpenAccessibility").addEventListener("click", () => runAction("open-accessibility").catch(showError));
}

function wireCommandPalette() {
  $("btnCommand").addEventListener("click", openCommandPalette);
  $("btnCloseCommand").addEventListener("click", closeCommandPalette);
  $("commandBackdrop").addEventListener("click", closeCommandPalette);

  document.querySelectorAll("[data-command]").forEach((el) => {
    el.addEventListener("click", async () => {
      closeCommandPalette();
      try {
        await runAction(el.dataset.command);
      } catch (e) {
        showError(e);
      }
    });
  });
}

function wireShortcuts() {
  window.addEventListener("keydown", async (event) => {
    const isMetaK = (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k";
    if (isMetaK) {
      event.preventDefault();
      const hidden = $("commandPalette").classList.contains("hidden");
      if (hidden) openCommandPalette();
      else closeCommandPalette();
      return;
    }

    if (event.key === "Escape") {
      closeCommandPalette();
      return;
    }

    if (event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.target && /input|textarea|select/i.test(event.target.tagName)) return;

    const key = event.key.toLowerCase();
    const actionByKey = {
      g: "refresh",
      p: "pause",
      r: "resume",
      s: "sign-in",
      o: "sign-out",
      u: "upload",
      a: "permissions",
      "1": "open-screen-recording",
      "2": "open-accessibility",
    };

    const action = actionByKey[key];
    if (!action) return;

    event.preventDefault();
    try {
      await runAction(action);
    } catch (e) {
      showError(e);
    }
  });
}

function wire() {
  wireButtons();
  wireCommandPalette();
  wireShortcuts();
}

window.addEventListener("DOMContentLoaded", async () => {
  wire();
  try {
    await refreshAll();
  } catch (e) {
    showError(e);
  }

  setInterval(() => {
    setText("nowPill", new Date().toLocaleTimeString());
  }, 1000);
  setInterval(() => {
    refreshCollector().catch(() => {});
  }, 5000);
  setInterval(() => {
    refreshDiagnostics().catch(() => {});
  }, 5000);
  setInterval(() => {
    refreshAuth().catch(() => {});
  }, 15000);
});
