// Hızır browser bridge (Manifest V3). Runs as a service worker in Chromium browsers and as an
// event page in Firefox-based browsers (Firefox, Zen, LibreWolf…); only `chrome.*` APIs that
// both implement with promises are used.
//
// Downloads are handed to the desktop app through the native messaging host before the browser's
// own download manager shows them:
// - Firefox/Zen: a blocking `webRequest` listener recognises a download from its response
//   headers (`Content-Disposition: attachment`, binary types) and cancels the request, so the
//   browser never starts it.
// - Chromium: blocking `webRequest` is not available in MV3, so the download is cancelled right
//   after it starts and the download bubble is hidden while capture is on (`downloads.ui`).
// If the app refuses or cannot be reached, the download is restarted in the browser so nothing
// is lost. Chromium warns about `webRequestBlocking` and Firefox about `downloads.ui` when
// loading the manifest; each ignores the permission it does not know.

const HOST = "app.hizir.native";
const MENU_ID = "hizir-download";
const MENU_ALL = "hizir-all-links";
const MENU_SELECTION = "hizir-selected-links";
/** URLs we gave back to the browser; their next download must not be captured again. Kept in
 * session storage: a Chromium service worker can be stopped between giving back and onCreated. */
const RETURNED_KEY = "returned";
const RETURNED_TTL = 60_000;

async function readReturned() {
  const { [RETURNED_KEY]: entries = [] } = await chrome.storage.session.get(RETURNED_KEY);
  const now = Date.now();
  return entries.filter((entry) => now - entry.at < RETURNED_TTL);
}

async function markReturned(url) {
  const entries = await readReturned();
  entries.push({ url, at: Date.now() });
  await chrome.storage.session.set({ [RETURNED_KEY]: entries });
}

/** Whether one of `urls` was given back (and forgets it). */
async function takeReturned(...urls) {
  const entries = await readReturned();
  const index = entries.findIndex((entry) => urls.includes(entry.url));
  if (index < 0) return false;
  entries.splice(index, 1);
  await chrome.storage.session.set({ [RETURNED_KEY]: entries });
  return true;
}

const t = (key) => chrome.i18n.getMessage(key);

async function isEnabled() {
  const { enabled = true } = await chrome.storage.local.get("enabled");
  return enabled;
}

async function showState() {
  const enabled = await isEnabled();
  await chrome.action.setBadgeText({ text: enabled ? "" : "OFF" });
  await chrome.action.setBadgeBackgroundColor({ color: "#6b7280" });
  await chrome.action.setTitle({ title: t(enabled ? "actionOn" : "actionOff") });
}

async function flashError() {
  await chrome.action.setBadgeBackgroundColor({ color: "#dc2626" });
  await chrome.action.setBadgeText({ text: "!" });
  setTimeout(showState, 3000);
}

const ALL_HOSTS = { origins: ["<all_urls>"] };

/** Firefox treats MV3 host permissions as optional; cookies need them. */
async function hasHostAccess() {
  try {
    return await chrome.permissions.contains(ALL_HOSTS);
  } catch {
    return false;
  }
}

/** `Cookie` header for the URL so sign-in protected downloads keep working in the app. */
async function cookieHeader(url) {
  if (!(await hasHostAccess())) return undefined;
  let cookies;
  try {
    cookies = await chrome.cookies.getAll({ url });
  } catch {
    // Firefox with first-party isolation requires `firstPartyDomain`; `null` means "any".
    // Chromium rejects the unknown key, so it is only tried after the plain call failed.
    cookies = await chrome.cookies.getAll({ url, firstPartyDomain: null }).catch(() => []);
  }
  return cookies.map((cookie) => `${cookie.name}=${cookie.value}`).join("; ") || undefined;
}

function baseName(path) {
  return path ? path.split(/[\\/]/).pop() || undefined : undefined;
}

/** Asks the app about a media stream or video page (`inspect`) or starts a quality (`grab`). */
async function mediaRequest(type, query, choice) {
  const response = await chrome.runtime.sendNativeMessage(HOST, {
    type,
    kind: query.kind,
    url: query.url,
    title: query.title || undefined,
    referrer: query.referrer || undefined,
    cookies: await cookieHeader(query.url),
    userAgent: navigator.userAgent,
    choice,
  });
  if (!response?.ok) throw new Error(response?.error ?? "no response");
  return response;
}

async function handOver(url, { fileName, referrer } = {}) {
  const response = await chrome.runtime.sendNativeMessage(HOST, {
    type: "download",
    url,
    fileName,
    referrer: referrer || undefined,
    cookies: await cookieHeader(url),
    userAgent: navigator.userAgent,
  });
  if (!response?.ok) throw new Error(response?.error ?? "no response");
}

/** Sends a page's links to the app, which opens its link picker. Each site's cookies go along
 *  so signed-in downloads keep working. */
async function sendLinks(links, { pageUrl, title }) {
  const origins = [...new Set(links.map((link) => new URL(link.url).origin))];
  const cookies = new Map(
    await Promise.all(origins.map(async (origin) => [origin, await cookieHeader(`${origin}/`)])),
  );
  const response = await chrome.runtime.sendNativeMessage(HOST, {
    type: "links",
    pageUrl,
    title: title || undefined,
    userAgent: navigator.userAgent,
    links: links.map((link) => ({
      url: link.url,
      text: link.text || undefined,
      cookies: cookies.get(new URL(link.url).origin),
    })),
  });
  if (!response?.ok) throw new Error(response?.error ?? "no response");
}

/** Asks the page's link collector (links.js) for its links. */
async function collectLinks(tabId, selection) {
  const answer = await chrome.tabs.sendMessage(tabId, { type: "links:collect", selection }, { frameId: 0 });
  return answer ?? { links: [] };
}

/** Chromium only: hides the download bubble while downloads go to Hızır. */
async function syncDownloadUi() {
  if (!chrome.downloads.setUiOptions) return;
  await chrome.downloads.setUiOptions({ enabled: !(await isEnabled()) }).catch(() => {});
}

let uiTimer = 0;
const UI_ALARM = "hizir-download-ui";
/** Lets a download the browser keeps show its bubble, then hides it again. The timer usually
 * fires; the alarm (30 s at the shortest) restores the state if the worker was stopped first. */
async function showDownloadUiBriefly() {
  if (!chrome.downloads.setUiOptions) return;
  await chrome.downloads.setUiOptions({ enabled: true }).catch(() => {});
  clearTimeout(uiTimer);
  uiTimer = setTimeout(syncDownloadUi, 10_000);
  await chrome.alarms.create(UI_ALARM, { delayInMinutes: 0.5 });
}

chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === UI_ALARM) void syncDownloadUi();
});

/** Restarts a download in the browser after the app could not take it. */
async function giveBack(url, error) {
  console.warn("Hızır: handing back to the browser:", error.message);
  await markReturned(url);
  await showDownloadUiBriefly();
  await chrome.downloads.download({ url });
}

chrome.downloads.onCreated.addListener(async (item) => {
  const url = item.finalUrl || item.url;
  if (await takeReturned(item.url, url)) return;
  // Private windows stay private; blob:/data: URLs only exist inside the browser.
  if (item.incognito || !/^https?:/i.test(url) || item.state !== "in_progress") {
    await showDownloadUiBriefly();
    return;
  }
  if (!(await isEnabled())) return;

  await chrome.downloads.cancel(item.id).catch(() => {});
  await chrome.downloads.erase({ id: item.id }).catch(() => {});
  try {
    await handOver(url, { fileName: baseName(item.filename), referrer: item.referrer });
  } catch (error) {
    await giveBack(url, error);
  }
});

// Firefox/Zen: catch downloads before the browser starts them.
const isGecko = typeof browser !== "undefined" && typeof browser.runtime?.getBrowserInfo === "function";

/** Types a browser does not display, so a navigation to them is a download. */
const DOWNLOAD_TYPES = new Set([
  "application/octet-stream",
  "application/zip",
  "application/x-zip-compressed",
  "application/x-7z-compressed",
  "application/x-rar-compressed",
  "application/vnd.rar",
  "application/x-tar",
  "application/gzip",
  "application/x-gzip",
  "application/x-bzip2",
  "application/x-xz",
  "application/zstd",
  "application/x-msdownload",
  "application/x-msdos-program",
  "application/x-msi",
  "application/x-apple-diskimage",
  "application/vnd.debian.binary-package",
  "application/x-rpm",
  "application/x-redhat-package-manager",
  "application/vnd.android.package-archive",
  "application/x-iso9660-image",
  "application/java-archive",
  "application/x-bittorrent",
]);

/** `filename*=UTF-8''…` or `filename="…"` from `Content-Disposition`. */
function dispositionName(value) {
  const encoded = /filename\*\s*=\s*(?:[\w-]+'[^']*')?"?([^";]+)"?/i.exec(value);
  if (encoded) {
    try {
      return decodeURIComponent(encoded[1]);
    } catch {
      return encoded[1];
    }
  }
  return /filename\s*=\s*"?([^";]+)"?/i.exec(value)?.[1]?.trim() || undefined;
}

/** The file name when the response is a download, otherwise `null`. */
function downloadOf(details) {
  if (details.method !== "GET" || details.statusCode < 200 || details.statusCode >= 300) {
    return null;
  }
  const disposition = header(details.responseHeaders, "content-disposition") ?? "";
  const type = (header(details.responseHeaders, "content-type") ?? "").split(";")[0].trim();
  const attachment = /^\s*attachment/i.test(disposition);
  if (!attachment && !DOWNLOAD_TYPES.has(type.toLowerCase())) return null;
  return { fileName: dispositionName(disposition) };
}

if (isGecko) {
  chrome.webRequest.onHeadersReceived.addListener(
    async (details) => {
      // Ordinary pages return at once: this blocking listener sees every navigation.
      const download = details.incognito ? null : downloadOf(details);
      if (!download || (await takeReturned(details.url)) || !(await isEnabled())) return {};
      // The request is cancelled before Firefox shows its download panel.
      handOver(details.url, {
        fileName: download.fileName,
        referrer: details.originUrl || details.documentUrl,
      })
        .then(() => closeBlankTab(details))
        .catch((error) => giveBack(details.url, error));
      return { cancel: true };
    },
    { urls: ["http://*/*", "https://*/*"], types: ["main_frame", "sub_frame"] },
    ["blocking", "responseHeaders"],
  );
}

/** A download link opened in a new tab leaves it empty after the request is cancelled. */
async function closeBlankTab(details) {
  if (details.type !== "main_frame" || details.tabId < 0) return;
  const tab = await chrome.tabs.get(details.tabId).catch(() => null);
  // Only a tab known to be empty: without host access `url` is missing, and that tab stays.
  if (tab?.url === "about:blank") await chrome.tabs.remove(tab.id);
}

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId === MENU_ALL || info.menuItemId === MENU_SELECTION) {
    if (tab?.id === undefined) return;
    try {
      const { links, title } = await collectLinks(tab.id, info.menuItemId === MENU_SELECTION);
      if (links.length === 0) throw new Error("no links");
      await sendLinks(links, { pageUrl: info.pageUrl ?? tab.url, title: title ?? tab.title });
    } catch (error) {
      console.warn("Hızır:", error.message);
      await flashError();
    }
    return;
  }
  if (info.menuItemId !== MENU_ID) return;
  const url = info.linkUrl || info.srcUrl;
  if (!url) return;
  try {
    await handOver(url, { referrer: info.pageUrl });
  } catch (error) {
    console.warn("Hızır:", error.message);
    await flashError();
  }
});

chrome.action.onClicked.addListener(async () => {
  const enable = !(await isEnabled());
  // A click is a user gesture, the only moment Firefox lets us ask for host access.
  if (enable && !(await hasHostAccess())) {
    await chrome.permissions.request(ALL_HOSTS).catch(() => false);
  }
  await chrome.storage.local.set({ enabled: enable });
  await showState();
  await syncDownloadUi();
});

async function setUp() {
  // Menus do not survive every browser restart in Firefox event pages; recreate them.
  await chrome.contextMenus.removeAll();
  chrome.contextMenus.create({
    id: MENU_ID,
    title: t("menuDownload"),
    contexts: ["link", "image", "video", "audio"],
    targetUrlPatterns: ["http://*/*", "https://*/*"],
  });
  chrome.contextMenus.create({
    id: MENU_SELECTION,
    title: t("menuSelectedLinks"),
    contexts: ["selection"],
    documentUrlPatterns: ["http://*/*", "https://*/*"],
  });
  chrome.contextMenus.create({
    id: MENU_ALL,
    title: t("menuAllLinks"),
    contexts: ["page", "selection", "link"],
    documentUrlPatterns: ["http://*/*", "https://*/*"],
  });
  await showState();
  await syncDownloadUi();
}

chrome.runtime.onInstalled.addListener(setUp);
chrome.runtime.onStartup.addListener(setUp);

// ---------------------------------------------------------------------------------------------
// Media detection: remembers audio/video files and stream manifests each tab loads, so the
// in-page button (content.js) can offer them. Kept in `storage.session` because the service
// worker is stopped when idle.

const MANIFEST_TYPES = {
  "application/vnd.apple.mpegurl": "hls",
  "application/x-mpegurl": "hls",
  "audio/mpegurl": "hls",
  "audio/x-mpegurl": "hls",
  "application/dash+xml": "dash",
};
/** Stream fragments are parts of a manifest, never offered on their own. */
const FRAGMENT_TYPES = /^(video\/mp2t|video\/iso\.segment|audio\/iso\.segment)$/i;
const FRAGMENT_PATH = /\.(ts|m4s|m4f|cmfv|cmfa|aac)$/i;
const MIN_FILE_SIZE = 512 * 1024;
const MAX_ITEMS = 30;

const tabKey = (tabId) => `media:${tabId}`;

function header(headers, name) {
  return headers?.find((entry) => entry.name.toLowerCase() === name)?.value;
}

/** Total size from `Content-Range: bytes a-b/total`, else `Content-Length` of a full response. */
function responseSize(details) {
  const range = header(details.responseHeaders, "content-range");
  const total = range?.match(/\/(\d+)\s*$/)?.[1];
  if (total) return Number(total);
  const length = header(details.responseHeaders, "content-length");
  return details.statusCode === 200 && length ? Number(length) : undefined;
}

function classify(url, contentType) {
  const type = (contentType ?? "").split(";")[0].trim().toLowerCase();
  const path = url.pathname.toLowerCase();
  if (MANIFEST_TYPES[type]) return MANIFEST_TYPES[type];
  if (path.endsWith(".m3u8")) return "hls";
  if (path.endsWith(".mpd")) return "dash";
  if (FRAGMENT_TYPES.test(type) || FRAGMENT_PATH.test(path)) return null;
  if (/^(video|audio)\//.test(type)) return "file";
  return null;
}

/** Range players request the same file many times; strip range-like query parameters
 * (`bytestart`/`byteend`: Facebook and Instagram CDNs). */
function mediaKey(url) {
  const copy = new URL(url);
  for (const name of ["range", "bytes", "start", "end", "bytestart", "byteend"]) {
    copy.searchParams.delete(name);
  }
  copy.hash = "";
  return copy.href;
}

async function readMedia(tabId) {
  const key = tabKey(tabId);
  const stored = await chrome.storage.session.get(key);
  return stored[key] ?? [];
}

async function writeMedia(tabId, items) {
  await chrome.storage.session.set({ [tabKey(tabId)]: items.slice(-MAX_ITEMS) });
}

chrome.webRequest.onHeadersReceived.addListener(
  (details) => {
    if (details.tabId < 0 || details.statusCode >= 400) return;
    let url;
    try {
      url = new URL(details.url);
    } catch {
      return;
    }
    // YouTube is resolved from the page URL (step 3); its googlevideo chunks are noise.
    if (url.hostname.endsWith("googlevideo.com")) return;
    const kind = classify(url, header(details.responseHeaders, "content-type"));
    if (!kind) return;
    const size = responseSize(details);
    if (kind === "file" && size !== undefined && size < MIN_FILE_SIZE) return;
    recordMedia(details.tabId, {
      key: mediaKey(url.href),
      url: details.url,
      kind,
      size,
      contentType: header(details.responseHeaders, "content-type"),
    });
  },
  { urls: ["http://*/*", "https://*/*"], types: ["media", "xmlhttprequest", "other"] },
  ["responseHeaders"],
);

// Serialize writes per tab: webRequest events arrive in bursts.
const pendingWrites = new Map();

function recordMedia(tabId, item) {
  const previous = pendingWrites.get(tabId) ?? Promise.resolve();
  const next = previous.then(async () => {
    const items = await readMedia(tabId);
    const existing = items.find((entry) => entry.key === item.key);
    if (existing) {
      existing.size ??= item.size;
      await writeMedia(tabId, items);
      return;
    }
    items.push(item);
    await writeMedia(tabId, items);
    chrome.tabs.sendMessage(tabId, { type: "media:changed" }).catch(() => {});
  });
  pendingWrites.set(
    tabId,
    next.catch(() => {}),
  );
}

chrome.tabs.onRemoved.addListener((tabId) => {
  pendingWrites.delete(tabId);
  chrome.storage.session.remove(tabKey(tabId));
});

chrome.tabs.onUpdated.addListener((tabId, change) => {
  // A new document starts: what the old page loaded no longer applies.
  if (change.status === "loading" && change.url) chrome.storage.session.remove(tabKey(tabId));
});

chrome.runtime.onMessage.addListener((message, sender, reply) => {
  const tabId = sender.tab?.id;
  if (tabId === undefined || typeof message?.type !== "string") return false;
  const handlers = {
    "media:list": async () => ({ items: await readMedia(tabId), enabled: await isEnabled() }),
    "media:download": async () => {
      await handOver(message.url, { fileName: message.fileName, referrer: message.referrer });
      return { ok: true };
    },
    "media:inspect": async () => {
      const { media } = await mediaRequest("inspect", message.query);
      return { ok: true, media };
    },
    "media:grab": async () => {
      await mediaRequest("grab", message.query, message.choice);
      return { ok: true };
    },
    "links:send": async () => {
      await sendLinks(message.links ?? [], { pageUrl: sender.tab?.url, title: message.title });
      return { ok: true };
    },
  };
  const handler = handlers[message.type];
  if (!handler) return false;
  handler()
    .then(reply)
    .catch((error) => reply({ ok: false, error: error.message }));
  return true; // keeps `reply` alive for the async answer
});
