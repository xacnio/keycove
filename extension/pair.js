// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

const codeView = document.getElementById("code");
const status = document.getElementById("status");
const retry = document.getElementById("retry");

function newCode() {
  const digits = crypto.getRandomValues(new Uint32Array(1))[0] % 1_000_000;
  const text = String(digits).padStart(6, "0");
  return `${text.slice(0, 3)} ${text.slice(3)}`;
}

async function start() {
  retry.hidden = true;
  const code = newCode();
  codeView.textContent = code;
  status.className = "status mute";
  status.textContent = chrome.i18n.getMessage("waiting");
  const reply = await chrome.runtime.sendMessage({ op: "pair", code });
  if (reply?.ok) {
    status.className = "status ok";
    status.textContent = chrome.i18n.getMessage("connected");
    setTimeout(() => window.close(), 1500);
    return;
  }
  status.className = "status bad";
  const messages = {
    locked: chrome.i18n.getMessage("unlockFirst"),
    denied: chrome.i18n.getMessage("denied"),
    timeout: chrome.i18n.getMessage("timeout"),
    not_running: chrome.i18n.getMessage("notRunning"),
    no_host: chrome.i18n.getMessage("notFound"),
  };
  // Why Keycove refused (rejected, or timed out).
  const told = reply?.error === "denied" && reply?.message ? `${reply.message}.` : "";
  status.textContent = told || messages[reply?.error] || reply?.message || chrome.i18n.getMessage("connectFailed");
  retry.hidden = false;
}

retry.addEventListener("click", start);
start();
