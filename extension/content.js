// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

// Page script: the Keycove button in login and code fields, the frame of its menu, filling, and offering
// typed logins to save. The menu is an extension page (menu.js): nothing in it is within the site's reach,
// and this script gets only the login chosen there.

(() => {
  if (!(document instanceof HTMLDocument) || !(document.documentElement instanceof HTMLElement)) return;
  // A sandboxed document has the site's address but not its origin: it is not the site.
  if (self.origin === "null") return;

  const run = chrome.runtime.id + ":" + chrome.runtime.getManifest().version;
  if (window.__keycove === run) return;
  window.__keycove = run;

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
    closeMenu();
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
    /* Above the menu, whose shadow would count as covering it. */
    .button { position: fixed; z-index: 1; width: 22px; height: 22px; border-radius: 6px; border: 0; padding: 0; cursor: pointer;
      pointer-events: auto; display: none; place-items: center; background: #6d5efc; box-shadow: 0 1px 4px rgba(0,0,0,.35); }
    .button:hover { background: #7d70fd; }
    .button svg { width: 14px; height: 14px; }
    /* The drawing only: a see-through button would take no clicks (plainlyShown). */
    .button.busy svg { animation: busy 1s ease-in-out infinite alternate; }
    @keyframes busy { to { opacity: .25; } }
    @media (prefers-reduced-motion: reduce) { .button.busy svg { animation: none; opacity: .5; } }
    /* Laid out, so the menu can tell its height, but not seen until it has something to show. */
    .menu { position: fixed; width: 300px; height: 340px; visibility: hidden; pointer-events: auto; background: #19191d;
      border: 1px solid #34343e; border-radius: 10px; box-shadow: 0 12px 32px rgba(0,0,0,.5); color-scheme: dark; }
    .menu.shown { visibility: visible; }
  </style>
  <button class="button" part="button" title="Keycove"><svg viewBox="0 0 64 64"><path d="M21 10H42V20H34L24 30V40H10V21Z M43 54H22V44H30L40 34V24H54V43Z" fill="#fff"/></svg></button>`;
  const button = shadow.querySelector(".button");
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
    if (menu) {
      const below = rect.bottom + 6;
      const fitsBelow = below + 340 < innerHeight;
      menu.frame.style.left = `${Math.max(8, Math.min(rect.left, innerWidth - 308))}px`;
      menu.frame.style.top = fitsBelow ? `${below}px` : "auto";
      menu.frame.style.bottom = fitsBelow ? "auto" : `${innerHeight - rect.top + 6}px`;
    }
    // A page that slides them under the pointer gets no click from it.
    for (const el of shownParts()) {
      const now = spot(el);
      if (now !== lastSpots.get(el)) restartSeen(el);
      lastSpots.set(el, now);
    }
  }

  /** Where the button and the menu really are: the page can also move the element they are in. */
  const lastSpots = new WeakMap();
  const shownParts = () => (menu ? [button, menu.frame] : [button]);
  function spot(el) {
    const { left, top, width, height } = el.getBoundingClientRect();
    return `${left},${top},${width},${height}`;
  }

  /** What was seen isn't what is there now: a click counts again only after `SEEN_FOR_MS`. */
  function restartSeen(el) {
    const now = performance.now();
    // A still visible element gives the observer nothing new to report.
    if (visibleSince.has(el)) visibleSince.set(el, now);
    if (el !== button) shownAt = now;
  }

  // The open menu: its frame, the port to the worker, the field it is for. It ends with a click elsewhere,
  // another field, or the port.
  let menu = null;

  function closeMenu() {
    const closing = menu;
    menu = null;
    button.classList.remove("busy");
    if (!closing) return;
    watcher?.unobserve(closing.frame);
    visibleSince.delete(closing.frame);
    closing.frame.remove();
    closing.port.disconnect();
    known.clear();
  }

  function openMenu() {
    closeMenu();
    if (!field || retired) return;
    let port;
    try {
      port = chrome.runtime.connect({ name: "field" });
    } catch {
      return retire();
    }
    mount();
    const frame = document.createElement("iframe");
    frame.className = "menu";
    frame.title = "Keycove";
    // Sites that isolate themselves (COEP) take no other frame.
    frame.credentialless = true;
    const opened = { frame, port, field, role };
    menu = opened;
    port.onDisconnect.addListener(() => menu === opened && closeMenu());
    port.onMessage.addListener((message) => menu === opened && fromWorker(message, opened));
    // Ties the frame to this menu. The site sees neither: the frame is in the closed shadow root.
    opened.ticket = [...crypto.getRandomValues(new Uint8Array(16))].map((byte) => byte.toString(16).padStart(2, "0")).join("");
    port.postMessage({ op: "open", ticket: opened.ticket, kind: role, password: field.type === "password" });
  }

  function fromWorker(message, { frame, port, field: target, role: kind, ticket }) {
    switch (message.op) {
      case "ready":
        frame.src = `${chrome.runtime.getURL("menu.html")}#${ticket}`;
        shadow.appendChild(frame);
        place();
        watcher?.observe(frame);
        break;
      case "show":
        button.classList.remove("busy");
        frame.style.height = `${Math.min(340, Math.max(20, Number(message.height) + 2 || 20))}px`;
        frame.classList.add("shown");
        place();
        restartSeen(frame);
        break;
      case "hide":
        // Waiting for Keycove's own window.
        frame.classList.remove("shown");
        button.classList.toggle("busy", message.busy === true);
        break;
      case "clicked":
        place();
        port.postMessage({ op: "clicked", id: message.id, ok: field === target && plainlyShown(frame) });
        break;
      case "fill":
        closeMenu();
        if (kind === "otp") setValue(target, message.code);
        else fillLogin(message, target);
        break;
      case "newPassword": {
        closeMenu();
        const fields = passwordFields(target.form || document);
        for (const el of fields.length ? fields : [target]) setValue(el, message.password);
        break;
      }
      case "close":
        closeMenu();
        if (message.focus) target.focus();
        break;
    }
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
      const key = [field, ...shownParts()].map(spot).join(";");
      if (key !== lastRect) {
        lastRect = key;
        place();
      }
      tracking = requestAnimationFrame(step);
    };
    tracking = requestAnimationFrame(step);
  }

  function hideAll() {
    closeMenu();
    cancelAnimationFrame(tracking);
    button.style.display = "none";
    field = null;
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
  let shownAt = 0;

  function plainlyShown(el) {
    if (!watcher) {
      if (el !== button && performance.now() - shownAt < SEEN_FOR_MS) return false;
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
    if (!event.isTrusted) return;
    if (menu) closeMenu();
    else if (plainlyShown(button)) openMenu();
  });

  /** Whether the button is worth showing in a kind of field, asked at most every few seconds. */
  const known = new Map();

  function worthShowing(kind) {
    const asked = kind === "otp" ? "otp" : "login";
    const cached = known.get(asked);
    if (cached && Date.now() - cached.at < 5000) return cached.show;
    const show = send({ op: "worthShowing", kind: asked }).then((reply) => reply.show === true);
    known.set(asked, { at: Date.now(), show });
    return show;
  }

  function roomy(el) {
    const rect = el.getBoundingClientRect();
    return rect.width >= 110 && rect.height >= 26 && !(el.maxLength > 0 && el.maxLength <= 2);
  }

  let focusToken = 0;

  document.addEventListener(
    "focusin",
    async (event) => {
      if (retired) return;
      if (!connected()) return retire();
      const el = event.composedPath?.()[0] || event.target;
      // Back from Keycove's window to the same field: the menu, or the wait for it, stays.
      if (el === field && menu) return;
      const kind = roleOf(el);
      const token = ++focusToken;
      if (!kind || !roomy(el)) {
        if (el !== host) hideAll();
        return;
      }
      const makesPassword = kind === "new-password" || (kind === "login" && el.type === "password" && passwordFields(el.form || document).length > 1);
      if (!makesPassword) {
        hideAll();
        const show = await worthShowing(kind);
        if (token !== focusToken || retired || !show) return;
      }
      showButton(el, kind);
    },
    true,
  );

  function showButton(el, kind) {
    closeMenu();
    field = el;
    role = kind;
    mount();
    place();
    button.style.display = roomy(el) ? "grid" : "none";
    track();
  }

  /** Where the keyboard shortcut opens the menu: the focused field, or else the page's login or code field. */
  function shortcutField() {
    const active = document.activeElement;
    if (roleOf(active)) return active;
    // Each frame gets the shortcut. One that isn't focused must not take it from the one that is.
    if (window !== top || active instanceof HTMLIFrameElement) return null;
    const password = passwordFields()[0];
    const found = [password && usernameFor(password), password, usernameFor(null), ...document.querySelectorAll("input")];
    return found.find((el) => el && roleOf(el)) || null;
  }

  document.addEventListener(
    "mousedown",
    (event) => {
      if (event.composedPath().includes(host)) return;
      if (event.target !== field) closeMenu();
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
      const target = shortcutField();
      if (target) {
        target.focus();
        // The focus itself would show only the button, and close the menu doing so.
        focusToken++;
        showButton(target, roleOf(target));
        openMenu();
      }
    }
    respond({ ok: true });
    return false;
  });
})();
