// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

// Shared by the popup and the menu under a field.

// Markup parsed apart from the page (DOMParser runs no scripts) and moved in; every dynamic value in it
// is escaped first, as with innerHTML before.
export const setHTML = (element, html) => {
  const parsed = new DOMParser().parseFromString(`<body>${html}</body>`, "text/html");
  element.replaceChildren(...parsed.body.childNodes);
};

export const escape = (text) =>
  String(text ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

/** As `keycove_core::tint::hue_of`, so a login looks the same in Keycove (64-bit FNV-1a over the lowercased title). */
const HUES = [0.62, 0.07, 0.36, 0.95, 0.13, 0.53, 0.78, 0.0, 0.45, 0.7, 0.27, 0.87];
function hueOf(title) {
  let hash = 0xcbf29ce484222325n;
  for (const byte of new TextEncoder().encode(String(title).toLowerCase())) {
    hash ^= BigInt(byte);
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  hash ^= hash >> 29n;
  return HUES[Number(hash % BigInt(HUES.length))] * 360;
}

/** As `keycove_core::listing::initial`: uppercased without locale rules (no dotted capital I); "•" if none. */
function initialOf(title) {
  const first = [...String(title ?? "")].find((c) => /[\p{Alphabetic}\p{N}]/u.test(c));
  return first ? [...first.toUpperCase()][0] : "•";
}

export const CLOCK = `<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>`;

/** The login's site icon, or its first letter on Keycove's color for it. */
export function avatar(item) {
  if (typeof item.icon === "string" && /^[A-Za-z0-9+/]+={0,2}$/.test(item.icon)) {
    const look = item.icon_style === "light" || item.icon_style === "full" ? ` ${item.icon_style}` : "";
    return `<div class="avatar icon${look}"><img alt="" src="data:image/png;base64,${item.icon}"></div>`;
  }
  return `<div class="avatar" style="background:hsl(${hueOf(item.title || "")} 70% 52%);color:#fff">${escape(initialOf(item.title))}</div>`;
}
