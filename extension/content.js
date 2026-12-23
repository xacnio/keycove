// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

// Page script: the Keycove button and menu in login and code fields, filling, and offering typed
// logins to save. The UI lives in a closed shadow root and reacts only to trusted input.

(() => {
  if (!(document instanceof HTMLDocument) || !(document.documentElement instanceof HTMLElement)) return;
  // A sandboxed document has the site's address but not its origin: it is not the site.
  if (self.origin === "null") return;

  const run = chrome.runtime.id + ":" + chrome.runtime.getManifest().version;
  if (window.__keycove === run) return;
  window.__keycove = run;

  // Markup parsed apart from the page (DOMParser runs no scripts) and moved in; every dynamic value in it
  // is escaped first, as with innerHTML before.
  const setHTML = (element, html) => {
    const parsed = new DOMParser().parseFromString(`<body>${html}</body>`, "text/html");
    element.replaceChildren(...parsed.body.childNodes);
  };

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

  function retire() {
    retired = true;
    host?.remove();
  }
  let retired = false;

  // Hand copy of `crates/keycove-core/src/forms.rs` (`classify` and its word lists): keep in sync.
  const CODE_WORDS = [
    "otp", "totp", "2fa", "mfa", "one-time", "one time", "onetime", "one_time", "authcode", "auth_code", "auth-code",
    "authenticator", "verification_code", "verificationcode", "verification code", "security code", "security_code",
    "tek kullanımlık", "doğrulama kodu", "dogrulama kodu", "dogrulama_kodu", "güvenlik kodu", "guvenlik kodu", "onay kodu",
  ];
  const WEAK_CODE_WORDS = ["verification", "verify", "doğrulama", "dogrulama", "code", "kod"];
  const NOT_CODE_WORDS = [
    "promo", "coupon", "kupon", "zip", "postal", "posta", "country", "ülke", "referral", "invite", "davet", "discount",
    "indirim", "captcha", "gift", "hediye", "voucher",
  ];
  const PASSWORD_WORDS = ["password", "passwd", "pass_", "pwd", "şifre", "sifre", "parola", "passwort", "contraseña", "mot de passe"];
  const USERNAME_WORDS = [
    "user", "email", "e-mail", "e_mail", "mail", "login", "log in", "log_in", "signin", "sign in", "sign_in", "identifier",
    "account", "phone", "telefon", "kullanıcı", "kullanici", "e-posta", "eposta", "oturum", "giriş", "giris",
  ];
  const NOT_USERNAME_WORDS = ["search", "arama", "query", "newsletter", "bülten", "subscribe", "abone"];

  const anyWord = (described, words) => words.some((word) => described.includes(word));

  function classify(described) {
    described = described.toLowerCase();
    const notSearch = !anyWord(described, NOT_USERNAME_WORDS);
    if (anyWord(described, CODE_WORDS)) return "code";
    if (anyWord(described, PASSWORD_WORDS) && notSearch) return "password";
    if (anyWord(described, WEAK_CODE_WORDS) && !anyWord(described, NOT_CODE_WORDS)) return "code";
    if (anyWord(described, USERNAME_WORDS) && notSearch) return "username";
    return "other";
  }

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

  const kindOf = (el) => classify(describe(el));

  function isOtpField(el) {
    if (!(el instanceof HTMLInputElement) || !visible(el)) return false;
    if (el.autocomplete === "one-time-code") return true;
    if (!textual(el) && el.type !== "number") return false;
    const short = el.maxLength > 0 && el.maxLength <= 8;
    return kindOf(el) === "code" && (short || el.inputMode === "numeric" || el.type === "number" || el.maxLength < 0);
  }

  function passwordFields(root = document) {
    return [...root.querySelectorAll("input[type=password]")].filter(visible);
  }

  function usernameFor(password) {
    const scope = password?.form || document;
    const inputs = [...scope.querySelectorAll("input")].filter((el) => textual(el) && visible(el) && !isOtpField(el));
    if (!password) {
      return inputs.find((el) => /username|email/.test(el.autocomplete) || el.type === "email") || null;
    }
    const before = inputs.filter((el) => el.compareDocumentPosition(password) & Node.DOCUMENT_POSITION_FOLLOWING);
    return (
      before.reverse().find((el) => /username|email/.test(el.autocomplete) || kindOf(el) === "username" || el.type === "email") ||
      before[0] ||
      null
    );
  }

  function roleOf(el) {
    if (!(el instanceof HTMLInputElement) || !visible(el)) return null;
    if (el.type === "password") return el.autocomplete === "new-password" ? "new-password" : "login";
    if (isOtpField(el)) return "otp";
    if (!textual(el)) return null;
    const passwords = passwordFields(el.form || document);
    if (passwords.length && usernameFor(passwords[0]) === el) return "login";
    if (!passwords.length && /username|email/.test(el.autocomplete)) return "login";
    if (!passwords.length && el.type === "email" && kindOf(el) === "username") return "login";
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

  const host = document.createElement("keycove-ui");
  // Inline !important beats the page's style sheets (`keycove-ui { opacity: 0 !important }`).
  host.style.cssText =
    "all: initial !important; position: fixed !important; inset: 0 auto auto 0 !important; z-index: 2147483647 !important; " +
    "pointer-events: none !important; opacity: 1 !important; visibility: visible !important; display: block !important;";
  const shadow = host.attachShadow({ mode: "closed" });
  shadow.innerHTML = `<style>
    :host { all: initial; }
    * { box-sizing: border-box; font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; }
    .button { position: fixed; width: 22px; height: 22px; border-radius: 6px; border: 0; padding: 0; cursor: pointer;
      pointer-events: auto; display: none; place-items: center; background: #6d5efc; box-shadow: 0 1px 4px rgba(0,0,0,.35); }
    .button:hover { background: #7d70fd; }
    .button svg { width: 14px; height: 14px; }
    /* The drawing only: a see-through button would take no clicks (plainlyShown). */
    .button.busy svg { animation: busy 1s ease-in-out infinite alternate; }
    @keyframes busy { to { opacity: .25; } }
    @media (prefers-reduced-motion: reduce) { .button.busy svg { animation: none; opacity: .5; } }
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
    .mono.icon { background: #26262e; overflow: hidden; }
    .mono.icon.light { background: #e4e4e7; }
    .mono.icon canvas { width: 18px; height: 18px; object-fit: contain; }
    .mono.icon.full canvas { width: 100%; height: 100%; object-fit: cover; }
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
    const spot = () => [button, menu].map(({ style }) => `${style.left},${style.top},${style.bottom}`).join();
    const before = spot();
    button.style.left = `${rect.right - 28}px`;
    button.style.top = `${rect.top + (rect.height - 22) / 2}px`;
    const below = rect.bottom + 6;
    const fitsBelow = below + 340 < innerHeight;
    menu.style.left = `${Math.max(8, Math.min(rect.left, innerWidth - 308))}px`;
    menu.style.top = fitsBelow ? `${below}px` : "auto";
    menu.style.bottom = fitsBelow ? "auto" : `${innerHeight - rect.top + 6}px`;
    // A page that slides them under the pointer gets no click from it.
    if (spot() !== before) restartSeen(button, menu);
  }

  /** What was seen isn't what is there now: a click counts again only after `SEEN_FOR_MS`. */
  function restartSeen(...changed) {
    const now = performance.now();
    // Still visible elements give the observer nothing new to report.
    for (const el of changed) if (visibleSince.has(el)) visibleSince.set(el, now);
    if (changed.includes(menu)) shownAt = now;
  }

  // One opening of the menu, with the waits for Keycove in it. The next one, another field or a click elsewhere
  // ends it.
  let turn = 0;

  function endTurn() {
    turn += 1;
    waiting = false;
    button.classList.remove("busy");
    return turn;
  }

  /** Waiting for Keycove's own window, with no menu up. */
  let waiting = false;

  function fillMenu(html) {
    if (menu.style.display !== "block") {
      place();
      menu.style.display = "block";
    }
    setHTML(menu, html);
    restartSeen(menu);
  }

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
    endTurn();
    cancelAnimationFrame(tracking);
    button.style.display = "none";
    menu.style.display = "none";
    field = null;
  }

  const escape = (text) =>
    String(text ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

  // Same as popup.js `hueOf` and `keycove_core::tint::hue_of` (64-bit FNV-1a over the lowercased
  // UTF-8 title, then `hash ^= hash >> 29`). Keep the copies in sync.
  const HUES = [0.62, 0.07, 0.36, 0.95, 0.13, 0.53, 0.78, 0.0, 0.45, 0.7, 0.27, 0.87];
  function hue(title) {
    let hash = 0xcbf29ce484222325n;
    for (const byte of new TextEncoder().encode(String(title).toLowerCase())) {
      hash ^= BigInt(byte);
      hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
    }
    hash ^= hash >> 29n;
    return HUES[Number(hash % BigInt(HUES.length))] * 360;
  }

  // As popup.js `initialOf` and `keycove_core::listing::initial`: first letter or digit, uppercased
  // without locale rules; "•" if none.
  function initialOf(title) {
    const first = [...String(title ?? "")].find((c) => /[\p{Alphabetic}\p{N}]/u.test(c));
    return first ? [...first.toUpperCase()][0] : "•";
  }

  // White letter on `keycove_core::tint::tile_color`, as in the popup.
  function row(item, extra = "") {
    const initial = escape(initialOf(item.title));
    return `<div class="row" tabindex="0" data-id="${escape(item.id)}">
      <div class="mono" style="background: hsl(${hue(item.title || "")} 70% 52%); color: #fff">${initial}</div>
      <div class="text"><div class="title">${escape(item.title)}</div><div class="sub">${escape(item.username)}</div></div>${extra}</div>`;
  }

  /** Site icons by their base64, decoded. Drawn on a canvas: the page's CSP may refuse an `<img>`. */
  async function decodeIcons(items) {
    const icons = new Map();
    await Promise.all(
      [...new Set(items.map((item) => item.icon))].map(async (icon) => {
        try {
          if (typeof icon !== "string" || !icon) return;
          const bytes = Uint8Array.from(atob(icon), (c) => c.charCodeAt(0));
          icons.set(icon, await createImageBitmap(new Blob([bytes], { type: "image/png" })));
        } catch {
          // The letter stays.
        }
      }),
    );
    return icons;
  }

  /** Puts each login's site icon in place of its letter, as in the popup. */
  function showIcons(items, icons) {
    const tiles = menu.querySelectorAll(".row > .mono");
    items.forEach((item, index) => {
      const picture = icons.get(item.icon);
      const tile = tiles[index];
      if (!picture || !tile) return;
      const canvas = document.createElement("canvas");
      const scale = Math.min(1, 64 / Math.max(picture.width, picture.height));
      canvas.width = Math.max(1, Math.round(picture.width * scale));
      canvas.height = Math.max(1, Math.round(picture.height * scale));
      canvas.getContext("2d").drawImage(picture, 0, 0, canvas.width, canvas.height);
      tile.removeAttribute("style");
      tile.classList.add("icon");
      if (item.icon_style === "light" || item.icon_style === "full") tile.classList.add(item.icon_style);
      tile.replaceChildren(canvas);
    });
  }

  const note = (text) => fillMenu(`<div class="empty">${escape(text)}</div>`);

  const SLOW_MS = 400;

  async function openMenu(asked = false) {
    if (!field) return;
    const mine = endTurn();
    askedAt = asked ? performance.now() : -Infinity;
    mount();
    // Not shown at once: a locked or closed Keycove opens its own window instead of the menu.
    const slow = setTimeout(() => {
      if (turn === mine && field) note(chrome.i18n.getMessage("asking"));
    }, SLOW_MS);
    const status = await send({ op: "state" });
    clearTimeout(slow);
    if (status.error === "orphaned" || turn !== mine || !field) return;
    if (status.error === "no_host") {
      fillMenu(`<div class="empty">${escape(chrome.i18n.getMessage("installApp"))}</div>`);
      return;
    }
    if (status.error === "timeout") {
      fillMenu(`<div class="empty">${escape(chrome.i18n.getMessage("appBusy"))}</div>`);
      return;
    }
    if (status.error === "not_running") return startApp();
    if (status.error) {
      fillMenu(`<div class="empty">${escape(chrome.i18n.getMessage("connectionError", status.message || status.error))}</div>`);
      return;
    }
    if (!status.paired && status.knownBrowser && status.state !== "setup") return connectHere();
    if (!status.paired) {
      fillMenu(`<div class="empty">${chrome.i18n.getMessage("connectHint", "<b>" + escape(chrome.i18n.getMessage("connect")) + "</b>")}</div>`);
      return;
    }
    if (status.state !== "unlocked") {
      return askUnlock();
    }
    const list = await send({ op: role === "otp" ? "codeList" : "list" });
    if (turn !== mine) return;
    if (list.error) {
      fillMenu(`<div class="empty">${escape(list.message || chrome.i18n.getMessage("genericError"))}</div>`);
      return;
    }
    const items = list.items;
    const icons = await decodeIcons(items);
    if (turn !== mine || !field) return;
    let html = `<div class="head"><b>Keycove</b> · ${escape(location.hostname.replace(/^www\./, ""))}</div>`;
    if (items.length) {
      html += items.map((item) => row(item, role === "otp" ? `<span class="chip">${escape(chrome.i18n.getMessage("code"))}</span>` : item.has_totp ? `<span class="chip clock" title="${escape(chrome.i18n.getMessage("hasCode"))}"><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg></span>` : "")).join("");
    } else {
      html += `<div class="empty">${role === "otp" ? chrome.i18n.getMessage("noAuthenticator") : chrome.i18n.getMessage("noLogins")}</div>`;
    }
    if (role === "new-password" || (role === "login" && field.type === "password" && !items.length)) {
      html += `<button class="action ghost" data-act="generate">${escape(chrome.i18n.getMessage("generateStrong"))}</button>`;
    }
    if (items.length && !mayFill()) html += `<div class="empty">${escape(await howToFill())}</div>`;
    fillMenu(html);
    showIcons(items, icons);
  }

  const POLL_MS = 700;
  const START_WAIT_MS = 20_000;
  const UNLOCK_WAIT_MS = 3 * 60_000;

  /** Closes the menu and opens it again once Keycove's state is `ready`. False when it took too long. */
  async function reopenWhen(ready, limit) {
    const mine = turn;
    const until = performance.now() + limit;
    const over = () => retired || turn !== mine || !field;
    while (performance.now() < until) {
      await new Promise((resolve) => setTimeout(resolve, POLL_MS));
      if (over()) return true;
      const status = await send({ op: "state" });
      if (over()) return true;
      if (!ready(status)) continue;
      known.list.reply = known.codeList.reply = null;
      openMenu(performance.now() - askedAt < ASKED_FOR_MS);
      return true;
    }
    endTurn();
    return false;
  }

  /** Starts a closed Keycove, then goes on as if it had been open. */
  async function startApp() {
    menu.style.display = "none";
    waiting = true;
    button.classList.add("busy");
    const mine = turn;
    const launched = await send({ op: "launch" });
    if (turn !== mine) return;
    if (!launched.error && launched.type !== "error" && (await reopenWhen((status) => !status.error, START_WAIT_MS))) return;
    endTurn();
    if (field) note(chrome.i18n.getMessage("startApp"));
  }

  /** Keycove asks for the approval in its own window, and for the master password first if locked. */
  async function connectHere() {
    menu.style.display = "none";
    waiting = true;
    const mine = turn;
    const reply = await send({ op: "pair" });
    if (turn !== mine || !field) return;
    known.list.reply = known.codeList.reply = null;
    if (reply.ok) return openMenu(performance.now() - askedAt < ASKED_FOR_MS);
    endTurn();
    note(reply.message || chrome.i18n.getMessage("connectFailed"));
  }

  /**
   * Keycove asks for the master password in a window of its own, never here: a site can read the keys pressed in
   * its page, and take the focus from a frame in it halfway through a password. The logins show once it is open.
   */
  async function askUnlock() {
    menu.style.display = "none";
    waiting = true;
    const mine = turn;
    const reply = await send({ op: "unlock" });
    if (turn !== mine) return;
    if (reply.error || reply.type === "error") {
      endTurn();
      return note(reply.message || chrome.i18n.getMessage("genericError"));
    }
    await reopenWhen((status) => status.state === "unlocked", UNLOCK_WAIT_MS);
  }

  async function choose(id) {
    const target = field;
    const kind = role;
    menu.style.display = "none";
    if (kind === "otp") {
      const reply = await send({ op: "totp", item: id });
      if (reply.code) setValue(target, reply.code);
      else refused(reply, target);
      return;
    }
    const reply = await send({ op: "fill", item: id });
    if (reply.error) return refused(reply, target);
    fillLogin(reply, target);
  }

  /** Says why nothing was filled, such as a code whose site Keycove first asks about in its own window. */
  function refused(reply, target) {
    if (!reply.message || field !== target) return;
    note(reply.message);
    menu.style.display = "block";
  }

  async function generate() {
    const reply = await send({ op: "generate" });
    if (!reply.password) return;
    const target = field;
    fillMenu(`<div class="head"><b>${escape(chrome.i18n.getMessage("newPassword"))}</b></div><div class="gen">${escape(reply.password)}</div>
      <button class="action" data-act="use">${escape(chrome.i18n.getMessage("usePassword"))}</button>`);
    menu.querySelector("[data-act=use]").addEventListener("click", (event) => {
      if (!event.isTrusted || !plainlyShown(menu)) return;
      const fields = passwordFields(target.form || document);
      for (const el of fields.length ? fields : [target]) setValue(el, reply.password);
      menu.style.display = "none";
    });
  }

  // Clickjacking guard: a page can hide the button and menu or cover them while clicks pass through.
  // A click counts only after IntersectionObserver v2 has seen the element fully visible for a moment.
  const SEEN_FOR_MS = 300;
  const visibleSince = new Map();
  const watcher =
    typeof IntersectionObserverEntry !== "undefined" && "isVisible" in IntersectionObserverEntry.prototype
      ? new IntersectionObserver(
          (entries) => {
            for (const entry of entries) {
              if (entry.isVisible) {
                if (!visibleSince.has(entry.target)) visibleSince.set(entry.target, performance.now());
              } else {
                visibleSince.delete(entry.target);
              }
            }
          },
          { trackVisibility: true, delay: 100, threshold: [0, 1] },
        )
      : null;
  watcher?.observe(button);
  watcher?.observe(menu);

  // Firefox has no such observer, and nothing else tells whether the page covers the menu. There a click
  // fills only after the keyboard shortcut opened the menu, which no page can press.
  const ASKED_FOR_MS = 60_000;
  let askedAt = -Infinity;
  let shownAt = 0;
  const mayFill = () => Boolean(watcher) || performance.now() - askedAt < ASKED_FOR_MS;

  async function howToFill() {
    const { shortcut } = await send({ op: "shortcut" });
    return shortcut ? chrome.i18n.getMessage("fillWithShortcut", shortcut) : chrome.i18n.getMessage("fillFromToolbar");
  }

  function plainlyShown(el) {
    if (!watcher) {
      if (el === menu && performance.now() - shownAt < SEEN_FOR_MS) return false;
      return [host, document.documentElement].every((shown) => {
        const style = getComputedStyle(shown);
        return (
          Number(style.opacity) === 1 &&
          style.visibility === "visible" &&
          [style.filter, style.clipPath, style.maskImage, style.transform].every((value) => !value || value === "none")
        );
      });
    }
    const since = visibleSince.get(el);
    return since !== undefined && performance.now() - since >= SEEN_FOR_MS;
  }

  button.addEventListener("mousedown", (event) => event.preventDefault());
  button.addEventListener("click", (event) => {
    if (!event.isTrusted || !plainlyShown(button)) return;
    if (menu.style.display === "block") {
      endTurn();
      menu.style.display = "none";
    } else openMenu();
  });
  menu.addEventListener("mousedown", (event) => event.preventDefault());
  menu.addEventListener("click", (event) => {
    if (!event.isTrusted || !plainlyShown(menu)) return;
    const action = event.target.closest("[data-act]")?.dataset.act;
    if (action === "generate") return generate();
    const id = event.target.closest(".row")?.dataset.id;
    if (id && mayFill()) choose(id);
  });
  menu.addEventListener("keydown", (event) => {
    if (!event.isTrusted) return;
    if (event.key === "Enter" && event.target.dataset?.id && plainlyShown(menu) && mayFill()) choose(event.target.dataset.id);
    if (event.key === "Escape") {
      menu.style.display = "none";
      field?.focus();
    }
  });

  const known = { list: { at: 0, reply: null }, codeList: { at: 0, reply: null } };

  function whatIsKnown(kind) {
    const op = kind === "otp" ? "codeList" : "list";
    const cached = known[op];
    if (!cached.reply || Date.now() - cached.at > 5000) {
      known[op] = { at: Date.now(), reply: send({ op }) };
    }
    return known[op].reply;
  }

  function roomy(el) {
    const rect = el.getBoundingClientRect();
    return rect.width >= 110 && rect.height >= 26 && !(el.maxLength > 0 && el.maxLength <= 2);
  }

  function worthShowing(reply, kind) {
    // Closed, locked or not connected yet: a click on the button sees to it.
    if (reply.error) return ["locked", "not_running", "not_paired"].includes(reply.error);
    return reply.items.length > 0;
  }

  let focusToken = 0;

  document.addEventListener(
    "focusin",
    async (event) => {
      if (retired) return;
      if (!connected()) return retire();
      const el = event.composedPath?.()[0] || event.target;
      // Back from Keycove's window to the same field: the menu, or the wait for it, stays.
      if (el === field && (waiting || menu.style.display === "block")) return;
      const kind = roleOf(el);
      const token = ++focusToken;
      if (!kind || !roomy(el)) {
        if (el !== host) hideAll();
        return;
      }
      const makesPassword = kind === "new-password" || (kind === "login" && el.type === "password" && passwordFields(el.form || document).length > 1);
      if (!makesPassword) {
        hideAll();
        const reply = await whatIsKnown(kind);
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
      if (event.target !== field) {
        endTurn();
        menu.style.display = "none";
      }
    },
    true,
  );
  addEventListener("scroll", place, true);
  addEventListener("resize", place);

  // Fill on page load: only when turned on in Keycove, only empty and plainly visible fields, never
  // sign-up or password change forms.

  const autoFilled = new WeakSet();
  let autoPage = "";
  let autoStopped = false;
  let autoAsks = 0;
  let autoBusy = false;
  let autoTimer = 0;

  function loneUsername() {
    const inputs = [...document.querySelectorAll("input")].filter((el) => textual(el) && visible(el) && !isOtpField(el));
    const named = inputs.filter(
      (el) =>
        /\busername\b|\bemail\b/.test(el.autocomplete) ||
        ((el.type === "email" || kindOf(el) === "username") &&
          !anyWord(describe(el).toLowerCase(), NOT_USERNAME_WORDS) &&
          !/\bq\b/i.test(describe(el))),
    );
    if (named.length !== 1) return null;
    const field = named[0];
    const scope = field.form || document;
    const others = [...scope.querySelectorAll("input")].filter((el) => el !== field && textual(el) && visible(el));
    return others.length === 0 ? field : null;
  }

  /** Stricter than `visible`, against hidden harvesting forms. */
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
    return { username: open(username), password: open(password), typed: username?.value || "" };
  }

  async function autoFill() {
    if (retired || autoStopped || autoBusy || document.visibilityState !== "visible") return;
    if (location.href !== autoPage) {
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
      autoStopped = true;
      return;
    }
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
  addEventListener("focus", () => {
    if (autoStopped && autoAsks < 6) {
      autoStopped = false;
      scheduleAutoFill(100);
    }
  });

  let lastCaptured = "";

  function chosenPassword(root) {
    const filled = passwordFields(root).filter((el) => el.value);
    return filled.find((el) => el.autocomplete === "new-password") || filled[filled.length - 1];
  }

  // Sites navigate or rewrite the address on submit, so note the login page's address while typing.
  let typedOn = "";
  document.addEventListener(
    "input",
    (event) => {
      if (event.isTrusted && event.target instanceof HTMLInputElement && event.target.type === "password") typedOn = location.href;
    },
    true,
  );

  function rememberUsername() {
    if (retired || passwordFields().length) return;
    const value = loneUsername()?.value.trim() || "";
    if (value && value.length <= 256) send({ op: "username", username: value });
  }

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

  // Trusted events only, so a page cannot raise a save prompt by itself.
  document.addEventListener(
    "submit",
    (event) => {
      if (!event.isTrusted) return;
      capture(event.target);
      rememberUsername();
    },
    true,
  );
  document.addEventListener("change", (event) => event.isTrusted && textual(event.target) && rememberUsername(), true);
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
      } else {
        rememberUsername();
      }
    },
    true,
  );
  document.addEventListener(
    "keydown",
    (event) => {
      if (event.isTrusted && event.key === "Enter" && event.target instanceof HTMLInputElement && event.target.type === "password") {
        capture(event.target.form);
      } else if (event.isTrusted && event.key === "Enter" && textual(event.target)) {
        rememberUsername();
      }
    },
    true,
  );

  // Two-factor setup: offered only after a trusted copy of the key or a click on its otpauth:// link.

  const SETUP_HINT =
    /authenticator|two.?factor|\b2fa\b|\bmfa\b|\btotp\b|iki.?(adım|faktör|aşama)|doğrulayıcı|doğrulama uygulama|setup key|secret key|gizli anahtar|kurulum anahtar|can.?t scan|unable to scan|tarayamıyor|manually|elle gir/i;
  const OTHER_CODE = /recovery|backup|yedek|kurtarma|api.?key|access.?key|licen[cs]e|lisans|\btoken\b|serial|seri no/i;
  const COPY_CONTROL = /\bcopy\b|kopyala|clipboard|pano/i;
  const CODES_HINT = /recovery|backup|yedek|kurtarma/i;
  const ONE_CODE = /^[a-z0-9]{3,12}(?:[ -][a-z0-9]{3,12}){0,3}$/i;
  const OTPAUTH = /otpauth:\/\/totp\/[^\s"'<>]+/i;
  const KEY_TEXT = /^[a-z2-7]{2,8}(?:[\s -]+[a-z2-7]{2,8}){2,15}=*$|^[a-z2-7]{16,64}=*$/i;
  const BASE32 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

  const handed = new Set();
  let lastClick = { el: null, at: 0 };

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

  function aboutSetup(el) {
    let about = SETUP_HINT.test(document.title);
    for (let node = el; node && node !== document.documentElement; node = node.parentElement) {
      const text = node.textContent || "";
      if (text.length > 3000) break;
      if (text.length <= 300 && OTHER_CODE.test(text)) return false;
      if (SETUP_HINT.test(text) || SETUP_HINT.test(node.getAttribute("aria-label") || "")) about = true;
    }
    return about;
  }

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

  function aboutCodes(el) {
    for (let node = el; node && node !== document.documentElement; node = node.parentElement) {
      const text = node.textContent || "";
      if (text.length > 3000) break;
      if (CODES_HINT.test(text) || CODES_HINT.test(node.getAttribute("aria-label") || "")) return true;
    }
    return CODES_HINT.test(document.title);
  }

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
    if (found.secret && !places.some((place) => place?.isConnected && aboutSetup(place))) return;
    handed.add(value);
    send({ op: "totpSetup", ...found });
  }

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
        // Copy buttons often skip the copy event: a key beside a pressed one counts as copied.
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

  chrome.runtime.onMessage.addListener((message, sender, respond) => {
    if (retired || sender.id !== chrome.runtime.id) return false;
    if (message.op === "doFill") {
      // The login itself is collected apart: the worker checks this frame's own address first.
      const hasFields = passwordFields().length || usernameFor(null) || [...document.querySelectorAll("input")].some(isOtpField);
      if (hasFields) {
        send({ op: "collect", ticket: message.ticket }).then((reply) => {
          if (!reply || reply.error || retired) return;
          fillLogin(reply, document.activeElement instanceof HTMLInputElement ? document.activeElement : null);
        });
      }
    } else if (message.op === "openMenu") {
      const target = document.activeElement;
      if (roleOf(target)) {
        field = target;
        role = roleOf(target);
        track();
        openMenu(true);
      }
    }
    respond({ ok: true });
    return false;
  });
})();
