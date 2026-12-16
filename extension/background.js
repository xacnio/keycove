// Keycove extension service worker: talks to the Keycove app through the native host and
// answers the popup, the pairing window and the page scripts.
//
// Secrets pass through here only on the way to a page the user chose to fill; nothing secret is
// written to extension storage. The pairing token is the only thing stored.

const HOST = "com.keycove.host";
const PAIR_TIMEOUT_MS = 130_000;
const CALL_TIMEOUT_MS = 15_000;
const SAVE_OFFER_MS = 90_000;

let port = null;
let nextId = 1;
const pending = new Map();
/** Logins typed on a page, waiting for the user to save them: tabId → offer. Memory only. */
const saveOffers = new Map();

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
      waiter({ type: "error", code, message: reason || "Keycove bağlantısı kapandı" });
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

/** Sends one request to the app and resolves with its reply (errors are replies too). */
async function call(request) {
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
      resolve({ type: "error", code: "not_running", message: String(error) });
      return;
    }
    const limit = request.type === "pair" ? PAIR_TIMEOUT_MS : CALL_TIMEOUT_MS;
    setTimeout(() => {
      if (pending.delete(id)) resolve({ type: "error", code: "timeout", message: "Keycove yanıt vermedi" });
    }, limit);
  });
}

async function activeTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  return tab;
}

const isWeb = (url) => /^https?:\/\//i.test(url || "");

async function state() {
  const reply = await call({ type: "status" });
  if (reply.type === "status") return { state: reply.state, paired: reply.paired };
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
  const reply = await call({ type: "fill", url, item, ...(wide ? { wide: true } : {}) });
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

async function offerSave(tab, frameUrl, username, password) {
  if (!tab || !isWeb(frameUrl) || !password) return;
  const reply = await call({ type: "check", url: frameUrl, username: username || "", password });
  // Nothing to offer when it is saved already or the person said "never on this site".
  if (reply.type !== "checked" || !["new", "changed"].includes(reply.state)) return;
  const offer = { url: frameUrl, username: username || "", password, state: reply.state, at: Date.now() };
  saveOffers.set(tab.id, offer);
  setTimeout(() => {
    if (saveOffers.get(tab.id) === offer) saveOffers.delete(tab.id);
  }, SAVE_OFFER_MS);
  showSaveOffer(tab.id);
}

async function showSaveOffer(tabId) {
  const offer = saveOffers.get(tabId);
  if (!offer) return;
  // The bar lives in the top page. It may show the password only when that page is where it was
  // typed: a login typed in another site's frame stays with that frame.
  const tab = await chrome.tabs.get(tabId).catch(() => null);
  const samePage = tab && isWeb(tab.url) && new URL(tab.url).origin === new URL(offer.url).origin;
  chrome.tabs
    .sendMessage(
      tabId,
      {
        op: "showSave",
        state: offer.state,
        username: offer.username,
        host: new URL(offer.url).hostname,
        length: offer.password.length,
        ...(samePage ? { password: offer.password } : {}),
      },
      { frameId: 0 },
    )
    .catch(() => {});
}

// Pages that navigate after a login form is sent: show the offer on the page that loads.
chrome.tabs.onUpdated.addListener((tabId, change) => {
  if (change.status === "complete" && saveOffers.has(tabId)) showSaveOffer(tabId);
});
chrome.tabs.onRemoved.addListener((tabId) => saveOffers.delete(tabId));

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
      if (fromPage) return { error: "denied" };
      return call({ type: "launch" });
    case "list": {
      const url = fromPage ? frameUrl : (await activeTab())?.url;
      if (!isWeb(url)) return { items: [], url: "" };
      // Only the popup may ask for the site's other logins; a page sees what matches it.
      const wide = !fromPage && message.wide === true;
      const reply = await call({ type: "list", url, ...(wide ? { wide: true } : {}) });
      return reply.type === "logins" ? { items: reply.items, url } : { error: reply.code, message: reply.message };
    }
    case "fill": {
      if (fromPage) {
        const reply = await call({ type: "fill", url: frameUrl, item: String(message.item) });
        if (reply.type !== "credentials") return { error: reply.code, message: reply.message };
        return { username: reply.username, password: reply.password, totp: reply.totp };
      }
      const tab = await activeTab();
      if (!tab || !isWeb(tab.url)) return { error: "no_page" };
      return fillTab(tab.id, tab.url, String(message.item), message.wide === true);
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
      const reply = await call({ type: "new_login", url: tab.url });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "captured":
      if (!fromPage) return { error: "denied" };
      offerSave(sender.tab, frameUrl, String(message.username || ""), String(message.password || ""));
      return { ok: true };
    case "save": {
      if (!fromPage || sender.frameId !== 0) return { error: "denied" };
      const offer = saveOffers.get(sender.tab.id);
      if (!offer) return { error: "expired" };
      saveOffers.delete(sender.tab.id);
      // The person may correct a username the page script guessed wrong.
      const username = typeof message.username === "string" ? message.username.trim().slice(0, 256) : offer.username;
      const reply = await call({ type: "save", url: offer.url, username, password: offer.password });
      return reply.type === "saved" ? { ok: true, updated: reply.updated } : { error: reply.code, message: reply.message };
    }
    case "neverSave": {
      if (!fromPage || sender.frameId !== 0) return { error: "denied" };
      const offer = saveOffers.get(sender.tab.id);
      if (!offer) return { error: "expired" };
      saveOffers.delete(sender.tab.id);
      const reply = await call({ type: "never_save", url: offer.url });
      return reply.type === "ok" ? { ok: true } : { error: reply.code, message: reply.message };
    }
    case "dismissSave":
      if (fromPage) saveOffers.delete(sender.tab.id);
      return { ok: true };
    case "unpair":
      if (fromPage) return { error: "denied" };
      await chrome.storage.local.remove("token");
      return { ok: true };
    default:
      return { error: "bad_request" };
  }
}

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
