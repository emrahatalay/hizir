// Hızır link collector ("download all").
//
// Answers the background's `links:collect` with the page's links (anchors, image maps, images,
// audio/video sources), or only those inside the current selection. When the user selects a
// part of the page that contains links, a small "Download N links with Hızır" button appears
// next to the selection.
(() => {
  if (window.__hizirLinks) return;
  window.__hizirLinks = true;

  const t = (key, ...substitutions) => chrome.i18n.getMessage(key, substitutions) || key;
  const MAX = 5000;

  function absolute(value) {
    try {
      const url = new URL(value, document.baseURI);
      return url.protocol === "http:" || url.protocol === "https:" ? url.href : null;
    } catch {
      return null;
    }
  }

  function textOf(element) {
    const text = element.innerText || element.getAttribute("title") || element.getAttribute("alt") || "";
    return text.replace(/\s+/g, " ").trim().slice(0, 200);
  }

  /** Every link once: anchors first, then media and image sources. */
  function collect(onlySelection) {
    const selection = window.getSelection();
    const inScope = (element) =>
      !onlySelection || (selection && selection.rangeCount > 0 && selection.containsNode(element, true));
    const seen = new Set();
    const links = [];
    const add = (raw, text) => {
      const url = absolute(raw);
      if (!url || seen.has(url) || links.length >= MAX) return;
      seen.add(url);
      links.push({ url, text });
    };
    for (const element of document.querySelectorAll("a[href], area[href]")) {
      if (inScope(element)) add(element.getAttribute("href"), textOf(element));
    }
    for (const element of document.querySelectorAll("video[src], audio[src], source[src]")) {
      if (inScope(element)) add(element.getAttribute("src"), textOf(element.closest("video, audio") ?? element));
    }
    for (const element of document.querySelectorAll("img[src]")) {
      if (inScope(element)) add(element.currentSrc || element.getAttribute("src"), textOf(element));
    }
    return links;
  }

  // ------------------------------------------------------------------ selection button

  const host = document.createElement("hizir-links");
  host.style.cssText =
    "all: initial; position: fixed; inset: 0 auto auto 0; width: 0; height: 0; z-index: 2147483647;";
  const root = host.attachShadow({ mode: "closed" });
  root.innerHTML = `
    <style>
      button { position: fixed; display: inline-flex; align-items: center; gap: 6px;
        padding: 5px 11px; border: 0; border-radius: 999px; background: rgba(15, 118, 110, 0.94);
        color: #fff; box-shadow: 0 2px 10px rgba(0, 0, 0, 0.3); cursor: pointer;
        font: 600 12.5px/1.3 -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }
      button:hover { background: rgb(13, 148, 136); }
      button[hidden] { display: none; }
      svg { width: 14px; height: 14px; }
    </style>
    <button type="button" hidden>
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4"
        stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v11m0 0-4.5-4.5M12 15l4.5-4.5M5 20h14"/></svg>
      <span></span>
    </button>`;
  const button = root.querySelector("button");
  let pending = [];
  let timer = 0;

  function mount() {
    if (!host.isConnected) document.documentElement.append(host);
  }

  function hide() {
    button.hidden = true;
    pending = [];
  }

  function update() {
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed || selection.rangeCount === 0) return hide();
    pending = collect(true);
    if (pending.length === 0) return hide();
    const rect = selection.getRangeAt(selection.rangeCount - 1).getBoundingClientRect();
    if (!rect.width && !rect.height) return hide();
    mount();
    button.querySelector("span").textContent = t("linksButton", String(pending.length));
    button.hidden = false;
    const left = Math.min(Math.max(8, rect.right - 40), window.innerWidth - 220);
    const top = rect.bottom + 8 < window.innerHeight - 36 ? rect.bottom + 8 : Math.max(8, rect.top - 36);
    button.style.left = `${left}px`;
    button.style.top = `${top}px`;
  }

  async function send(links) {
    button.hidden = true;
    try {
      const response = await chrome.runtime.sendMessage({ type: "links:send", links, title: document.title });
      if (!response?.ok) console.warn("Hızır:", response?.error);
    } catch {
      // Extension reloaded: this content script is orphaned.
    }
  }

  button.addEventListener("mousedown", (event) => event.preventDefault());
  button.addEventListener("click", () => send(pending));
  document.addEventListener("selectionchange", () => {
    clearTimeout(timer);
    timer = setTimeout(update, 250);
  });
  window.addEventListener("scroll", hide, { passive: true });

  chrome.runtime.onMessage.addListener((message, _sender, reply) => {
    if (message?.type !== "links:collect" || window !== window.top) return false;
    reply({ links: collect(Boolean(message.selection)), title: document.title });
    return false;
  });
})();
