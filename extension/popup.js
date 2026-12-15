const main = document.getElementById("main");
const siteView = document.getElementById("site");
const footer = document.getElementById("footer");
const addButton = document.getElementById("add");
const passwordView = document.getElementById("password");
const strengthView = document.getElementById("strength");
const meter = document.getElementById("meter");
const lengthInput = document.getElementById("length");
const lengthValue = document.getElementById("length-value");
const ambiguousInput = document.getElementById("ambiguous");
const copyButton = document.getElementById("copy");

const send = (message) => chrome.runtime.sendMessage(message);

const escape = (text) =>
  String(text ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

const ICONS = {
  plus: `<svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>`,
};

function hue(title) {
  let hash = 2166136261;
  for (const ch of String(title).toLowerCase()) hash = Math.imul(hash ^ ch.codePointAt(0), 16777619);
  const hues = [0.62, 0.07, 0.36, 0.95, 0.13, 0.53, 0.78, 0.0, 0.45, 0.7, 0.27, 0.87];
  return hues[(hash >>> 0) % hues.length] * 360;
}

function stateView(title, text, buttonLabel, onClick) {
  main.innerHTML = `<div class="state card"><h2>${escape(title)}</h2><p>${escape(text)}</p>${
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

/** The page the popup was opened on, when it is a web page. */
let host = "";

async function render() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const web = /^https?:/.test(tab?.url || "");
  host = web ? new URL(tab.url).hostname.replace(/^www\./, "") : "";
  siteView.textContent = host;

  const status = await send({ op: "state" });
  footer.hidden = true;
  addButton.hidden = true;
  if (status.error === "no_host") {
    return stateView(
      "Keycove bulunamadı",
      "Masaüstü uygulamasını kurup bir kez aç; eklenti onunla otomatik tanışır.",
    );
  }
  if (status.error) {
    return stateView("Keycove çalışmıyor", "Uygulama kapalı görünüyor.", "Keycove'u başlat", async () => {
      await send({ op: "launch" });
      main.innerHTML = `<div class="notice mute">Başlatılıyor…</div>`;
      pollUntil((next) => !next.error);
    });
  }
  if (!status.paired) {
    return stateView(
      "Bu tarayıcıyı bağla",
      "Eklentinin kasana erişebilmesi için Keycove'da bir kez onay vermen gerekiyor.",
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
      main.innerHTML = `<div class="notice mute">Keycove'da kilidi aç…</div>`;
      pollUntil((next) => next.state === "unlocked");
    });
  }

  footer.hidden = false;
  if (!passwordView.textContent) generate();
  if (!web) {
    main.innerHTML = `<div class="notice mute">Bir web sayfasında girişlerin burada görünür.</div>`;
    return;
  }
  addButton.hidden = false;
  const list = await send({ op: "list" });
  if (list.error) {
    main.innerHTML = `<div class="notice mute">${escape(list.message || "Bir sorun oldu")}</div>`;
    return;
  }
  if (!list.items.length) {
    main.innerHTML = `<div class="empty"><div class="mute">Bu site için kayıtlı giriş yok.<br>Giriş yaptığında Keycove kaydetmeyi önerir.</div>
      <button class="small ghost" data-add>${ICONS.plus} Keycove'da giriş ekle</button></div>`;
    return;
  }
  main.innerHTML = `<div class="section"><span>Bu site için ${list.items.length} giriş</span></div><div class="list card">${list.items
    .map(
      (item) => `<div class="row">
        <div class="avatar" style="background:hsl(${hue(item.title)} 42% 20%);color:hsl(${hue(item.title)} 90% 80%)">${escape((item.title || "?").charAt(0).toUpperCase())}</div>
        <div class="text"><div class="title">${escape(item.title)}</div><div class="sub">${escape(item.username)}</div></div>
        ${item.has_totp ? `<span class="code" data-totp="${escape(item.id)}" title="Kodu kopyala">2FA</span>` : ""}
        <button class="small" data-fill="${escape(item.id)}">Doldur</button>
      </div>`,
    )
    .join("")}</div>`;
}

main.addEventListener("click", async (event) => {
  if (event.target.closest("[data-add]")) {
    showAddForm();
    return;
  }
  const fill = event.target.closest("[data-fill]")?.dataset.fill;
  if (fill) {
    const reply = await send({ op: "fill", item: fill });
    if (reply.ok) window.close();
    return;
  }
  const totpChip = event.target.closest("[data-totp]");
  if (totpChip) {
    const reply = await send({ op: "totp", item: totpChip.dataset.totp });
    if (reply.code) {
      await copyText(reply.code);
      totpChip.textContent = `${reply.code} ✓`;
    }
  }
});

addButton.addEventListener("click", () => showAddForm());

// The app copies: it keeps secrets out of clipboard history and wipes them after its timeout.
// Without the app, fall back to the browser clipboard.
async function copyText(text) {
  const reply = await send({ op: "copy", text });
  if (!reply.ok) await navigator.clipboard.writeText(text);
}

// ---------------------------------------------------------------------------------------------
// New login for this site: typed and saved in Keycove, so nothing secret passes through here.

async function showAddForm() {
  if (!host) return;
  const reply = await send({ op: "add" });
  if (reply.ok) {
    window.close();
    return;
  }
  main.innerHTML = `<div class="notice mute">${escape(reply.message || "Keycove açılamadı")}</div>`;
}

// ---------------------------------------------------------------------------------------------
// Password generator

const DEFAULT_RULES = { length: 20, uppercase: true, lowercase: true, digits: true, symbols: true, avoidAmbiguous: false };
const CLASSES = ["uppercase", "lowercase", "digits", "symbols"];
/** Characters the decode animation flickers through; decoration only, never the password. */
const GLYPHS = {
  lowercase: "abcdefghijkmnopqrstuvwxyz",
  uppercase: "ABCDEFGHJKLMNPQRSTUVWXYZ",
  digits: "23456789",
  symbols: "!@#$%^&*-_=+?",
};

let rules = { ...DEFAULT_RULES };
let current = "";
let serial = 0;
let animation = 0;

async function loadGenerator() {
  const saved = await chrome.storage.local.get("generator");
  if (saved.generator && typeof saved.generator === "object") rules = { ...DEFAULT_RULES, ...saved.generator };
  showRules();
}

function saveRules() {
  chrome.storage.local.set({ generator: rules });
}

function showRules() {
  lengthInput.value = rules.length;
  lengthValue.textContent = rules.length;
  const fill = ((rules.length - Number(lengthInput.min)) / (Number(lengthInput.max) - Number(lengthInput.min))) * 100;
  lengthInput.style.setProperty("--fill", `${fill}%`);
  for (const chip of document.querySelectorAll(".chip")) chip.classList.toggle("on", Boolean(rules[chip.dataset.class]));
  ambiguousInput.checked = rules.avoidAmbiguous;
}

async function generate() {
  const mine = ++serial;
  const reply = await send({ op: "generate", rules });
  if (mine !== serial) return;
  if (!reply.password) {
    passwordView.textContent = reply.message || "Üretilemedi";
    return;
  }
  current = reply.password;
  resetCopy();
  showStrength(reply.bits || 0);
  decode(current);
}

const charSpan = (ch) =>
  /[0-9]/.test(ch) ? `<span class="d">${ch}</span>` : /[A-Za-z]/.test(ch) ? ch : `<span class="s">${escape(ch)}</span>`;

/** Lets the password settle out of random glyphs, left to right, like the desktop generator. */
function decode(text) {
  cancelAnimationFrame(animation);
  const pool = CLASSES.filter((name) => rules[name]).map((name) => GLYPHS[name]).join("") || "#";
  const duration = Math.min(560, 160 + 10 * text.length);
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
  const [label, level, color] =
    bits >= 100
      ? ["Çok güçlü", 4, "var(--success)"]
      : bits >= 70
        ? ["Güçlü", 3, "var(--success)"]
        : bits >= 50
          ? ["Orta", 2, "var(--warn)"]
          : ["Zayıf", 1, "var(--danger)"];
  strengthView.textContent = bits ? `${label} · ${bits} bit` : label;
  strengthView.style.color = color;
  meter.dataset.level = level;
}

function resetCopy() {
  copyButton.classList.remove("done");
  copyButton.lastElementChild.textContent = "Kopyala";
}

let lengthTimer = 0;
lengthInput.addEventListener("input", () => {
  rules.length = Number(lengthInput.value);
  showRules();
  clearTimeout(lengthTimer);
  lengthTimer = setTimeout(() => {
    saveRules();
    generate();
  }, 60);
});

for (const chip of document.querySelectorAll(".chip")) {
  chip.addEventListener("click", () => {
    const name = chip.dataset.class;
    // At least one kind of character stays on.
    if (rules[name] && CLASSES.filter((other) => rules[other]).length === 1) return;
    rules[name] = !rules[name];
    showRules();
    saveRules();
    generate();
  });
}

ambiguousInput.addEventListener("change", () => {
  rules.avoidAmbiguous = ambiguousInput.checked;
  saveRules();
  generate();
});

document.getElementById("regen").addEventListener("click", generate);
copyButton.addEventListener("click", async () => {
  if (!current) return;
  await copyText(current);
  copyButton.classList.add("done");
  copyButton.lastElementChild.textContent = "Kopyalandı";
  setTimeout(resetCopy, 1500);
});

loadGenerator().then(render);
