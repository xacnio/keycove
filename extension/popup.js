const main = document.getElementById("main");
const siteView = document.getElementById("site");
const tabs = document.getElementById("tabs");
const generatorView = document.getElementById("generator");
const addButton = document.getElementById("add");
const passwordView = document.getElementById("password");
const strengthView = document.getElementById("strength");
const bar = document.getElementById("bar");
const lengthRange = document.getElementById("length");
const lengthNumber = document.getElementById("length-num");
const symbolInput = document.getElementById("symbol-set");
const symbolBox = document.getElementById("symbol-box");
const ambiguousInput = document.getElementById("ambiguous");
const copyButton = document.getElementById("copy");

const send = (message) => chrome.runtime.sendMessage(message);

const escape = (text) =>
  String(text ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

function stateView(title, text, buttonLabel, onClick) {
  showTabs(false);
  main.innerHTML = `<div class="state rise"><h2>${escape(title)}</h2><p>${escape(text)}</p>${
    buttonLabel ? `<button id="act">${escape(buttonLabel)}</button>` : ""
  }</div>`;
  if (buttonLabel) document.getElementById("act").addEventListener("click", onClick);
}

let polling = null;
function pollUntil(predicate) {
  clearInterval(polling);
  polling = setInterval(async () => {
    const status = await send({ op: "state" });
    if (predicate(status)) {
      clearInterval(polling);
      render();
    }
  }, 1200);
}

// ---------------------------------------------------------------------------------------------
// Unlocking from the popup: the master password goes straight to Keycove (which may be running
// in the tray, its window closed) and is not kept anywhere in the extension.

function unlockView(status) {
  showTabs(false);
  main.innerHTML = `<form class="state unlock rise" id="unlock" autocomplete="off">
    <h2>${escape(chrome.i18n.getMessage("vaultLocked"))}</h2>
    <p>${status.passwordUnlock ? chrome.i18n.getMessage("passwordHint") : chrome.i18n.getMessage("helloHint")}</p>
    ${status.passwordUnlock ? `<input id="master" class="text secret" type="password" placeholder="${escape(chrome.i18n.getMessage("masterPassword"))}" aria-label="${escape(chrome.i18n.getMessage("masterPassword"))}" spellcheck="false" autocomplete="off">` : ""}
    <p id="unlock-error" class="error" role="alert" hidden></p>
    ${status.passwordUnlock ? `<button id="unlock-go" class="primary wide" type="submit">${escape(chrome.i18n.getMessage("unlock"))}</button>` : ""}
    ${status.hello ? `<button id="unlock-hello" class="${status.passwordUnlock ? "ghost" : "primary"} wide" type="button">${escape(chrome.i18n.getMessage("unlockHello"))}</button>` : ""}
    <button id="unlock-app" class="link" type="button">${escape(chrome.i18n.getMessage("openInApp"))}</button>
  </form>`;
  const form = document.getElementById("unlock");
  const input = document.getElementById("master");
  const error = document.getElementById("unlock-error");
  const buttons = [...form.querySelectorAll("button")];
  const busy = (on, label) => {
    for (const button of buttons) button.disabled = on;
    if (input) input.disabled = on;
    const go = document.getElementById("unlock-go");
    if (go) go.textContent = on && label ? label : chrome.i18n.getMessage("unlock");
  };
  const failed = (reply) => {
    busy(false);
    error.textContent = reply.message || chrome.i18n.getMessage("unlockFailed");
    error.hidden = false;
    if (input) {
      input.classList.add("invalid");
      input.select();
      input.focus();
    }
  };
  input?.focus();
  input?.addEventListener("input", () => {
    input.classList.remove("invalid");
    error.hidden = true;
  });
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (!input || !input.value) return;
    const password = input.value;
    input.value = "";
    busy(true, chrome.i18n.getMessage("unlocking"));
    const reply = await send({ op: "unlockPassword", password });
    if (reply.ok) return render();
    failed(reply);
  });
  document.getElementById("unlock-hello")?.addEventListener("click", async () => {
    busy(true);
    error.hidden = true;
    // Windows shows its own prompt; the popup may close meanwhile, and Keycove unlocks anyway.
    const reply = await send({ op: "unlockHello" });
    if (reply.ok) return render();
    failed(reply);
  });
  document.getElementById("unlock-app").addEventListener("click", async () => {
    await send({ op: "unlock" });
    window.close();
  });
}

// ---------------------------------------------------------------------------------------------
// Tabs: the logins for this page, and the generator.

function showTabs(visible) {
  tabs.hidden = !visible;
  if (!visible) {
    main.hidden = false;
    generatorView.hidden = true;
  }
}

/** Plays a CSS entrance again on an element that is already in the page. */
function replay(element, name) {
  element.classList.remove(name);
  void element.offsetWidth;
  element.classList.add(name);
}

/** Keycove's animation setting (sent with its status), or the system's. */
const reduced = () =>
  document.documentElement.classList.contains("reduce-motion") || matchMedia("(prefers-reduced-motion: reduce)").matches;

function selectTab(name) {
  for (const button of tabs.querySelectorAll(".tab")) button.classList.toggle("on", button.dataset.tab === name);
  const switched = (name === "logins") === main.hidden;
  main.hidden = name !== "logins";
  generatorView.hidden = name !== "generator";
  if (switched) replay(name === "logins" ? main : generatorView, "fade");
  if (name === "generator" && !current) generate();
}

tabs.addEventListener("click", (event) => {
  const name = event.target.closest("[data-tab]")?.dataset.tab;
  if (name) selectTab(name);
});

// ---------------------------------------------------------------------------------------------
// Logins for the page

let host = "";

async function render() {
  const [active] = await chrome.tabs.query({ active: true, currentWindow: true });
  const web = /^https?:/.test(active?.url || "");
  host = web ? new URL(active.url).hostname.replace(/^www\./, "") : "";
  siteView.textContent = host;
  addButton.hidden = true;

  const status = await send({ op: "state" });
  document.documentElement.classList.toggle("reduce-motion", status.reduceMotion === true);
  if (status.error === "no_host") {
    return stateView(
      chrome.i18n.getMessage("notInstalled"),
      chrome.i18n.getMessage("installHint"),
      chrome.i18n.getMessage("download"),
      async () => {
        await send({ op: "download" });
        window.close();
      },
    );
  }
  if (status.error === "timeout") {
    return stateView(chrome.i18n.getMessage("unresponsive"), chrome.i18n.getMessage("busyHint"), chrome.i18n.getMessage("retry"), () => render());
  }
  if (status.error && status.error !== "not_running") {
    return stateView(chrome.i18n.getMessage("unreachable"), status.message || chrome.i18n.getMessage("connectionHint"), chrome.i18n.getMessage("retry"), () => render());
  }
  if (status.error) {
    return stateView(chrome.i18n.getMessage("closed"), chrome.i18n.getMessage("backgroundHint"), chrome.i18n.getMessage("launch"), async () => {
      const launched = await send({ op: "launch" });
      if (launched.error) {
        return stateView(chrome.i18n.getMessage("launchFailed"), launched.message || chrome.i18n.getMessage("launchHint"), chrome.i18n.getMessage("retry"), () => render());
      }
      main.innerHTML = `<p class="note">${escape(chrome.i18n.getMessage("launching"))}</p>`;
      pollUntil((next) => !next.error);
    });
  }
  if (!status.paired) {
    return stateView(
      chrome.i18n.getMessage("pairBrowser"),
      chrome.i18n.getMessage("pairHint"),
      chrome.i18n.getMessage("connect"),
      () => {
        chrome.windows.create({ url: "pair.html", type: "popup", width: 380, height: 440 });
        window.close();
      },
    );
  }
  if (status.state === "setup") {
    return stateView(chrome.i18n.getMessage("noVault"), chrome.i18n.getMessage("setupHint"), chrome.i18n.getMessage("openApp"), async () => {
      await send({ op: "launch", show: true });
      window.close();
    });
  }
  if (status.state !== "unlocked") {
    if (status.passwordUnlock || status.hello) return unlockView(status);
    return stateView(chrome.i18n.getMessage("vaultLocked"), chrome.i18n.getMessage("unlockHint"), chrome.i18n.getMessage("unlock"), async () => {
      await send({ op: "unlock" });
      main.innerHTML = `<p class="note">${escape(chrome.i18n.getMessage("unlockInApp"))}</p>`;
      pollUntil((next) => next.state === "unlocked");
    });
  }

  showTabs(true);
  addButton.hidden = !web;
  // The popup always opens on the page's logins; the generator is one click away.
  selectTab("logins");
  if (!web) {
    main.innerHTML = `<p class="note">${escape(chrome.i18n.getMessage("siteHint"))}</p>`;
    return;
  }
  // `wide` also brings the site's logins saved for another subdomain or address, marked `nearby`.
  const list = await send({ op: "list", wide: true });
  if (list.error) {
    main.innerHTML = `<p class="note">${escape(list.message || chrome.i18n.getMessage("listFailed"))}</p>`;
    return;
  }
  here = list.items.filter((item) => !item.nearby);
  nearby = list.items.filter((item) => item.nearby);
  showLogins();
}

let here = [];
let nearby = [];
let nearbyOpen = false;

/** Twelve hues spread around the wheel, as in Keycove, so a login looks the same in both. */
const HUES = [0.62, 0.07, 0.36, 0.95, 0.13, 0.53, 0.78, 0.0, 0.45, 0.7, 0.27, 0.87];
function hueOf(title) {
  let hash = 0xcbf29ce484222325n;
  for (const byte of new TextEncoder().encode(String(title).toLowerCase())) {
    hash ^= BigInt(byte);
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  hash ^= hash >> 29n;
  return HUES[Number(hash % BigInt(HUES.length))] * 360;
}

const STAR = `<svg class="star" viewBox="0 0 24 24"><path d="m12 3 2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1-4.4-4.3 6.1-.9z"/></svg>`;
const CLOCK = `<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>`;

/**
 * The letter of a title's tile, as `keycove_core::listing::initial` picks it: the first letter or
 * digit, uppercase without the UI language's rules (never Turkish "İ"); "•" when it has none.
 */
function initialOf(title) {
  const first = [...String(title ?? "")].find((c) => /[\p{Alphabetic}\p{N}]/u.test(c));
  return first ? [...first.toUpperCase()][0] : "•";
}

/**
 * The site's icon when Keycove has one (a PNG it made itself), else the letter in white on the
 * title's colour: `keycove_core::tint::tile_color` for a login (the only kind listed here), the
 * same tile Keycove and the phones draw.
 */
function avatar(item, hue, letter) {
  if (typeof item.icon === "string" && /^[A-Za-z0-9+/]+={0,2}$/.test(item.icon)) {
    const look = item.icon_style === "light" || item.icon_style === "full" ? ` ${item.icon_style}` : "";
    return `<div class="avatar icon${look}"><img alt="" src="data:image/png;base64,${item.icon}"></div>`;
  }
  return `<div class="avatar" style="background:hsl(${hue} 70% 52%);color:#fff">${escape(letter)}</div>`;
}

/** One login; `index` staggers its entrance, and -1 shows it without one. */
const loginRow = (item, index = -1) => {
  const title = item.title || chrome.i18n.getMessage("untitled");
  // The colour and letter come from the title as saved (none: no letter), as everywhere else.
  const letter = initialOf(item.title);
  const hue = hueOf(item.title || "");
  // For another subdomain the address says more than the username, so it comes first.
  const user = item.username ? escape(item.username) : "";
  const sub = item.nearby && item.host
    ? `<span class="host">${escape(item.host)}</span>${user ? ` · ${user}` : ""}`
    : user || chrome.i18n.getMessage("noUsername");
  const wide = item.nearby ? " data-wide" : "";
  const classes = `row${index >= 0 ? " rise" : ""}${item.nearby ? " near" : ""}`;
  const stagger = index >= 0 ? ` style="--i:${Math.min(index, 10)}"` : "";
  return `<div class="${classes}"${stagger}>
    ${avatar(item, hue, letter)}
    <div class="text">
      <div class="title"><span>${escape(title)}</span>${item.favorite ? STAR : ""}</div>
      <div class="sub${user || item.nearby ? "" : " empty"}">${sub}</div>
    </div>
    <div class="actions">
      ${item.has_totp ? `<button class="code" data-totp="${escape(item.id)}"${wide} title="${escape(chrome.i18n.getMessage("copyCode"))}" aria-label="${escape(chrome.i18n.getMessage("copyCode"))}">${CLOCK}</button>` : ""}
      <button class="fill" data-fill="${escape(item.id)}"${wide}>${escape(chrome.i18n.getMessage("fill"))}</button>
    </div>
  </div>`;
};

/** `animate`: the whole list rises in (first show), only the other logins (opened later), or none. */
function showLogins(animate = "all") {
  let html = "";
  if (here.length) {
    html += `<div class="section">${escape(chrome.i18n.getMessage("thisSite"))}<span class="n">${here.length}</span></div>`;
    html += `<div class="list">${here.map((item, index) => loginRow(item, animate === "all" ? index : -1)).join("")}</div>`;
  } else {
    html += `<p class="note">${escape(chrome.i18n.getMessage("noLoginsFor", host))}<br>
      ${escape(chrome.i18n.getMessage("saveHint"))}<br><button class="fill" data-add>${escape(chrome.i18n.getMessage("addInApp"))}</button></p>`;
  }
  if (nearby.length) {
    html += `<button class="nearby-toggle${nearbyOpen ? " open" : ""}" data-nearby>
      <svg viewBox="0 0 24 24"><path d="m9 6 6 6-6 6"/></svg>${escape(chrome.i18n.getMessage("otherLogins"))}
      <span class="hint">${nearby.length}</span></button>`;
    if (nearbyOpen) {
      html += `<div class="list">${nearby.map((item, index) => loginRow(item, animate === "none" ? -1 : index)).join("")}</div>`;
    }
  }
  main.innerHTML = html;
}

main.addEventListener("click", async (event) => {
  if (event.target.closest("[data-add]")) return addInKeycove();
  if (event.target.closest("[data-nearby]")) {
    nearbyOpen = !nearbyOpen;
    chrome.storage.local.set({ nearbyOpen });
    showLogins("nearby");
    return;
  }
  const fillButton = event.target.closest("[data-fill]");
  if (fillButton) {
    const reply = await send({ op: "fill", item: fillButton.dataset.fill, wide: "wide" in fillButton.dataset });
    if (reply.ok) window.close();
    return;
  }
  const totpButton = event.target.closest("[data-totp]");
  if (totpButton) {
    const reply = await send({ op: "totp", item: totpButton.dataset.totp, wide: "wide" in totpButton.dataset });
    if (reply.code) {
      await copyText(reply.code);
      totpButton.textContent = reply.code;
    }
  }
});

// A new login is typed and saved in Keycove's own window: nothing secret passes through here.
async function addInKeycove() {
  const reply = await send({ op: "add" });
  if (reply.ok) {
    window.close();
    return;
  }
  selectTab("logins");
  main.innerHTML = `<p class="note">${escape(reply.message || chrome.i18n.getMessage("openFailed"))}</p>`;
}
addButton.addEventListener("click", addInKeycove);

// The app copies: it keeps secrets out of clipboard history and wipes them after its timeout.
// Without the app, fall back to the browser clipboard.
async function copyText(text) {
  const reply = await send({ op: "copy", text });
  if (!reply.ok) await navigator.clipboard.writeText(text);
}

// ---------------------------------------------------------------------------------------------
// Generator

const ALL_SYMBOLS = "!@#$%^&*()-_=+[]{};:,.?/~'\"`\\|<>";
const PRESETS = {
  default: "!@#$%^&*()-_=+[]{};:,.?/~",
  // Survive URLs, form encoding, SQL quoting and shells without escaping.
  safe: "!@#$*-_.",
  all: ALL_SYMBOLS,
};
const DEFAULT_RULES = {
  length: 20,
  uppercase: true,
  lowercase: true,
  digits: true,
  symbols: true,
  symbolSet: PRESETS.default,
  avoidAmbiguous: false,
};
const CLASSES = ["uppercase", "lowercase", "digits", "symbols"];
/** The lengths the generator offers: the core's `PasswordRules` limits, as every app has them. */
const MIN_LENGTH = 4;
const MAX_LENGTH = 128;
/** A length within the limits, whole; the default for anything unreadable. */
const clampLength = (value) => Math.min(MAX_LENGTH, Math.max(MIN_LENGTH, Math.round(Number(value) || DEFAULT_RULES.length)));
/** What the decode animation flickers through; decoration only, never the password. */
const GLYPHS = { lowercase: "abcdefghijkmnopqrstuvwxyz", uppercase: "ABCDEFGHJKLMNPQRSTUVWXYZ", digits: "23456789" };

let rules = { ...DEFAULT_RULES };
let current = "";
let serial = 0;
let animation = 0;

/** Only punctuation Keycove knows, each once. */
const cleanSymbols = (text) => [...new Set([...String(text)].filter((c) => ALL_SYMBOLS.includes(c)))].join("");

async function loadGenerator() {
  const saved = await chrome.storage.local.get(["generator", "nearbyOpen"]);
  nearbyOpen = saved.nearbyOpen === true;
  if (saved.generator && typeof saved.generator === "object") rules = { ...DEFAULT_RULES, ...saved.generator };
  rules.symbolSet = cleanSymbols(rules.symbolSet);
  rules.length = clampLength(rules.length);
  chrome.storage.local.remove("tab");
  showRules();
}

const saveRules = () => chrome.storage.local.set({ generator: rules });

function showRules() {
  lengthRange.value = rules.length;
  lengthNumber.value = rules.length;
  for (const box of document.querySelectorAll("[data-class]")) box.checked = Boolean(rules[box.dataset.class]);
  if (document.activeElement !== symbolInput) symbolInput.value = rules.symbolSet;
  symbolBox.hidden = !rules.symbols;
  document.getElementById("presets").hidden = !rules.symbols;
  for (const link of document.querySelectorAll("[data-preset]")) {
    link.classList.toggle("on", PRESETS[link.dataset.preset] === rules.symbolSet);
  }
  ambiguousInput.checked = rules.avoidAmbiguous;
}

async function generate() {
  const mine = ++serial;
  const reply = await send({ op: "generate", rules });
  if (mine !== serial) return;
  if (!reply.password) {
    current = "";
    passwordView.textContent = "";
    strengthView.textContent = reply.message || chrome.i18n.getMessage("generateFailed");
    bar.style.width = "0";
    return;
  }
  current = reply.password;
  resetCopy();
  showStrength(reply.bits || 0);
  decode(current);
}

let soon = 0;
function regenerateSoon() {
  clearTimeout(soon);
  soon = setTimeout(() => {
    saveRules();
    generate();
  }, 80);
}

const charSpan = (ch) =>
  /[0-9]/.test(ch) ? `<span class="d">${ch}</span>` : /[A-Za-z]/.test(ch) ? ch : `<span class="s">${escape(ch)}</span>`;

/** Lets the password settle out of random glyphs, left to right. */
function decode(text) {
  cancelAnimationFrame(animation);
  if (reduced()) {
    passwordView.innerHTML = [...text].map(charSpan).join("");
    return;
  }
  const pool =
    CLASSES.map((name) => (rules[name] ? (name === "symbols" ? rules.symbolSet : GLYPHS[name]) : "")).join("") || "#";
  const duration = Math.min(420, 120 + 8 * text.length);
  const start = performance.now();
  const frame = (now) => {
    const settled = Math.floor(text.length * Math.min(1, (now - start) / duration));
    let html = "";
    for (let index = 0; index < text.length; index++) {
      html += index < settled ? charSpan(text[index]) : `<span class="r">${escape(pool[(Math.random() * pool.length) | 0])}</span>`;
    }
    passwordView.innerHTML = html;
    if (settled < text.length) animation = requestAnimationFrame(frame);
  };
  animation = requestAnimationFrame(frame);
}

function showStrength(bits) {
  const [label, color] =
    bits >= 100 ? [chrome.i18n.getMessage("veryStrong"), "var(--success)"] : bits >= 70 ? [chrome.i18n.getMessage("strong"), "var(--success)"] : bits >= 50 ? [chrome.i18n.getMessage("fair"), "var(--warn)"] : [chrome.i18n.getMessage("weak"), "var(--danger)"];
  strengthView.textContent = bits ? chrome.i18n.getMessage(bits === 1 ? "strengthBit" : "strengthBits", [label, String(bits)]) : label;
  // `keycove_core::strength::{rating_of_bits, meter_of_bits}`: the same 100/70/50 thresholds and
  // a meter of bits / 100 kept between 5% and full, so it fills where "very strong" starts.
  bar.style.width = `${Math.min(100, Math.max(5, bits))}%`;
  bar.style.background = color;
}

function resetCopy() {
  copyButton.classList.remove("done");
  copyButton.textContent = chrome.i18n.getMessage("copy");
}

function setLength(value) {
  rules.length = clampLength(value);
  showRules();
  regenerateSoon();
}
lengthRange.addEventListener("input", () => setLength(lengthRange.value));
lengthNumber.addEventListener("change", () => setLength(lengthNumber.value));

for (const box of document.querySelectorAll("[data-class]")) {
  box.addEventListener("change", () => {
    const name = box.dataset.class;
    // At least one kind of character stays on.
    if (!box.checked && CLASSES.filter((other) => rules[other]).length === 1) {
      box.checked = true;
      return;
    }
    rules[name] = box.checked;
    showRules();
    regenerateSoon();
  });
}

symbolInput.addEventListener("input", () => {
  const clean = cleanSymbols(symbolInput.value);
  if (clean !== symbolInput.value) {
    const caret = symbolInput.selectionStart - (symbolInput.value.length - clean.length);
    symbolInput.value = clean;
    symbolInput.setSelectionRange(caret, caret);
  }
  rules.symbolSet = clean;
  showRules();
  regenerateSoon();
});

for (const link of document.querySelectorAll("[data-preset]")) {
  link.addEventListener("click", () => {
    rules.symbolSet = PRESETS[link.dataset.preset];
    symbolInput.value = rules.symbolSet;
    showRules();
    regenerateSoon();
  });
}

ambiguousInput.addEventListener("change", () => {
  rules.avoidAmbiguous = ambiguousInput.checked;
  regenerateSoon();
});

document.getElementById("regen").addEventListener("click", generate);
copyButton.addEventListener("click", async () => {
  if (!current) return;
  await copyText(current);
  copyButton.classList.add("done");
  copyButton.textContent = chrome.i18n.getMessage("copied");
  setTimeout(resetCopy, 1500);
});

loadGenerator().then(render);
