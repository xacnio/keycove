const main = document.getElementById("main");
const siteView = document.getElementById("site");
const footer = document.getElementById("footer");
const passwordView = document.getElementById("password");

const send = (message) => chrome.runtime.sendMessage(message);

const escape = (text) =>
  String(text ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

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

async function render() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const web = /^https?:/.test(tab?.url || "");
  siteView.textContent = web ? new URL(tab.url).hostname.replace(/^www\./, "") : "";

  const status = await send({ op: "state" });
  footer.hidden = true;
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
  generate();
  if (!web) {
    main.innerHTML = `<div class="notice mute">Bir web sayfasında girişlerin burada görünür.</div>`;
    return;
  }
  const list = await send({ op: "list" });
  if (list.error) {
    main.innerHTML = `<div class="notice mute">${escape(list.message || "Bir sorun oldu")}</div>`;
    return;
  }
  if (!list.items.length) {
    main.innerHTML = `<div class="notice mute">Bu site için kayıtlı giriş yok.<br>Giriş yaptığında Keycove kaydetmeyi önerir.</div>`;
    return;
  }
  main.innerHTML = `<div class="section">Bu site için ${list.items.length} giriş</div><div class="list card">${list.items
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

// The app copies: it keeps secrets out of clipboard history and wipes them after its timeout.
// Without the app, fall back to the browser clipboard.
async function copyText(text) {
  const reply = await send({ op: "copy", text });
  if (!reply.ok) await navigator.clipboard.writeText(text);
}

async function generate() {
  const reply = await send({ op: "generate" });
  passwordView.textContent = reply.password || "";
}

document.getElementById("regen").addEventListener("click", generate);
document.getElementById("copy").addEventListener("click", async (event) => {
  if (!passwordView.textContent) return;
  await copyText(passwordView.textContent);
  event.target.textContent = "Kopyalandı ✓";
  setTimeout(() => (event.target.textContent = "Kopyala"), 1500);
});

render();
