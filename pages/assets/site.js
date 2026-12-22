// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;

const seen = new IntersectionObserver((entries) => {
  for (const entry of entries) {
    if (entry.isIntersecting) {
      entry.target.classList.add("in");
      seen.unobserve(entry.target);
    }
  }
}, { threshold: 0.15 });
document.querySelectorAll(".reveal").forEach((element) => seen.observe(element));

document.addEventListener("pointermove", (event) => {
  const panel = event.target.closest?.(".glass");
  if (!panel) return;
  const box = panel.getBoundingClientRect();
  panel.style.setProperty("--x", `${event.clientX - box.left}px`);
  panel.style.setProperty("--y", `${event.clientY - box.top}px`);
});

const header = document.querySelector("header");
const menuButton = document.querySelector(".menu-btn");
function setMenu(open) {
  header.classList.toggle("open", open);
  menuButton.setAttribute("aria-expanded", String(open));
}
menuButton?.addEventListener("click", () => setMenu(!header.classList.contains("open")));
document.querySelectorAll("nav a").forEach((link) => link.addEventListener("click", () => setMenu(false)));
document.addEventListener("click", (event) => { if (!header.contains(event.target)) setMenu(false); });
addEventListener("keydown", (event) => { if (event.key === "Escape") setMenu(false); });

const stage = document.querySelector(".stage .tilt");
if (stage && !calm) {
  addEventListener("pointermove", (event) => {
    const x = event.clientX / innerWidth - 0.5;
    const y = event.clientY / innerHeight - 0.5;
    stage.style.transform = `rotateY(${x * 6}deg) rotateX(${-y * 5}deg)`;
  });
}

const tabs = [...document.querySelectorAll("#tour .tabs button")];
const caption = document.querySelector(".tour-caption");
function show(tab) {
  for (const other of tabs) other.setAttribute("aria-selected", String(other === tab));
  for (const slide of document.querySelectorAll("#tour .slides > *")) {
    slide.classList.toggle("on", slide.dataset.slide === tab.dataset.slide);
  }
  caption.textContent = tab.dataset.caption;
}
tabs.forEach((tab) => tab.addEventListener("click", () => { show(tab); clearInterval(timer); }));
let timer = calm || !tabs.length ? 0 : setInterval(() => {
  const next = tabs[(tabs.findIndex((tab) => tab.getAttribute("aria-selected") === "true") + 1) % tabs.length];
  show(next);
}, 5000);
if (tabs.length) show(tabs[0]);

const agent = navigator.userAgent;
const platform =
  /android/i.test(agent) ? "android" :
  /iphone|ipad/i.test(agent) ? "ios" :
  /mac/i.test(agent) ? "macos" :
  /win/i.test(agent) ? "windows" :
  /linux/i.test(agent) ? "linux" : "";
document.querySelector(`.platform[data-os="${platform}"]`)?.classList.add("mine");

const journey = document.querySelector(".journey");
if (journey) {
  const buttons = [...journey.querySelectorAll(".steps button")];
  const scenes = [...journey.querySelectorAll(".scene")];
  const scrub = journey.querySelector(".scrub");
  const fill = journey.querySelector(".track .fill");
  const progress = journey.querySelector(".progress");
  const STEP = 9000;
  let step = 0, playing = false, timer = 0, held = 0, later = [];

  const after = (ms, fn) => later.push(setTimeout(fn, calm ? 0 : ms));

  function scramble(element) {
    const from = element.dataset.from ?? "", to = element.dataset.to, glyphs = "0123456789abcdef";
    const delay = Number(element.dataset.delay ?? 500), scene = element.closest(".scene");
    element.textContent = from;
    if (calm) { element.textContent = to; return; }
    const start = performance.now() + delay, length = Math.max(from.length, to.length);
    const frame = (now) => {
      if (!scene.classList.contains("on")) return;
      const t = (now - start) / 1300;
      if (t >= 0) {
        let text = "";
        for (let i = 0; i < length; i++) {
          if (i / length < t) text += to[i] ?? "";
          else text += glyphs[(Math.random() * 16) | 0];
        }
        element.textContent = text;
      }
      if (t < 1) requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  }

  function memory(viz) {
    const map = viz.querySelector(".memmap"), pw = viz.querySelector(".pw"), ticker = viz.querySelector(".ticker");
    const field = viz.querySelector(".typing");
    const say = (text, found) => { ticker.innerHTML = `<span${found ? ' class="found"' : ""}>${text}</span>`; };
    map.classList.remove("p2", "p3", "p4");
    pw.textContent = field.textContent = "gh-Tidal-Lantern-42!";
    say("Typed into a page of memory that Keycove pins in place.");
    after(2800, () => { map.classList.add("p2"); say("Memory is tight, so the system moves idle pages to disk. Keycove's page stays put."); });
    after(5600, () => { map.classList.add("p3"); pw.textContent = "00 00 00 00 00 00 00 00 00 00";
      field.textContent = "•".repeat(20); say("Saved and sealed, so Keycove fills the page with zeros."); });
    after(7400, () => { map.classList.add("p4"); say("A memory scanner searches RAM and disk for the password…"); });
    after(8900, () => say("“gh-Tidal-Lantern-42!”: 0 matches found", true));
  }

  const tamper = journey.querySelector(".tamper");
  const cipher = journey.querySelector(".cipher");
  function untamper() {
    tamper.querySelector("button").textContent = "Flip one bit";
    const verdict = tamper.querySelector(".verdict");
    verdict.textContent = "✓ Tag valid: opens with the item key";
    verdict.classList.remove("bad");
    tamper.dataset.on = "";
  }
  tamper?.querySelector("button").addEventListener("click", () => {
    hold();
    const to = cipher.dataset.to;
    if (tamper.dataset.on) { cipher.textContent = to; untamper(); return; }
    const at = 41, flipped = (parseInt(to[at], 16) ^ 1).toString(16);
    cipher.innerHTML = `${to.slice(0, at)}<span class="bad">${flipped}</span>${to.slice(at + 1)}`;
    tamper.querySelector("button").textContent = "Undo";
    const verdict = tamper.querySelector(".verdict");
    verdict.textContent = "✕ Tag check failed: not a single byte is decrypted";
    verdict.classList.add("bad");
    tamper.dataset.on = "1";
  });

  function go(next) {
    step = (next + scenes.length) % scenes.length;
    later.forEach(clearTimeout);
    later = [];
    buttons.forEach((button, i) => {
      button.classList.toggle("done", i < step);
      button.classList.toggle("now", i === step);
    });
    scenes.forEach((scene, i) => scene.classList.toggle("on", i === step));
    fill.style.width = `${(step / (scenes.length - 1)) * 100}%`;
    scrub.value = step;
    const scene = scenes[step];
    if (tamper && scene.contains(tamper)) untamper();
    scene.querySelectorAll(".scramble").forEach(scramble);
    scene.querySelectorAll(".memmap").forEach((map) => memory(map.closest(".viz")));
    progress.classList.remove("run");
    clearTimeout(timer);
    if (playing && !calm) {
      void progress.offsetWidth;
      const time = Number(scene.dataset.time ?? STEP);
      progress.style.setProperty("--step-time", `${time}ms`);
      progress.classList.add("run");
      timer = setTimeout(() => go(step + 1), time);
    }
  }

  function hold() {
    playing = false;
    clearTimeout(timer);
    progress.classList.remove("run");
    clearTimeout(held);
    held = setTimeout(() => { playing = true; go(step + 1); }, 15000);
  }
  function pick(next) {
    hold();
    go(next);
  }

  buttons.forEach((button, i) => button.addEventListener("click", () => pick(i)));
  scrub.addEventListener("input", () => pick(Number(scrub.value)));

  new IntersectionObserver(([entry]) => {
    const visible = entry.isIntersecting;
    if (visible && !playing) { playing = true; go(step); }
    if (!visible) { playing = false; clearTimeout(timer); clearTimeout(held); progress.classList.remove("run"); }
  }, { threshold: 0.35 }).observe(journey);
  go(0);
}

function timeline(steps, done) {
  const timers = steps.map(([at, fn]) => setTimeout(fn, at));
  const end = Math.max(...steps.map(([at]) => at)) + 1400;
  if (done) timers.push(setTimeout(done, end));
  return () => timers.forEach(clearTimeout);
}
const lengthOf = (steps) => Math.max(...steps.map(([at]) => at)) + 1400;

function whileVisible(element, start, stop) {
  new IntersectionObserver(([entry]) => (entry.isIntersecting ? start() : stop()), { threshold: 0.3 }).observe(element);
}

function tapOn(target) {
  const tap = target.closest(".mock, .term, .screen, .look-panel, .pc-scene")?.querySelector(".tap");
  if (!tap) return;
  const box = target.getBoundingClientRect(), frame = tap.offsetParent.getBoundingClientRect();
  tap.style.left = `${box.left - frame.left + box.width / 2}px`;
  tap.style.top = `${box.top - frame.top + box.height / 2}px`;
  tap.classList.remove("go");
  void tap.offsetWidth;
  tap.classList.add("go");
}

document.querySelectorAll(".keys").forEach((keys) => {
  const row = (chars) => `<div>${[...chars].map((c) => `<span data-k="${c}">${c}</span>`).join("")}</div>`;
  keys.innerHTML = row("qwertyuiop") + row("asdfghjkl") +
    `<div><span class="mod">⇧</span>${[..."zxcvbnm"].map((c) => `<span data-k="${c}">${c}</span>`).join("")}<span class="mod">⌫</span></div>` +
    `<div><span class="mod" data-k="@">?123</span><span data-k=",">,</span><span class="wide" data-k=" "></span><span data-k=".">.</span><span class="mod">⏎</span></div>`;
});
function press(keys, char) {
  const key = keys?.querySelector(`[data-k="${CSS.escape(char.toLowerCase())}"]`);
  if (!key) return;
  key.classList.add("hit");
  setTimeout(() => key.classList.remove("hit"), 140);
}

const fillStage = document.querySelector(".fill-stage");
if (fillStage) {
  const fillTabs = [...document.querySelectorAll(".fill-tabs button")];
  const demos = [...fillStage.querySelectorAll(".demo")];
  const bar = fillStage.querySelector(".progress");
  const STATES = ["kb", "chips-on", "f-user", "f-pass", "f-code", "twofa", "signed", "bubble", "open", "save", "drop-on",
    "touch-on", "touch-ok", "pkmode", "kbtn-on", "menu-on", "evil", "pair", "paired"];
  const DOTS = "••••••••••••";
  let current = 0, cancel = () => {}, running = false;

  const SAMPLE_SECRET = "GEZDGNBVGY3TQOJQGEZDGNBV";
  let otp = "482913";
  async function totp(secret) {
    const bits = [...secret].map((c) => "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".indexOf(c).toString(2).padStart(5, "0")).join("");
    const key = new Uint8Array(bits.match(/.{8}/g).map((byte) => parseInt(byte, 2)));
    const counter = new DataView(new ArrayBuffer(8));
    counter.setUint32(4, Math.floor(Date.now() / 30000));
    const hmacKey = await crypto.subtle.importKey("raw", key, { name: "HMAC", hash: "SHA-1" }, false, ["sign"]);
    const mac = new Uint8Array(await crypto.subtle.sign("HMAC", hmacKey, counter));
    const at = mac[19] & 15;
    const value = (((mac[at] & 127) << 24) | (mac[at + 1] << 16) | (mac[at + 2] << 8) | mac[at + 3]) % 1e6;
    return String(value).padStart(6, "0");
  }
  const refreshCode = () => crypto.subtle && totp(SAMPLE_SECRET).then((code) => { otp = code; }).catch(() => {});
  refreshCode();
  setInterval(refreshCode, 5000);

  function helpers(demo) {
    const $ = (selector) => demo.querySelector(selector);
    const flash = (ff) => { ff.classList.remove("filled"); void ff.offsetWidth; ff.classList.add("filled"); };
    return {
      $,
      on: (...names) => demo.classList.add(...names),
      off: (...names) => demo.classList.remove(...names),
      fill(user, pass) {
        $(".user .val").textContent = user;
        $(".pass .val").textContent = pass;
        if (user) [$(".ff.user"), $(".ff.pass")].forEach(flash);
      },
      fillCode() {
        $(".code .val").textContent = otp;
        flash($(".ff.code"));
      },
    };
  }

  const scripts = {
    android(demo) {
      const { $, on, off, fill, fillCode } = helpers(demo);
      const app = (name, color, letter) => {
        const icon = $(".appicon");
        icon.style.setProperty("--app", color);
        icon.classList.toggle("lettered", Boolean(letter));
        $(".letter").textContent = letter || "";
        $(".app-name").textContent = name;
        $(".app-sub").textContent = "Sign in to continue";
        $(".fb").textContent = "Sign in";
        $(".toast-text").textContent = `Signed in to ${name}`;
      };
      const slide = (change) => {
        const screen = $(".app");
        screen.classList.remove("swap");
        void screen.offsetWidth;
        screen.classList.add("swap");
        setTimeout(change, 270);
      };
      const switchTo = (...args) => slide(() => { off("twofa"); fill("", ""); app(...args); });
      const twoFactor = () => slide(() => {
        on("twofa");
        $(".code .val").textContent = "";
        $(".app-sub").textContent = "Two-factor authentication";
        $(".fb").textContent = "Verify";
      });
      const type = (selector, text, at, speed) => [...text].map((char, i) => [at + i * speed, () => {
        $(selector).textContent = selector.includes("pass") ? "•".repeat(i + 1) : text.slice(0, i + 1);
        press($(".keys"), char);
      }]);
      app("GitHub", "#24292f");
      $(".sheet-title").textContent = "Save to Keycove?";
      return [
        [0, () => point(demo, 0)],
        [700, () => on("f-user", "kb")],
        [1400, () => on("chips-on")],
        [2700, () => tapOn($(".sug.one"))],
        [3000, () => { off("kb", "chips-on", "f-user"); fill("alex.sample", DOTS); }],
        [3900, () => tapOn($(".fb"))],
        [4100, () => on("signed")],
        [5200, () => { point(demo, 1); off("signed"); twoFactor(); }],
        [5900, () => on("f-code", "kb")],
        [6500, () => on("chips-on")],
        [7600, () => tapOn($(".sug.code"))],
        [7900, () => { off("kb", "chips-on", "f-code"); fillCode(); }],
        [8700, () => tapOn($(".fb"))],
        [8900, () => on("signed")],
        [10200, () => { point(demo, 2); off("signed"); switchTo("Discord", "#5865f2", "D"); }],
        [11000, () => on("f-user", "bubble")],
        [12300, () => tapOn($(".edge .tab"))],
        [12550, () => on("open")],
        [13700, () => tapOn($(".edge .list .one"))],
        [13950, () => { off("open", "bubble", "f-user"); fill("alex.sample", DOTS); }],
        [14700, () => tapOn($(".fb"))],
        [14900, () => on("signed")],
        [16200, () => { point(demo, 3); off("signed"); switchTo("Slack", "#4a154b", "S"); }],
        [16800, () => on("f-user", "kb")],
        ...type(".user .val", "alex@example.com", 17400, 75),
        [18700, () => { off("f-user"); on("f-pass"); }],
        ...type(".pass .val", "newteam2026", 18900, 75),
        [19900, () => { off("kb", "f-pass"); tapOn($(".fb")); }],
        [20100, () => on("signed")],
        [20800, () => on("save")],
        [22100, () => tapOn($(".sbtn"))],
        [22350, () => { $(".sheet-title").textContent = "Saved ✓"; }],
      ];
    },
    mac(demo) {
      const { $, on, off, fill, fillCode } = helpers(demo);
      $(".fb").textContent = "Sign in";
      return [
        [0, () => point(demo, 0)],
        [600, () => on("f-user")],
        [1300, () => on("drop-on")],
        [2500, () => tapOn($(".drop .one"))],
        [2800, () => { off("drop-on"); point(demo, 1); $(".touch-text").textContent = "Touch ID to fill alex.sample"; on("touch-on"); }],
        [4300, () => on("touch-ok")],
        [4900, () => { off("touch-on", "touch-ok", "f-user"); fill("alex.sample", DOTS); }],
        [5600, () => tapOn($(".fb"))],
        [5800, () => on("signed")],
        [7000, () => { point(demo, 2); off("signed"); on("twofa", "f-code"); $(".code .val").textContent = ""; $(".fb").textContent = "Verify"; }],
        [7700, () => on("drop-on")],
        [8900, () => tapOn($(".code .drop .otp"))],
        [9200, () => { off("drop-on", "f-code"); fillCode(); }],
        [9900, () => tapOn($(".fb"))],
        [10100, () => on("signed")],
        [11300, () => { point(demo, 3); off("signed", "twofa"); fill("", ""); $(".fb").textContent = "Sign in"; on("f-user"); }],
        [12000, () => on("pkmode", "drop-on")],
        [13200, () => tapOn($(".drop .pk"))],
        [13500, () => { off("drop-on"); $(".touch-text").textContent = "Touch ID to sign in with a passkey"; on("touch-on"); }],
        [15000, () => on("touch-ok")],
        [15600, () => { off("touch-on", "touch-ok", "f-user", "pkmode"); $(".fb").textContent = "Signed in with a passkey ✓"; on("signed"); }],
      ];
    },
    browser(demo) {
      const { $, on, off, fill, fillCode } = helpers(demo);
      const heads = (text) => demo.querySelectorAll(".menu-head").forEach((head) => { head.textContent = text; });
      $(".caddr .url").textContent = "github.com/login";
      $(".fb").textContent = "Sign in";
      heads("Keycove · github.com");
      return [
        [0, () => { point(demo, 0); on("pair"); }],
        [1600, () => tapOn($(".approve"))],
        [1850, () => on("paired")],
        [2900, () => { off("pair", "paired"); point(demo, 1); }],
        [3300, () => on("f-user", "kbtn-on")],
        [4300, () => tapOn($(".user .kbtn"))],
        [4550, () => on("menu-on")],
        [5700, () => tapOn($(".user .menu .one"))],
        [5950, () => { off("menu-on", "f-user"); fill("alex.sample", DOTS); }],
        [6600, () => tapOn($(".fb"))],
        [6800, () => on("signed")],
        [8000, () => { point(demo, 2); off("signed", "kbtn-on"); on("twofa"); $(".code .val").textContent = ""; $(".fb").textContent = "Verify"; }],
        [8500, () => on("f-code", "kbtn-on")],
        [9500, () => tapOn($(".code .kbtn"))],
        [9750, () => on("menu-on")],
        [10900, () => tapOn($(".code .menu .one"))],
        [11150, () => { off("menu-on", "f-code"); fillCode(); }],
        [11800, () => tapOn($(".fb"))],
        [12000, () => on("signed")],
        [13200, () => {
          point(demo, 3); off("signed", "kbtn-on", "twofa"); fill("", "");
          $(".fb").textContent = "Sign in";
          $(".caddr .url").textContent = "github.com.account-verify.example";
          heads("Keycove · account-verify.example");
          on("evil");
        }],
        [14000, () => on("f-user", "kbtn-on")],
        [15000, () => tapOn($(".user .kbtn"))],
        [15250, () => on("menu-on")],
      ];
    },
  };

  function point(demo, index) {
    demo.querySelectorAll(".points li").forEach((li, i) => li.classList.toggle("now", i === index));
  }

  function showDemo(index) {
    cancel();
    current = (index + demos.length) % demos.length;
    const demo = demos[current];
    fillTabs.forEach((tab, i) => tab.setAttribute("aria-selected", String(i === current)));
    demos.forEach((other, i) => other.classList.toggle("on", i === current));
    demo.classList.remove(...STATES);
    demo.querySelectorAll(".val").forEach((val) => { val.textContent = ""; });
    const steps = scripts[demo.dataset.demo](demo);
    if (calm || !running) { steps.forEach(([, fn]) => fn()); return; }
    bar.classList.remove("run");
    void bar.offsetWidth;
    bar.style.setProperty("--step-time", `${lengthOf(steps)}ms`);
    bar.classList.add("run");
    cancel = timeline(steps, () => showDemo(current + 1));
  }

  fillTabs.forEach((tab, i) => tab.addEventListener("click", () => showDemo(i)));
  whileVisible(fillStage, () => { if (!running) { running = true; showDemo(current); } },
    () => { running = false; cancel(); bar.classList.remove("run"); });
  showDemo(0);
}

const mesh = document.querySelector(".mesh");
if (mesh) {
  const cloudTabs = [...document.querySelectorAll(".cloud-tabs button")];
  const hub = mesh.querySelector(".hub");
  const devices = Object.fromEntries([...mesh.querySelectorAll(".dev")].map((dev) => [dev.dataset.dev, dev]));
  const caption = mesh.querySelector(".mesh-caption");
  const wires = mesh.querySelector(".wires");
  const CLOUDS = {
    drive: { name: "Google Drive", note: "a hidden app folder" },
    icloud: { name: "iCloud", note: "your private database" },
  };
  const ROUNDS = [
    { cloud: "drive", item: "GitHub", from: "windows" },
    { cloud: "icloud", item: "Discord", from: "android" },
    { cloud: "drive", item: "Steam", from: "iphone" },
    { cloud: "icloud", item: "Netflix", from: "linux" },
  ];
  let round = 0, cancel = () => {}, running = false;

  const centre = (element) => {
    const box = element.getBoundingClientRect(), frame = mesh.getBoundingClientRect();
    return [box.left - frame.left + box.width / 2, box.top - frame.top + box.height / 2];
  };
  function drawWires() {
    wires.setAttribute("viewBox", `0 0 ${mesh.clientWidth} ${mesh.clientHeight}`);
    const [hx, hy] = centre(hub);
    wires.innerHTML = Object.values(devices).map((dev) => {
      const [x, y] = centre(dev);
      return `<line x1="${hx}" y1="${hy}" x2="${x}" y2="${y}"/>`;
    }).join("");
  }
  function packet(from, to, ms) {
    const dot = document.createElement("i");
    dot.className = "packet";
    mesh.append(dot);
    const [x1, y1] = centre(from), [x2, y2] = centre(to);
    dot.animate([{ left: `${x1}px`, top: `${y1}px`, opacity: 0 }, { opacity: 1, offset: .15 },
      { opacity: 1, offset: .85 }, { left: `${x2}px`, top: `${y2}px`, opacity: 0 }],
      { duration: ms, easing: "ease-in-out", fill: "forwards" }).finished.then(() => dot.remove());
  }

  function play(index) {
    cancel();
    round = (index + ROUNDS.length) % ROUNDS.length;
    const { cloud, item, from } = ROUNDS[round];
    const origin = devices[from], others = Object.values(devices).filter((dev) => dev !== origin);
    const where = CLOUDS[cloud];
    mesh.dataset.cloud = cloud;
    cloudTabs.forEach((tab) => tab.setAttribute("aria-selected", String(tab.dataset.cloud === cloud)));
    hub.querySelector(".hub-name").textContent = where.name;
    hub.querySelector(".hub-note").textContent = where.note;
    Object.values(devices).forEach((dev) => {
      dev.classList.remove("active");
      const row = dev.querySelector(".new");
      row.classList.remove("on");
      row.textContent = item;
    });
    const name = origin.querySelector("b").textContent;
    const steps = [
      [0, () => { caption.textContent = `You add “${item}” on ${name}.`; origin.classList.add("active"); origin.querySelector(".new").classList.add("on"); }],
      [1000, () => { caption.textContent = `A sealed snapshot goes up to your ${where.name}.`; packet(origin, hub, 900); }],
      [1900, () => { hub.classList.remove("pulse"); void hub.offsetWidth; hub.classList.add("pulse"); origin.classList.remove("active"); }],
      [2400, () => { caption.textContent = "Every other device brings it down and merges it in."; others.forEach((dev) => packet(hub, dev, 1000)); }],
      [3400, () => others.forEach((dev) => { dev.classList.add("active"); dev.querySelector(".new").classList.add("on"); })],
      [4800, () => { others.forEach((dev) => dev.classList.remove("active")); caption.textContent = `The same vault everywhere, through ${where.name}.`; }],
    ];
    if (calm || !running) { steps.forEach(([, fn]) => fn()); return; }
    cancel = timeline(steps.concat([[6000, () => {}]]), () => play(round + 1));
  }

  cloudTabs.forEach((tab) => tab.addEventListener("click", () => {
    const next = ROUNDS.findIndex((r, i) => i > round && r.cloud === tab.dataset.cloud);
    play(next >= 0 ? next : ROUNDS.findIndex((r) => r.cloud === tab.dataset.cloud));
  }));
  addEventListener("resize", drawWires);
  whileVisible(mesh, () => { drawWires(); if (!running) { running = true; play(round); } },
    () => { running = false; cancel(); });
  drawWires();
  play(0);
}

const term = document.querySelector(".term");
if (term) {
  const out = term.querySelector(".tout");
  const askText = term.querySelector(".ask-text");
  const PROMPT = '<span class="p">~/keycove $</span> ';
  const FINGERPRINT = "SHA256:KJBzpXDCb/8pUdw7pnscGBdmLAOEoDW53O7qkm7Griw";
  let lines = [], typing = "", cancel = () => {}, running = false;

  const render = (cursor = true) => { out.innerHTML = lines.join("\n") + (lines.length ? "\n" : "") + typing + (cursor ? '<span class="cur"></span>' : ""); };
  const print = (...more) => { lines.push(...more); typing = ""; render(); };
  const prompt = () => { typing = PROMPT; render(); };
  function type(text, at) {
    const steps = [...text].map((_, i) => [at + i * 45, () => { typing = PROMPT + text.slice(0, i + 1); render(); }]);
    steps.push([at + text.length * 45 + 300, () => print(PROMPT + text)]);
    return steps;
  }
  const ask = (text) => { askText.textContent = text; term.classList.add("asking"); };
  const allow = () => tapOn(term.querySelector(".allow"));

  function run() {
    cancel();
    lines = [];
    term.classList.remove("asking");
    prompt();
    const steps = [
      ...type('git commit -S -m "Fix the sync badge"', 500),
      [2600, () => ask("git wants to use this key to sign a Git commit.")],
      [4000, allow],
      [4250, () => { term.classList.remove("asking"); print("[main 3f9c2e1] Fix the sync badge", " 1 file changed, 4 insertions(+), 1 deletion(-)"); prompt(); }],
      ...type("ssh deploy@build.example.com", 5200),
      [6900, () => ask("ssh wants to use this key to sign in to a server.")],
      [8300, allow],
      [8550, () => { term.classList.remove("asking"); print('<span class="ok">Welcome to build.example.com</span>', "deploy@build:~$ exit", "Connection to build.example.com closed."); prompt(); }],
      ...type("ssh-add -l", 9800),
      [10600, () => { print(`256 ${FINGERPRINT} alex@work-laptop (ED25519)`, '<span class="dim"># Keycove locks: the agent stops offering keys</span>'); prompt(); }],
      ...type("ssh-add -l", 12000),
      [12800, () => { print("The agent has no identities."); prompt(); }],
    ];
    if (calm || !running) { steps.forEach(([, fn]) => fn()); term.classList.remove("asking"); return; }
    cancel = timeline(steps.concat([[14600, () => {}]]), run);
  }
  whileVisible(term, () => { if (!running) { running = true; run(); } }, () => { running = false; cancel(); });
  run();
}

const section = document.querySelector(".section-demo");
if (section) {
  const state = section.querySelector(".sd-state");
  const pass = section.querySelector(".sd-pass");
  let cancel = () => {}, running = false, clock = 0;

  function run() {
    cancel();
    clearInterval(clock);
    section.classList.remove("sd-open", "sd-count");
    state.textContent = "Locked: the master password alone can't open these";
    pass.textContent = "";
    if (calm || !running) { section.classList.add("sd-open"); state.textContent = "Open"; return; }
    const steps = [...Array(10)].map((_, i) => [700 + i * 90, () => { pass.textContent = "•".repeat(i + 1); }]);
    steps.push(
      [1900, () => { section.classList.add("sd-open"); state.textContent = "Open"; }],
      [2600, () => {
        section.classList.add("sd-count");
        const start = performance.now();
        clock = setInterval(() => {
          const left = Math.max(0, 300 - ((performance.now() - start) / 6000) * 300);
          state.textContent = `Open · locks again in ${Math.floor(left / 60)}:${String(Math.floor(left % 60)).padStart(2, "0")}`;
          if (!left) clearInterval(clock);
        }, 100);
      }],
      [8700, () => { clearInterval(clock); section.classList.remove("sd-open", "sd-count"); state.textContent = "Locked again"; pass.textContent = ""; }],
      [10000, () => {}],
    );
    cancel = timeline(steps, run);
  }
  whileVisible(section, () => { if (!running) { running = true; run(); } },
    () => { running = false; cancel(); clearInterval(clock); });
  run();
}

const lookPanel = document.querySelector(".look-panel");
if (lookPanel) {
  const shots = [...document.querySelectorAll(".look-shot .window img")];
  const dock = document.querySelector(".look-dock");
  const dockIcon = dock.querySelector("img");
  const looks = [
    { bg: "violet", accent: "indigo", theme: "dark", icon: "violet" },
    { bg: "aurora", accent: "green", theme: "dark", icon: "aurora" },
    { bg: "ocean", accent: "blue", theme: "light", icon: "blue" },
    { bg: "photo-nebula", accent: "pink", theme: "dark", icon: "pink" },
    { bg: "sunset", accent: "orange", theme: "dark", icon: "orange" },
    { bg: "photo-dusk", accent: "amber", theme: "light", icon: "amber" },
  ];
  const control = (kind, value) => lookPanel.querySelector(`[data-${kind}="${value}"]`);
  const mark = (kind, value) => lookPanel.querySelectorAll(`[data-${kind}]`).forEach((el) => el.classList.toggle("on", el.dataset[kind] === value));
  function setIcon(name, hop) {
    dockIcon.src = `assets/img/look/icon-${name}.webp`;
    if (!hop) return;
    dock.classList.remove("swap");
    void dock.offsetWidth;
    dock.classList.add("swap");
  }
  let current = 0, cancel = () => {}, running = false;
  for (const kind of ["bg", "accent", "theme", "icon"]) mark(kind, looks[0][kind]);

  function next() {
    const from = looks[current], to = (current + 1) % looks.length, look = looks[to];
    const steps = [];
    let at = 500;
    for (const kind of ["bg", "accent", "theme", "icon"]) {
      if (from[kind] === look[kind]) continue;
      steps.push([at, () => {
        tapOn(control(kind, look[kind]));
        mark(kind, look[kind]);
        if (kind === "icon") setIcon(look.icon, true);
      }]);
      at += 520;
    }
    steps.push([at - 300, () => { current = to; shots.forEach((shot, index) => shot.classList.toggle("on", index === to)); }]);
    steps.push([at + 2400, () => {}]);
    cancel = timeline(steps, () => running && next());
  }
  if (!calm) {
    whileVisible(lookPanel, () => { if (!running) { running = true; next(); } }, () => { running = false; cancel(); });
  }
}

const pc = document.querySelector(".pc-scene");
if (pc) {
  const stage = pc.closest(".perf-stage");
  const seconds = pc.querySelector(".pc-sec");
  const state = stage.querySelector(".tm-state");
  const memory = stage.querySelector(".tm-mem");
  const line = stage.querySelector(".tm-line");
  const area = stage.querySelector(".tm-area");
  const OPEN = 25.4, TRAY = 1.4, TOP = 32, SAMPLES = 70;
  let samples = [], value = 0, target = 0, cancel = () => {}, running = false, sampler = 0, stopwatch = 0;

  function draw() {
    const points = samples.map((v, i) => `${(i / (SAMPLES - 1)) * 300},${(86 - (v / TOP) * 76).toFixed(1)}`);
    line.setAttribute("d", points.length ? `M${points.join(" L")}` : "");
    const end = ((samples.length - 1) / (SAMPLES - 1)) * 300;
    area.setAttribute("d", points.length ? `M0,90 L${points.join(" L")} L${end},90 Z` : "");
  }
  function sample() {
    value += (target - value) * 0.22;
    if (Math.abs(target - value) < 0.05) value = target;
    samples.push(value);
    if (samples.length > SAMPLES) samples.shift();
    memory.textContent = `${value.toFixed(1)} MB`;
    draw();
  }
  function reset() {
    pc.classList.remove("pc-open", "pc-tucked");
    clearInterval(stopwatch);
    samples = []; value = 0; target = 0;
    seconds.textContent = "0.00";
    state.textContent = "Not running";
    memory.textContent = "0.0 MB";
    draw();
  }
  function run() {
    cancel();
    reset();
    cancel = timeline([
      [700, () => {
        tapOn(pc.querySelector(".pc-app"));
        state.textContent = "Starting";
        const start = performance.now();
        stopwatch = setInterval(() => {
          const ms = Math.min(600, performance.now() - start);
          seconds.textContent = (ms / 1000).toFixed(2);
          if (ms >= 600) clearInterval(stopwatch);
        }, 16);
      }],
      [1300, () => { pc.classList.add("pc-open"); state.textContent = "Running"; target = OPEN; }],
      [5200, () => { tapOn(pc.querySelector(".pc-x")); }],
      [5450, () => { pc.classList.add("pc-tucked"); state.textContent = "In the tray"; }],
      [6100, () => { target = TRAY; }],
      [10500, () => {}],
    ], () => running && run());
  }
  if (calm) {
    pc.classList.add("pc-open");
    seconds.textContent = "0.60";
    state.textContent = "Running";
    samples = Array(SAMPLES).fill(OPEN); value = target = OPEN;
    memory.textContent = `${OPEN} MB`;
    draw();
  } else {
    reset();
    whileVisible(stage, () => {
      if (running) return;
      running = true;
      sampler = setInterval(sample, 100);
      run();
    }, () => { running = false; cancel(); clearInterval(sampler); clearInterval(stopwatch); });
  }

  const counts = [...document.querySelectorAll(".perf-stats .count")];
  if (!calm) {
    counts.forEach((count) => { count.textContent = "0"; });
    new IntersectionObserver(([entry], observer) => {
      if (!entry.isIntersecting) return;
      observer.disconnect();
      const start = performance.now();
      const tick = () => {
        const t = Math.min(1, (performance.now() - start) / 1300);
        const eased = 1 - (1 - t) ** 3;
        counts.forEach((count) => { count.textContent = (Number(count.dataset.to) * eased).toFixed(Number(count.dataset.dec)); });
        if (t < 1) requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    }, { threshold: 0.4 }).observe(document.querySelector(".perf-stats"));
  }
}

const toc = document.querySelector(".toc");
if (toc) {
  const links = [...toc.querySelectorAll("a")];
  const headings = links.map((link) => document.querySelector(link.getAttribute("href")));
  const mark = () => {
    let current = 0;
    headings.forEach((heading, i) => { if (heading.getBoundingClientRect().top < innerHeight * 0.3) current = i; });
    links.forEach((link, i) => link.classList.toggle("now", i === current));
  };
  addEventListener("scroll", mark, { passive: true });
  mark();
}

// Changelog: one app's releases at a time, picked by the tabs and the address.
const logTabs = document.querySelectorAll(".log-tabs a");
if (logTabs.length) {
  const pick = () => {
    const app = (/^#(desktop|android|extension|ios)/.exec(location.hash) || [, "desktop"])[1];
    document.documentElement.dataset.log = app;
    logTabs.forEach((tab) => {
      if (tab.hash === `#${app}`) tab.setAttribute("aria-current", "page");
      else tab.removeAttribute("aria-current");
    });
  };
  logTabs.forEach((tab) => tab.addEventListener("click", (event) => {
    event.preventDefault();
    history.replaceState(null, "", tab.hash);
    pick();
  }));
  addEventListener("hashchange", pick);
  pick();
}
