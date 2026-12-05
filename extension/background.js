// Hızır browser bridge (Manifest V3). Runs as a service worker in Chromium browsers and as an
// event page in Firefox-based browsers (Firefox, Zen, LibreWolf…); only `chrome.*` APIs that
// both implement with promises are used.
//
// Captured downloads are cancelled in the browser and handed to the desktop app through the
// native messaging host. If the app refuses or cannot be reached, the download is restarted in
// the browser so nothing is lost.

const HOST = "app.hizir.native";
const MENU_ID = "hizir-download";
/** URLs we gave back to the browser; their next onCreated must not be captured again. */
const returned = new Set();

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

chrome.downloads.onCreated.addListener(async (item) => {
  const url = item.finalUrl || item.url;
  if (returned.delete(item.url) || returned.delete(url)) return;
  // Private windows stay private; blob:/data: URLs only exist inside the browser.
  if (item.incognito || !/^https?:/i.test(url) || item.state !== "in_progress") return;
  if (!(await isEnabled())) return;

  await chrome.downloads.cancel(item.id).catch(() => {});
  try {
    await handOver(url, { fileName: baseName(item.filename), referrer: item.referrer });
    await chrome.downloads.erase({ id: item.id });
  } catch (error) {
    console.warn("Hızır: handing back to the browser:", error.message);
    await chrome.downloads.erase({ id: item.id }).catch(() => {});
    returned.add(url);
    await chrome.downloads.download({ url });
  }
});

chrome.contextMenus.onClicked.addListener(async (info) => {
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
  await showState();
}

chrome.runtime.onInstalled.addListener(setUp);
chrome.runtime.onStartup.addListener(setUp);
