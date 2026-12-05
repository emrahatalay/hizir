// Built-in and user-defined categories together; the user's rules win (as in hizir-core).
import type { CustomCategory } from "../api/bindings/CustomCategory";
import { builtInCategory, extensionOf } from "../domain/categories";
import { settings } from "./settings.svelte";

function hostOf(url: string): string {
  try {
    return new URL(url).hostname.toLowerCase();
  } catch {
    return "";
  }
}

/** Same rule as `CustomCategory::matches`. */
export function matches(category: CustomCategory, fileName: string, url: string): boolean {
  const extension = extensionOf(fileName);
  const host = hostOf(url);
  const byExtension =
    extension !== "" &&
    category.extensions.some((wanted) => wanted.replace(/^\./, "").toLowerCase() === extension);
  const byHost =
    host !== "" &&
    category.hosts.some((wanted) => {
      const site = wanted.trim().toLowerCase();
      return site !== "" && (host === site || host.endsWith(`.${site}`));
    });
  return byExtension || byHost;
}

class CategoryStore {
  custom: CustomCategory[] = $derived(settings.value?.categories ?? []);

  find(id: string): CustomCategory | undefined {
    return this.custom.find((category) => category.id === id);
  }

  /** Category id of a download: a custom id or a built-in one. */
  of = (fileName: string, url: string): string =>
    this.custom.find((category) => matches(category, fileName, url))?.id ??
    builtInCategory(fileName);
}

export const categories = new CategoryStore();
