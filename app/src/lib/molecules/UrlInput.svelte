<script lang="ts">
  import Button from "../atoms/Button.svelte";
  import Input from "../atoms/Input.svelte";
  import { t } from "../i18n/index.svelte";

  let {
    value = $bindable(""),
    invalid = false,
    onpaste,
  }: { value?: string; invalid?: boolean; onpaste: () => void } = $props();
</script>

<div class="url-input">
  <Input
    bind:value
    {invalid}
    type="url"
    spellcheck={false}
    autocomplete="off"
    placeholder={t("add.urlPlaceholder")}
    aria-label={t("add.url")}
  />
  <Button icon="clipboard" label={t("add.paste")} onclick={onpaste} />
</div>

<style>
  .url-input {
    display: flex;
    gap: var(--space-2);
  }
</style>
