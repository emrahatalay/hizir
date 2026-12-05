// Settings state plus the side effects that belong to it: theme and language.
import { api } from "../api/client";
import type { Settings } from "../api/bindings/Settings";
import type { Theme } from "../api/bindings/Theme";
import { i18n } from "../i18n/index.svelte";

export function applyTheme(theme: Theme): void {
  document.documentElement.dataset.theme = theme;
}

class SettingsStore {
  value: Settings | null = $state(null);

  async load(): Promise<void> {
    this.#apply(await api.settings());
  }

  async save(next: Settings): Promise<void> {
    this.#apply(await api.saveSettings(next));
  }

  #apply(settings: Settings): void {
    this.value = settings;
    applyTheme(settings.theme);
    i18n.use(settings.language);
  }
}

export const settings = new SettingsStore();
