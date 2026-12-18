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
    .menu::-webkit-scrollbar { width: 12px; }
    .menu::-webkit-scrollbar-track { background: transparent; margin: 8px 0; }
    .menu::-webkit-scrollbar-button { display: none; width: 0; height: 0; }
    .menu::-webkit-scrollbar-corner { background: transparent; }
    .menu::-webkit-scrollbar-thumb { min-height: 36px; border-radius: 999px; border: 4px solid transparent;
      background: rgba(255,255,255,.14) padding-box; }
    .menu::-webkit-scrollbar-thumb:hover { background-color: rgba(255,255,255,.26); }
    .menu::-webkit-scrollbar-thumb:active { background-color: rgba(169,159,255,.55); }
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
  <button class="button" part="button" title="Keycove"><svg viewBox="0 0 64 64"><path d="M21 10H42V20H34L24 30V40H10V21Z M43 54H22V44H30L40 34V24H54V43Z" fill="#fff"/></svg></button>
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
    menu.innerHTML = `<div class="empty">${escape(chrome.i18n.getMessage("asking"))}</div>`;
    const status = await send({ op: "state" });
    if (status.error === "orphaned") return;
    if (status.error === "no_host") {
      menu.innerHTML = `<div class="empty">${escape(chrome.i18n.getMessage("installApp"))}</div>`;
      return;
    }
    if (status.error === "timeout") {
      menu.innerHTML = `<div class="empty">${escape(chrome.i18n.getMessage("appBusy"))}</div>`;
      return;
    }
    if (status.error === "not_running") {
      menu.innerHTML = `<div class="empty">${escape(chrome.i18n.getMessage("startApp"))}</div>`;
      return;
    }
    if (status.error) {
      menu.innerHTML = `<div class="empty">${escape(chrome.i18n.getMessage("connectionError", status.message || status.error))}</div>`;
      return;
    }
    if (!status.paired) {
      menu.innerHTML = `<div class="empty">${chrome.i18n.getMessage("connectHint", "<b>" + escape(chrome.i18n.getMessage("connect")) + "</b>")}</div>`;
      return;
    }
    if (status.state !== "unlocked") {
      menu.innerHTML = `<div class="head"><b>${escape(chrome.i18n.getMessage("appLocked"))}</b></div><button class="action" data-act="unlock">${escape(chrome.i18n.getMessage("unlock"))}</button>`;
      return;
    }
    const list = await send({ op: "list" });
    if (list.error) {
      menu.innerHTML = `<div class="empty">${escape(list.message || chrome.i18n.getMessage("genericError"))}</div>`;
      return;
    }
    const items = role === "otp" ? list.items.filter((item) => item.has_totp) : list.items;
    let html = `<div class="head"><b>Keycove</b> · ${escape(location.hostname.replace(/^www\./, ""))}</div>`;
    if (items.length) {
      html += items.map((item) => row(item, role === "otp" ? `<span class="chip">${escape(chrome.i18n.getMessage("code"))}</span>` : item.has_totp ? `<span class="chip clock" title="${escape(chrome.i18n.getMessage("hasCode"))}"><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg></span>` : "")).join("");
    } else {
      html += `<div class="empty">${role === "otp" ? chrome.i18n.getMessage("noAuthenticator") : chrome.i18n.getMessage("noLogins")}</div>`;
    }
    if (role === "new-password" || (role === "login" && field.type === "password" && !items.length)) {
      html += `<button class="action ghost" data-act="generate">${escape(chrome.i18n.getMessage("generateStrong"))}</button>`;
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
    menu.innerHTML = `<div class="head"><b>${escape(chrome.i18n.getMessage("newPassword"))}</b></div><div class="gen">${escape(reply.password)}</div>
      <button class="action" data-act="use">${escape(chrome.i18n.getMessage("usePassword"))}</button>`;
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
      menu.innerHTML = `<div class="empty">${escape(chrome.i18n.getMessage("unlockAndRetry"))}</div>`;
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

  // What Keycove has for this page, asked once in a while rather than at every focus.
  let known = { at: 0, reply: null };

  function whatIsKnown() {
    if (!known.reply || Date.now() - known.at > 5000) {
      known = { at: Date.now(), reply: send({ op: "list" }) };
    }
    return known.reply;
  }

  /** Room for the button: it sits inside the field, so a small box (one digit of a code) gets none. */
  function roomy(el) {
    const rect = el.getBoundingClientRect();
    return rect.width >= 110 && rect.height >= 26 && !(el.maxLength > 0 && el.maxLength <= 2);
  }

  /** Whether the button has anything to offer here: a login or a code for this page, or a locked app to open. */
  function worthShowing(reply, kind) {
    if (reply.error) return reply.error === "locked";
    return kind === "otp" ? reply.items.some((item) => item.has_totp) : reply.items.length > 0;
  }

  let focusToken = 0;

  document.addEventListener(
    "focusin",
    async (event) => {
      if (retired) return;
      if (!connected()) return retire();
      const el = event.composedPath?.()[0] || event.target;
      const kind = roleOf(el);
      const token = ++focusToken;
      if (!kind || !roomy(el)) {
        if (el !== host) hideAll();
        return;
      }
      // A field for a new password always offers the generator; elsewhere the button stays away
      // unless Keycove has something for this page (a sign-up form with several password fields
      // counts as new).
      const makesPassword = kind === "new-password" || (kind === "login" && el.type === "password" && passwordFields(el.form || document).length > 1);
      if (!makesPassword) {
        hideAll();
        const reply = await whatIsKnown();
        if (token !== focusToken || retired) return;
        if (!worthShowing(reply, kind)) return;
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
  // When the person copies the key a two-factor setup page shows for typing by hand, or opens
  // its `otpauth://` link, Keycove offers, in its own window, to keep it with the site's login
  // and shows the code the site asks for next. Only the person's own action counts, and the
  // page is not watched or read until it happens.

  const SETUP_HINT =
    /authenticator|two.?factor|\b2fa\b|\bmfa\b|\btotp\b|iki.?(adım|faktör|aşama)|doğrulayıcı|doğrulama uygulama|setup key|secret key|gizli anahtar|kurulum anahtar|can.?t scan|unable to scan|tarayamıyor|manually|elle gir/i;
  // Codes that look alike but are not a setup key.
  const OTHER_CODE = /recovery|backup|yedek|kurtarma|api.?key|access.?key|licen[cs]e|lisans|\btoken\b|serial|seri no/i;
  const COPY_CONTROL = /\bcopy\b|kopyala|clipboard|pano/i;
  // Backup codes: words that name them, and one code ("a1b2c3d4", "1234 5678", "abcde-12345").
  const CODES_HINT = /recovery|backup|yedek|kurtarma/i;
  const ONE_CODE = /^[a-z0-9]{3,12}(?:[ -][a-z0-9]{3,12}){0,3}$/i;
  const OTPAUTH = /otpauth:\/\/totp\/[^\s"'<>]+/i;
  // Keys to type are base32, often in groups: "JBSW Y3DP EHPK 3PXP" or "jbsw-y3dp-…".
  const KEY_TEXT = /^[a-z2-7]{2,8}(?:[\s -]+[a-z2-7]{2,8}){2,15}=*$|^[a-z2-7]{16,64}=*$/i;
  const BASE32 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

  const handed = new Set(); // links and keys already given to Keycove
  let lastClick = { el: null, at: 0 };

  /** The key in `text`, if all of it is one, normalised; otherwise "". */
  function keyIn(text) {
    const value = (text || "").trim();
    if (value.length < 16 || value.length > 120 || !KEY_TEXT.test(value)) return "";
    const key = value.replace(/[\s -]+/g, "").replace(/=+$/, "").toUpperCase();
    // Random keys mix letters and digits; a run of letters alone is more likely a word.
    if (key.length < 16 || key.length > 64 || !/[2-7]/.test(key) || !/[A-Z]/.test(key)) return "";
    // A key is whole bytes: the bits past the last byte are zero. Most other codes fail this.
    const spare = (key.length * 5) % 8;
    if (spare > 4 || BASE32.indexOf(key[key.length - 1]) & ((1 << spare) - 1)) return "";
    return key;
  }

  /**
   * Whether the part of the page around `el` is about two-factor setup, and not about recovery
   * codes or other keys. Text is read only from `el` upwards, until it gets long.
   */
  function aboutSetup(el) {
    let about = SETUP_HINT.test(document.title);
    for (let node = el; node && node !== document.documentElement; node = node.parentElement) {
      const text = node.textContent || "";
      if (text.length > 3000) break;
      // The words right around the key say what it is.
      if (text.length <= 300 && OTHER_CODE.test(text)) return false;
      if (SETUP_HINT.test(text) || SETUP_HINT.test(node.getAttribute("aria-label") || "")) about = true;
    }
    return about;
  }

  /** `places`: where on the page the key was, for the words around it. */
  /** A list of backup codes in `text`, one a line (numbering and bullets dropped), or "". */
  function codesIn(text) {
    let items = (text || "")
      .split(/\r?\n/)
      .map((line) => line.replace(/^\s*(?:\d{1,2}[.)]|[-•*·])\s+/, "").trim())
      .filter(Boolean);
    if (items.length === 1) items = items[0].split(/[,;\t]+|\s{2,}/).map((item) => item.trim()).filter(Boolean);
    if (items.length < 4 || items.length > 40) return "";
    if (!items.every((item) => item.length <= 32 && ONE_CODE.test(item)) || !items.some((item) => /\d/.test(item))) return "";
    return items.join("\n");
  }

  /** Whether the part of the page around `el` names backup codes. */
  function aboutCodes(el) {
    for (let node = el; node && node !== document.documentElement; node = node.parentElement) {
      const text = node.textContent || "";
      if (text.length > 3000) break;
      if (CODES_HINT.test(text) || CODES_HINT.test(node.getAttribute("aria-label") || "")) return true;
    }
    return CODES_HINT.test(document.title);
  }

  /** The backup codes listed near `el` (a copy button's surroundings), or "". */
  function codesNear(el) {
    for (let node = el.parentElement, depth = 0; node && depth < 4; node = node.parentElement, depth++) {
      if ((node.textContent || "").length > 3000) break;
      const items = [];
      const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
      for (let text = walker.nextNode(); text; text = walker.nextNode()) {
        for (const line of text.nodeValue.split(/\r?\n/)) {
          const item = line.replace(/^\s*(?:\d{1,2}[.)]|[-•*·])\s+/, "").trim();
          if (item && ONE_CODE.test(item) && /\d/.test(item)) items.push(item);
        }
      }
      if (items.length >= 4) return codesIn(items.join("\n"));
    }
    return "";
  }

  function offerCodes(codes, ...places) {
    if (retired || window !== window.top || handed.has(codes)) return;
    if (!places.some((place) => place?.isConnected && aboutCodes(place))) return;
    handed.add(codes);
    send({ op: "backupCodes", codes });
  }

  function offerSetup(found, ...places) {
    const value = found.uri || found.secret;
    if (retired || window !== window.top || handed.has(value)) return;
    // A setup link says what it is; a key needs words about two-factor setup around it.
    if (found.secret && !places.some((place) => place?.isConnected && aboutSetup(place))) return;
    handed.add(value);
    send({ op: "totpSetup", ...found });
  }

  /** The one key shown near `el` (a copy button's surroundings), or "". */
  function keyNear(el) {
    for (let node = el.parentElement, depth = 0; node && depth < 4; node = node.parentElement, depth++) {
      if ((node.textContent || "").length > 600) break;
      const keys = new Set();
      for (const field of node.querySelectorAll("input, textarea")) {
        const key = keyIn(field.value);
        if (key) keys.add(key);
      }
      const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
      for (let text = walker.nextNode(); text; text = walker.nextNode()) {
        const key = keyIn(text.nodeValue);
        if (key) keys.add(key);
      }
      // A key split into one element per group.
      for (const child of node.children) {
        const key = keyIn(child.textContent);
        if (key) keys.add(key);
      }
      if (keys.size === 1) return [...keys][0];
      if (keys.size > 1) return "";
    }
    return "";
  }

  if (window === window.top) {
    // Copied with the keyboard or the menu, or by a copy button that selects the text.
    document.addEventListener(
      "copy",
      (event) => {
        if (!event.isTrusted) return;
        const active = document.activeElement;
        let text = "";
        let anchor = null;
        if ((active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement) && active.type !== "password") {
          text = active.value.slice(active.selectionStart ?? 0, active.selectionEnd ?? active.value.length);
          anchor = active;
        } else {
          const selection = document.getSelection();
          text = selection ? selection.toString() : "";
          const node = selection?.rangeCount ? selection.getRangeAt(0).commonAncestorContainer : null;
          anchor = node instanceof Element ? node : node?.parentElement;
        }
        // A copy button that copies through a hidden field of its own: the button's place counts.
        const button = Date.now() - lastClick.at < 1000 ? lastClick.el : null;
        const key = keyIn(text);
        if (key) {
          offerSetup({ secret: key }, anchor, button);
        } else {
          const codes = codesIn(text);
          if (codes) offerCodes(codes, anchor, button);
        }
      },
      true,
    );
    document.addEventListener(
      "click",
      (event) => {
        if (!event.isTrusted || !(event.target instanceof Element)) return;
        const link = event.target.closest('a[href^="otpauth:" i]');
        if (link) {
          const match = OTPAUTH.exec(link.getAttribute("href") || "");
          if (match) offerSetup({ uri: match[0] }, link);
          return;
        }
        const control = event.target.closest("button, [role=button], a, [onclick], [tabindex]");
        if (!control) return;
        lastClick = { el: control, at: Date.now() };
        // Copy buttons often write to the clipboard without a copy event: the key beside one
        // counts as copied when the person presses it.
        const label = [control.textContent, control.getAttribute("aria-label"), control.getAttribute("title"), control.getAttribute("data-tooltip")]
          .concat([...control.querySelectorAll("[aria-label], [title], use")].map((el) => el.getAttribute("aria-label") || el.getAttribute("title") || el.getAttribute("href") || ""))
          .join(" ");
        if (label.length > 200 || !COPY_CONTROL.test(label)) return;
        const key = keyNear(control);
        if (key) {
          offerSetup({ secret: key }, control);
        } else {
          const codes = codesNear(control);
          if (codes) offerCodes(codes, control);
        }
      },
      true,
    );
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
