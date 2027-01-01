// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

// Service worker: relays the popup, the pairing window, the menu under a field and page scripts to the Keycove app.
// Secrets only pass through; only the pairing token and popup settings are kept on disk.

const HOST = "com.keycove.host";
const PAIR_TIMEOUT_MS = 130_000;
const CALL_TIMEOUT_MS = 15_000;
const UNLOCK_TIMEOUT_MS = 90_000;
const DOWNLOAD_URL = "https://keycove.xacnio.dev/";

// The pairing token stays out of page scripts' reach, even in a compromised page process.
Promise.resolve()
  .then(() => chrome.storage.local.setAccessLevel({ accessLevel: "TRUSTED_CONTEXTS" }))
  .catch(() => {});

let port = null;
let nextId = 1;
const pending = new Map();

function connect() {
  port = chrome.runtime.connectNative(HOST);
  port.onMessage.addListener((message) => {
    const waiter = pending.get(message.id);
    if (waiter) {
      pending.delete(message.id);
      waiter(message);
    }
  });
  // Chromium reports why in `runtime.lastError`, Firefox on the port itself.
  port.onDisconnect.addListener((closed) => {
    const reason = chrome.runtime.lastError?.message || closed?.error?.message || "";
    port = null;
    const code = /not found|forbidden|no such native|does not have permission/i.test(reason) ? "no_host" : "not_running";
    for (const [id, waiter] of pending) {
      pending.delete(id);
      waiter({ type: "error", code, message: reason || chrome.i18n.getMessage("disconnected") });
    }
  });
}

async function identity() {
  let { client, token } = await chrome.storage.local.get(["client", "token"]);
  if (!client) {
    client = crypto.randomUUID();
    await chrome.storage.local.set({ client });
  }
  return { client, token };
}

function browserName() {
  if (/\bFirefox\//.test(navigator.userAgent)) return "Firefox";
  const brands = navigator.userAgentData?.brands?.map((brand) => brand.brand) || [];
  if (brands.some((brand) => /Edge/i.test(brand))) return "Microsoft Edge";
  if (navigator.brave) return "Brave";
  if (brands.some((brand) => /Opera/i.test(brand))) return "Opera";
  if (brands.some((brand) => /Chrome/i.test(brand))) return "Google Chrome";
  return "Chromium";
}

async function call(request) {
  const reply = await callOnce(request);
  if (reply.type === "error" && reply.code === "not_running" && request.type !== "launch") {
    await new Promise((resolve) => setTimeout(resolve, 250));
    return callOnce(request);
  }
  return reply;
}

async function callOnce(request) {
  if (!port) connect();
  const { client, token } = await identity();
  const id = nextId++;
  const message = { id, client, ...(token ? { token } : {}), ...request };
  return new Promise((resolve) => {
    pending.set(id, resolve);
    try {
      port.postMessage(message);
    } catch (error) {
      pending.delete(id);
      port = null;
      resolve({ type: "error", code: "not_running", message: String(error) });
      return;
    }
    const limit =
      request.type === "pair" ? PAIR_TIMEOUT_MS : /^unlock_/.test(request.type) ? UNLOCK_TIMEOUT_MS : CALL_TIMEOUT_MS;
    setTimeout(() => {
      if (pending.delete(id)) resolve({ type: "error", code: "timeout", message: chrome.i18n.getMessage("noResponse") });
    }, limit);
  });
}

async function activeTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  return tab;
}

const isWeb = (url) => /^https?:\/\//i.test(url || "");

/** Same site per Keycove's matching (`alice.github.io` != `bob.github.io`). An error counts as no. */
async function sameSite(url, other) {
  if (!isWeb(url) || !isWeb(other)) return false;
  if (originOf(url) === originOf(other)) return true;
  const reply = await call({ type: "same_site", url, other });
  return reply.type === "same_site" && reply.same === true;
}

function originOf(url) {
  try {
    return new URL(url).origin;
  } catch {
    return "";
  }
}

async function state() {
  const reply = await call({ type: "status" });
  if (reply.type === "status") {
    return {
      state: reply.state,
      paired: reply.paired,
      reduceMotion: reply.reduce_motion === true,
      passwordUnlock: reply.password_unlock === true,
      hello: reply.hello === true,
      knownBrowser: reply.known_browser === true,
    };
  }
  return { error: reply.code, message: reply.message };
}

async function pair(code) {
  const reply = await call({ type: "pair", browser: browserName(), code });
  if (reply.type === "paired") {
    await chrome.storage.local.set({ token: reply.token });
    return { ok: true };
  }
  return { error: reply.code, message: reply.message };
}

// A fill waiting for the tab's frames to collect it. The message to the frames carries no secrets.
const HANDOVER_MS = 10_000;
let handover = null;

/** The app checks the login against the tab's address; each frame then asks for it with its own. */
async function fillTab(tabId, url, item, wide = false) {
  const icon = await siteIcon(url);
  const reply = await call({ type: "fill", url, item, ...(wide ? { wide: true } : {}), ...(icon ? { icon } : {}) });
  if (reply.type !== "credentials") return { error: reply.code, message: reply.message };
  const ticket = crypto.randomUUID();
  const { username, password, totp } = reply;
  handover = { ticket, tabId, url, item, credentials: { username, password, totp } };
  setTimeout(() => {
    if (handover?.ticket === ticket) handover = null;
  }, HANDOVER_MS);
  await chrome.tabs.sendMessage(tabId, { op: "doFill", ticket });
  return { ok: true };
}

/** The tab's own origin gets the login the app approved; a frame elsewhere on the site only what fits its own address. */
async function collect(ticket, sender) {
  const waiting = handover;
  if (!waiting || waiting.ticket !== ticket || sender.tab?.id !== waiting.tabId) return { error: "denied" };
  if (sender.origin === originOf(waiting.url)) return waiting.credentials;
  if (!(await sameSite(waiting.url, sender.url))) return { error: "denied" };
  const reply = await call({ type: "fill", url: sender.url, item: waiting.item });
  if (reply.type !== "credentials") return { error: reply.code, message: reply.message };
  return { username: reply.username, password: reply.password, totp: reply.totp };
}

// Site icons come from the browser's own favicon cache; nothing is fetched from the network.
// Only Chromium has that cache (`favicon` permission); elsewhere the app finds icons itself.
const BROWSER_FAVICONS = Boolean(chrome.runtime.getManifest().permissions?.includes("favicon"));

const ICON_LIMIT = 48 * 1024;
const iconCache = new Map();
let blankIcon = null;

async function faviconBytes(pageUrl) {
  const url = new URL(chrome.runtime.getURL("/_favicon/"));
  url.searchParams.set("pageUrl", pageUrl);
  url.searchParams.set("size", "64");
  const response = await fetch(url.toString());
  return response.ok ? new Uint8Array(await response.arrayBuffer()) : null;
}

const sameBytes = (a, b) => a && b && a.length === b.length && a.every((byte, index) => byte === b[index]);

function base64(bytes) {
  let text = "";
  for (let index = 0; index < bytes.length; index += 0x8000) {
    text += String.fromCharCode(...bytes.subarray(index, index + 0x8000));
  }
  return btoa(text);
}

async function siteIcon(pageUrl) {
  try {
    if (!BROWSER_FAVICONS || !isWeb(pageUrl)) return undefined;
    const key = new URL(pageUrl).origin;
    if (iconCache.has(key)) return iconCache.get(key);
    blankIcon ??= await faviconBytes("https://keycove-no-icon.invalid/");
    const bytes = await faviconBytes(pageUrl);
    if (!bytes || bytes.length > ICON_LIMIT || sameBytes(bytes, blankIcon)) return undefined;
    const icon = base64(bytes);
    if (iconCache.size > 64) iconCache.clear();
    iconCache.set(key, icon);
    return icon;
  } catch {
    return undefined;
  }
}

const ICON_RECHECK_MS = 30 * 60 * 1000;
const iconChecked = new Map();

async function refreshIcons(pageUrl, items) {
  try {
    if (!isWeb(pageUrl)) return;
    const origin = new URL(pageUrl).origin;
    const checked = iconChecked.get(origin);
    if (checked && Date.now() - checked < ICON_RECHECK_MS) return;
    if (!items) {
      const { token } = await chrome.storage.local.get("token");
      if (!token) return;
      const reply = await call({ type: "list", url: pageUrl });
      if (reply.type !== "logins") return;
      items = reply.items;
    }
    if (iconChecked.size > 256) iconChecked.clear();
    if (!items.some((item) => !item.nearby && !item.icon)) {
      iconChecked.set(origin, Date.now());
      return;
    }
    const icon = await siteIcon(pageUrl);
    if (!icon) return;
    iconChecked.set(origin, Date.now());
    call({ type: "site_icon", url: pageUrl, icon });
  } catch {
  }
}

chrome.tabs.onUpdated.addListener((_tabId, change, tab) => {
  if (change.favIconUrl && !tab.incognito && isWeb(tab.url)) {
    setTimeout(() => refreshIcons(tab.url), 1500);
  }
});

async function offerSave(frameUrl, username, password) {
  if (!isWeb(frameUrl) || !password) return;
  // The frame's own page: a sign-in frame from another site is not the tab's site.
  const icon = await siteIcon(frameUrl);
  call({ type: "offer_save", url: frameUrl, username: (username || "").slice(0, 256), password, ...(icon ? { icon } : {}) });
}

// Two-step sign-ins: a username typed on its own page is kept per tab and site in session storage
// (memory only, out of page scripts' reach) for five minutes, or until the password page takes it.

const TWO_STEP_LIFETIME_MS = 5 * 60_000;
const TWO_STEP_PREFIX = "twoStep:";
const twoStepKey = (tabId) => TWO_STEP_PREFIX + tabId;
const twoStepLive = (entry, now) => entry && typeof entry.at === "number" && entry.at <= now && now - entry.at < TWO_STEP_LIFETIME_MS;

let twoStepQueue = Promise.resolve();
function twoStepSerial(task) {
  const run = twoStepQueue.then(task, task);
  twoStepQueue = run.catch(() => {});
  return run;
}

async function keptUsernames(tabId) {
  const key = twoStepKey(tabId);
  const list = (await chrome.storage.session.get(key))[key];
  if (!Array.isArray(list)) return [];
  const now = Date.now();
  const live = list.filter((entry) => twoStepLive(entry, now));
  if (live.length !== list.length) {
    await (live.length ? chrome.storage.session.set({ [key]: live }) : chrome.storage.session.remove(key));
  }
  return live;
}

function forgetStaleUsernames() {
  return twoStepSerial(async () => {
    const all = await chrome.storage.session.get(null);
    const now = Date.now();
    const stale = [];
    const changed = {};
    for (const [key, list] of Object.entries(all)) {
      if (!key.startsWith(TWO_STEP_PREFIX)) continue;
      const live = Array.isArray(list) ? list.filter((entry) => twoStepLive(entry, now)) : [];
      if (!live.length) stale.push(key);
      else if (live.length !== list.length) changed[key] = live;
    }
    if (stale.length) await chrome.storage.session.remove(stale);
    if (Object.keys(changed).length) await chrome.storage.session.set(changed);
  });
}

let staleTimer = 0;
function forgetStaleLater() {
  clearTimeout(staleTimer);
  staleTimer = setTimeout(() => forgetStaleUsernames().catch(() => {}), TWO_STEP_LIFETIME_MS + 1000);
}

function rememberUsername(tabId, url, username) {
  return twoStepSerial(async () => {
    const kept = await keptUsernames(tabId);
    const others = [];
    for (const entry of kept) if (!(await sameSite(entry.url, url))) others.push(entry);
    others.push({ url, username, at: Date.now() });
    await chrome.storage.session.set({ [twoStepKey(tabId)]: others.slice(-4) });
    forgetStaleLater();
  });
}

function takeUsername(tabId, page) {
  return twoStepSerial(async () => {
    const kept = await keptUsernames(tabId);
    if (!kept.length) return "";
    let found = "";
    const others = [];
    for (const entry of kept) {
      if (await sameSite(entry.url, page)) found = entry.username;
      else others.push(entry);
    }
    if (others.length !== kept.length) {
      await (others.length ? chrome.storage.session.set({ [twoStepKey(tabId)]: others }) : chrome.storage.session.remove(twoStepKey(tabId)));
    }
    return found;
  });
}

chrome.tabs.onRemoved.addListener((tabId) => {
  twoStepSerial(() => chrome.storage.session.remove(twoStepKey(tabId))).catch(() => {});
});
forgetStaleUsernames().catch(() => {});

async function offerSetup(message, url) {
  let found;
  if (typeof message.uri === "string" && /^otpauth:\/\/totp\//i.test(message.uri)) {
    found = { uri: message.uri.slice(0, 2048) };
  } else if (typeof message.secret === "string" && /^[A-Z2-7]{16,64}$/.test(message.secret)) {
    found = { secret: message.secret };
  } else {
    return { error: "bad_request" };
  }
  const icon = await siteIcon(url);
  const reply = await call({ type: "offer_totp", url, ...found, ...(icon ? { icon } : {}) });
  return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
}

function generateRules(rules) {
  return {
    length: Math.min(128, Math.max(4, Math.round(Number(rules.length) || 20))),
    lowercase: Boolean(rules.lowercase),
    uppercase: Boolean(rules.uppercase),
    digits: Boolean(rules.digits),
    symbols: Boolean(rules.symbols),
    ...(typeof rules.symbolSet === "string" ? { symbol_set: rules.symbolSet.slice(0, 64) } : {}),
    avoid_ambiguous: Boolean(rules.avoidAmbiguous),
  };
}

async function loginsFor(url, wide = false) {
  if (!isWeb(url)) return { items: [], url: "" };
  const reply = await call({ type: "list", url, ...(wide ? { wide: true } : {}) });
  if (reply.type !== "logins") return { error: reply.code, message: reply.message };
  refreshIcons(url, reply.items);
  return { items: reply.items, url };
}

async function codesFor(url) {
  if (!isWeb(url)) return { items: [], url: "" };
  const reply = await call({ type: "code_list", url });
  if (reply.type !== "logins") return { error: reply.code, message: reply.message };
  return { items: reply.items, url };
}

async function codeOf(url, item, wide = false) {
  const reply = await call({ type: "totp", url, item, ...(wide ? { wide: true } : {}) });
  return reply.type === "code" ? { code: reply.code, remaining: reply.remaining } : { error: reply.code, message: reply.message };
}

async function newPassword(rules) {
  const reply = await call({ type: "generate", ...(rules ? { rules } : {}) });
  return reply.type === "generated"
    ? { password: reply.password, bits: reply.bits }
    : { error: reply.code, message: reply.message };
}

// The menu under a field: an extension page (menu.html) in a frame the page script places. Each has a port here
// and never talks to the other. The page script only shows, hides and fills; what is listed, and which login is
// chosen, stays between the frame and this worker.

const menus = new Map();
const CLICK_ANSWER_MS = 1000;
const SHORTCUT_MS = 3000;
let shortcutUsed = { tabId: -1, at: 0 };

const FIELD_KINDS = ["login", "new-password", "otp"];

/** The page script's end. Its address is the frame's own, as the browser states it. */
function openMenu(port) {
  const { url, origin, tab } = port.sender;
  if (!isWeb(url) || origin !== originOf(url)) return port.disconnect();
  let ticket = "";
  port.onMessage.addListener((message) => {
    if (message.op === "clicked") return menus.get(ticket)?.clicks.get(message.id)?.(message.ok === true);
    if (message.op !== "open" || ticket) return;
    if (!/^[0-9a-f]{32}$/.test(message.ticket) || menus.has(message.ticket) || !FIELD_KINDS.includes(message.kind)) {
      return port.disconnect();
    }
    ticket = message.ticket;
    menus.set(ticket, {
      open: true,
      page: port,
      frame: null,
      tabId: tab.id,
      url,
      kind: message.kind,
      password: message.password === true,
      asked: shortcutUsed.tabId === tab.id && Date.now() - shortcutUsed.at < SHORTCUT_MS,
      clicks: new Map(),
      generated: "",
    });
    port.postMessage({ op: "ready" });
  });
  port.onDisconnect.addListener(() => {
    const menu = menus.get(ticket);
    if (!menu) return;
    menu.open = false;
    menus.delete(ticket);
    menu.frame?.disconnect();
  });
}

/** The frame's end. Any site can put menu.html in a frame; only the one with a page script's ticket gets answers. */
function joinMenu(port) {
  let menu = null;
  port.onMessage.addListener((message) => {
    if (!menu) {
      menu = message.op === "hello" ? menus.get(message.ticket) : null;
      if (!menu || menu.frame || menu.tabId !== port.sender.tab.id) {
        menu = null;
        return port.disconnect();
      }
      menu.frame = port;
      const site = new URL(menu.url).hostname.replace(/^www\./, "");
      return port.postMessage({ op: "init", kind: menu.kind, password: menu.password, asked: menu.asked, site });
    }
    if (message.op === "show") return menu.page.postMessage({ op: "show", height: message.height });
    if (message.op === "hide") return menu.page.postMessage({ op: "hide", busy: message.busy === true });
    if (message.op === "close") return menu.page.postMessage({ op: "close", focus: message.focus === true });
    fromMenu(menu, message)
      .catch((error) => ({ error: "failed", message: String(error) }))
      .then((reply) => {
        // Closed while Keycove was answering.
        if (menu.open) port.postMessage({ id: message.id, reply });
      });
  });
  port.onDisconnect.addListener(() => {
    if (menu?.open) menu.page.postMessage({ op: "close" });
  });
}

const refused = (reply) => ({ message: reply.message || chrome.i18n.getMessage("genericError") });

async function fromMenu(menu, message) {
  switch (message.op) {
    case "state":
      return state();
    case "launch":
      // Keycove starts in the background, locked.
      return call({ type: "launch" });
    case "unlock":
      return call({ type: "unlock" });
    case "pair": {
      // Only where there is no code to compare. Keycove asks in its own window either way.
      const { knownBrowser, paired } = await state();
      return knownBrowser && !paired ? pair("") : { error: "denied" };
    }
    case "shortcut":
      // Firefox keeps `commands` from a frame in a site.
      return { shortcut: (await chrome.commands.getAll()).find((command) => command.name === "fill")?.shortcut || "" };
    case "list":
      return menu.kind === "otp" ? codesFor(menu.url) : loginsFor(menu.url);
    case "choose": {
      if (!(await stoodStill(menu))) return {};
      menu.page.postMessage({ op: "hide" });
      const item = String(message.item);
      if (menu.kind === "otp") {
        const reply = await codeOf(menu.url, item);
        if (!reply.code) return refused(reply);
        menu.page.postMessage({ op: "fill", code: reply.code });
        return {};
      }
      const icon = await siteIcon(menu.url);
      const reply = await call({ type: "fill", url: menu.url, item, ...(icon ? { icon } : {}) });
      if (reply.type !== "credentials") return refused(reply);
      menu.page.postMessage({ op: "fill", username: reply.username, password: reply.password, totp: reply.totp });
      return {};
    }
    case "generate": {
      const reply = await newPassword();
      menu.generated = reply.password || "";
      return reply;
    }
    case "use":
      if (menu.generated && (await stoodStill(menu))) menu.page.postMessage({ op: "newPassword", password: menu.generated });
      return {};
    default:
      return { error: "bad_request" };
  }
}

/** The frame can't tell that the page moved it under the pointer: the page script says whether it stood still. */
function stoodStill(menu) {
  const id = crypto.randomUUID();
  return new Promise((resolve) => {
    menu.clicks.set(id, resolve);
    setTimeout(resolve, CLICK_ANSWER_MS, false);
    menu.page.postMessage({ op: "clicked", id });
  }).finally(() => menu.clicks.delete(id));
}

chrome.runtime.onConnect.addListener((port) => {
  if (port.sender?.id !== chrome.runtime.id || port.sender.tab?.id == null) return port.disconnect();
  if (port.name === "field") openMenu(port);
  else if (port.name === "menu" && !isWeb(port.sender.url)) joinMenu(port);
  else port.disconnect();
});

/** All a page script may ask for. The rest is for the popup and the pairing window. */
const PAGE_OPS = ["worthShowing", "collect", "autofill", "captured", "username", "totpSetup", "backupCodes"];

async function handle(message, sender) {
  // Pages get answers for their own frame's address, never a claimed one. Extension pages also
  // arrive with a tab, so they are told apart by address.
  const fromPage = !String(sender.url || "").startsWith(chrome.runtime.getURL(""));
  const frameUrl = sender.url;
  // A sandboxed document keeps the site's address but is not the site: its origin is opaque ("null").
  if (fromPage && (!isWeb(frameUrl) || sender.origin !== originOf(frameUrl))) return { error: "denied" };
  if (fromPage !== PAGE_OPS.includes(message.op)) return { error: "denied" };
  switch (message.op) {
    case "state":
      return state();
    case "pair":
      return pair(String(message.code || ""));
    case "unlock":
      return call({ type: "unlock" });
    case "launch":
      return call({ type: "launch", ...(message.show === true ? { show: true } : {}) });
    case "unlockPassword": {
      const password = typeof message.password === "string" ? message.password : "";
      if (!password || password.length > 1024) return { error: "bad_request", message: chrome.i18n.getMessage("enterPassword") };
      const reply = await call({ type: "unlock_password", password });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "unlockHello": {
      const reply = await call({ type: "unlock_hello" });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "download":
      await chrome.tabs.create({ url: DOWNLOAD_URL });
      return { ok: true };
    case "list":
      return loginsFor((await activeTab())?.url, message.wide === true);
    case "worthShowing": {
      const reply = message.kind === "otp" ? await codesFor(frameUrl) : await loginsFor(frameUrl);
      // Closed, locked or not connected yet: a click on the button sees to it.
      return { show: reply.items ? reply.items.length > 0 : ["locked", "not_running", "not_paired"].includes(reply.error) };
    }
    case "fill": {
      const tab = await activeTab();
      if (!tab || !isWeb(tab.url)) return { error: "no_page" };
      return fillTab(tab.id, tab.url, String(message.item), message.wide === true);
    }
    case "collect":
      return collect(String(message.ticket || ""), sender);
    case "autofill": {
      // Top page or a same-origin frame only: a cross-site frame is never filled unasked.
      if (sender.frameId !== 0 && originOf(frameUrl) !== originOf(sender.tab?.url)) return { error: "denied" };
      const reply = await call({ type: "auto_fill", url: frameUrl });
      if (reply.type !== "credentials") return { error: reply.code, message: reply.message };
      return { username: reply.username, password: reply.password };
    }
    case "totp":
      return codeOf((await activeTab())?.url, String(message.item), message.wide === true);
    case "copy": {
      const reply = await call({ type: "copy", text: String(message.text || "") });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "generate":
      return newPassword(message.rules && typeof message.rules === "object" ? generateRules(message.rules) : undefined);
    case "add": {
      const tab = await activeTab();
      if (!tab || !isWeb(tab.url)) return { error: "no_page" };
      const icon = await siteIcon(tab.url);
      const reply = await call({ type: "new_login", url: tab.url, ...(icon ? { icon } : {}) });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "captured": {
      // The address noted while typing counts only if it is on the frame's own site.
      const noted = String(message.url || "");
      const page = (await sameSite(noted, frameUrl)) ? noted : frameUrl;
      let username = String(message.username || "");
      if (sender.tab?.id != null) {
        const kept = await takeUsername(sender.tab.id, page).catch(() => "");
        if (!username.trim()) username = kept;
      }
      offerSave(page, username, String(message.password || ""));
      return { ok: true };
    }
    case "username": {
      if (sender.tab?.id == null) return { error: "denied" };
      const username = String(message.username || "").trim();
      if (!username || username.length > 256) return { error: "bad_request" };
      await rememberUsername(sender.tab.id, frameUrl, username);
      return { ok: true };
    }
    case "totpSetup":
      // Top page only: a cross-site frame is not the site being set up.
      if (sender.frameId !== 0) return { error: "denied" };
      return offerSetup(message, frameUrl);
    case "backupCodes": {
      if (sender.frameId !== 0) return { error: "denied" };
      const codes = String(message.codes || "");
      if (!codes || codes.length > 4096) return { error: "bad_request" };
      const reply = await call({ type: "backup_codes", url: frameUrl, codes });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "unpair":
      await chrome.storage.local.remove("token");
      return { ok: true };
    default:
      return { error: "bad_request" };
  }
}

// Tabs opened before install or reload get a fresh page script.
async function injectOpenTabs() {
  const tabs = await chrome.tabs.query({ url: ["http://*/*", "https://*/*"] });
  for (const tab of tabs) {
    chrome.scripting
      .executeScript({ target: { tabId: tab.id, allFrames: true }, files: ["content.js"] })
      .catch(() => {});
  }
}

chrome.runtime.onInstalled.addListener(async ({ reason }) => {
  if (reason === "install") {
    const status = await state();
    if (status.error === "no_host") chrome.tabs.create({ url: DOWNLOAD_URL });
  }
  await injectOpenTabs();
});

// Firefox leaves site access to the user; once granted, open tabs get the page script too.
chrome.permissions?.onAdded?.addListener((granted) => {
  if (granted.origins?.length) injectOpenTabs().catch(() => {});
});

chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (sender.id !== chrome.runtime.id) return false;
  handle(message, sender).then(respond, (error) => respond({ error: "failed", message: String(error) }));
  return true;
});

// Ctrl+Shift+F: fill the only match, or open the menu on the login field. The menu also starts a closed Keycove
// and has a locked one unlocked. Not Ctrl+Shift+L: Chrome and Edge took it, and then assign it to no extension.
chrome.commands.onCommand.addListener(async (command) => {
  if (command !== "fill") return;
  const tab = await activeTab();
  if (!tab || !isWeb(tab.url)) return;
  const reply = await call({ type: "list", url: tab.url });
  if (reply.type === "logins" && reply.items.length === 1) {
    fillTab(tab.id, tab.url, reply.items[0].id);
  } else {
    shortcutUsed = { tabId: tab.id, at: Date.now() };
    chrome.tabs.sendMessage(tab.id, { op: "openMenu" }).catch(() => {});
  }
});
