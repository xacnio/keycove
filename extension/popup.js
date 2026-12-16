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
    return stateView("Keycove bulunamadı", "Masaüstü uygulamasını kurup bir kez aç; eklenti onu kendiliğinden bulur.");
  }
  if (status.error) {
    return stateView("Keycove kapalı", "Girişlerine ulaşmak için uygulamanın açık olması gerekiyor.", "Keycove'u aç", async () => {
      await send({ op: "launch" });
      main.innerHTML = `<p class="note">Açılıyor…</p>`;
      pollUntil((next) => !next.error);
    });
  }
  if (!status.paired) {
    return stateView(
      "Bu tarayıcıyı bağla",
      "Eklentinin kasana ulaşabilmesi için Keycove'da bir kez onay vermen gerekiyor.",
      "Bağlan",
      () => {
        chrome.windows.create({ url: "pair.html", type: "popup", width: 380, height: 440 });
        window.close();
      },
    );
  }
  if (status.state === "setup") {
    return stateView("Kasa henüz yok", "Keycove uygulamasında kasanı oluştur.");
  }
  if (status.state !== "unlocked") {
    return stateView("Kasa kilitli", "Keycove'da ana parolanla ya da Windows Hello ile aç.", "Kilidi aç", async () => {
      await send({ op: "unlock" });
      main.innerHTML = `<p class="note">Keycove'da kilidi aç…</p>`;
      pollUntil((next) => next.state === "unlocked");
    });
  }

  showTabs(true);
  addButton.hidden = !web;
  // The popup always opens on the page's logins; the generator is one click away.
  selectTab("logins");
  if (!web) {
    main.innerHTML = `<p class="note">Bir web sayfasında, o siteye ait girişler burada görünür.</p>`;
    return;
  }
  // `wide` also brings the site's logins saved for another subdomain or address, marked `nearby`.
  const list = await send({ op: "list", wide: true });
  if (list.error) {
    main.innerHTML = `<p class="note">${escape(list.message || "Girişler alınamadı.")}</p>`;
    return;
  }
  here = list.items.filter((item) => !item.nearby);
  nearby = list.items.filter((item) => item.nearby);
  showLogins();
}

let here = [];
let nearby = [];
let nearbyOpen = false;

/** One login; index staggers its entrance, and -1 shows it without one. */
const loginRow = (item, index = -1) => {
  // For another subdomain the address says more than the username, so it comes first.
  const user = escape(item.username || "kullanıcı adı yok");
  const sub = item.nearby && item.host ? `<span class="host">${escape(item.host)}</span> · ${user}` : user;
  const wide = item.nearby ? " data-wide" : "";
  const rise = index >= 0 ? `class="row rise${item.nearby ? " near" : ""}" style="--i:${Math.min(index, 10)}"` : `class="row${item.nearby ? " near" : ""}"`;
  return `<div ${rise}>
    <div class="avatar">${escape((item.title || "?").charAt(0).toUpperCase())}</div>
    <div class="text"><div class="title">${escape(item.title)}</div><div class="sub">${sub}</div></div>
    ${item.has_totp ? `<button class="code" data-totp="${escape(item.id)}"${wide} title="Doğrulama kodunu kopyala">2FA</button>` : ""}
    <button class="fill" data-fill="${escape(item.id)}"${wide}>Doldur</button>
  </div>`;
};

/** nimate: the whole list rises in (first show), or only the other logins (opened later). */
function showLogins(animate = "all") {
  let html = here.length
    ? here.map((item, index) => loginRow(item, animate === "all" ? index : -1)).join("")
    : `<p class="note">${escape(host)} için kayıtlı giriş yok.<br>
      Giriş yaptığında Keycove kaydetmeyi önerir.<br><button class="fill" data-add>Keycove'da ekle</button></p>`;
  if (nearby.length) {
    html += `<button class="nearby-toggle${nearbyOpen ? " open" : ""}" data-nearby>
      <svg viewBox="0 0 24 24"><path d="m9 6 6 6-6 6"/></svg>Bu sitenin diğer girişleri
      <span class="hint">${nearby.length}</span></button>`;
    if (nearbyOpen) html += nearby.map((item, index) => loginRow(item, animate === "none" ? -1 : index)).join("");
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
  main.innerHTML = `<p class="note">${escape(reply.message || "Keycove açılamadı.")}</p>`;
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
    strengthView.textContent = reply.message || "Bu ayarlarla parola üretilemiyor.";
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
    bits >= 100 ? ["Çok güçlü", "var(--success)"] : bits >= 70 ? ["Güçlü", "var(--success)"] : bits >= 50 ? ["Orta", "var(--warn)"] : ["Zayıf", "var(--danger)"];
  strengthView.textContent = bits ? `${label} · ${bits} bit` : label;
  bar.style.width = `${Math.min(100, (bits / 128) * 100)}%`;
  bar.style.background = color;
}

function resetCopy() {
  copyButton.classList.remove("done");
  copyButton.textContent = "Kopyala";
}

function setLength(value) {
  const length = Math.min(64, Math.max(8, Math.round(Number(value) || DEFAULT_RULES.length)));
  rules.length = length;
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
  copyButton.textContent = "Kopyalandı";
  setTimeout(resetCopy, 1500);
});

loadGenerator().then(render);
