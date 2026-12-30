"use strict";

importScripts("version.js", "bookmarks.js");

const INSTANCE_KEY = "markbayInstanceId";
const RELOADED_HASH_KEY = "markbayReloadedHash";
const ALARM_NAME = "markbay-keepalive";
const BROWSER_NAME = navigator.userAgent.includes("Edg/") ? "Edge" : "Chrome";

let ws = null;
let connecting = false;
let connectedAt = null;
let lastSyncAt = null;
let lastError = null;
let heartbeatTimer = null;
let changeDebounceTimer = null;
let applyingDepth = 0;
let lastReportedScopes = null;

async function getInstanceId() {
  const stored = await chrome.storage.local.get(INSTANCE_KEY);
  if (typeof stored[INSTANCE_KEY] === "string" && stored[INSTANCE_KEY].startsWith("mb-inst-")) {
    return stored[INSTANCE_KEY];
  }
  const fresh = "mb-inst-" + crypto.randomUUID();
  await chrome.storage.local.set({ [INSTANCE_KEY]: fresh });
  await chrome.storage.local.get(INSTANCE_KEY);
  return fresh;
}

async function ensureOffscreen() {
  if (!chrome.offscreen) return;
  try {
    if (chrome.offscreen.hasDocument && (await chrome.offscreen.hasDocument())) {
      return;
    }
    await chrome.offscreen.createDocument({
      url: "offscreen.html",
      reasons: ["BLOBS"],
      justification: "Keep MarkBay local loopback bookmark sync responsive while browser is open.",
    });
  } catch (err) {
    const msg = String(err?.message ?? err);
    if (!msg.includes("Only a single offscreen")) {
      lastError = msg;
    }
  }
}

async function loadBridgeConfig() {
  const resp = await fetch(chrome.runtime.getURL("bridge.json"), { cache: "no-store" });
  if (!resp.ok) return null;
  const cfg = await resp.json();
  if (
    !cfg ||
    typeof cfg.port !== "number" ||
    cfg.port <= 0 ||
    cfg.port > 65535 ||
    typeof cfg.token !== "string" ||
    !cfg.token.length
  ) {
    return null;
  }
  return cfg;
}

function sendJson(payload) {
  if (ws && ws.readyState === WebSocket.OPEN) {
    ws.send(JSON.stringify(payload));
    return true;
  }
  return false;
}

function clearHeartbeat() {
  if (heartbeatTimer !== null) {
    clearInterval(heartbeatTimer);
    heartbeatTimer = null;
  }
}

async function maybeAutoReload(expectedHash) {
  if (
    typeof expectedHash !== "string" ||
    !expectedHash.length ||
    typeof BUNDLE_HASH !== "string" ||
    expectedHash === BUNDLE_HASH
  ) {
    return false;
  }
  const store = chrome.storage.session ?? chrome.storage.local;
  try {
    const prev = await store.get(RELOADED_HASH_KEY);
    if (prev?.[RELOADED_HASH_KEY] === expectedHash) {
      return false;
    }
    await store.set({ [RELOADED_HASH_KEY]: expectedHash });
  } catch {}
  chrome.runtime.reload();
  return true;
}

async function handleServerMessage(raw) {
  let msg;
  try {
    msg = JSON.parse(raw);
  } catch {
    return;
  }
  if (!msg || typeof msg.type !== "string") return;

  if (msg.type === "ping") {
    sendJson({ type: "pong" });
    return;
  }

  if (msg.type === "reload") {
    await maybeAutoReload(msg.bundleHash);
    return;
  }

  if (msg.type === "getTree") {
    try {
      const scopes = serializeAllScopes(await readScopes());
      if (sendJson({ type: "treeSnapshot", requestId: msg.requestId ?? 0, scopes })) {
        lastReportedScopes = JSON.stringify(scopes);
      }
    } catch (err) {
      sendJson({
        type: "error",
        requestId: msg.requestId ?? 0,
        error: String(err?.message ?? err),
      });
    }
    return;
  }

  if (msg.type === "applyTree") {
    const requestId = msg.requestId ?? 0;
    try {
      const result = await navigator.locks.request("markbay-live-sync", async () => {
        applyingDepth++;
        try {
          return await applyDesiredScope(msg.scope, msg.roots, msg.expectedRoots);
        } finally {
          applyingDepth--;
          // Reconcile any browser events that overlapped the write.
          scheduleRemoteChangePush();
        }
      });
      lastSyncAt = Date.now();
      lastError = null;
      lastReportedScopes = JSON.stringify(result.scopes);
      sendJson({
        type: "applyResult",
        requestId,
        ok: true,
        actualScope: result.actualScope,
        scopes: result.scopes,
      });
    } catch (err) {
      lastReportedScopes = null;
      scheduleRemoteChangePush();
      const message = String(err?.message ?? err);
      lastError = message;
      sendJson({
        type: "applyResult",
        requestId,
        ok: false,
        error: message,
      });
    }
  }
}

async function ensureConnected() {
  if (connecting) return;
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) {
    return;
  }
  connecting = true;
  try {
    const cfg = await loadBridgeConfig();
    if (!cfg) {
      connecting = false;
      return;
    }
    if (await maybeAutoReload(cfg.bundleHash)) {
      connecting = false;
      return;
    }
    const instanceId = await getInstanceId();
    const scopes = serializeAllScopes(await readScopes());
    const socket = new WebSocket(`ws://127.0.0.1:${cfg.port}/ws`);
    ws = socket;

    socket.onopen = () => {
      connecting = false;
      connectedAt = Date.now();
      lastError = null;
      sendJson({
        type: "hello",
        protocol: 2,
        token: cfg.token,
        browser: BROWSER_NAME,
        instanceId,
        bundleHash: BUNDLE_HASH,
        scopes,
      });
      lastReportedScopes = JSON.stringify(scopes);
      scheduleRemoteChangePush();
      clearHeartbeat();
      heartbeatTimer = setInterval(() => {
        sendJson({ type: "heartbeat" });
      }, 18000);
    };

    socket.onmessage = (evt) => {
      if (typeof evt.data === "string") {
        handleServerMessage(evt.data);
      }
    };

    socket.onerror = () => {
      connecting = false;
    };

    socket.onclose = () => {
      connecting = false;
      connectedAt = null;
      clearHeartbeat();
      if (ws === socket) {
        ws = null;
      }
    };
  } catch (err) {
    connecting = false;
    lastError = String(err?.message ?? err);
  }
}

function scheduleRemoteChangePush() {
  if (applyingDepth > 0) {
    return;
  }
  if (changeDebounceTimer !== null) {
    clearTimeout(changeDebounceTimer);
  }
  changeDebounceTimer = setTimeout(async () => {
    changeDebounceTimer = null;
    if (applyingDepth > 0) return;
    await ensureConnected();
    if (!ws || ws.readyState !== WebSocket.OPEN) return;
    try {
      const scopes = serializeAllScopes(await readScopes());
      const serialized = JSON.stringify(scopes);
      if (applyingDepth > 0 || serialized === lastReportedScopes) return;
      if (sendJson({ type: "treeChanged", scopes })) {
        lastReportedScopes = serialized;
        lastSyncAt = Date.now();
      }
    } catch (err) {
      lastError = String(err?.message ?? err);
      sendJson({ type: "error", error: lastError });
    }
  }, 180);
}

// Top-level synchronous MV3 event registrations.
api.onCreated.addListener(scheduleRemoteChangePush);
api.onRemoved.addListener(scheduleRemoteChangePush);
api.onChanged.addListener(scheduleRemoteChangePush);
api.onMoved.addListener(scheduleRemoteChangePush);
api.onChildrenReordered.addListener(scheduleRemoteChangePush);
api.onImportEnded.addListener(scheduleRemoteChangePush);

chrome.runtime.onInstalled.addListener(() => {
  chrome.alarms.create(ALARM_NAME, { periodInMinutes: 0.5 });
  ensureOffscreen();
  ensureConnected();
});

chrome.runtime.onStartup.addListener(() => {
  chrome.alarms.create(ALARM_NAME, { periodInMinutes: 0.5 });
  ensureOffscreen();
  ensureConnected();
});

chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === ALARM_NAME) {
    ensureOffscreen();
    ensureConnected();
  }
});

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg || typeof msg.type !== "string") return false;
  if (msg.type === "markbay-tick") {
    ensureConnected().finally(() => {
      sendResponse({ connected: Boolean(ws && ws.readyState === WebSocket.OPEN) });
    });
    return true;
  }
  if (msg.type === "markbay-status") {
    (async () => {
      if (msg.reconnect) {
        if (ws) {
          try {
            ws.close();
          } catch {}
          ws = null;
        }
        await ensureConnected();
      } else {
        await ensureConnected();
      }
      let counts = {};
      try {
        const scopes = serializeAllScopes(await readScopes());
        for (const [k, roots] of Object.entries(scopes)) {
          let links = 0;
          let folders = 0;
          const walk = (items) => {
            for (const n of items) {
              if (Array.isArray(n.children)) {
                folders++;
                walk(n.children);
              } else {
                links++;
              }
            }
          };
          roots.forEach(walk);
          counts[k] = { links, folders };
        }
      } catch {}
      sendResponse({
        browser: BROWSER_NAME,
        connected: Boolean(ws && ws.readyState === WebSocket.OPEN),
        connectedAt,
        lastSyncAt,
        lastError,
        counts,
      });
    })();
    return true;
  }
  return false;
});

// Boot immediately when the worker evaluates.
chrome.alarms.create(ALARM_NAME, { periodInMinutes: 0.5 });
ensureOffscreen();
ensureConnected();
