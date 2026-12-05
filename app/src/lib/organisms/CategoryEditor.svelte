<script lang="ts">
  // The user's own categories: extensions and/or sites, and an optional folder. They appear
  // in the sidebar and decide where matching files are saved.
  import Button from "../atoms/Button.svelte";
  import Input from "../atoms/Input.svelte";
  import FormField from "../molecules/FormField.svelte";
  import { api } from "../api/client";
  import type { CustomCategory } from "../api/bindings/CustomCategory";
  import { t } from "../i18n/index.svelte";
  import { settings } from "../stores/settings.svelte";

  let timer: ReturnType<typeof setTimeout> | undefined;
  let list: CustomCategory[] = $state(
    structuredClone($state.snapshot(settings.value?.categories ?? [])),
  );

  const split = (text: string) =>
    text
      .split(/[\s,;]+/)
      .map((part) => part.trim())
      .filter(Boolean);

  function save(): void {
    clearTimeout(timer);
    timer = setTimeout(() => {
      const current = settings.value;
      if (current) void settings.save({ ...current, categories: $state.snapshot(list) });
    }, 400);
  }

  function add(): void {
    const used = new Set(list.map((category) => category.id));
    let number = list.length + 1;
    while (used.has(`c${number}`)) number += 1;
    list.push({
      id: `c${number}`,
      name: t("categories.newName", { number }),
      extensions: [],
      hosts: [],
      directory: null,
    });
    save();
  }

  function remove(index: number): void {
    list.splice(index, 1);
    save();
  }

  async function chooseFolder(category: CustomCategory): Promise<void> {
    const folder = await api.pickFolder();
    if (folder) {
      category.directory = folder;
      save();
    }
  }
</script>

<section>
  <h2>{t("categories.title")}</h2>
  <p class="hint">{t("categories.intro")}</p>
  {#each list as category, index (category.id)}
    <div class="category">
      <div class="head">
        <Input
          value={category.name}
          aria-label={t("categories.name")}
          oninput={(event) => {
            category.name = event.currentTarget.value;
            save();
          }}
        />
        <Button
          variant="ghost"
          iconOnly
          icon="trash"
          label={t("categories.remove")}
          onclick={() => remove(index)}
        />
      </div>
      <FormField label={t("categories.extensions")}>
        <Input
          value={category.extensions.join(", ")}
          placeholder="iso, img"
          spellcheck={false}
          oninput={(event) => {
            category.extensions = split(event.currentTarget.value.toLowerCase());
            save();
          }}
        />
      </FormField>
      <FormField label={t("categories.hosts")}>
        <Input
          value={category.hosts.join(", ")}
          placeholder="releases.ubuntu.com"
          spellcheck={false}
          oninput={(event) => {
            category.hosts = split(event.currentTarget.value.toLowerCase());
            save();
          }}
        />
      </FormField>
      <FormField label={t("categories.folder")}>
        <div class="row">
          <span class="path">{category.directory ?? t("categories.defaultFolder")}</span>
          {#if category.directory}
            <Button
              variant="ghost"
              label={t("categories.clearFolder")}
              onclick={() => {
                category.directory = null;
                save();
              }}
            />
          {/if}
          <Button icon="folder" label={t("add.choose")} onclick={() => chooseFolder(category)} />
        </div>
      </FormField>
    </div>
  {/each}
  <div><Button icon="plus" label={t("categories.add")} onclick={add} /></div>
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    max-width: 560px;
    margin: 0 var(--space-6) var(--space-6);
    padding: var(--space-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-lg);
    background: var(--color-surface);
  }
  h2 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: var(--weight-semibold);
  }
  .hint {
    margin: 0;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }
  .category {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
  }
  .head,
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .head :global(input) {
    font-weight: var(--weight-medium);
  }
  .path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
