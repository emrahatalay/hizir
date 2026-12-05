<script lang="ts" module>
  export type MenuItem =
    | { kind?: "item"; label: string; onselect: () => void; disabled?: boolean; danger?: boolean }
    | { kind: "check"; label: string; checked: boolean; onselect: () => void; disabled?: boolean }
    | { kind: "separator" };
</script>

<script lang="ts">
  // Right-click menu at the pointer. Closes on selection, Escape, outside click or scroll.
  let { x, y, items, onclose }: { x: number; y: number; items: MenuItem[]; onclose: () => void } =
    $props();

  let menu: HTMLElement | undefined = $state();
  // Kept inside the window.
  const left = $derived(Math.min(x, window.innerWidth - (menu?.offsetWidth ?? 220) - 4));
  const top = $derived(Math.min(y, window.innerHeight - (menu?.offsetHeight ?? 200) - 4));

  $effect(() => {
    menu?.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") onclose();
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const buttons = [...(menu?.querySelectorAll<HTMLElement>("button:not(:disabled)") ?? [])];
    const index = buttons.indexOf(document.activeElement as HTMLElement);
    const next = event.key === "ArrowDown" ? index + 1 : index - 1;
    buttons[(next + buttons.length) % buttons.length]?.focus();
  }

  function onpointerdown(event: PointerEvent): void {
    if (!menu?.contains(event.target as Node)) onclose();
  }
</script>

<svelte:window {onkeydown} {onpointerdown} onblur={onclose} onresize={onclose} />

<div class="menu" role="menu" bind:this={menu} style:left="{left}px" style:top="{top}px">
  {#each items as item, index (index)}
    {#if item.kind === "separator"}
      <hr />
    {:else}
      <button
        type="button"
        role={item.kind === "check" ? "menuitemcheckbox" : "menuitem"}
        aria-checked={item.kind === "check" ? item.checked : undefined}
        class:danger={item.kind !== "check" && item.danger}
        disabled={item.disabled}
        onclick={() => {
          item.onselect();
          onclose();
        }}
      >
        {#if item.kind === "check"}<span class="mark">{item.checked ? "✓" : ""}</span>{/if}
        {item.label}
      </button>
    {/if}
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 50;
    min-width: 200px;
    padding: var(--space-1);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    box-shadow: var(--shadow-lg, 0 8px 24px rgb(0 0 0 / 0.25));
  }
  button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    padding: 5px var(--space-2);
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-sm);
    text-align: left;
    cursor: pointer;
  }
  button:hover:not(:disabled),
  button:focus-visible {
    outline: none;
    background: var(--color-accent);
    color: var(--color-on-accent);
  }
  button:disabled {
    color: var(--color-text-subtle);
    cursor: default;
  }
  .danger {
    color: var(--color-danger);
  }
  .mark {
    width: 1em;
  }
  hr {
    margin: var(--space-1) 0;
    border: 0;
    border-top: 1px solid var(--color-border);
  }
</style>
