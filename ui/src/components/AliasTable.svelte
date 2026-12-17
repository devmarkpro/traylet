<script lang="ts">
  interface Props {
    value: Record<string, string>;
    keyLabel: string;
    valueLabel: string;
    examplePairs: [string, string][];
    onchange: (next: Record<string, string>) => void;
  }

  let { value, keyLabel, valueLabel, examplePairs, onchange }: Props = $props();

  let newKey = $state("");
  let newVal = $state("");

  let entries = $derived(Object.entries(value ?? {}));
  let placeholderKey = $derived(examplePairs[0]?.[0] ?? "raw-app");
  let placeholderVal = $derived(examplePairs[0]?.[1] ?? "Display Name");

  function addEntry() {
    const k = newKey.trim();
    const v = newVal.trim();
    if (!k || !v) return;
    onchange({ ...value, [k]: v });
    newKey = "";
    newVal = "";
  }

  function removeEntry(k: string) {
    const copy = { ...value };
    delete copy[k];
    onchange(copy);
  }
</script>

<div class="alias-wrap">
  {#if entries.length > 0}
    <div class="alias-list">
      {#each entries as [k, v] (k)}
        <div class="alias-row">
          <span class="k">{k}</span>
          <span class="arrow">-></span>
          <span class="v">{v}</span>
          <button
            type="button"
            class="rm-btn"
            aria-label={`Remove alias ${k}`}
            onclick={() => removeEntry(k)}
          >
            Remove
          </button>
        </div>
      {/each}
    </div>
  {:else}
    <p class="empty-hint">No aliases configured yet. Add raw process names to group and rename them.</p>
  {/if}

  <div class="add-row">
    <input
      type="text"
      bind:value={newKey}
      aria-label={keyLabel}
      placeholder={`${keyLabel} (e.g. ${placeholderKey})`}
      onkeydown={(e) => e.key === "Enter" && addEntry()}
    />
    <input
      type="text"
      bind:value={newVal}
      aria-label={valueLabel}
      placeholder={`${valueLabel} (e.g. ${placeholderVal})`}
      onkeydown={(e) => e.key === "Enter" && addEntry()}
    />
    <button
      type="button"
      class="pill-btn"
      disabled={!newKey.trim() || !newVal.trim()}
      onclick={addEntry}
    >
      Add
    </button>
  </div>
</div>

<style>
  .alias-wrap {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: 100%;
  }

  .alias-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .alias-row {
    display: grid;
    grid-template-columns: 1fr auto 1fr auto;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
    border-radius: var(--radius-control);
    background: var(--surface-control);
    font-size: 12px;
  }

  .k,
  .v {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .arrow {
    color: var(--text-secondary);
    font-size: 11px;
  }

  .rm-btn {
    border: none;
    background: transparent;
    color: var(--danger);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    padding: 2px 4px;
    border-radius: var(--radius-control);
  }

  .rm-btn:hover {
    background: var(--danger-soft);
  }

  .empty-hint {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .add-row {
    display: grid;
    grid-template-columns: 1fr 1fr auto;
    gap: 6px;
  }

  .add-row input {
    min-width: 0;
    padding: 6px 8px;
    font-size: 12px;
    border-radius: var(--radius-control);
    border: var(--border-width) solid var(--border-subtle);
    background: var(--surface-input);
  }
</style>
