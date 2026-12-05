// Hızır browser bridge (Manifest V3 service worker).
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

/** `Cookie` header for the URL so sign-in protected downloads keep working in the app. */
async function cookieHeader(url) {
  try {
    const cookies = await chrome.cookies.getAll({ url });
    return cookies.map((cookie) => `${cookie.name}=${cookie.value}`).join("; ") || undefined;
  } catch {
    return undefined;
  }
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
  await chrome.storage.local.set({ enabled: !(await isEnabled()) });
  await showState();
});

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({
    id: MENU_ID,
    title: t("menuDownload"),
    contexts: ["link", "image", "video", "audio"],
    targetUrlPatterns: ["http://*/*", "https://*/*"],
  });
  showState();
});

chrome.runtime.onStartup.addListener(showState);
