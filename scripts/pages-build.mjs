// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

// Copies pages/ to <out> with CSS and JS minified and HTML tidied, keeping each file's copyright header.
//
// It also reads the repository's releases (GITHUB_TOKEN, GITHUB_REPOSITORY): each platform has its own,
// tagged <platform>-v<version>. The newest published one of each becomes <out>/updates/<platform>.json,
// the file the apps check for updates (its <platform>-update.json asset plus the notes from the release's
// body), and the site's download links point at its files. Without releases the links go to the list.
// changelog/ lists every published release of each platform with its notes; iOS releases have no
// files and stay pre-releases (unlisted) until Apple releases the build.

import { cp, mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { createHash } from "node:crypto";
import { basename, extname, join } from "node:path";
import { transform } from "esbuild";

const source = "pages";
const out = process.argv[2] ?? "_site";
const repo = process.env.GITHUB_REPOSITORY ?? "xacnio/keycove";
const PLATFORMS = ["desktop", "android", "extension", "ios"];
/** The ones people can get now; changelog/ says "Coming soon" for the rest (as the cards in pages/index.html do). */
const AVAILABLE = ["ios", "desktop", "android", "extension"];
const APP_STORE = "https://apps.apple.com/us/app/keycove/id6848908166";
/** Every published release, newest first. */
let published = [];

async function github(path, accept = "application/vnd.github+json") {
  const headers = { accept, "user-agent": "keycove-pages" };
  if (process.env.GITHUB_TOKEN) headers.authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
  const response = await fetch(path.startsWith("https:") ? path : `https://api.github.com${path}`, { headers });
  if (!response.ok) throw new Error(`${path}: ${response.status}`);
  return accept.includes("json") ? response.json() : response.text();
}

/** The newest published release of each platform, with its update manifest and notes. */
async function releases() {
  let list;
  try {
    list = await github(`/repos/${repo}/releases?per_page=100`);
  } catch (error) {
    console.warn(`no releases: ${error.message}`);
    return {};
  }
  // Editing a release can move it in GitHub's own order. `created_at` is the date of the tagged commit:
  // `published_at` changes when a release is made again.
  published = list.filter((r) => !r.draft).sort((a, b) => b.created_at.localeCompare(a.created_at));
  const found = {};
  for (const platform of PLATFORMS) {
    const release = published.find((r) => !r.prerelease && r.tag_name.startsWith(`${platform}-v`));
    if (!release) continue;
    const notes = notesOf(release);
    const asset = release.assets.find((a) => a.name === `${platform}-update.json`);
    const manifest = asset ? JSON.parse(await github(asset.url, "application/octet-stream")) : null;
    found[platform] = { release, notes, manifest };
  }
  return found;
}

function notesOf(release) {
  return release.body?.match(/<!-- notes -->([\s\S]*?)<!-- \/notes -->/)?.[1].trim() ?? "";
}

const escape = (text) =>
  text.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

/** The little Markdown release notes use: paragraphs, "- " lists, `code`, **bold** and [links](https://…). */
function markdown(text) {
  const inline = (line) =>
    escape(line)
      .replace(/`([^`]+)`/g, "<code>$1</code>")
      .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
      .replace(/\[([^\]]+)\]\((https:\/\/[^)\s]+)\)/g, '<a href="$2">$1</a>');
  const html = [];
  let list = null;
  let paragraph = [];
  const flush = () => {
    if (paragraph.length) html.push(`<p>${paragraph.map(inline).join(" ")}</p>`);
    if (list) html.push(`<ul>${list.map((item) => `<li>${inline(item)}</li>`).join("")}</ul>`);
    paragraph = [];
    list = null;
  };
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    const item = line.match(/^[-*]\s+(.*)$/);
    if (item) {
      if (paragraph.length) flush();
      (list ??= []).push(item[1]);
    } else if (!line || /^#+\s/.test(line)) {
      flush();
      if (line) html.push(`<h3>${inline(line.replace(/^#+\s+/, ""))}</h3>`);
    } else if (list) {
      list[list.length - 1] += ` ${line}`;
    } else {
      paragraph.push(line);
    }
  }
  flush();
  return html.join("");
}

/** A platform's releases for changelog/, newest first. */
function changelog(platform) {
  if (!AVAILABLE.includes(platform)) return '<p class="log-empty glass">Coming soon.</p>';
  // An iOS pre-release is a build on its way to the App Store: listed as coming. Other platforms'
  // pre-releases aren't listed.
  const releases = published.filter(
    (r) => r.tag_name.startsWith(`${platform}-v`) && (!r.prerelease || platform === "ios"),
  );
  const latest = releases.find((r) => !r.prerelease);
  if (!releases.length) {
    const empty = platform === "ios" ? `Out now on the <a href="${APP_STORE}">App Store</a>.` : "No releases yet.";
    return `<p class="log-empty glass">${empty}</p>`;
  }
  return releases
    .map((release) => {
      const version = release.tag_name.slice(`${platform}-v`.length);
      const date = new Date(release.created_at);
      const when = date.toLocaleDateString("en-US", { year: "numeric", month: "long", day: "numeric", timeZone: "UTC" });
      return `<article class="release glass" id="${escape(platform)}-${escape(version)}">
  <div class="release-head">
    <h2>${escape(version)}</h2>${badge(release, latest)}
    <time datetime="${date.toISOString().slice(0, 10)}">${when}</time>
    ${platform === "ios" ? "" : `<a href="${escape(release.html_url)}">Downloads</a>`}
  </div>
  ${markdown(notesOf(release)) || "<p>Fixes and improvements.</p>"}
</article>`;
    })
    .join("\n");
}

function badge(release, latest) {
  // An older pre-release never reached the store: a later version did.
  if (release.prerelease) {
    const passed = latest && release.created_at < latest.created_at;
    return passed ? "" : '<span class="latest soon">Coming soon</span>';
  }
  return release === latest ? '<span class="latest">Latest</span>' : "";
}

function platformOf(file) {
  if (/android|wear/i.test(file)) return "android";
  if (/extension/i.test(file)) return "extension";
  return "desktop";
}

/**
 * Points the release links in the site's pages at each platform's newest release: GitHub's "latest" is
 * one release of the repository, whichever platform published last. A file that release lacks goes to
 * its page, and a platform without releases to the list filtered to its tags.
 */
function links(html, found) {
  const base = `https://github.com/${repo}/releases`;
  const page = (platform) => {
    const release = found[platform]?.release;
    return release ? `${base}/tag/${release.tag_name}` : `${base}?q=${platform}-v&amp;expanded=true`;
  };
  return html
    .replaceAll(new RegExp(`${base.replaceAll(".", "\\.")}/latest/download/([\\w.-]+)`, "g"), (_, file) => {
      const platform = platformOf(file);
      const release = found[platform]?.release;
      // The pages name files without a version; releases name them Keycove-1.2.0-… (release-manifest.py).
      const version = release?.tag_name.slice(`${platform}-v`.length);
      const asset = release?.assets.find((a) => a.name === file || a.name.replace(`-${version}-`, "-") === file);
      return asset ? asset.browser_download_url : page(platform);
    })
    .replaceAll(`${base}/latest"`, `${page("desktop")}"`);
}

const HEADERS = {
  ".css": /^\/\*[\s\S]*?\*\/\n/,
  ".js": /^(\/\/.*\n)+/,
};

async function files(dir) {
  const entries = await readdir(dir, { withFileTypes: true });
  const nested = await Promise.all(entries.map((entry) => {
    const path = join(dir, entry.name);
    return entry.isDirectory() ? files(path) : [path];
  }));
  return nested.flat();
}

/** The site's own HTML without its comments and indentation, except inside elements where they count. */
function tidy(html) {
  return html
    .split(/(<(?:pre|textarea|script|style)\b[\s\S]*?<\/(?:pre|textarea|script|style)>)/)
    .map((part, i) => i % 2 ? part : part
      .replace(/<!--(?![^>]*Copyright)[\s\S]*?-->/g, "")
      .replace(/\s*\n\s*/g, "\n"))
    .join("");
}

async function build(path, found) {
  const type = extname(path);
  const text = await readFile(path, "utf8");
  if (type === ".html") {
    const filled = text.replace(/<!-- changelog:(\w+) -->/g, (_, platform) => changelog(platform));
    return tidy(links(filled, found));
  }
  const header = text.match(HEADERS[type])?.[0] ?? "";
  const { code } = await transform(text, { loader: type.slice(1), minify: true, legalComments: "none" });
  return header + code;
}

await rm(out, { recursive: true, force: true });
await cp(source, out, { recursive: true });
const found = await releases();
await mkdir(join(out, "updates"), { recursive: true });
for (const [platform, { release, notes, manifest }] of Object.entries(found)) {
  if (!manifest) continue;
  const update = { ...manifest, notes, published: release.created_at, page: release.html_url };
  await writeFile(join(out, "updates", `${platform}.json`), JSON.stringify(update, null, 2) + "\n");
  console.log(`updates/${platform}.json: ${release.tag_name}`);
}
let saved = 0;
// The CSS and JS first, so the pages can name them by content: Cloudflare keeps them for hours, and a
// page pointing at assets/site.css?v=<hash> gets this build's copy, never one cached from the last.
const hashes = {};
const order = (path) => (extname(path) === ".html" ? 1 : 0);
for (const path of (await files(out)).sort((a, b) => order(a) - order(b))) {
  if (![".html", ".css", ".js"].includes(extname(path))) continue;
  const before = (await readFile(path)).length;
  let result = await build(path, found);
  if (extname(path) === ".html") {
    result = result.replace(/((?:\.\.\/)*assets\/([\w-]+\.(?:css|js)))(?=["'])/g, (whole, ref, name) =>
      hashes[name] ? `${ref}?v=${hashes[name]}` : whole);
  } else {
    hashes[basename(path)] = createHash("sha256").update(result).digest("hex").slice(0, 10);
  }
  await writeFile(path, result);
  saved += before - Buffer.byteLength(result);
  console.log(`${path}: ${before} → ${Buffer.byteLength(result)} bytes`);
}
console.log(`saved ${saved} bytes`);
