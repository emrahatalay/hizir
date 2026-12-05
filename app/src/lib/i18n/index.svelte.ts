// Translation catalog. Adding a language: add a file like `tr.ts`, register it below and add
// the variant to `Language` in `hizir-core`.
import type { Language } from "../api/bindings/Language";
import { en, type MessageKey } from "./en";
import { tr } from "./tr";

const catalogs: Record<Language, Record<MessageKey, string>> = { en, tr };

export function systemLanguage(): Language {
  return navigator.language.toLowerCase().startsWith("tr") ? "tr" : "en";
}

class I18n {
  language = $state<Language>(systemLanguage());

  /** Follows the saved preference, or the OS language when it is `null`. */
  use(preference: Language | null): void {
    this.language = preference ?? systemLanguage();
    document.documentElement.lang = this.language;
  }

  t = (key: MessageKey, params?: Record<string, string | number>): string => {
    const template = catalogs[this.language][key] ?? en[key];
    if (!params) return template;
    return template.replace(/\{(\w+)\}/g, (_, name: string) => String(params[name] ?? ""));
  };
}

export const i18n = new I18n();
export const t = i18n.t;
export type { MessageKey };
