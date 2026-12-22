// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

// Copies pages/ to <out> with HTML, CSS and JS minified, keeping each file's copyright header.
//
// It also reads the repository's releases (GITHUB_TOKEN, GITHUB_REPOSITORY): each platform has its own,
// tagged <platform>-v<version>. The newest published one of each becomes <out>/updates/<platform>.json,
// the file the apps check for updates (its <platform>-update.json asset plus the notes from the release's
// body), and the site's download links point at its files. Without releases the links go to the list.

import { cp, mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { extname, join } from "node:path";
import { transform } from "esbuild";
import { minify } from "html-minifier-terser";

const source = "pages";
const out = process.argv[2] ?? "_site";
const repo = process.env.GITHUB_REPOSITORY ?? "xacnio/keycove";
const PLATFORMS = ["desktop", "android", "extension"];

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
  const found = {};
  for (const platform of PLATFORMS) {
    const release = list.find((r) => !r.draft && !r.prerelease && r.tag_name.startsWith(`${platform}-v`));
    if (!release) continue;
    const notes = release.body?.match(/<!-- notes -->([\s\S]*?)<!-- \/notes -->/)?.[1].trim() ?? "";
    const asset = release.assets.find((a) => a.name === `${platform}-update.json`);
    const manifest = asset ? JSON.parse(await github(asset.url, "application/octet-stream")) : null;
    found[platform] = { release, notes, manifest };
  }
  return found;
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

async function build(path, found) {
  const type = extname(path);
  const text = await readFile(path, "utf8");
  if (type === ".html") {
    return minify(links(text, found), {
      collapseWhitespace: true,
      conservativeCollapse: true,
      removeComments: true,
      ignoreCustomComments: [/Copyright/],
      minifyCSS: true,
      minifyJS: true,
    });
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
  const update = { ...manifest, notes, published: release.published_at, page: release.html_url };
  await writeFile(join(out, "updates", `${platform}.json`), JSON.stringify(update, null, 2) + "\n");
  console.log(`updates/${platform}.json: ${release.tag_name}`);
}
let saved = 0;
for (const path of await files(out)) {
  if (![".html", ".css", ".js"].includes(extname(path))) continue;
  const before = (await readFile(path)).length;
  const result = await build(path, found);
  await writeFile(path, result);
  saved += before - Buffer.byteLength(result);
  console.log(`${path}: ${before} → ${Buffer.byteLength(result)} bytes`);
}
console.log(`saved ${saved} bytes`);
