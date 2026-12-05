// Hızır in-page media button.
//
// Shows a "Download with Hızır" button over audio/video elements. Plain files go straight to
// the app; streams (HLS/DASH) and YouTube and Instagram pages are first inspected by the app,
// which answers with the available qualities. DRM-protected media (Encrypted Media Extensions) is skipped.
(() => {
  if (window.__hizirMedia) return;
  window.__hizirMedia = true;

  const t = (key, ...substitutions) => chrome.i18n.getMessage(key, substitutions) || key;
  const YOUTUBE = /(^|\.)(youtube\.com|youtube-nocookie\.com)$/.test(location.hostname);
  // Instagram plays separate video and audio tracks in byte-range pieces: the files it loads
  // are never whole videos, so the post is resolved from its address instead (like YouTube).
  const INSTAGRAM = /(^|\.)instagram\.com$/.test(location.hostname);
  const INSTAGRAM_POST = /^(?:\/[\w.]+)?\/(p|reels?|tv)\/([\w-]+)(?:\/|$)/;
  const INSTAGRAM_STORY = /^\/stories\/[^/]+\/\d+/;
  const SHOW_AFTER_PLAY_MS = 4000;
  const HIDE_DELAY_MS = 1500;

  /** Media the background saw this tab load (files and manifests). */
  let detected = [];
  let enabled = true;
  /** The element the button belongs to. */
  let target = null;
  let pointerInside = false;
  let playedAt = 0;
  let hideTimer = 0;
  let panelOpen = false;

  // ------------------------------------------------------------------ overlay

  const host = document.createElement("hizir-media");
  host.style.cssText =
    "all: initial; position: fixed; inset: 0 auto auto 0; width: 0; height: 0; z-index: 2147483647;";
  const root = host.attachShadow({ mode: "closed" });
  root.innerHTML = `
    <style>
      :host { all: initial; }
      .wrap { position: fixed; display: flex; flex-direction: column; align-items: flex-end;
        gap: 6px; font: 13px/1.35 -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }
      .wrap[hidden], .panel[hidden] { display: none; }
      button { font: inherit; cursor: pointer; }
      .btn { display: inline-flex; align-items: center; gap: 6px; padding: 6px 12px; border: 0;
        border-radius: 999px; background: rgba(79, 70, 229, 0.94); color: #fff;
        box-shadow: 0 2px 10px rgba(0, 0, 0, 0.35); font-weight: 600; }
      .btn:hover { background: rgb(67, 56, 202); }
      .btn svg { width: 15px; height: 15px; }
      .panel { min-width: 260px; max-width: 360px; max-height: 360px; overflow: auto;
        padding: 6px; border-radius: 10px; background: #fff; color: #18181b;
        box-shadow: 0 8px 30px rgba(0, 0, 0, 0.35); }
      .title { padding: 6px 8px 8px; font-weight: 600; white-space: nowrap; overflow: hidden;
        text-overflow: ellipsis; border-bottom: 1px solid rgba(0, 0, 0, 0.08); margin-bottom: 4px; }
      .row { display: flex; width: 100%; align-items: baseline; gap: 8px; padding: 7px 8px;
        border: 0; border-radius: 6px; background: transparent; color: inherit; text-align: left; }
      .row:hover:not(:disabled) { background: rgba(79, 70, 229, 0.12); }
      .row:disabled { opacity: 0.5; cursor: default; }
      .label { flex: 1; font-weight: 500; }
      .meta { color: #71717a; font-size: 12px; white-space: nowrap; }
      .note { padding: 7px 8px; color: #71717a; }
      .error { color: #dc2626; }
      .ok { color: #4338ca; }
      @media (prefers-color-scheme: dark) {
        .panel { background: #252526; color: #cccccc; border: 1px solid #3c3c3c; }
        .title { border-color: rgba(255, 255, 255, 0.1); }
        .meta, .note { color: #9d9d9d; }
        .row:hover:not(:disabled) { background: rgba(129, 140, 248, 0.15); }
        .ok { color: #a5b4fc; }
      }
    </style>
    <div class="wrap" hidden>
      <button class="btn" type="button">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4"
          stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v11m0 0-4.5-4.5M12 15l4.5-4.5M5 20h14"/></svg>
        <span></span>
      </button>
      <div class="panel" hidden></div>
    </div>`;
  const wrap = root.querySelector(".wrap");
  const button = root.querySelector(".btn");
  const panel = root.querySelector(".panel");
  button.querySelector("span").textContent = t("mediaButton");

  function mountHost() {
    // Fullscreen elements live in the top layer; the overlay must be inside to stay visible.
    const parent = document.fullscreenElement ?? document.documentElement;
    if (host.parentNode !== parent) parent.appendChild(host);
  }

  // ------------------------------------------------------------------ candidates

  const isHttp = (url) => /^https?:/i.test(url ?? "");

  function title() {
    const raw = YOUTUBE ? document.title.replace(/\s*-\s*YouTube$/, "") : document.title;
    return raw.trim() || location.hostname;
  }

  /** `https://www.instagram.com/reel/CODE/` for a post link or path, else `null`. */
  function instagramPost(path) {
    const match = INSTAGRAM_POST.exec(path ?? "");
    if (!match || match[2] === "audio") return null;
    const type = match[1] === "reels" ? "reel" : match[1];
    return `https://www.instagram.com/${type}/${match[2]}/`;
  }

  function linkPost(link) {
    return instagramPost(new URL(link.href, location.href).pathname);
  }

  /**
   * The post a video belongs to. The nearest container that links to exactly one post wins
   * (a feed item, a grid tile); once a container links to several posts, the open post or reel
   * in the address bar is used instead. Taking the first link or the address bar alone picked
   * neighbouring posts, such as a photo above the video or the post a grid sits under.
   */
  function instagramPage(element) {
    if (INSTAGRAM_STORY.test(location.pathname)) return location.origin + location.pathname;
    const tile = element.closest("a[href]");
    const own = tile && linkPost(tile);
    if (own) return own;
    let node = element.parentElement;
    for (let depth = 0; node && depth < 20; depth += 1, node = node.parentElement) {
      const posts = new Set([...node.querySelectorAll("a[href]")].map(linkPost).filter(Boolean));
      if (posts.size === 1) return [...posts][0];
      if (posts.size > 1 || node.tagName === "ARTICLE") break;
    }
    return instagramPost(location.pathname);
  }

  /** What can be downloaded for this element: plain files and things to inspect. */
  function candidates(element) {
    if (INSTAGRAM) {
      const page = instagramPage(element);
      return page ? [{ kind: "page", url: page }] : [];
    }
    if (YOUTUBE) {
      return /^\/(watch|shorts\/|embed\/|live\/)/.test(location.pathname)
        ? [{ kind: "page", url: location.href }]
        : [];
    }
    const own = [element.currentSrc, element.src, ...[...element.querySelectorAll("source")].map((s) => s.src)]
      .filter(isHttp)
      .map((url) => ({ kind: /\.m3u8(\?|$)/i.test(url) ? "hls" : /\.mpd(\?|$)/i.test(url) ? "dash" : "file", url }));
    const streams = detected.filter((item) => item.kind !== "file");
    const files = detected.filter((item) => item.kind === "file");
    // Media Source players (blob: src) are fed by a manifest; plain players by files.
    const list = own.length > 0 ? [...own, ...files] : streams.length > 0 ? streams : files;
    const seen = new Set();
    return list.filter((item) => !seen.has(item.url) && seen.add(item.url));
  }

  function eligible(element) {
    if (!element.isConnected || element.mediaKeys) return false; // DRM: not ours to touch
    const rect = element.getBoundingClientRect();
    const big = element instanceof HTMLVideoElement ? rect.width >= 200 && rect.height >= 100 : rect.width >= 120;
    return big && candidates(element).length > 0;
  }

  // ------------------------------------------------------------------ visibility & position

  function place() {
    if (!target) return;
    const rect = target.getBoundingClientRect();
    wrap.style.top = `${Math.max(8, rect.top + 8)}px`;
    wrap.style.left = "auto";
    wrap.style.right = `${Math.max(8, window.innerWidth - rect.right + 8)}px`;
  }

  function update() {
    const recentlyPlayed = Date.now() - playedAt < SHOW_AFTER_PLAY_MS;
    const show = enabled && target && eligible(target) && (pointerInside || recentlyPlayed || panelOpen);
    if (show) {
      clearTimeout(hideTimer);
      hideTimer = 0;
      mountHost();
      place();
      wrap.hidden = false;
    } else if (!wrap.hidden && !hideTimer) {
      hideTimer = setTimeout(() => {
        hideTimer = 0;
        if (!panelOpen && !pointerInside) wrap.hidden = true;
      }, HIDE_DELAY_MS);
    }
  }

  function mediaAt(x, y) {
    for (const element of document.querySelectorAll("video, audio")) {
      const rect = element.getBoundingClientRect();
      if (x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom && eligible(element)) {
        return element;
      }
    }
    return null;
  }

  let moveQueued = false;
  document.addEventListener(
    "mousemove",
    (event) => {
      if (moveQueued) return;
      moveQueued = true;
      requestAnimationFrame(() => {
        moveQueued = false;
        // Players cover the video with their own controls, so hit-test by rectangle.
        const overOverlay = event.composedPath().includes(host);
        const element = overOverlay ? target : mediaAt(event.clientX, event.clientY);
        pointerInside = element !== null;
        if (element && element !== target && !panelOpen) target = element;
        update();
      });
    },
    { passive: true, capture: true },
  );

  document.addEventListener(
    "play",
    (event) => {
      if (!(event.target instanceof HTMLMediaElement) || panelOpen) return;
      target = event.target;
      playedAt = Date.now();
      update();
      setTimeout(update, SHOW_AFTER_PLAY_MS + 50);
    },
    true,
  );

  let scrollQueued = false;
  const reposition = () => {
    if (scrollQueued || wrap.hidden) return;
    scrollQueued = true;
    requestAnimationFrame(() => {
      scrollQueued = false;
      place();
    });
  };
  window.addEventListener("scroll", reposition, { passive: true, capture: true });
  window.addEventListener("resize", reposition, { passive: true });
  document.addEventListener("fullscreenchange", () => {
    mountHost();
    update();
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && panelOpen) closePanel();
  });
  document.addEventListener(
    "pointerdown",
    (event) => {
      if (panelOpen && !event.composedPath().includes(host)) closePanel();
    },
    true,
  );

  // ------------------------------------------------------------------ panel

  function formatSize(bytes) {
    if (!bytes) return "";
    const units = ["B", "KB", "MB", "GB"];
    let value = bytes;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
      value /= 1024;
      unit += 1;
    }
    return `${value.toFixed(value >= 100 || unit === 0 ? 0 : 1)} ${units[unit]}`;
  }

  function fileLabel(url) {
    const name = decodeURIComponent(new URL(url).pathname.split("/").pop() || "");
    const quality = url.match(/(?:^|[^\d])(2160|1440|1080|720|480|360|240)p/i)?.[1];
    return quality ? `${quality}p · ${name}` : name || new URL(url).hostname;
  }

  function extension(url, contentType) {
    const fromPath = new URL(url).pathname.match(/\.([a-z0-9]{2,4})$/i)?.[1];
    if (fromPath) return fromPath.toLowerCase();
    const type = (contentType ?? "").toLowerCase();
    if (type.includes("webm")) return "webm";
    if (type.includes("mpeg") && type.startsWith("audio")) return "mp3";
    if (type.startsWith("audio")) return "m4a";
    return "mp4";
  }

  function safeName(text) {
    return text.replace(/[\\/:*?"<>|\u0000-\u001f]+/g, " ").replace(/\s+/g, " ").trim().slice(0, 150);
  }

  function row(label, meta, onClick, disabled = false) {
    const element = document.createElement("button");
    element.type = "button";
    element.className = "row";
    element.disabled = disabled;
    const labelSpan = document.createElement("span");
    labelSpan.className = "label";
    labelSpan.textContent = label;
    element.append(labelSpan);
    if (meta) {
      const metaSpan = document.createElement("span");
      metaSpan.className = "meta";
      metaSpan.textContent = meta;
      element.append(metaSpan);
    }
    if (onClick) element.addEventListener("click", onClick);
    return element;
  }

  function note(text, className = "") {
    const element = document.createElement("div");
    element.className = `note ${className}`.trim();
    element.textContent = text;
    return element;
  }

  function finish(message, ok) {
    panel.replaceChildren(note(message, ok ? "ok" : "error"));
    if (ok) setTimeout(closePanel, 1600);
  }

  async function send(message) {
    const response = await chrome.runtime.sendMessage(message);
    if (!response?.ok) throw new Error(response?.error ?? "no response");
    return response;
  }

  async function downloadFile(item) {
    try {
      await send({
        type: "media:download",
        url: item.url,
        fileName: `${safeName(title())}.${extension(item.url, item.contentType)}`,
        referrer: location.href,
      });
      finish(t("mediaStarted"), true);
    } catch (error) {
      finish(t("mediaFailed", error.message), false);
    }
  }

  /** Asks the app for the qualities of a stream or page, then lists them. */
  async function inspect(item, container) {
    const query = { kind: item.kind, url: item.url, title: title(), referrer: location.href };
    const loading = note(t("mediaLoading"));
    container.append(loading);
    try {
      const { media } = await send({ type: "media:inspect", query });
      loading.remove();
      if (!media?.choices?.length) {
        container.append(note(t("mediaNone")));
        return;
      }
      for (const choice of media.choices) {
        const label = choice.kind === "audio" ? `${t("mediaAudio")} · ${choice.label}` : choice.label;
        const meta = [choice.detail, formatSize(choice.size), noteText(choice)]
          .filter(Boolean)
          .join(" · ");
        container.append(row(label, meta, () => grab(query, choice.id), !choice.available));
      }
    } catch (error) {
      loading.replaceWith(note(failure(error), "error"));
    }
  }

  function noteText(choice) {
    if (choice.available) return "";
    return choice.note === "needsFfmpeg" ? t("mediaNeedsFfmpeg") : t("mediaUnavailable");
  }

  /** Errors the user can fix get their own message; the rest are shown as the app sent them. */
  function failure(error) {
    const message = String(error?.message ?? error);
    if (message.includes("yt-dlp is not installed")) return t("mediaNeedsYtdlp");
    if (message.includes("ffmpeg is not installed")) return t("mediaNeedsFfmpeg");
    if (message.includes("live streams")) return t("mediaLive");
    if (message.includes("DRM")) return t("mediaDrm");
    return t("mediaFailed", message);
  }

  async function grab(query, choice) {
    panel.replaceChildren(note(t("mediaStarting")));
    try {
      await send({ type: "media:grab", query, choice });
      finish(t("mediaStarted"), true);
    } catch (error) {
      finish(failure(error), false);
    }
  }

  function openPanel() {
    if (!target) return;
    panelOpen = true;
    const heading = document.createElement("div");
    heading.className = "title";
    heading.textContent = title();
    panel.replaceChildren(heading);
    const items = candidates(target);
    for (const item of items) {
      if (item.kind === "file") {
        panel.append(row(fileLabel(item.url), formatSize(item.size), () => downloadFile(item)));
      } else {
        const group = document.createElement("div");
        panel.append(group);
        inspect(item, group);
      }
    }
    if (items.length === 0) panel.append(note(t("mediaNone")));
    panel.hidden = false;
    update();
  }

  function closePanel() {
    panelOpen = false;
    panel.hidden = true;
    update();
  }

  button.addEventListener("click", () => (panelOpen ? closePanel() : openPanel()));

  // ------------------------------------------------------------------ background link

  async function refresh() {
    try {
      const response = await chrome.runtime.sendMessage({ type: "media:list" });
      detected = response?.items ?? [];
      enabled = response?.enabled ?? true;
    } catch {
      // Extension reloaded or updated: this content script is orphaned.
      detected = [];
    }
    update();
  }

  chrome.runtime.onMessage.addListener((message) => {
    if (message?.type === "media:changed") refresh();
  });
  refresh();
})();
