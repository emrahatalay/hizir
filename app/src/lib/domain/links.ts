// Helpers for the link picker: a file name for each address and whether it looks like a page
// rather than a file.
import { extensionOf } from "./categories";

const PAGE_EXTENSIONS = ["", "html", "htm", "php", "asp", "aspx", "jsp", "cgi", "shtml"];

export function fileNameOf(url: string): string {
  try {
    const parsed = new URL(url);
    const last = parsed.pathname.split("/").filter(Boolean).pop() ?? "";
    return decodeURIComponent(last) || parsed.hostname;
  } catch {
    return url;
  }
}

export function hostOf(url: string): string {
  try {
    return new URL(url).hostname;
  } catch {
    return "";
  }
}

/** Web pages (no extension, .html, .php…) are hidden unless the user asks for them. */
export function looksLikePage(url: string): boolean {
  try {
    const path = new URL(url).pathname;
    const last = path.split("/").pop() ?? "";
    return PAGE_EXTENSIONS.includes(extensionOf(last));
  } catch {
    return true;
  }
}
