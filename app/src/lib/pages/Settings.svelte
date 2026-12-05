<script lang="ts">
  import CategoryEditor from "../organisms/CategoryEditor.svelte";
  import SettingsPanel from "../organisms/SettingsPanel.svelte";
  import SettingsLayout from "../templates/SettingsLayout.svelte";
  import { settings } from "../stores/settings.svelte";
</script>

<SettingsLayout>
  {#if settings.value}
    <SettingsPanel initial={settings.value} />
    <CategoryEditor />
  {/if}
</SettingsLayout>
