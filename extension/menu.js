// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

// The menu under a login or code field. An extension page in a frame: a site can neither read what is in it nor
// probe for it (`window.find` sees into a closed shadow root). It talks to the worker only; the page script
// places the frame and gets just the login chosen here.

import { avatar, CLOCK, escape, setHTML } from "./view.js";

const menu = document.getElementById("menu");
const message = chrome.i18n.getMessage;

const port = chrome.runtime.connect({ name: "menu" });
const pending = new Map();
let nextId = 1;
const tell = (op, more = {}) => port.postMessage({ op, ...more });
const ask = (op, more = {}) =>
  new Promise((resolve) => {
    const id = nextId++;
    pending.set(id, resolve);
    port.postMessage({ id, op, ...more });
  });

/** What the menu is for: `kind` of field, whether it takes a `password`, the `site`. */
let about = null;

port.onMessage.addListener((reply) => {
  if (reply.op === "init") {
    about = reply;
    askedAt = reply.asked ? performance.now() : -Infinity;
    open();
    return;
  }
  pending.get(reply.id)?.(reply.reply);
  pending.delete(reply.id);
});
port.onDisconnect.addListener(() => menu.replaceChildren());
// One use, from the page script that made this frame; nothing else can fill in for it.
tell("hello", { ticket: location.hash.slice(1) });
history.replaceState(null, "", location.pathname);

function show(html) {
  setHTML(menu, html);
  restartSeen();
  tell("show", { height: Math.ceil(menu.getBoundingClientRect().height) });
}

const note = (text) => show(`<div class="empty">${escape(text)}</div>`);

function row(item) {
  const chip =
    about.kind === "otp"
      ? `<span class="chip">${escape(message("code"))}</span>`
      : item.has_totp
        ? `<span class="chip clock" title="${escape(message("hasCode"))}">${CLOCK}</span>`
        : "";
  return `<div class="row" role="option" tabindex="0" data-id="${escape(item.id)}">${avatar(item)}
    <div class="text"><div class="title">${escape(item.title)}</div><div class="sub">${escape(item.username)}</div></div>${chip}</div>`;
}

const SLOW_MS = 400;
const POLL_MS = 700;
const START_WAIT_MS = 20_000;
const UNLOCK_WAIT_MS = 3 * 60_000;

async function open() {
  // Not shown at once: a locked or closed Keycove opens its own window instead of the menu.
  const slow = setTimeout(() => note(message("asking")), SLOW_MS);
  const status = await ask("state");
  clearTimeout(slow);
  if (status.error === "no_host") return note(message("installApp"));
  if (status.error === "timeout") return note(message("appBusy"));
  if (status.error === "not_running") return startApp();
  if (status.error) return note(message("connectionError", status.message || status.error));
  if (!status.paired && status.knownBrowser && status.state !== "setup") return connectHere();
  if (!status.paired) {
    return show(`<div class="empty">${message("connectHint", "<b>" + escape(message("connect")) + "</b>")}</div>`);
  }
  if (status.state !== "unlocked") return askUnlock();
  const list = await ask("list");
  if (list.error) return note(list.message || message("genericError"));
  const items = list.items;
  const code = about.kind === "otp";
  let html = `<div class="head"><b>Keycove</b> · ${escape(about.site)}</div>`;
  html += items.map(row).join("") || `<div class="empty">${escape(message(code ? "noAuthenticator" : "noLogins"))}</div>`;
  if (about.kind === "new-password" || (about.kind === "login" && about.password && !items.length)) {
    html += `<button class="action ghost" data-act="generate">${escape(message("generateStrong"))}</button>`;
  }
  if (items.length && !mayFill()) html += `<div class="empty">${escape(await howToFill())}</div>`;
  show(html);
}

/** Opens again once Keycove's state is `ready`. False when it took too long. */
async function reopenWhen(ready, limit) {
  const until = performance.now() + limit;
  while (performance.now() < until) {
    await new Promise((resolve) => setTimeout(resolve, POLL_MS));
    if (!ready(await ask("state"))) continue;
    if (askedFor()) askedAt = performance.now();
    open();
    return true;
  }
  return false;
}

/** Starts a closed Keycove, then goes on as if it had been open. */
async function startApp() {
  tell("hide", { busy: true });
  const launched = await ask("launch");
  if (!launched.error && launched.type !== "error" && (await reopenWhen((status) => !status.error, START_WAIT_MS))) return;
  note(message("startApp"));
}

/** Keycove asks for the approval in its own window, and for the master password first if locked. */
async function connectHere() {
  tell("hide");
  const reply = await ask("pair");
  if (reply.ok) return open();
  note(reply.message || message("connectFailed"));
}

/**
 * Keycove asks for the master password in a window of its own, never here: a site can take the focus from a frame
 * in it halfway through a password. The logins show once it is open.
 */
async function askUnlock() {
  tell("hide");
  const reply = await ask("unlock");
  if (reply.error || reply.type === "error") return note(reply.message || message("genericError"));
  if (!(await reopenWhen((status) => status.state === "unlocked", UNLOCK_WAIT_MS))) tell("close");
}

/** The worker hands the login to the page script, which closes the menu. Here comes back only why it did not. */
async function choose(item) {
  const reply = await ask("choose", { item });
  // Such as a code whose site Keycove first asks about in its own window.
  if (reply.message) note(reply.message);
}

async function generate() {
  const reply = await ask("generate");
  if (!reply.password) return;
  show(`<div class="head"><b>${escape(message("newPassword"))}</b></div><div class="gen mono">${escape(reply.password)}</div>
    <button class="action" data-act="use">${escape(message("usePassword"))}</button>`);
}

// Clickjacking guard: the page can cover the frame or make it see-through while clicks pass to it. A click counts
// only after IntersectionObserver v2 has seen the menu fully visible for a moment; the page script checks the same
// for the frame, and that it stood still.
const SEEN_FOR_MS = 300;
let seenSince = Infinity;
let shownAt = Infinity;
const watched = "isVisible" in IntersectionObserverEntry.prototype;
if (watched) {
  new IntersectionObserver(
    (entries) => {
      const visible = entries[entries.length - 1].isVisible;
      if (!visible) seenSince = Infinity;
      else if (seenSince === Infinity) seenSince = performance.now();
    },
    { trackVisibility: true, delay: 100, threshold: [0, 1] },
  ).observe(menu);
}

function restartSeen() {
  shownAt = performance.now();
  if (seenSince !== Infinity) seenSince = shownAt;
}

const plainlyShown = () => performance.now() - (watched ? seenSince : shownAt) >= SEEN_FOR_MS;

// Firefox has no such observer, and nothing else tells whether the page covers the menu. There a click
// fills only after the keyboard shortcut opened the menu, which no page can press.
const ASKED_FOR_MS = 60_000;
let askedAt = -Infinity;
const askedFor = () => performance.now() - askedAt < ASKED_FOR_MS;
const mayFill = () => watched || askedFor();

async function howToFill() {
  const { shortcut } = await ask("shortcut");
  return shortcut ? message("fillWithShortcut", shortcut) : message("fillFromToolbar");
}

// The field keeps the focus.
menu.addEventListener("mousedown", (event) => event.preventDefault());
menu.addEventListener("click", (event) => {
  if (!event.isTrusted || !plainlyShown()) return;
  const action = event.target.closest("[data-act]")?.dataset.act;
  if (action === "generate") return generate();
  if (action === "use") return ask("use");
  const id = event.target.closest(".row")?.dataset.id;
  if (id && mayFill()) choose(id);
});
addEventListener("keydown", (event) => {
  if (!event.isTrusted) return;
  if (event.key === "Enter" && event.target.dataset?.id && plainlyShown() && mayFill()) choose(event.target.dataset.id);
  if (event.key === "Escape") tell("close", { focus: true });
});
