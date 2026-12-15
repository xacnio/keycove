// Keycove page script: finds login and code fields, shows the Keycove button and menu inside
// them, fills what the user picks, and offers to save logins typed by hand.
//
// The UI lives in a closed shadow root, so the page cannot read or restyle it, and it only
// reacts to real (isTrusted) clicks. Secrets are put into fields and then dropped.

(() => {
  if (window.__keycove) return;
  window.__keycove = true;

  const SECOND_LEVEL = new Set(["co", "com", "org", "net", "gov", "edu", "ac", "gen", "web", "biz", "info", "k12", "bel", "av", "dr", "pol", "tsk", "name", "tv"]);

  function site(url) {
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

  const send = (message) =>
    chrome.runtime.sendMessage(message).catch((error) => ({ error: "failed", message: String(error) }));

  // ---------------------------------------------------------------------------------------
  // Fields

  const USER_HINT = /user|e-?mail|login|account|kullan|eposta|e-posta|giriş|kimlik|tc|phone|telefon/i;
  const OTP_HINT = /otp|totp|2fa|mfa|one.?time|verification|verify|auth.?code|security.?code|doğrulama|onay.?kod|tek.?kullan/i;

  function visible(el) {
    if (!el.isConnected || el.disabled || el.readOnly) return false;
    const rect = el.getBoundingClientRect();
    if (rect.width < 30 || rect.height < 14) return false;
    const style = getComputedStyle(el);
    return style.visibility !== "hidden" && style.display !== "none" && Number(style.opacity) > 0.1;
  }

  const textual = (el) => el instanceof HTMLInputElement && ["text", "email", "tel", ""].includes(el.type);

  function describe(el) {
    return [el.name, el.id, el.placeholder, el.getAttribute("aria-label"), el.autocomplete].join(" ");
  }

  function isOtpField(el) {
    if (!(el instanceof HTMLInputElement) || !visible(el)) return false;
    if (el.autocomplete === "one-time-code") return true;
    if (!textual(el) && el.type !== "number") return false;
    const short = el.maxLength > 0 && el.maxLength <= 8;
    return OTP_HINT.test(describe(el)) && (short || el.inputMode === "numeric" || el.type === "number" || el.maxLength < 0);
  }

  function passwordFields(root = document) {
    return [...root.querySelectorAll("input[type=password]")].filter(visible);
  }

  /** The username field that belongs to a password field (or a lone username step). */
  function usernameFor(password) {
    const scope = password?.form || document;
    const inputs = [...scope.querySelectorAll("input")].filter((el) => textual(el) && visible(el) && !isOtpField(el));
    if (!password) {
      return inputs.find((el) => /username|email/.test(el.autocomplete) || el.type === "email") || null;
    }
    const before = inputs.filter((el) => el.compareDocumentPosition(password) & Node.DOCUMENT_POSITION_FOLLOWING);
    return (
      before.reverse().find((el) => /username|email/.test(el.autocomplete) || USER_HINT.test(describe(el)) || el.type === "email") ||
      before[0] ||
      null
    );
  }

  /** What kind of field this is, for the menu: "login", "new-password", "otp" or null. */
  function roleOf(el) {
    if (!(el instanceof HTMLInputElement) || !visible(el)) return null;
    if (el.type === "password") return el.autocomplete === "new-password" ? "new-password" : "login";
    if (isOtpField(el)) return "otp";
    if (!textual(el)) return null;
    const passwords = passwordFields(el.form || document);
    if (passwords.length && usernameFor(passwords[0]) === el) return "login";
    if (!passwords.length && /username|email/.test(el.autocomplete)) return "login";
    if (!passwords.length && el.type === "email" && USER_HINT.test(describe(el))) return "login";
    return null;
  }

  function setValue(el, value) {
    if (!el || value == null) return;
    el.focus({ preventScroll: true });
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    setter.call(el, value);
    el.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, inputType: "insertReplacementText" }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }

  function fillLogin(credentials, anchor) {
    const password = anchor?.type === "password" ? anchor : passwordFields(anchor?.form || document)[0] || passwordFields()[0];
    const username = password ? usernameFor(password) : anchor && textual(anchor) ? anchor : usernameFor(null);
    if (username && credentials.username) setValue(username, credentials.username);
    if (password && credentials.password) setValue(password, credentials.password);
    const otp = [...document.querySelectorAll("input")].find(isOtpField);
    if (otp && credentials.totp) setValue(otp, credentials.totp);
    (password || username)?.focus({ preventScroll: true });
  }

  // ---------------------------------------------------------------------------------------
  // UI

  const host = document.createElement("keycove-ui");
  host.style.cssText = "all: initial; position: fixed; inset: 0 auto auto 0; z-index: 2147483647; pointer-events: none;";
  const shadow = host.attachShadow({ mode: "closed" });
  shadow.innerHTML = `<style>
    :host { all: initial; }
    * { box-sizing: border-box; font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; }
    .button { position: fixed; width: 22px; height: 22px; border-radius: 7px; border: 0; padding: 0; cursor: pointer;
      pointer-events: auto; display: none; place-items: center;
      background: linear-gradient(135deg, #4ff0b0, #3cc8ff); box-shadow: 0 2px 8px rgba(60,200,255,.35); }
    .button svg { width: 13px; height: 13px; }
    .menu { position: fixed; width: 300px; max-height: 340px; overflow: auto; display: none; pointer-events: auto;
      background: rgba(22,24,31,.97); color: #eef0f5; border: 1px solid rgba(255,255,255,.12); border-radius: 14px;
      box-shadow: 0 18px 50px rgba(0,0,0,.5); padding: 6px; font-size: 13px; backdrop-filter: blur(18px); }
    .head { display: flex; align-items: center; gap: 8px; padding: 8px 10px 6px; color: #8b90a0; font-size: 11px; letter-spacing: .02em; }
    .head b { color: #eef0f5; font-weight: 600; }
    .row { display: flex; align-items: center; gap: 10px; padding: 8px 10px; border-radius: 10px; cursor: pointer; }
    .row:hover, .row:focus { background: rgba(255,255,255,.07); outline: none; }
    .mono { width: 28px; height: 28px; border-radius: 9px; display: grid; place-items: center; font-weight: 700; color: #061a16; flex: none; }
    .text { min-width: 0; flex: 1; }
    .title { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
    .sub { color: #8b90a0; font-size: 11.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
    .chip { font-size: 10px; padding: 2px 6px; border-radius: 99px; background: rgba(79,240,176,.14); color: #9ff5d2; border: 1px solid rgba(79,240,176,.3); }
    .empty { padding: 14px 10px; color: #8b90a0; font-size: 12px; line-height: 1.45; }
    .action { margin: 4px; padding: 9px 12px; border-radius: 10px; border: 0; cursor: pointer; font-weight: 600; font-size: 12.5px;
      background: linear-gradient(135deg, #4ff0b0, #3cc8ff); color: #061a16; width: calc(100% - 8px); }
    .ghost { background: rgba(255,255,255,.08); color: #eef0f5; }
    .gen { font-family: "Cascadia Code", Consolas, monospace; padding: 6px 10px 2px; word-break: break-all; color: #9ff5d2; }
    .bar { position: fixed; top: 14px; right: 14px; width: 330px; display: none; pointer-events: auto;
      background: rgba(22,24,31,.97); color: #eef0f5; border: 1px solid rgba(255,255,255,.12); border-radius: 16px;
      box-shadow: 0 18px 50px rgba(0,0,0,.5); padding: 14px; font-size: 13px; }
    .bar .top { display: flex; gap: 10px; align-items: center; margin-bottom: 10px; }
    .bar .logo { width: 30px; height: 30px; border-radius: 9px; display: grid; place-items: center; background: linear-gradient(135deg, #4ff0b0, #3cc8ff); }
    .bar .buttons { display: flex; gap: 8px; }
    .bar .buttons button { margin: 0; flex: 1; }
  </style>
  <button class="button" part="button" title="Keycove"><svg viewBox="0 0 24 24" fill="none" stroke="#061a16" stroke-width="2.4" stroke-linecap="round"><circle cx="7.5" cy="15.5" r="4.5"/><path d="m10.7 12.3 9.3-9.3"/><path d="m17 6 3 3"/><path d="m15 8 2 2"/></svg></button>
  <div class="menu" role="listbox"></div>
  <div class="bar" role="dialog"></div>`;
  const button = shadow.querySelector(".button");
  const menu = shadow.querySelector(".menu");
  const bar = shadow.querySelector(".bar");
  let mounted = false;
  let field = null;
  let role = null;

  function mount() {
    if (!mounted) {
      document.documentElement.appendChild(host);
      mounted = true;
    }
  }

  function place() {
    if (!field || !field.isConnected) return hideAll();
    const rect = field.getBoundingClientRect();
    button.style.left = `${rect.right - 28}px`;
    button.style.top = `${rect.top + (rect.height - 22) / 2}px`;
    const below = rect.bottom + 6;
    const fitsBelow = below + 340 < innerHeight;
    menu.style.left = `${Math.max(8, Math.min(rect.left, innerWidth - 308))}px`;
    menu.style.top = fitsBelow ? `${below}px` : "auto";
    menu.style.bottom = fitsBelow ? "auto" : `${innerHeight - rect.top + 6}px`;
  }

  function hideAll() {
    button.style.display = "none";
    menu.style.display = "none";
    field = null;
  }

  const escape = (text) =>
    String(text ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

  function hue(title) {
    let hash = 2166136261;
    for (const ch of String(title).toLowerCase()) hash = Math.imul(hash ^ ch.codePointAt(0), 16777619);
    const hues = [0.62, 0.07, 0.36, 0.95, 0.13, 0.53, 0.78, 0.0, 0.45, 0.7, 0.27, 0.87];
    return hues[(hash >>> 0) % hues.length] * 360;
  }

  function row(item, extra = "") {
    const initial = escape((item.title || "?").trim().charAt(0).toUpperCase());
    return `<div class="row" tabindex="0" data-id="${escape(item.id)}">
      <div class="mono" style="background: hsl(${hue(item.title)} 70% 62%)">${initial}</div>
      <div class="text"><div class="title">${escape(item.title)}</div><div class="sub">${escape(item.username)}</div></div>${extra}</div>`;
  }

  async function openMenu() {
    if (!field) return;
    mount();
    place();
    menu.style.display = "block";
    menu.innerHTML = `<div class="empty">Keycove'a soruluyor…</div>`;
    const status = await send({ op: "state" });
    if (status.error === "no_host") {
      menu.innerHTML = `<div class="empty">Keycove uygulaması bu bilgisayarda bulunamadı. Uygulamayı kurup bir kez aç.</div>`;
      return;
    }
    if (status.error) {
      menu.innerHTML = `<div class="empty">Keycove çalışmıyor. Araç çubuğundaki Keycove simgesinden başlatabilirsin.</div>`;
      return;
    }
    if (!status.paired) {
      menu.innerHTML = `<div class="empty">Bu tarayıcı henüz Keycove'a bağlı değil. Araç çubuğundaki Keycove simgesine tıklayıp <b>Bağlan</b>'ı seç.</div>`;
      return;
    }
    if (status.state !== "unlocked") {
      menu.innerHTML = `<div class="head"><b>Keycove kilitli</b></div><button class="action" data-act="unlock">Kilidi aç</button>`;
      return;
    }
    const list = await send({ op: "list" });
    if (list.error) {
      menu.innerHTML = `<div class="empty">${escape(list.message || "Bir sorun oldu")}</div>`;
      return;
    }
    const items = role === "otp" ? list.items.filter((item) => item.has_totp) : list.items;
    let html = `<div class="head"><b>Keycove</b> · ${escape(location.hostname.replace(/^www\./, ""))}</div>`;
    if (items.length) {
      html += items.map((item) => row(item, role === "otp" ? `<span class="chip">kod</span>` : item.has_totp ? `<span class="chip">2FA</span>` : "")).join("");
    } else {
      html += `<div class="empty">${role === "otp" ? "Bu site için doğrulayıcı yok." : "Bu site için kayıtlı giriş yok."}</div>`;
    }
    if (role === "new-password" || (role === "login" && field.type === "password" && !items.length)) {
      html += `<button class="action ghost" data-act="generate">Güçlü parola üret</button>`;
    }
    menu.innerHTML = html;
  }

  async function choose(id) {
    const target = field;
    const kind = role;
    menu.style.display = "none";
    if (kind === "otp") {
      const reply = await send({ op: "totp", item: id });
      if (reply.code) setValue(target, reply.code);
      return;
    }
    const reply = await send({ op: "fill", item: id });
    if (reply.error) return;
    fillLogin(reply, target);
  }

  async function generate() {
    const reply = await send({ op: "generate" });
    if (!reply.password) return;
    const target = field;
    menu.innerHTML = `<div class="head"><b>Yeni parola</b></div><div class="gen">${escape(reply.password)}</div>
      <button class="action" data-act="use">Bu parolayı kullan</button>`;
    menu.querySelector("[data-act=use]").addEventListener("click", (event) => {
      if (!event.isTrusted) return;
      const fields = passwordFields(target.form || document);
      for (const el of fields.length ? fields : [target]) setValue(el, reply.password);
      menu.style.display = "none";
    });
  }

  button.addEventListener("mousedown", (event) => event.preventDefault());
  button.addEventListener("click", (event) => {
    if (!event.isTrusted) return;
    if (menu.style.display === "block") menu.style.display = "none";
    else openMenu();
  });
  menu.addEventListener("mousedown", (event) => event.preventDefault());
  menu.addEventListener("click", (event) => {
    if (!event.isTrusted) return;
    const action = event.target.closest("[data-act]")?.dataset.act;
    if (action === "unlock") {
      send({ op: "unlock" });
      menu.innerHTML = `<div class="empty">Keycove'da kilidi aç, sonra bu alana yeniden tıkla.</div>`;
      return;
    }
    if (action === "generate") return generate();
    const id = event.target.closest(".row")?.dataset.id;
    if (id) choose(id);
  });
  menu.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && event.target.dataset?.id) choose(event.target.dataset.id);
    if (event.key === "Escape") {
      menu.style.display = "none";
      field?.focus();
    }
  });

  document.addEventListener(
    "focusin",
    (event) => {
      const el = event.composedPath?.()[0] || event.target;
      const kind = roleOf(el);
      if (!kind) {
        if (el !== host) hideAll();
        return;
      }
      field = el;
      role = kind;
      mount();
      place();
      button.style.display = "grid";
      menu.style.display = "none";
    },
    true,
  );
  document.addEventListener(
    "mousedown",
    (event) => {
      if (event.composedPath().includes(host)) return;
      if (event.target !== field) menu.style.display = "none";
    },
    true,
  );
  addEventListener("scroll", place, true);
  addEventListener("resize", place);

  // ---------------------------------------------------------------------------------------
  // Saving logins typed by hand

  let lastCaptured = "";

  function capture(form) {
    const password = passwordFields(form || document).find((el) => el.value);
    if (!password) return;
    const username = usernameFor(password);
    const key = `${username?.value}\u0000${password.value}`;
    if (key === lastCaptured) return;
    lastCaptured = key;
    send({ op: "captured", username: username?.value || "", password: password.value });
  }

  document.addEventListener("submit", (event) => capture(event.target), true);
  document.addEventListener(
    "click",
    (event) => {
      const clicked = event.target.closest?.("button, input[type=submit], [role=button]");
      if (!clicked) return;
      const form = clicked.form || clicked.closest("form");
      if (passwordFields(form || document).some((el) => el.value)) setTimeout(() => capture(form), 0);
    },
    true,
  );
  document.addEventListener(
    "keydown",
    (event) => {
      if (event.key === "Enter" && event.target instanceof HTMLInputElement && event.target.type === "password") {
        capture(event.target.form);
      }
    },
    true,
  );

  function showSave({ state, username, host: siteHost }) {
    if (window !== window.top) return;
    mount();
    const update = state === "changed";
    bar.innerHTML = `<div class="top"><div class="logo"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#061a16" stroke-width="2.4" stroke-linecap="round"><circle cx="7.5" cy="15.5" r="4.5"/><path d="m10.7 12.3 9.3-9.3"/><path d="m17 6 3 3"/><path d="m15 8 2 2"/></svg></div>
      <div class="text"><div class="title">${update ? "Parola güncellensin mi?" : "Keycove'a kaydedilsin mi?"}</div>
      <div class="sub">${escape(username || "kullanıcı adı yok")} · ${escape(siteHost)}</div></div></div>
      <div class="buttons"><button class="action ghost" data-act="later">Şimdi değil</button><button class="action" data-act="save">${update ? "Güncelle" : "Kaydet"}</button></div>`;
    bar.style.display = "block";
  }

  bar.addEventListener("click", async (event) => {
    if (!event.isTrusted) return;
    const action = event.target.closest("[data-act]")?.dataset.act;
    if (action === "save") {
      const reply = await send({ op: "save" });
      bar.innerHTML = `<div class="empty">${reply.ok ? (reply.updated ? "Parola güncellendi ✓" : "Keycove'a kaydedildi ✓") : escape(reply.message || "Kaydedilemedi")}</div>`;
      setTimeout(() => (bar.style.display = "none"), 1800);
    } else if (action === "later") {
      send({ op: "dismissSave" });
      bar.style.display = "none";
    }
  });

  // ---------------------------------------------------------------------------------------
  // From the extension

  chrome.runtime.onMessage.addListener((message, sender, respond) => {
    if (sender.id !== chrome.runtime.id) return false;
    if (message.op === "doFill") {
      // Only frames of the site the login belongs to receive it.
      if (site(location.href) && site(location.href) === site(message.url)) {
        const hasFields = passwordFields().length || usernameFor(null) || [...document.querySelectorAll("input")].some(isOtpField);
        if (hasFields) fillLogin(message, document.activeElement instanceof HTMLInputElement ? document.activeElement : null);
      }
    } else if (message.op === "showSave") {
      showSave(message);
    } else if (message.op === "openMenu") {
      const target = document.activeElement;
      if (roleOf(target)) {
        field = target;
        role = roleOf(target);
        openMenu();
      }
    }
    respond({ ok: true });
    return false;
  });
})();
