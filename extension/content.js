// Keycove page script: finds login and code fields, shows the Keycove button and menu inside
// them, fills what the user picks, and passes logins typed by hand to Keycove, which asks in its
// own window whether to save them (nothing about saving is drawn on the page).
//
// The UI lives in a closed shadow root, so the page cannot read or restyle it, and it only
// reacts to real (isTrusted) clicks. Secrets are put into fields and then dropped.

(() => {
  // HTML pages only: XML, feeds and SVG files opened on their own have no forms, and their
  // elements cannot hold Keycove's button (no style, no shadow root).
  if (!(document instanceof HTMLDocument) || !(document.documentElement instanceof HTMLElement)) return;

  // One page script per extension run. After a reload the old one is cut off from the
  // extension (`chrome.runtime.id` is gone) and a new one is injected beside it.
  const run = chrome.runtime.id + ":" + chrome.runtime.getManifest().version;
  if (window.__keycove === run) return;
  window.__keycove = run;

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

  /** Whether this script can still reach the extension (it cannot once the extension reloads). */
  const connected = () => {
    try {
      return Boolean(chrome.runtime?.id);
    } catch {
      return false;
    }
  };

  async function send(message) {
    if (!connected()) {
      retire();
      return { error: "orphaned" };
    }
    try {
      return await chrome.runtime.sendMessage(message);
    } catch (error) {
      if (!connected()) {
        retire();
        return { error: "orphaned" };
      }
      return { error: "failed", message: String(error) };
    }
  }

  /** Stands down for good: the extension was reloaded and a fresh script takes over. */
  function retire() {
    retired = true;
    host?.remove();
  }
  let retired = false;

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

  function setValue(el, value, focus = true) {
    if (!el || value == null) return;
    if (focus) el.focus({ preventScroll: true });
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
    .button { position: fixed; width: 22px; height: 22px; border-radius: 6px; border: 0; padding: 0; cursor: pointer;
      pointer-events: auto; display: none; place-items: center; background: #6d5efc; box-shadow: 0 1px 4px rgba(0,0,0,.35); }
    .button:hover { background: #7d70fd; }
    .button svg { width: 14px; height: 14px; }
    .menu { position: fixed; width: 300px; max-height: 340px; overflow: auto; display: none; pointer-events: auto;
      background: #19191d; color: #ededf0; border: 1px solid #34343e; border-radius: 10px;
      box-shadow: 0 12px 32px rgba(0,0,0,.5); padding: 4px; font-size: 13px; }
    .head { display: flex; align-items: center; gap: 8px; padding: 8px 10px 6px; color: #6b6b76; font-size: 11px; }
    .head b { color: #ededf0; font-weight: 600; }
    .row { display: flex; align-items: center; gap: 10px; padding: 7px 8px; border-radius: 7px; cursor: pointer; }
    .row:hover, .row:focus { background: #212128; outline: none; }
    .mono { width: 28px; height: 28px; border-radius: 7px; display: grid; place-items: center; font-weight: 600; font-size: 12px; flex: none; }
    .text { min-width: 0; flex: 1; }
    .title { font-weight: 600; font-size: 13.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
    .sub { color: #a1a1aa; font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
    .chip { font-size: 10px; padding: 2px 6px; border-radius: 5px; background: #141417; color: #a99fff; border: 1px solid #24242b; }
    .chip.clock { padding: 0; width: 22px; height: 22px; display: grid; place-items: center; flex: none; }
    .chip.clock svg { width: 12px; height: 12px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
    .empty { padding: 14px 10px; color: #a1a1aa; font-size: 12px; line-height: 1.45; }
    .action { margin: 4px; padding: 8px 12px; border-radius: 8px; border: 0; cursor: pointer; font-weight: 600; font-size: 12.5px;
      background: #6d5efc; color: #fff; width: calc(100% - 8px); }
    .action:hover { background: #7d70fd; }
    .ghost { background: #212128; color: #ededf0; border: 1px solid #34343e; }
    .ghost:hover { background: #27272f; }
    .gen { font-family: "Cascadia Code", Consolas, monospace; padding: 6px 10px 2px; word-break: break-all; color: #ededf0; }
  </style>
  <button class="button" part="button" title="Keycove"><svg viewBox="0 0 64 64" fill="none"><path d="M13 54V31a19 19 0 0 1 38 0v23" stroke="#fff" stroke-width="7.2" stroke-linecap="round"/><circle cx="32" cy="32" r="6.5" fill="#fff"/><path d="M28.6 35 26.5 46h11l-2.1-11z" fill="#fff"/></svg></button>
  <div class="menu" role="listbox"></div>`;
  const button = shadow.querySelector(".button");
  const menu = shadow.querySelector(".menu");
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

  // Pages move fields after they appear (a message inserted above, a step sliding in): while
  // the button shows, follow the field every frame, and hide when it is gone.
  let tracking = 0;
  let lastRect = "";

  function track() {
    cancelAnimationFrame(tracking);
    lastRect = "";
    const step = () => {
      if (!field || retired) return;
      const rect = field.getBoundingClientRect();
      if (!field.isConnected || (rect.width === 0 && rect.height === 0)) return hideAll();
      const key = `${rect.left},${rect.top},${rect.width},${rect.height}`;
      if (key !== lastRect) {
        lastRect = key;
        place();
      }
      tracking = requestAnimationFrame(step);
    };
    tracking = requestAnimationFrame(step);
  }

  function hideAll() {
    cancelAnimationFrame(tracking);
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
      <div class="mono" style="background: hsl(${hue(item.title)} 42% 20%); color: hsl(${hue(item.title)} 90% 80%)">${initial}</div>
      <div class="text"><div class="title">${escape(item.title)}</div><div class="sub">${escape(item.username)}</div></div>${extra}</div>`;
  }

  async function openMenu() {
    if (!field) return;
    mount();
    place();
    menu.style.display = "block";
    menu.innerHTML = `<div class="empty">Keycove'a soruluyor…</div>`;
    const status = await send({ op: "state" });
    if (status.error === "orphaned") return;
    if (status.error === "no_host") {
      menu.innerHTML = `<div class="empty">Keycove uygulaması bu bilgisayarda bulunamadı. Uygulamayı kurup bir kez aç.</div>`;
      return;
    }
    if (status.error === "timeout") {
      menu.innerHTML = `<div class="empty">Keycove yanıt vermedi; başka bir işle meşgul olabilir. Birazdan yeniden dene.</div>`;
      return;
    }
    if (status.error === "not_running") {
      menu.innerHTML = `<div class="empty">Keycove çalışmıyor. Araç çubuğundaki Keycove simgesinden başlatabilirsin.</div>`;
      return;
    }
    if (status.error) {
      menu.innerHTML = `<div class="empty">Keycove'a ulaşılamadı: ${escape(status.message || status.error)}</div>`;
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
      html += items.map((item) => row(item, role === "otp" ? `<span class="chip">kod</span>` : item.has_totp ? `<span class="chip clock" title="Doğrulama kodu var"><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg></span>` : "")).join("");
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
      if (retired) return;
      if (!connected()) return retire();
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
      track();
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
  // Filling by itself
  //
  // When a page shows login fields, Keycove is asked for the one login that belongs here (it
  // answers only if there is exactly one and that login allows it). Only empty, visible fields
  // are filled, without moving the focus; a field the person typed in is left alone. A username
  // step alone gets the username, a password step alone the password. Sign-up and password
  // change forms (several password fields, or a new-password one) are never filled.

  const autoFilled = new WeakSet();
  let autoPage = "";
  let autoStopped = false;
  let autoAsks = 0;
  let autoBusy = false;
  let autoTimer = 0;

  /** The username field of a page that asks for the username first, with no password field. */
  function loneUsername() {
    const inputs = [...document.querySelectorAll("input")].filter((el) => textual(el) && visible(el) && !isOtpField(el));
    const named = inputs.filter(
      (el) => /\busername\b|\bemail\b/.test(el.autocomplete) || ((el.type === "email" || USER_HINT.test(describe(el))) && !/search|query|\bq\b/i.test(describe(el))),
    );
    if (named.length !== 1) return null;
    const field = named[0];
    // Alone in its form: a newsletter box next to other fields is not a sign-in step.
    const scope = field.form || document;
    const others = [...scope.querySelectorAll("input")].filter((el) => el !== field && textual(el) && visible(el));
    return others.length === 0 ? field : null;
  }

  /**
   * Stricter than `visible` for filling unasked: also not pushed off the page, and not inside
   * something transparent or hidden. Pages that harvest logins hide their forms that way.
   */
  function plainlyVisible(el) {
    if (!el || !visible(el)) return false;
    if (el.checkVisibility && !el.checkVisibility({ opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true })) {
      return false;
    }
    const rect = el.getBoundingClientRect();
    const right = rect.right + scrollX;
    const bottom = rect.bottom + scrollY;
    const width = Math.max(document.documentElement.scrollWidth, innerWidth);
    return right > 0 && bottom > 0 && rect.left + scrollX < width;
  }

  function autoTargets() {
    const passwords = passwordFields();
    if (passwords.length > 1 || passwords.some((el) => el.autocomplete === "new-password")) return {};
    const password = passwords[0] || null;
    const username = password ? usernameFor(password) : loneUsername();
    if ((password && !plainlyVisible(password)) || (username && !plainlyVisible(username))) return {};
    const open = (el) => (el && !el.value && !autoFilled.has(el) ? el : null);
    // `typed`: a username already in the field, by the person or the page.
    return { username: open(username), password: open(password), typed: username?.value || "" };
  }

  async function autoFill() {
    if (retired || autoStopped || autoBusy || document.visibilityState !== "visible") return;
    if (location.href !== autoPage) {
      // A new page in a single-page site: ask again.
      autoPage = location.href;
      autoStopped = false;
      autoAsks = 0;
    }
    const targets = autoTargets();
    if (!targets.username && !targets.password) return;
    if (++autoAsks > 6) return;
    autoBusy = true;
    const reply = await send({ op: "autofill" });
    autoBusy = false;
    if (reply.error) {
      // No single login allows it, or Keycove is locked: stay quiet on this page.
      autoStopped = true;
      return;
    }
    // Fields may have changed while Keycove answered: look again, still only empty ones.
    const now = autoTargets();
    // Another account's name is in the field: its password is not this one.
    if (now.typed && !now.username && reply.username && now.typed.trim().toLowerCase() !== reply.username.trim().toLowerCase()) {
      autoStopped = true;
      return;
    }
    if (now.username && reply.username) {
      setValue(now.username, reply.username, false);
      autoFilled.add(now.username);
    }
    if (now.password && reply.password) {
      setValue(now.password, reply.password, false);
      autoFilled.add(now.password);
    }
  }

  function scheduleAutoFill(delay = 250) {
    clearTimeout(autoTimer);
    autoTimer = setTimeout(autoFill, delay);
  }

  scheduleAutoFill(150);
  new MutationObserver(() => scheduleAutoFill()).observe(document.documentElement, { childList: true, subtree: true });
  document.addEventListener("visibilitychange", () => scheduleAutoFill(100));
  // Locked when the page opened: try again once the person comes back to it.
  addEventListener("focus", () => {
    if (autoStopped && autoAsks < 6) {
      autoStopped = false;
      scheduleAutoFill(100);
    }
  });

  // ---------------------------------------------------------------------------------------
  // Saving logins typed by hand

  let lastCaptured = "";

  /** The password being set: on sign-up and change forms (current, new, again) the new one. */
  function chosenPassword(root) {
    const filled = passwordFields(root).filter((el) => el.value);
    return filled.find((el) => el.autocomplete === "new-password") || filled[filled.length - 1];
  }

  // The address of the page the password was typed on. Sites move to the next page (or
  // rewrite the address) as the form is sent, so the address at that moment is the login
  // page's only if it was noted before.
  let typedOn = "";
  document.addEventListener(
    "input",
    (event) => {
      if (event.isTrusted && event.target instanceof HTMLInputElement && event.target.type === "password") typedOn = location.href;
    },
    true,
  );

  function capture(form, at = location.href) {
    if (retired) return;
    const password = chosenPassword(form || document);
    if (!password) return;
    const username = usernameFor(password);
    const key = `${username?.value}\u0000${password.value}`;
    if (key === lastCaptured) return;
    lastCaptured = key;
    send({ op: "captured", username: username?.value || "", password: password.value, url: typedOn || at });
  }

  // Only the person's own actions count: a page cannot make Keycove ask by faking a submit.
  document.addEventListener("submit", (event) => event.isTrusted && capture(event.target), true);
  document.addEventListener(
    "click",
    (event) => {
      if (!event.isTrusted) return;
      const clicked = event.target.closest?.("button, input[type=submit], [role=button]");
      if (!clicked) return;
      const form = clicked.form || clicked.closest("form");
      if (passwordFields(form || document).some((el) => el.value)) {
        const at = location.href;
        setTimeout(() => capture(form, at), 0);
      }
    },
    true,
  );
  document.addEventListener(
    "keydown",
    (event) => {
      if (event.isTrusted && event.key === "Enter" && event.target instanceof HTMLInputElement && event.target.type === "password") {
        capture(event.target.form);
      }
    },
    true,
  );

  // ---------------------------------------------------------------------------------------
  // Two-factor setup
  //
  // A page that sets up an authenticator shows, next to its QR code, the key to type by hand
  // (and sometimes an `otpauth://` link). Keycove offers, in its own window, to keep the key
  // with the site's login, and shows the code the site asks for next. Pictures are never read.
  //
  // Nothing is polled and the page is never read as a whole: what a page adds is looked at once,
  // in idle time. A key that is added hidden (in a closed dialog, behind a "can't scan?" link)
  // is handed to an IntersectionObserver and offered when it comes on screen. Single-page
  // sites that show the setup without changing the address work the same way.

  const SETUP_HINT =
    /authenticator|two.?factor|2fa|\bmfa\b|totp|iki.?(adım|faktör|aşama)|doğrulayıcı|doğrulama uygulama|setup key|secret key|gizli anahtar|kurulum anahtar|can.?t scan|unable to scan|tarayamıyor|enter (this|the) (code|key) manually|elle gir/i;
  const OTPAUTH = /otpauth:\/\/totp\/[^\s"'<>]+/i;
  // Keys to type are base32, often in groups: "JBSW Y3DP EHPK 3PXP" or "jbsw-y3dp-…".
  const KEY_TEXT = /^[a-z2-7]{2,8}(?:[ -][a-z2-7]{2,8}){2,15}=*$|^[a-z2-7]{16,64}=*$/i;
  const KEY_GROUP = /^[a-z2-7]{2,8}$/i;
  const SETUP_LINKS = 'a[href^="otpauth:" i]';
  const KEY_FIELDS = "input[readonly], input[disabled], textarea[readonly]";
  const SKIPPED = /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|TEXTAREA)$/;

  const handed = new Set(); // links and keys already given to Keycove
  const waiting = new Map(); // keys not on screen yet, by element
  let asking = Promise.resolve();

  /** Whether the page, or the part of it around `el`, is about setting up two-factor sign-in. */
  function aboutSetup(el, reach = 4000) {
    if (SETUP_HINT.test(document.title)) return true;
    for (let node = el; node && node !== document.documentElement; node = node.parentElement) {
      for (const name of ["aria-label", "title"]) {
        const label = node.getAttribute(name);
        if (label && SETUP_HINT.test(label)) return true;
      }
      // textContent needs no layout; climbing stops once the text gets long.
      const text = node.textContent || "";
      if (SETUP_HINT.test(text.length > reach ? text.slice(0, reach) : text)) return true;
      if (text.length > reach) return false;
    }
    return false;
  }

  /** On screen and not hidden: drawn where the person can see it. */
  function shown(el) {
    if (!el?.isConnected) return false;
    if (el.checkVisibility && !el.checkVisibility({ opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true })) return false;
    const rect = el.getBoundingClientRect();
    return rect.width > 0 && rect.height > 0 && rect.bottom > 0 && rect.right > 0 && rect.top < innerHeight && rect.left < innerWidth;
  }

  function keyIn(text) {
    if (text.length < 16 || text.length > 100 || !KEY_TEXT.test(text)) return "";
    const key = text.replace(/[\s-]/g, "").replace(/=+$/, "").toUpperCase();
    // Random keys mix letters and digits; a run of letters alone is more likely a word.
    return key.length >= 16 && key.length <= 64 && /[2-7]/.test(key) && /[A-Z]/.test(key) ? key : "";
  }

  const watcher = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (entry.isIntersecting && waiting.has(entry.target)) offerFound(entry.target, waiting.get(entry.target));
    }
  });

  function offerFound(el, found) {
    const value = found.uri || found.secret;
    if (handed.has(value)) return;
    // A setup link says what it is; a key must be seen, among words about two-factor setup.
    if (found.secret) {
      if (!shown(el)) {
        if (!waiting.has(el)) {
          waiting.set(el, found);
          watcher.observe(el);
        }
        return;
      }
      if (!aboutSetup(el)) return;
    }
    handed.add(value);
    if (waiting.delete(el)) watcher.unobserve(el);
    // One question to Keycove at a time.
    asking = asking.then(() => (retired ? null : send({ op: "totpSetup", ...found }))).catch(() => {});
  }

  function checkText(value, el) {
    if (!value || !el) return;
    if (value.includes("otpauth:")) {
      const match = OTPAUTH.exec(value);
      if (match) offerFound(el, { uri: match[0] });
      return;
    }
    // Keys are short: longer text is passed over without a closer look.
    if (value.length > 120) return;
    const text = value.trim();
    const key = keyIn(text);
    if (key) {
      offerFound(el, { secret: key });
    } else if (KEY_GROUP.test(text) && !el.childElementCount && el.parentElement && el.parentElement.childElementCount <= 16) {
      // A key split into one element per group: the groups' parent holds it whole.
      const parent = el.parentElement;
      const whole = keyIn((parent.textContent || "").trim());
      if (whole) offerFound(parent, { secret: whole });
    }
  }

  function lookAt(root) {
    if (retired || !root.isConnected) return;
    if (root.nodeType === Node.TEXT_NODE) {
      const parent = root.parentElement;
      if (parent && !SKIPPED.test(parent.tagName)) checkText(root.nodeValue, parent);
      return;
    }
    if (!(root instanceof Element) || SKIPPED.test(root.tagName)) return;
    const pick = (selector) => (root.matches(selector) ? [root] : []).concat([...root.querySelectorAll(selector)]);
    for (const link of pick(SETUP_LINKS)) checkText(link.getAttribute("href"), link);
    for (const field of pick(KEY_FIELDS)) checkText(field.value, field);
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const parent = node.parentElement;
      if (parent && !SKIPPED.test(parent.tagName)) checkText(node.nodeValue, parent);
    }
  }

  /** Keys that were on screen but hidden (faded, behind visibility) may show without other changes. */
  function recheck() {
    for (const [el, found] of waiting) {
      if (!el.isConnected) {
        waiting.delete(el);
        watcher.unobserve(el);
      } else {
        offerFound(el, found);
      }
    }
  }

  if (window === window.top) {
    const queue = [];
    let idle = 0;
    const later = window.requestIdleCallback
      ? (work) => requestIdleCallback(work, { timeout: 1500 })
      : (work) => setTimeout(() => work({ timeRemaining: () => 8 }), 80);
    const work = (deadline) => {
      idle = 0;
      while (queue.length && deadline.timeRemaining() > 1) lookAt(queue.shift());
      if (queue.length) idle = later(work);
    };
    const add = (node) => {
      queue.push(node);
      if (!idle) idle = later(work);
    };
    add(document.body || document.documentElement);
    new MutationObserver((records) => {
      if (retired) return;
      for (const record of records) {
        if (record.type === "childList") record.addedNodes.forEach(add);
        else add(record.target);
      }
    }).observe(document.documentElement, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
      attributeFilter: ["href", "value"],
    });
    for (const type of ["transitionend", "animationend"]) document.addEventListener(type, () => waiting.size && recheck(), true);
    document.addEventListener("click", (event) => event.isTrusted && waiting.size && setTimeout(recheck, 300), true);
  }

  // ---------------------------------------------------------------------------------------
  // From the extension

  chrome.runtime.onMessage.addListener((message, sender, respond) => {
    if (retired || sender.id !== chrome.runtime.id) return false;
    if (message.op === "doFill") {
      // Only frames of the site the login belongs to receive it.
      if (site(location.href) && site(location.href) === site(message.url)) {
        const hasFields = passwordFields().length || usernameFor(null) || [...document.querySelectorAll("input")].some(isOtpField);
        if (hasFields) fillLogin(message, document.activeElement instanceof HTMLInputElement ? document.activeElement : null);
      }
    } else if (message.op === "openMenu") {
      const target = document.activeElement;
      if (roleOf(target)) {
        field = target;
        role = roleOf(target);
        track();
        openMenu();
      }
    }
    respond({ ok: true });
    return false;
  });
})();
