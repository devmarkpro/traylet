<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    description?: string | null;
    children: Snippet;
  }

  let { title, description = null, children }: Props = $props();
</script>

<section class="pref-group">
  <div class="group-head">
    <h3>{title}</h3>
    {#if description}
      <p>{description}</p>
    {/if}
  </div>
  <div class="group-box">
    {@render children()}
  </div>
</section>

<style>
  .pref-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .group-head h3 {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .group-head p {
    margin: 2px 0 0;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .group-box {
    display: flex;
    flex-direction: column;
    background: var(--surface-card);
    border: var(--border-width) solid var(--border-subtle);
    border-radius: var(--radius-card);
    overflow: hidden;
  }

  :global([data-platform="windows"]) .group-box {
    background: transparent;
    border: none;
    gap: 6px;
    overflow: visible;
  }
</style>
