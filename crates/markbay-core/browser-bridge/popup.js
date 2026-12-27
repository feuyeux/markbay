"use strict";

const el = (id) => document.getElementById(id);

function render(state) {
  el("browser-tag").textContent = state.browser || "";
  if (state.connected) {
    el("dot").className = "dot ok";
    el("title").textContent = "已连接 MarkBay · 实时同步中";
    el("sub").textContent = state.lastSyncAt
      ? "上次同步：" + new Date(state.lastSyncAt).toLocaleTimeString()
      : "在 MarkBay 中的任何增删改移都会立即在此配置生效。";
  } else {
    el("dot").className = "dot";
    el("title").textContent = "等待打开 MarkBay 桌面端";
    el("sub").textContent =
      state.lastError || "打开 MarkBay 应用后会自动连接，无需手动操作。";
  }
  const lines = [];
  if (state.counts?.account) {
    lines.push(
      `账号书签：${state.counts.account.links} 条书签 · ${state.counts.account.folders} 个文件夹`
    );
  }
  if (state.counts?.local) {
    lines.push(
      `本机书签：${state.counts.local.links} 条书签 · ${state.counts.local.folders} 个文件夹`
    );
  }
  if (lines.length) {
    el("stats").hidden = false;
    el("stats").textContent = lines.join(" ｜ ");
  } else {
    el("stats").hidden = true;
  }
}

function query(reconnect) {
  chrome.runtime.sendMessage({ type: "markbay-status", reconnect }, (resp) => {
    if (chrome.runtime.lastError || !resp) {
      render({ connected: false, lastError: "扩展后台正在启动…" });
      return;
    }
    render(resp);
  });
}

el("reconnect").onclick = () => query(true);
query(false);
