"use strict";

function pingWorker() {
  try {
    chrome.runtime.sendMessage({ type: "markbay-tick" }, () => {
      void chrome.runtime.lastError;
    });
  } catch {}
}

pingWorker();
setInterval(pingWorker, 1500);
