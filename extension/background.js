// Keycove extension service worker: talks to the Keycove app through the native host and
// answers the popup, the pairing window and the page scripts.
//
// Secrets pass through here only on the way to a page the user chose to fill, or from a page to
// Keycove, which asks in its own window whether to save them. Nothing secret is kept here or
// written to extension storage; the pairing token is the only thing stored.

const HOST = "com.keycove.host";
const PAIR_TIMEOUT_MS = 130_000;
const CALL_TIMEOUT_MS = 15_000;
// The master password takes about a second to check; Windows Hello waits for the person.
const UNLOCK_TIMEOUT_MS = 90_000;
/** Where Keycove is downloaded, for a browser that has the extension but not the app. */
const DOWNLOAD_URL = "https://xacnio.github.io/keycove/";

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
  port.onDisconnect.addListener(() => {
    const reason = chrome.runtime.lastError?.message || "";
    port = null;
    const code = /not found|forbidden/i.test(reason) ? "no_host" : "not_running";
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
  const brands = navigator.userAgentData?.brands?.map((brand) => brand.brand) || [];
  if (brands.some((brand) => /Edge/i.test(brand))) return "Microsoft Edge";
  if (navigator.brave) return "Brave";
  if (brands.some((brand) => /Opera/i.test(brand))) return "Opera";
  if (brands.some((brand) => /Chrome/i.test(brand))) return "Google Chrome";
  return "Chromium";
}

/**
 * Sends one request to the app and resolves with its reply (errors are replies too). A request
 * that found the host gone or Keycove momentarily unreachable is tried once more on a fresh
 * connection, so a restarted host or app does not show up as "Keycove is closed".
 */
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
      // The host went away and the disconnect has not arrived yet: start over next time.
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

const SECOND_LEVEL = new Set(["co", "com", "org", "net", "gov", "edu", "ac", "gen", "web", "biz", "info", "k12", "bel", "av", "dr", "pol", "tsk", "name", "tv"]);

/** The registrable domain, as Keycove reckons it (`accounts.example.com.tr` → `example.com.tr`). */
function siteOf(url) {
  try {
    const host = new URL(url).hostname.toLowerCase().replace(/^www\./, "");
    if (/^[\d.]+$/.test(host) || host.includes(":") || !host.includes(".")) return host;
    const labels = host.split(".");
    const n = labels.length;
    const keep = n >= 3 && labels[n - 1].length === 2 && SECOND_LEVEL.has(labels[n - 2]) ? 3 : 2;
    return labels.slice(-keep).join(".");
  } catch {
    return "";
  }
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
    };
  }
  return { error: reply.code, message: reply.message };
}

async function pair(code) {
  // `call` puts this browser's client id on the envelope.
  const reply = await call({ type: "pair", browser: browserName(), code });
  if (reply.type === "paired") {
    await chrome.storage.local.set({ token: reply.token });
    return { ok: true };
  }
  return { error: reply.code, message: reply.message };
}

/** Fills a tab with a login, handing the secrets to the page script of the frames on that site. */
async function fillTab(tabId, url, item, wide = false) {
  const icon = await siteIcon(url);
  const reply = await call({ type: "fill", url, item, ...(wide ? { wide: true } : {}), ...(icon ? { icon } : {}) });
  if (reply.type !== "credentials") return { error: reply.code, message: reply.message };
  await chrome.tabs.sendMessage(tabId, {
    op: "doFill",
    url,
    username: reply.username,
    password: reply.password,
    totp: reply.totp,
  });
  return { ok: true };
}

// ---------------------------------------------------------------------------------------
// Site icons, as the browser already shows them: read from the browser's own icon cache
// (`_favicon`), so no request leaves the computer. Keycove checks, shrinks and keeps them.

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

/** The page's icon (base64), or undefined when the browser has none but its blank globe. */
async function siteIcon(pageUrl) {
  try {
    if (!isWeb(pageUrl)) return undefined;
    const key = new URL(pageUrl).origin;
    if (iconCache.has(key)) return iconCache.get(key);
    // What the browser answers for a page it has no icon for.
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

// A login saved without an icon (typed in Keycove, imported, or saved from a page the browser
// had no icon for yet) takes the site's icon the next time its page is opened. Each site is
// asked about once in a while, and only when Keycove is open and this browser is paired.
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
    // None yet (the page is still loading it): the next icon change asks again.
    const icon = await siteIcon(pageUrl);
    if (!icon) return;
    iconChecked.set(origin, Date.now());
    call({ type: "site_icon", url: pageUrl, icon });
  } catch {
    // Nothing to show: the next visit tries again.
  }
}

// The browser knows a tab's icon once it shows it.
chrome.tabs.onUpdated.addListener((_tabId, change, tab) => {
  if (change.favIconUrl && !tab.incognito && isWeb(tab.url)) {
    // Its own icon cache takes a moment to hold the new icon.
    setTimeout(() => refreshIcons(tab.url), 1500);
  }
});

/** Hands a login typed on a page to Keycove, which asks in its own window whether to keep it. */
async function offerSave(frameUrl, username, password) {
  if (!isWeb(frameUrl) || !password) return;
  // The form's own page only: a sign-in frame from another site is not the tab's site.
  const icon = await siteIcon(frameUrl);
  call({ type: "offer_save", url: frameUrl, username: (username || "").slice(0, 256), password, ...(icon ? { icon } : {}) });
}

/** A setup link or key the page script found on a two-factor setup page, handed to Keycove. */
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

/** The generator options in the shape the app expects. */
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

async function handle(message, sender) {
  // Page scripts get answers for their own frame's address, never one they claim. The extension's
  // own pages (the pairing window) also arrive with a tab, so tell them apart by address.
  const fromPage = !String(sender.url || "").startsWith(chrome.runtime.getURL(""));
  const frameUrl = sender.url;
  switch (message.op) {
    case "state":
      return state();
    case "pair":
      if (fromPage) return { error: "denied" };
      return pair(String(message.code || ""));
    case "unlock":
      return call({ type: "unlock" });
    case "launch":
      // In the tray, unless the popup asks to show the window (to create a vault in it).
      if (fromPage) return { error: "denied" };
      return call({ type: "launch", ...(message.show === true ? { show: true } : {}) });
    case "unlockPassword": {
      // The popup only: a page never sees or sends the master password. It is passed on and
      // not kept anywhere here.
      if (fromPage) return { error: "denied" };
      const password = typeof message.password === "string" ? message.password : "";
      if (!password || password.length > 1024) return { error: "bad_request", message: chrome.i18n.getMessage("enterPassword") };
      const reply = await call({ type: "unlock_password", password });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "unlockHello": {
      if (fromPage) return { error: "denied" };
      const reply = await call({ type: "unlock_hello" });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "download":
      if (fromPage) return { error: "denied" };
      await chrome.tabs.create({ url: DOWNLOAD_URL });
      return { ok: true };
    case "list": {
      const url = fromPage ? frameUrl : (await activeTab())?.url;
      if (!isWeb(url)) return { items: [], url: "" };
      // Only the popup may ask for the site's other logins; a page sees what matches it.
      const wide = !fromPage && message.wide === true;
      const reply = await call({ type: "list", url, ...(wide ? { wide: true } : {}) });
      if (reply.type !== "logins") return { error: reply.code, message: reply.message };
      refreshIcons(url, reply.items);
      // Icons are for the popup; the page's menu draws letters.
      const items = fromPage ? reply.items.map(({ icon, ...item }) => item) : reply.items;
      return { items, url };
    }
    case "fill": {
      if (fromPage) {
        const icon = await siteIcon(frameUrl);
        const reply = await call({ type: "fill", url: frameUrl, item: String(message.item), ...(icon ? { icon } : {}) });
        if (reply.type !== "credentials") return { error: reply.code, message: reply.message };
        return { username: reply.username, password: reply.password, totp: reply.totp };
      }
      const tab = await activeTab();
      if (!tab || !isWeb(tab.url)) return { error: "no_page" };
      return fillTab(tab.id, tab.url, String(message.item), message.wide === true);
    }
    case "autofill": {
      // Pages only, and only the top page or a frame from the same origin: a frame from another
      // site embedded in the page never gets the page's login filled into it by itself.
      if (!fromPage || !isWeb(frameUrl)) return { error: "denied" };
      if (sender.frameId !== 0 && originOf(frameUrl) !== originOf(sender.tab?.url)) return { error: "denied" };
      const reply = await call({ type: "auto_fill", url: frameUrl });
      if (reply.type !== "credentials") return { error: reply.code, message: reply.message };
      return { username: reply.username, password: reply.password };
    }
    case "totp": {
      const url = fromPage ? frameUrl : (await activeTab())?.url;
      const wide = !fromPage && message.wide === true;
      const reply = await call({ type: "totp", url, item: String(message.item), ...(wide ? { wide: true } : {}) });
      return reply.type === "code" ? { code: reply.code, remaining: reply.remaining } : { error: reply.code, message: reply.message };
    }
    case "copy": {
      // Only the popup copies; a page must not fill the clipboard through Keycove.
      if (fromPage) return { error: "denied" };
      const reply = await call({ type: "copy", text: String(message.text || "") });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "generate": {
      const rules = message.rules && typeof message.rules === "object" ? generateRules(message.rules) : undefined;
      const reply = await call({ type: "generate", ...(rules ? { rules } : {}) });
      return reply.type === "generated"
        ? { password: reply.password, bits: reply.bits }
        : { error: reply.code, message: reply.message };
    }
    case "add": {
      // A new login for the active tab is typed in Keycove itself; only the address goes there.
      if (fromPage) return { error: "denied" };
      const tab = await activeTab();
      if (!tab || !isWeb(tab.url)) return { error: "no_page" };
      const icon = await siteIcon(tab.url);
      const reply = await call({ type: "new_login", url: tab.url, ...(icon ? { icon } : {}) });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "captured": {
      if (!fromPage) return { error: "denied" };
      // The page notes its own address when the password is typed: by the time this message
      // arrives the frame may already be on the page after signing in. Only an address on the
      // same site as the frame is taken from it.
      const noted = String(message.url || "");
      const page = isWeb(noted) && siteOf(noted) && siteOf(noted) === siteOf(frameUrl) ? noted : frameUrl;
      offerSave(page, String(message.username || ""), String(message.password || ""));
      return { ok: true };
    }
    case "totpSetup":
      // The tab's own page only: a frame from another site is not the site being set up.
      if (!fromPage || sender.frameId !== 0 || !isWeb(frameUrl)) return { error: "denied" };
      return offerSetup(message, frameUrl);
    case "backupCodes": {
      if (!fromPage || sender.frameId !== 0 || !isWeb(frameUrl)) return { error: "denied" };
      const codes = String(message.codes || "");
      if (!codes || codes.length > 4096) return { error: "bad_request" };
      const reply = await call({ type: "backup_codes", url: frameUrl, codes });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "unpair":
      if (fromPage) return { error: "denied" };
      await chrome.storage.local.remove("token");
      return { ok: true };
    default:
      return { error: "bad_request" };
  }
}

// Pages open before the extension was installed, updated or reloaded keep a page script that
// can no longer reach it (it then stands down by itself); give them a working one.
chrome.runtime.onInstalled.addListener(async ({ reason }) => {
  // Installed without the app: show where to get it, once.
  if (reason === "install") {
    const status = await state();
    if (status.error === "no_host") chrome.tabs.create({ url: DOWNLOAD_URL });
  }
  const tabs = await chrome.tabs.query({ url: ["http://*/*", "https://*/*"] });
  for (const tab of tabs) {
    chrome.scripting
      .executeScript({ target: { tabId: tab.id, allFrames: true }, files: ["content.js"] })
      .catch(() => {});
  }
});

chrome.runtime.onMessage.addListener((message, sender, respond) => {
  // Only our own pages and page scripts can reach this listener.
  if (sender.id !== chrome.runtime.id) return false;
  handle(message, sender).then(respond, (error) => respond({ error: "failed", message: String(error) }));
  return true;
});

// Ctrl+Shift+L: fill the only match, or open the menu on the focused field.
chrome.commands.onCommand.addListener(async (command) => {
  if (command !== "fill") return;
  const tab = await activeTab();
  if (!tab || !isWeb(tab.url)) return;
  const reply = await call({ type: "list", url: tab.url });
  if (reply.type !== "logins") return;
  if (reply.items.length === 1) {
    fillTab(tab.id, tab.url, reply.items[0].id);
  } else if (reply.items.length > 1) {
    chrome.tabs.sendMessage(tab.id, { op: "openMenu" }, { frameId: 0 }).catch(() => {});
  }
});
