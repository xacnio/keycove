// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

document.documentElement.lang = chrome.i18n.getUILanguage();
for (const element of document.querySelectorAll("[data-i18n]")) {
  const emphasis = element.querySelector("b");
  if (emphasis) {
    const [before, after] = chrome.i18n.getMessage(element.dataset.i18n, "\uFFFC").split("\uFFFC");
    element.replaceChildren(before, emphasis, after);
  } else {
    element.textContent = chrome.i18n.getMessage(element.dataset.i18n);
  }
}
for (const element of document.querySelectorAll("[data-i18n-title]")) {
  element.title = chrome.i18n.getMessage(element.dataset.i18nTitle);
}
for (const element of document.querySelectorAll("[data-i18n-label]")) {
  element.setAttribute("aria-label", chrome.i18n.getMessage(element.dataset.i18nLabel));
}
