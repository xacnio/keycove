// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

// Copies pages/ to <out> with HTML, CSS and JS minified, keeping each file's copyright header.

import { cp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { extname, join } from "node:path";
import { transform } from "esbuild";
import { minify } from "html-minifier-terser";

const source = "pages";
const out = process.argv[2] ?? "_site";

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

async function build(path) {
  const type = extname(path);
  const text = await readFile(path, "utf8");
  if (type === ".html") {
    return minify(text, {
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
let saved = 0;
for (const path of await files(out)) {
  if (![".html", ".css", ".js"].includes(extname(path))) continue;
  const before = (await readFile(path)).length;
  const result = await build(path);
  await writeFile(path, result);
  saved += before - Buffer.byteLength(result);
  console.log(`${path}: ${before} → ${Buffer.byteLength(result)} bytes`);
}
console.log(`saved ${saved} bytes`);
